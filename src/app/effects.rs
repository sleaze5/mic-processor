use mic_processor::dsp::{EffectKind, EffectState};
use mic_processor::engine::{ChainController, ChainError};
use mic_processor::profiles::parse_effects;

use super::RouteController;
use crate::chain_editor::{ChainEditor, ChainedEffect, EffectKey};

impl RouteController {
	pub fn effects(&self) -> &[ChainedEffect] {
		self.chain_editor.effects()
	}

	pub fn effect(&self, key: EffectKey) -> Option<&ChainedEffect> {
		self.chain_editor.find(key)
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
			for effect in &effects {
				let state = effect.to_state();
				keys.push(editor.add(
					state,
					effect.is_bypassed,
					chain.as_deref_mut(),
				)?);
			}
			Ok(())
		});
		self.log("effects pasted", &[("count", &keys.len())]);
		self.finish_chain_edit(outcome);
		keys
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
		let Some(effect) = self.chain_editor.find(key) else {
			return;
		};
		effect.state.values().set(parameter_index, value);
		let can_change_latency =
			effect.state.values().parameters()[parameter_index].can_change_latency;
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
		let Some(effect) = self.chain_editor.find(key) else {
			return;
		};
		let latency_values = |state: &EffectState| -> Vec<u32> {
			let values = state.values();
			(0..values.parameters().len())
				.filter(|index| values.parameters()[*index].can_change_latency)
				.map(|index| values.get(index).to_bits())
				.collect()
		};
		let latency_values_before = latency_values(&effect.state);
		change(&effect.state);
		let has_changed_latency =
			latency_values(&effect.state) != latency_values_before;
		self.finish_parameter_change(key, has_changed_latency);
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
