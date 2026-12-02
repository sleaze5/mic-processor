use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// Values that one effect publishes for the UI. Each `f32` is stored as its bits,
/// which order like the values while they are not negative.
#[derive(Default)]
pub struct EffectMeters {
	input_peak: AtomicU32,
	output_peak: AtomicU32,
	gain_reduction_decibels: AtomicU32,
	voice_probability: AtomicU32,
}

/// The largest values since the UI took them last. The peaks are linear, where 1
/// is full scale.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EffectLevels {
	pub input_peak: f32,
	pub output_peak: f32,
	pub gain_reduction_decibels: f32,
	pub voice_probability: f32,
}

impl EffectMeters {
	/// Returns the values since the last call, and starts new measurements.
	pub fn take(&self) -> EffectLevels {
		let take = |value: &AtomicU32| f32::from_bits(value.swap(0, Relaxed));
		EffectLevels {
			input_peak: take(&self.input_peak),
			output_peak: take(&self.output_peak),
			gain_reduction_decibels: take(&self.gain_reduction_decibels),
			voice_probability: take(&self.voice_probability),
		}
	}

	pub(crate) fn record_input(&self, block: &[f32]) {
		record(&self.input_peak, peak_of(block));
	}

	pub(crate) fn record_output(&self, block: &[f32]) {
		record(&self.output_peak, peak_of(block));
	}

	pub(crate) fn record_gain_reduction(&self, decibels: f32) {
		record(&self.gain_reduction_decibels, decibels);
	}

	pub(crate) fn record_voice_probability(&self, probability: f32) {
		record(&self.voice_probability, probability);
	}
}

fn record(meter: &AtomicU32, value: f32) {
	if value.is_finite() && value > 0.0 {
		meter.fetch_max(value.to_bits(), Relaxed);
	}
}

fn peak_of(block: &[f32]) -> f32 {
	block.iter().fold(0.0, |peak, sample| peak.max(sample.abs()))
}
