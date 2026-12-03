use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// Values that one effect publishes for the UI. Each `f32` is stored as its bits,
/// which order like the values while they are not negative.
pub struct EffectMeters {
	input_peak: AtomicU32,
	output_peak: AtomicU32,
	gain_reduction_decibels: AtomicU32,
	voice_probability: AtomicU32,
	/// The newest values of the leveler, which can be negative. Not a number
	/// means that none arrived since the UI took them last.
	loudness: AtomicU32,
	level_gain_decibels: AtomicU32,
}

impl Default for EffectMeters {
	fn default() -> Self {
		Self {
			input_peak: AtomicU32::default(),
			output_peak: AtomicU32::default(),
			gain_reduction_decibels: AtomicU32::default(),
			voice_probability: AtomicU32::default(),
			loudness: AtomicU32::new(f32::NAN.to_bits()),
			level_gain_decibels: AtomicU32::new(f32::NAN.to_bits()),
		}
	}
}

/// The largest values since the UI took them last. The peaks are linear, where 1
/// is full scale.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EffectLevels {
	pub input_peak: f32,
	pub output_peak: f32,
	pub gain_reduction_decibels: f32,
	pub voice_probability: f32,
	/// The newest momentary loudness that the leveler measured, in LUFS.
	pub loudness: Option<f32>,
	/// The newest gain of the leveler, positive when it raises the voice.
	pub level_gain_decibels: Option<f32>,
}

impl EffectMeters {
	/// Returns the values since the last call, and starts new measurements.
	pub fn take(&self) -> EffectLevels {
		let take = |value: &AtomicU32| f32::from_bits(value.swap(0, Relaxed));
		let take_newest = |value: &AtomicU32| {
			Some(f32::from_bits(value.swap(f32::NAN.to_bits(), Relaxed)))
				.filter(|value| !value.is_nan())
		};
		EffectLevels {
			input_peak: take(&self.input_peak),
			output_peak: take(&self.output_peak),
			gain_reduction_decibels: take(&self.gain_reduction_decibels),
			voice_probability: take(&self.voice_probability),
			loudness: take_newest(&self.loudness),
			level_gain_decibels: take_newest(&self.level_gain_decibels),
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

	pub(crate) fn record_loudness(&self, loudness: f32) {
		self.loudness.store(loudness.to_bits(), Relaxed);
	}

	pub(crate) fn record_level_gain(&self, decibels: f32) {
		self.level_gain_decibels.store(decibels.to_bits(), Relaxed);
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
