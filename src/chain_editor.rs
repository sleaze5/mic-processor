use std::borrow::Cow;
use std::ffi::OsStr;
use std::fmt;
use std::path::Path;

use mic_processor::dsp::{Effect, EffectState};
use mic_processor::engine::{ChainController, ChainError, ChannelMix, EffectId};
use mic_processor::plugins::{Plugin, PluginError, PluginFormat};
use mic_processor::profiles::{
	BuiltInEffect, DEFAULT_PROFILE_NAME, PluginEffect, Profile, ProfileEffect,
	ProfileError, ProfileLibrary,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EffectKey(u64);

impl fmt::Display for EffectKey {
	fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
		self.0.fmt(formatter)
	}
}

pub struct ChainedEffect {
	pub key: EffectKey,
	pub source: EffectSource,
	pub is_bypassed: bool,
	id_in_chain: Option<EffectId>,
}

pub enum EffectSource {
	BuiltIn(EffectState),
	Plugin(ChainedPlugin),
}

impl EffectSource {
	/// `None` for a plugin that did not load, which stays out of the chain.
	fn create_effect(&self) -> Option<Box<dyn Effect>> {
		match self {
			Self::BuiltIn(state) => Some(state.create_effect()),
			Self::Plugin(plugin) => plugin.plugin().map(Plugin::create_effect),
		}
	}
}

/// A plugin of the chain. A plugin that did not load keeps its saved entry, so that
/// the profile never loses its path or state.
pub struct ChainedPlugin {
	saved: PluginEffect,
	loaded: Result<Plugin, PluginError>,
}

impl ChainedPlugin {
	fn load(saved: PluginEffect) -> Self {
		let loaded = Plugin::load(&saved.path, saved.state.as_ref());
		Self { saved, loaded }
	}

	pub fn plugin(&self) -> Option<&Plugin> {
		self.loaded.as_ref().ok()
	}

	pub fn plugin_mut(&mut self) -> Option<&mut Plugin> {
		self.loaded.as_mut().ok()
	}

	pub fn error(&self) -> Option<&PluginError> {
		self.loaded.as_ref().err()
	}

	pub fn path(&self) -> &Path {
		&self.saved.path
	}

	pub fn format(&self) -> Option<PluginFormat> {
		self.saved.format()
	}

	/// The name that the plugin gives, or the name of its file when it did not load.
	pub fn name(&self) -> Cow<'_, str> {
		match &self.loaded {
			Ok(plugin) => Cow::Borrowed(plugin.name()),
			Err(_) => {
				self.saved.path.file_stem().map_or_default(OsStr::to_string_lossy)
			},
		}
	}

	fn to_saved(&self, is_bypassed: bool) -> PluginEffect {
		match &self.loaded {
			Ok(plugin) => PluginEffect {
				is_bypassed,
				path: plugin.path().to_path_buf(),
				state: Some(plugin.save_state()),
			},
			Err(_) => PluginEffect { is_bypassed, ..self.saved.clone() },
		}
	}
}

pub struct ChainEditor {
	library: Option<ProfileLibrary>,
	profile_name: String,
	effects: Vec<ChainedEffect>,
	/// Removed plugins that wait until the chain releases them, so that they unload
	/// on the UI thread and never on an audio thread.
	retired_plugins: Vec<Plugin>,
	/// The mix of a profile before version 6, which the settings now hold.
	channel_mix_before_version_6: Option<ChannelMix>,
	next_key: u64,
}

impl ChainEditor {
	pub fn load(saved_profile_name: Option<&str>) -> Self {
		let library = ProfileLibrary::in_app_data();
		let profile_name = saved_profile_name
			.and_then(|name| library.as_ref()?.find(name))
			.unwrap_or_else(|| DEFAULT_PROFILE_NAME.to_owned());
		let mut editor = Self {
			library,
			profile_name,
			effects: Vec::new(),
			retired_plugins: Vec::new(),
			channel_mix_before_version_6: None,
			next_key: 0,
		};
		editor.load_profile();
		editor
	}

	pub fn library(&self) -> Option<&ProfileLibrary> {
		self.library.as_ref()
	}

	pub fn profile_name(&self) -> &str {
		&self.profile_name
	}

	pub fn set_profile_name(&mut self, profile_name: String) {
		self.profile_name = profile_name;
	}

	pub fn profile(&self) -> Profile {
		Profile {
			effects: self
				.effects
				.iter()
				.map(|effect| match &effect.source {
					EffectSource::BuiltIn(state) => ProfileEffect::BuiltIn(
						BuiltInEffect::new(state, effect.is_bypassed),
					),
					EffectSource::Plugin(plugin) => {
						ProfileEffect::Plugin(plugin.to_saved(effect.is_bypassed))
					},
				})
				.collect(),
			channel_mix: None,
		}
	}

	/// A removal that the chain refuses keeps the current profile.
	pub fn switch(
		&mut self,
		profile_name: String,
		mut chain: Option<&mut ChainController>,
	) -> Result<(), ChainError> {
		if let Some(chain) = chain.as_deref_mut() {
			for effect in &mut self.effects {
				if let Some(id) = effect.id_in_chain {
					chain.remove(id)?;
					effect.id_in_chain = None;
				}
			}
		}
		self.profile_name = profile_name;
		self.load_profile();
		match chain {
			Some(chain) => self.rebuild(chain),
			None => Ok(()),
		}
	}

	fn load_profile(&mut self) {
		let profile = self
			.library
			.as_ref()
			.map_or_default(|library| library.load(&self.profile_name));
		let effects = std::mem::take(&mut self.effects);
		self.retire(effects);
		self.effects = profile
			.effects
			.into_iter()
			.map(|effect| self.create_from_profile(effect))
			.collect();
		self.channel_mix_before_version_6 = profile.channel_mix;
	}

	pub fn take_channel_mix_before_version_6(&mut self) -> Option<ChannelMix> {
		self.channel_mix_before_version_6.take()
	}

	pub fn effects(&self) -> &[ChainedEffect] {
		&self.effects
	}

	pub fn find(&self, key: EffectKey) -> Option<&ChainedEffect> {
		self.effects.iter().find(|effect| effect.key == key)
	}

	pub fn find_plugin_mut(&mut self, key: EffectKey) -> Option<&mut ChainedPlugin> {
		self.effects.iter_mut().find(|effect| effect.key == key).and_then(|effect| {
			match &mut effect.source {
				EffectSource::Plugin(plugin) => Some(plugin),
				EffectSource::BuiltIn(_) => None,
			}
		})
	}

	pub fn loaded_plugins(&self) -> impl Iterator<Item = (EffectKey, &Plugin)> {
		self.effects.iter().filter_map(|effect| match &effect.source {
			EffectSource::Plugin(plugin) => Some((effect.key, plugin.plugin()?)),
			EffectSource::BuiltIn(_) => None,
		})
	}

	/// Drops the removed plugins that the chain no longer uses.
	pub fn release_retired_plugins(&mut self) {
		self.retired_plugins.retain(|plugin| !plugin.is_released_by_chain());
	}

	pub fn rebuild(&mut self, chain: &mut ChainController) -> Result<(), ChainError> {
		let mut outcome = Ok(());
		for effect in &mut self.effects {
			effect.id_in_chain = None;
			let Some(created) = effect.source.create_effect() else {
				continue;
			};
			let index = chain.entries().len();
			match chain.add(index, created) {
				Ok(id) => {
					effect.id_in_chain = Some(id);
					if effect.is_bypassed {
						outcome = outcome.and(chain.set_bypassed(id, true));
					}
				},
				Err(error) => outcome = outcome.and(Err(error)),
			}
		}
		outcome
	}

	/// An effect whose bypass the chain refuses stays in the chain and On.
	pub fn add(
		&mut self,
		state: EffectState,
		is_bypassed: bool,
		chain: Option<&mut ChainController>,
	) -> Result<EffectKey, ChainError> {
		let chained =
			self.create_chained_effect(EffectSource::BuiltIn(state), is_bypassed);
		self.push(chained, chain)
	}

	/// Adds an effect of a profile, such as a pasted one, to the end of the chain.
	pub fn add_from_profile(
		&mut self,
		effect: ProfileEffect,
		chain: Option<&mut ChainController>,
	) -> Result<EffectKey, ChainError> {
		let chained = self.create_from_profile(effect);
		self.push(chained, chain)
	}

	/// A plugin that does not load is not added.
	pub fn add_plugin(
		&mut self,
		path: &Path,
		chain: Option<&mut ChainController>,
	) -> Result<Result<EffectKey, ChainError>, PluginError> {
		let plugin = Plugin::load(path, None)?;
		let saved =
			PluginEffect { is_bypassed: false, path: path.to_path_buf(), state: None };
		let source = EffectSource::Plugin(ChainedPlugin { saved, loaded: Ok(plugin) });
		let chained = self.create_chained_effect(source, false);
		Ok(self.push(chained, chain))
	}

	/// Loads a plugin that did not load again, and puts it in its place in the chain.
	pub fn reload_plugin(
		&mut self,
		key: EffectKey,
		chain: Option<&mut ChainController>,
	) -> Result<(), ChainError> {
		let Some(index) = self.index_of(key) else {
			return Ok(());
		};
		let effect = &mut self.effects[index];
		let EffectSource::Plugin(plugin) = &mut effect.source else {
			return Ok(());
		};
		if plugin.plugin().is_some() {
			return Ok(());
		}
		*plugin = ChainedPlugin::load(plugin.saved.clone());
		let (Some(chain), Some(created)) = (chain, effect.source.create_effect())
		else {
			return Ok(());
		};
		let chain_index = self.effects[..index]
			.iter()
			.filter(|effect| effect.id_in_chain.is_some())
			.count();
		let id = chain.add(chain_index, created)?;
		let effect = &mut self.effects[index];
		effect.id_in_chain = Some(id);
		if effect.is_bypassed {
			chain.set_bypassed(id, true)?;
		}
		Ok(())
	}

	fn push(
		&mut self,
		mut chained: ChainedEffect,
		chain: Option<&mut ChainController>,
	) -> Result<EffectKey, ChainError> {
		let is_bypassed = chained.is_bypassed;
		let mut bypass_outcome = Ok(());
		if let Some(chain) = chain
			&& let Some(created) = chained.source.create_effect()
		{
			let index = chain.entries().len();
			let id = match chain.add(index, created) {
				Ok(id) => id,
				Err(error) => {
					self.retire(vec![chained]);
					return Err(error);
				},
			};
			chained.id_in_chain = Some(id);
			if is_bypassed {
				bypass_outcome = chain.set_bypassed(id, true);
				chained.is_bypassed = bypass_outcome.is_ok();
			}
		}
		let key = chained.key;
		self.effects.push(chained);
		bypass_outcome.map(|()| key)
	}

	pub fn remove(
		&mut self,
		key: EffectKey,
		chain: Option<&mut ChainController>,
	) -> Result<(), ChainError> {
		let Some(index) = self.index_of(key) else {
			return Ok(());
		};
		if let (Some(chain), Some(id)) = (chain, self.effects[index].id_in_chain) {
			chain.remove(id)?;
		}
		let effect = self.effects.remove(index);
		self.retire(vec![effect]);
		Ok(())
	}

	pub fn move_to(
		&mut self,
		key: EffectKey,
		index: usize,
		chain: Option<&mut ChainController>,
	) -> Result<(), ChainError> {
		let Some(current_index) = self.index_of(key) else {
			return Ok(());
		};
		let index = index.min(self.effects.len() - 1);
		if let (Some(chain), Some(id)) =
			(chain, self.effects[current_index].id_in_chain)
		{
			let chain_index = self.effects[..=index]
				.iter()
				.filter(|effect| effect.id_in_chain.is_some())
				.count()
				.saturating_sub(1);
			chain.move_to(id, chain_index)?;
		}
		let effect = self.effects.remove(current_index);
		self.effects.insert(index, effect);
		Ok(())
	}

	pub fn set_bypassed(
		&mut self,
		key: EffectKey,
		is_bypassed: bool,
		chain: Option<&mut ChainController>,
	) -> Result<(), ChainError> {
		let Some(index) = self.index_of(key) else {
			return Ok(());
		};
		if let (Some(chain), Some(id)) = (chain, self.effects[index].id_in_chain) {
			chain.set_bypassed(id, is_bypassed)?;
		}
		self.effects[index].is_bypassed = is_bypassed;
		Ok(())
	}

	/// Prepares the effect again with a new instance, which takes its new latency.
	pub fn replace(
		&mut self,
		key: EffectKey,
		chain: Option<&mut ChainController>,
	) -> Result<(), ChainError> {
		let Some(effect) = self.find(key) else {
			return Ok(());
		};
		match (chain, effect.id_in_chain, effect.source.create_effect()) {
			(Some(chain), Some(id), Some(created)) => chain.replace(id, created),
			_ => Ok(()),
		}
	}

	pub fn save(&self) -> Result<(), ProfileError> {
		match &self.library {
			Some(library) => library.save(&self.profile_name, &self.profile()),
			None => Ok(()),
		}
	}

	fn index_of(&self, key: EffectKey) -> Option<usize> {
		self.effects.iter().position(|effect| effect.key == key)
	}

	fn create_from_profile(&mut self, effect: ProfileEffect) -> ChainedEffect {
		match effect {
			ProfileEffect::BuiltIn(effect) => self.create_chained_effect(
				EffectSource::BuiltIn(effect.to_state()),
				effect.is_bypassed,
			),
			ProfileEffect::Plugin(saved) => {
				let is_bypassed = saved.is_bypassed;
				let source = EffectSource::Plugin(ChainedPlugin::load(saved));
				self.create_chained_effect(source, is_bypassed)
			},
		}
	}

	fn create_chained_effect(
		&mut self,
		source: EffectSource,
		is_bypassed: bool,
	) -> ChainedEffect {
		let key = EffectKey(self.next_key);
		self.next_key += 1;
		ChainedEffect { key, source, is_bypassed, id_in_chain: None }
	}

	/// Keeps the loaded plugins of `effects` until the chain releases them.
	fn retire(&mut self, effects: Vec<ChainedEffect>) {
		for effect in effects {
			if let EffectSource::Plugin(ChainedPlugin {
				loaded: Ok(mut plugin), ..
			}) = effect.source
			{
				plugin.close_editor();
				self.retired_plugins.push(plugin);
			}
		}
	}
}
