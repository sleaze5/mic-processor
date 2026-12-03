//! The built-in effects and the interface that they share. This module is pure
//! signal processing: it imports nothing from Windows, GPUI, or the engine.

mod biquad;
mod compressor;
mod de_esser;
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

pub use biquad::{octaves_to_q, q_to_octaves};
pub use effect_meters::{EffectLevels, EffectMeters};
pub use effect_state::{EffectKind, EffectState};
pub use noise_suppression::warm_up_audio_thread;
pub use parameter::{Parameter, ParameterKind, ParameterValues, Scale, Unit};
pub use preset::Preset;

/// One effect of the chain. It processes mono blocks at 48 kHz in place.
pub trait Effect: Send {
	/// Allocates every buffer for blocks of `block_size` samples. The chain calls
	/// it off the audio thread, before the first `process`. The engine passes
	/// every block with exactly this size, and an effect may rely on it.
	fn prepare(&mut self, block_size: usize);

	/// Processes one block. It runs on the audio thread, so it must not
	/// allocate, lock, or block.
	fn process(&mut self, block: &mut [f32]);

	/// Clears the memory of earlier audio, such as filter state and envelopes.
	fn reset(&mut self);

	/// The delay that the effect adds, in samples. It must stay the same after
	/// `prepare`, because the chain aligns the bypass path to it.
	fn latency_samples(&self) -> usize;
}

/// The sample rate of every effect. The engine processes at this rate.
pub const SAMPLE_RATE_HERTZ: u32 = 48_000;
const SAMPLE_RATE: f32 = SAMPLE_RATE_HERTZ as f32;

/// `exp` is faster than `powf`, and gives the same value within rounding.
fn decibels_to_gain(decibels: f32) -> f32 {
	(decibels * (std::f32::consts::LN_10 / 20.0)).exp()
}
