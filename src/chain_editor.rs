//! The effects that the user chose. They outlive the running chain, so each start
//! of the route rebuilds the chain from them.

use mic_processor::dsp::{EffectKind, EffectState};
use mic_processor::engine::{ChainController, ChainError, EffectId};
use mic_processor::profiles::{Profile, ProfileEffect, ProfileFile};

/// Identifies an effect in the UI while the app runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EffectKey(u64);

impl EffectKey {
	pub fn number(self) -> u64 {
		self.0
	}
}

pub struct ChainedEffect {
	pub key: EffectKey,
	pub state: EffectState,
	pub is_bypassed: bool,
	/// The place in the running chain, or `None` while the route is stopped.
	id: Option<EffectId>,
}

pub struct ChainEditor {
	file: Option<ProfileFile>,
	effects: Vec<ChainedEffect>,
	next_key: u64,
}

impl ChainEditor {
	pub fn load() -> Self {
		let file = ProfileFile::in_app_data();
		let profile = file.as_ref().map(ProfileFile::load).unwrap_or_default();
		let mut editor = Self { file, effects: Vec::new(), next_key: 0 };
		for effect in &profile.effects {
			let chained = editor.chained(effect.to_state(), effect.is_bypassed);
			editor.effects.push(chained);
		}
		editor
	}

	pub fn effects(&self) -> &[ChainedEffect] {
		&self.effects
	}

	pub fn find(&self, key: EffectKey) -> Option<&ChainedEffect> {
		self.effects.iter().find(|effect| effect.key == key)
	}

	/// Puts every effect into a new chain. An effect that does not fit stays in the
	/// list, outside of the chain.
	pub fn rebuild(&mut self, chain: &mut ChainController) -> Result<(), ChainError> {
		let mut outcome = Ok(());
		for effect in &mut self.effects {
			effect.id = None;
			let index = chain.entries().len();
			match chain.insert(index, effect.state.create_effect()) {
				Ok(id) => {
					effect.id = Some(id);
					if effect.is_bypassed {
						outcome = outcome.and(chain.set_bypassed(id, true));
					}
				},
				Err(error) => outcome = outcome.and(Err(error)),
			}
		}
		outcome
	}

	/// Adds an effect at the end of the chain.
	pub fn add(
		&mut self,
		kind: EffectKind,
		chain: Option<&mut ChainController>,
	) -> Result<EffectKey, ChainError> {
		let mut chained = self.chained(EffectState::new(kind), false);
		if let Some(chain) = chain {
			let index = chain.entries().len();
			chained.id = Some(chain.insert(index, chained.state.create_effect())?);
		}
		let key = chained.key;
		self.effects.push(chained);
		Ok(key)
	}

	pub fn remove(
		&mut self,
		key: EffectKey,
		chain: Option<&mut ChainController>,
	) -> Result<(), ChainError> {
		let Some(index) = self.index_of(key) else {
			return Ok(());
		};
		if let (Some(chain), Some(id)) = (chain, self.effects[index].id) {
			chain.remove(id)?;
		}
		self.effects.remove(index);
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
		if let (Some(chain), Some(id)) = (chain, self.effects[current_index].id) {
			let chain_index = self.effects[..=index]
				.iter()
				.filter(|effect| effect.id.is_some())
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
		if let (Some(chain), Some(id)) = (chain, self.effects[index].id) {
			chain.set_bypassed(id, is_bypassed)?;
		}
		self.effects[index].is_bypassed = is_bypassed;
		Ok(())
	}

	/// Prepares the effect again after a change of its latency.
	pub fn replace(
		&mut self,
		key: EffectKey,
		chain: Option<&mut ChainController>,
	) -> Result<(), ChainError> {
		match (chain, self.find(key)) {
			(Some(chain), Some(ChainedEffect { id: Some(id), state, .. })) => {
				chain.replace(*id, state.create_effect())
			},
			_ => Ok(()),
		}
	}

	pub fn save(&self) -> std::io::Result<()> {
		let Some(file) = &self.file else {
			return Ok(());
		};
		file.save(&Profile {
			effects: self
				.effects
				.iter()
				.map(|effect| ProfileEffect::new(&effect.state, effect.is_bypassed))
				.collect(),
		})
	}

	fn index_of(&self, key: EffectKey) -> Option<usize> {
		self.effects.iter().position(|effect| effect.key == key)
	}

	fn chained(&mut self, state: EffectState, is_bypassed: bool) -> ChainedEffect {
		let key = EffectKey(self.next_key);
		self.next_key += 1;
		ChainedEffect { key, state, is_bypassed, id: None }
	}
}
