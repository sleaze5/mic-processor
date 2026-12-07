mod atomic_maximum;
mod biquad;
mod compressor;
mod de_esser;
pub mod deep_filter_net_suppression;
mod dynamics;
mod effect_meters;
mod effect_state;
mod leveler;
pub mod loudness;
mod noise_gate;
pub mod noise_suppression;
mod parameter;
pub mod parametric_eq;
mod preamp;
mod preset;
mod smoothing;
mod true_peak_limiter;

pub(crate) use atomic_maximum::AtomicMaximum;
pub use biquad::{octaves_to_q, q_to_octaves};
pub use effect_meters::{EffectLevels, EffectMeters, ModelState};
pub use effect_state::{EffectCategory, EffectKind, EffectState};
pub use noise_suppression::warm_up_audio_thread;
pub use parameter::{
	Parameter, ParameterKind, ParameterValues, Scale, Unit, is_switched_on,
	option_index,
};
pub use preset::Preset;

pub trait Effect: Send {
	/// Runs off the audio thread. Every later block has exactly `block_size` samples.
	fn prepare(&mut self, block_size: usize);

	/// Runs on the audio thread, so it must not allocate, lock, or block.
	fn process(&mut self, block: &mut [f32]);

	fn reset(&mut self);

	/// Must not change after `prepare`, because the chain aligns the bypass path to it.
	fn latency_samples(&self) -> usize;
}

pub const SAMPLE_RATE_HERTZ: u32 = 48_000;
const SAMPLE_RATE: f32 = SAMPLE_RATE_HERTZ as f32;
pub const LOWEST_AUDIBLE_HERTZ: f32 = 20.0;
pub const HIGHEST_AUDIBLE_HERTZ: f32 = 20_000.0;

// -120 dBFS.
const FLOOR_LEVEL: f32 = 1e-6;

// `exp` is faster than `powf`.
pub fn decibels_to_gain(decibels: f32) -> f32 {
	(decibels * (std::f32::consts::LN_10 / 20.0)).exp()
}

/// Reads a level below -120 dBFS as -120 dBFS.
pub fn level_decibels(level: f32) -> f32 {
	20.0 * level.max(FLOOR_LEVEL).log10()
}
