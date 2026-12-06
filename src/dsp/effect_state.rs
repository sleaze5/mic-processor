use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::{
	Effect, EffectMeters, Parameter, ParameterValues, Preset, compressor, de_esser,
	leveler, noise_gate, noise_suppression, parametric_eq, preamp, true_peak_limiter,
};

/// Profiles store the names, so they must stay stable.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EffectKind {
	Preamp,
	Compressor,
	NoiseGate,
	TruePeakLimiter,
	NoiseSuppression,
	ParametricEq,
	Leveler,
	DeEsser,
}

/// Groups the Add effect menu by purpose. It never changes the order of the chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EffectCategory {
	Gain,
	Tone,
	Dynamics,
	NoiseReduction,
	MouthSounds,
}

impl EffectCategory {
	/// In the order of the Add effect menu.
	pub const ALL: [Self; 5] = [
		Self::Gain,
		Self::Tone,
		Self::Dynamics,
		Self::NoiseReduction,
		Self::MouthSounds,
	];

	pub fn name(self) -> &'static str {
		match self {
			Self::Gain => "Gain",
			Self::Tone => "Tone",
			Self::Dynamics => "Dynamics",
			Self::NoiseReduction => "Noise reduction",
			Self::MouthSounds => "Mouth sounds",
		}
	}

	/// In the order of [`EffectKind::ALL`].
	pub fn effects(self) -> impl Iterator<Item = EffectKind> {
		EffectKind::ALL.into_iter().filter(move |kind| kind.category() == self)
	}
}

impl EffectKind {
	/// In the order of the Add effect menu within each category.
	pub const ALL: [Self; 8] = [
		Self::Preamp,
		Self::ParametricEq,
		Self::Leveler,
		Self::Compressor,
		Self::TruePeakLimiter,
		Self::NoiseGate,
		Self::NoiseSuppression,
		Self::DeEsser,
	];

	pub fn name(self) -> &'static str {
		match self {
			Self::Preamp => "Preamp",
			Self::Compressor => "Compressor",
			Self::NoiseGate => "Noise Gate / Expander",
			Self::TruePeakLimiter => "True Peak Limiter",
			Self::NoiseSuppression => "RNNoise Suppression",
			Self::ParametricEq => "Parametric EQ",
			Self::Leveler => "Leveler",
			Self::DeEsser => "De-esser",
		}
	}

	pub fn category(self) -> EffectCategory {
		match self {
			Self::Preamp => EffectCategory::Gain,
			Self::ParametricEq => EffectCategory::Tone,
			Self::Leveler | Self::Compressor | Self::TruePeakLimiter => {
				EffectCategory::Dynamics
			},
			Self::NoiseGate | Self::NoiseSuppression => EffectCategory::NoiseReduction,
			Self::DeEsser => EffectCategory::MouthSounds,
		}
	}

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
			Self::DeEsser => {
				"Lowers sibilance, such as \"s\" and \"sh\", when it stands out from the voice."
			},
			Self::Leveler => {
				"Slowly raises or lowers the voice toward a target loudness, and holds while you pause. Put it before the compressor."
			},
		}
	}

	pub fn presets(self) -> &'static [Preset] {
		match self {
			Self::Preamp => &[],
			Self::Compressor => compressor::PRESETS,
			Self::NoiseGate => noise_gate::PRESETS,
			Self::TruePeakLimiter => true_peak_limiter::PRESETS,
			Self::NoiseSuppression => noise_suppression::PRESETS,
			Self::ParametricEq => parametric_eq::PRESETS,
			Self::Leveler => leveler::PRESETS,
			Self::DeEsser => de_esser::PRESETS,
		}
	}

	pub fn parameters(self) -> &'static [Parameter] {
		match self {
			Self::Preamp => &preamp::PARAMETERS,
			Self::Compressor => &compressor::PARAMETERS,
			Self::NoiseGate => &noise_gate::PARAMETERS,
			Self::TruePeakLimiter => &true_peak_limiter::PARAMETERS,
			Self::NoiseSuppression => &noise_suppression::PARAMETERS,
			Self::ParametricEq => &parametric_eq::PARAMETERS,
			Self::Leveler => &leveler::PARAMETERS,
			Self::DeEsser => &de_esser::PARAMETERS,
		}
	}
}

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

	pub fn apply_preset(&self, preset: &Preset) {
		preset.apply(&self.values);
	}

	pub fn applied_preset(&self) -> Option<&'static Preset> {
		self.kind.presets().iter().find(|preset| preset.is_applied(&self.values))
	}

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
			EffectKind::Leveler => Box::new(leveler::Leveler::new(values, meters)),
			EffectKind::DeEsser => Box::new(de_esser::DeEsser::new(values, meters)),
		};
		Box::new(MeteredEffect { effect, meters: Arc::clone(&self.meters) })
	}
}

struct MeteredEffect {
	effect: Box<dyn Effect>,
	meters: Arc<EffectMeters>,
}

impl Effect for MeteredEffect {
	fn prepare(&mut self, block_size: usize) {
		self.effect.prepare(block_size);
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
