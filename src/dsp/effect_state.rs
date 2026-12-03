use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::{
	Effect, EffectMeters, Parameter, ParameterValues, Preset, compressor, noise_gate,
	noise_suppression, parametric_eq, preamp, true_peak_limiter,
};

/// The built-in effects, in the order of the Add effect menu.
/// Profiles store the names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EffectKind {
	Preamp,
	Compressor,
	NoiseGate,
	TruePeakLimiter,
	NoiseSuppression,
	ParametricEq,
}

impl EffectKind {
	pub const ALL: [Self; 6] = [
		Self::Preamp,
		Self::ParametricEq,
		Self::Compressor,
		Self::NoiseGate,
		Self::NoiseSuppression,
		Self::TruePeakLimiter,
	];

	pub fn name(self) -> &'static str {
		match self {
			Self::Preamp => "Preamp",
			Self::Compressor => "Compressor",
			Self::NoiseGate => "Noise Gate / Expander",
			Self::TruePeakLimiter => "True Peak Limiter",
			Self::NoiseSuppression => "RNNoise Suppression",
			Self::ParametricEq => "Parametric EQ",
		}
	}

	/// What the effect does, in one sentence for a new user.
	pub fn description(self) -> &'static str {
		match self {
			Self::Preamp => "Raises or lowers the level, and can remove a DC offset.",
			Self::Compressor => {
				"Lowers loud sound, so that the level of the voice stays even."
			},
			Self::NoiseGate => {
				"Lowers the sound between words, such as room noise and keyboard sound."
			},
			Self::TruePeakLimiter => {
				"Keeps true peaks below the ceiling. Put it last in the chain."
			},
			Self::NoiseSuppression => {
				"Removes background noise from the voice with a neural network."
			},
			Self::ParametricEq => {
				"Raises or lowers ranges of frequencies to shape the tone of the voice."
			},
		}
	}

	/// The built-in starting points of the effect, or none.
	pub fn presets(self) -> &'static [Preset] {
		match self {
			Self::Preamp => &[],
			Self::Compressor => compressor::PRESETS,
			Self::NoiseGate => noise_gate::PRESETS,
			Self::TruePeakLimiter => true_peak_limiter::PRESETS,
			Self::NoiseSuppression => noise_suppression::PRESETS,
			Self::ParametricEq => parametric_eq::PRESETS,
		}
	}

	fn parameters(self) -> &'static [Parameter] {
		match self {
			Self::Preamp => &preamp::PARAMETERS,
			Self::Compressor => &compressor::PARAMETERS,
			Self::NoiseGate => &noise_gate::PARAMETERS,
			Self::TruePeakLimiter => &true_peak_limiter::PARAMETERS,
			Self::NoiseSuppression => &noise_suppression::PARAMETERS,
			Self::ParametricEq => &parametric_eq::PARAMETERS,
		}
	}
}

/// The parameters and meters of one effect. They outlive the effect that runs in
/// the chain, so that a restart of the route keeps them.
#[derive(Clone)]
pub struct EffectState {
	kind: EffectKind,
	values: Arc<ParameterValues>,
	meters: Arc<EffectMeters>,
}

impl EffectState {
	pub fn new(kind: EffectKind) -> Self {
		Self {
			kind,
			values: Arc::new(ParameterValues::new(kind.parameters())),
			meters: Arc::default(),
		}
	}

	pub fn kind(&self) -> EffectKind {
		self.kind
	}

	pub fn values(&self) -> &ParameterValues {
		&self.values
	}

	pub fn meters(&self) -> &EffectMeters {
		&self.meters
	}

	/// Sets the values of a preset of this effect. Every parameter that the preset
	/// does not name takes its default.
	pub fn apply_preset(&self, preset: &Preset) {
		preset.apply(&self.values);
	}

	/// The preset whose values the parameters have, or `None` for custom values.
	pub fn applied_preset(&self) -> Option<&'static Preset> {
		self.kind.presets().iter().find(|preset| preset.is_applied(&self.values))
	}

	/// The output level in dBFS for a steady input level, or `None` for an effect
	/// that does not depend on the level alone.
	pub fn transfer_decibels(&self, input: f32) -> Option<f32> {
		match self.kind {
			EffectKind::Compressor => {
				Some(compressor::transfer_decibels(&self.values, input))
			},
			EffectKind::NoiseGate => {
				Some(noise_gate::transfer_decibels(&self.values, input))
			},
			_ => None,
		}
	}

	/// Creates the effect that the chain runs. It follows these parameters and
	/// publishes to these meters.
	pub fn create_effect(&self) -> Box<dyn Effect> {
		let values = Arc::clone(&self.values);
		let meters = Arc::clone(&self.meters);
		let effect: Box<dyn Effect> = match self.kind {
			EffectKind::Preamp => Box::new(preamp::Preamp::new(values)),
			EffectKind::Compressor => {
				Box::new(compressor::Compressor::new(values, meters))
			},
			EffectKind::NoiseGate => {
				Box::new(noise_gate::NoiseGate::new(values, meters))
			},
			EffectKind::TruePeakLimiter => {
				Box::new(true_peak_limiter::TruePeakLimiter::new(values, meters))
			},
			EffectKind::NoiseSuppression => {
				Box::new(noise_suppression::NoiseSuppression::new(values, meters))
			},
			EffectKind::ParametricEq => {
				Box::new(parametric_eq::ParametricEq::new(values))
			},
		};
		Box::new(MeteredEffect { effect, meters: Arc::clone(&self.meters) })
	}
}

/// Measures the input and the output of an effect.
struct MeteredEffect {
	effect: Box<dyn Effect>,
	meters: Arc<EffectMeters>,
}

impl Effect for MeteredEffect {
	fn prepare(&mut self, max_block_size: usize) {
		self.effect.prepare(max_block_size);
	}

	fn process(&mut self, block: &mut [f32]) {
		self.meters.record_input(block);
		self.effect.process(block);
		self.meters.record_output(block);
	}

	fn reset(&mut self) {
		self.effect.reset();
	}

	fn latency_samples(&self) -> usize {
		self.effect.latency_samples()
	}
}
