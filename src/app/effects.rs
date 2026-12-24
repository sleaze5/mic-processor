use std::path::Path;
use std::time::{Duration, Instant};

use mic_processor::dsp::{EffectKind, EffectState};
use mic_processor::engine::{ChainController, ChainError};
use mic_processor::plugins::Plugin;
use mic_processor::profiles::{export_effect, parse_effects};

use super::RouteController;
use crate::chain_editor::{ChainEditor, ChainedEffect, EffectKey, EffectSource};

/// How long the values of a plugin rest before a change in its editor is saved, so
/// that a turned knob saves once.
const PLUGIN_SAVE_DELAY: Duration = Duration::from_millis(500);

impl RouteController {
	pub fn effects(&self) -> &[ChainedEffect] {
		self.chain_editor.effects()
	}

	pub fn add_effect(&mut self, kind: EffectKind) -> Option<EffectKey> {
		let outcome = self.edit_chain(|editor, chain| {
			editor.add(EffectState::new(kind), false, chain)
		});
		let key = outcome.as_ref().ok().copied();
		self.finish_chain_edit(outcome.map(|_| ()));
		key
	}

	/// Adds the effects of the JSON text to the end of the chain, with their values
	/// and bypass states. The first effect that the chain refuses stops the paste.
	pub fn paste_effects(&mut self, text: &str) -> Vec<EffectKey> {
		let effects = match parse_effects(text) {
			Ok(effects) => effects,
			Err(error) => {
				self.show_notice(error.to_string());
				return Vec::new();
			},
		};
		let mut keys = Vec::new();
		let outcome = self.edit_chain(|editor, mut chain| {
			for effect in effects {
				keys.push(editor.add_from_profile(effect, chain.as_deref_mut())?);
			}
			Ok(())
		});
		self.log("effects pasted", &[("count", &keys.len())]);
		self.finish_chain_edit(outcome);
		keys
	}

	/// The effect as JSON, which [`Self::paste_effects`] takes.
	pub fn export_effect(&self, key: EffectKey) -> Option<String> {
		let effect = self.chain_editor.find(key)?;
		Some(export_effect(&effect.to_saved()))
	}

	/// Adds the VST2, VST3, or CLAP plugin at `path` to the end of the chain.
	pub fn add_plugin(&mut self, path: &Path) -> Option<EffectKey> {
		let plugin = match Plugin::load(path, None) {
			Ok(plugin) => plugin,
			Err(error) => {
				self.log("could not add plugin", &[("error", &format!("{error:?}"))]);
				self.show_notice(error.to_string());
				return None;
			},
		};
		let outcome = self.edit_chain(|editor, chain| editor.add_plugin(plugin, chain));
		if outcome.is_ok() {
			self.log("plugin added", &[]);
		}
		let key = outcome.as_ref().ok().copied();
		self.finish_chain_edit(outcome.map(|_| ()));
		key
	}

	pub fn reload_plugin(&mut self, key: EffectKey) {
		let outcome = self.edit_chain(|editor, chain| editor.reload_plugin(key, chain));
		self.finish_chain_edit(outcome);
	}

	pub fn plugin_parameter(&self, key: EffectKey, index: usize) -> Option<f32> {
		let plugin = self.plugin(key)?;
		(index < plugin.parameters().len()).then(|| plugin.parameter_value(index))
	}

	pub fn plugin_parameter_default(
		&self,
		key: EffectKey,
		index: usize,
	) -> Option<f32> {
		Some(self.plugin(key)?.parameters().get(index)?.default)
	}

	pub fn set_plugin_parameter(
		&mut self,
		key: EffectKey,
		parameter_index: usize,
		value: f32,
		is_final: bool,
	) {
		let Some(plugin) = self.plugin(key) else {
			return;
		};
		plugin.set_parameter_value(parameter_index, value);
		if is_final {
			self.save_profile();
		}
	}

	pub fn open_plugin_editor(&mut self, key: EffectKey, owner: isize) {
		let outcome = self
			.chain_editor
			.find_plugin_mut(key)
			.and_then(|plugin| plugin.plugin_mut())
			.map(|plugin| plugin.open_editor(owner));
		if let Some(Err(error)) = outcome {
			self.show_notice(error.to_string());
		}
	}

	fn plugin(&self, key: EffectKey) -> Option<&Plugin> {
		match &self.chain_editor.find(key)?.source {
			EffectSource::Plugin(plugin) => plugin.plugin(),
			EffectSource::BuiltIn(_) => None,
		}
	}

	/// Saves the profile once the values that the editor of a plugin changed rest.
	pub(super) fn follow_plugin_changes(&mut self) {
		self.chain_editor.release_retired_plugins();
		// Every plugin takes its change, so the count goes through all of them.
		let has_change = self
			.chain_editor
			.loaded_plugins()
			.filter(|(_, plugin)| plugin.take_change())
			.count()
			> 0;
		let restarts: Vec<EffectKey> = self
			.chain_editor
			.loaded_plugins()
			.filter(|(_, plugin)| plugin.take_restart_request())
			.map(|(key, _)| key)
			.collect();
		for key in restarts {
			let outcome = self.edit_chain(|editor, chain| editor.replace(key, chain));
			self.show_error(outcome);
		}
		let now = Instant::now();
		if has_change {
			self.plugin_change_at = Some(now);
		}
		if self
			.plugin_change_at
			.is_some_and(|changed_at| now - changed_at >= PLUGIN_SAVE_DELAY)
		{
			self.plugin_change_at = None;
			self.save_profile();
		}
	}

	pub fn remove_effect(&mut self, key: EffectKey) {
		let outcome = self.edit_chain(|editor, chain| editor.remove(key, chain));
		self.finish_chain_edit(outcome);
	}

	pub fn move_effect(&mut self, key: EffectKey, index: usize) {
		let outcome =
			self.edit_chain(|editor, chain| editor.move_to(key, index, chain));
		self.finish_chain_edit(outcome);
	}

	pub fn set_effect_bypassed(&mut self, key: EffectKey, is_bypassed: bool) {
		let outcome = self
			.edit_chain(|editor, chain| editor.set_bypassed(key, is_bypassed, chain));
		self.finish_chain_edit(outcome);
	}

	pub fn set_parameter(
		&mut self,
		key: EffectKey,
		parameter_index: usize,
		value: f32,
		is_final: bool,
	) {
		let Some(state) = self.built_in_state(key) else {
			return;
		};
		state.values().set(parameter_index, value);
		let can_change_latency =
			state.values().parameters()[parameter_index].can_change_latency;
		if is_final {
			self.finish_parameter_change(key, can_change_latency);
		}
	}

	pub fn reset_effect(&mut self, key: EffectKey) {
		self.change_every_parameter(key, |state| state.values().reset_all());
	}

	pub fn apply_preset(&mut self, key: EffectKey, preset_index: usize) {
		self.change_every_parameter(key, |state| {
			if let Some(preset) = state.kind().presets().get(preset_index) {
				state.apply_preset(preset);
			}
		});
	}

	/// Preparing an effect again restarts its sound, so only a latency change does it.
	fn change_every_parameter(
		&mut self,
		key: EffectKey,
		change: impl FnOnce(&EffectState),
	) {
		let Some(state) = self.built_in_state(key) else {
			return;
		};
		let latency_values = |state: &EffectState| -> Vec<u32> {
			let values = state.values();
			(0..values.parameters().len())
				.filter(|index| values.parameters()[*index].can_change_latency)
				.map(|index| values.get(index).to_bits())
				.collect()
		};
		let latency_values_before = latency_values(state);
		change(state);
		let has_changed_latency = latency_values(state) != latency_values_before;
		self.finish_parameter_change(key, has_changed_latency);
	}

	pub fn built_in_state(&self, key: EffectKey) -> Option<&EffectState> {
		match &self.chain_editor.find(key)?.source {
			EffectSource::BuiltIn(state) => Some(state),
			EffectSource::Plugin(_) => None,
		}
	}

	fn finish_parameter_change(&mut self, key: EffectKey, can_change_latency: bool) {
		let outcome = if can_change_latency {
			self.edit_chain(|editor, chain| editor.replace(key, chain))
		} else {
			Ok(())
		};
		self.finish_chain_edit(outcome);
	}

	pub(super) fn edit_chain<T>(
		&mut self,
		edit: impl FnOnce(
			&mut ChainEditor,
			Option<&mut ChainController>,
		) -> Result<T, ChainError>,
	) -> Result<T, ChainError> {
		let chain = self
			.engine
			.as_mut()
			.filter(|engine| engine.failure().is_none())
			.map(|engine| engine.controls_mut().chain_mut());
		edit(&mut self.chain_editor, chain)
	}

	fn finish_chain_edit(&mut self, outcome: Result<(), ChainError>) {
		self.show_error(outcome);
		self.save_profile();
	}

	pub(super) fn save_profile(&mut self) {
		let outcome = self.chain_editor.save();
		self.show_error(outcome);
	}
}
