use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use super::AtomicMaximum;

const NO_NEW_VALUE: u32 = f32::NAN.to_bits();

pub struct EffectMeters {
	input_peak: AtomicMaximum,
	output_peak: AtomicMaximum,
	gain_reduction_decibels: AtomicMaximum,
	voice_probability: AtomicMaximum,
	loudness: AtomicU32,
	level_gain_decibels: AtomicU32,
}

impl Default for EffectMeters {
	fn default() -> Self {
		Self {
			input_peak: AtomicMaximum::default(),
			output_peak: AtomicMaximum::default(),
			gain_reduction_decibels: AtomicMaximum::default(),
			voice_probability: AtomicMaximum::default(),
			loudness: AtomicU32::new(NO_NEW_VALUE),
			level_gain_decibels: AtomicU32::new(NO_NEW_VALUE),
		}
	}
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EffectLevels {
	pub input_peak: f32,
	pub output_peak: f32,
	pub gain_reduction_decibels: f32,
	pub voice_probability: f32,
	/// In LUFS.
	pub loudness: Option<f32>,
	pub level_gain_decibels: Option<f32>,
}

impl EffectMeters {
	pub fn take(&self) -> EffectLevels {
		let take_newest = |value: &AtomicU32| {
			Some(f32::from_bits(value.swap(NO_NEW_VALUE, Relaxed)))
				.filter(|value| !value.is_nan())
		};
		EffectLevels {
			input_peak: self.input_peak.take(),
			output_peak: self.output_peak.take(),
			gain_reduction_decibels: self.gain_reduction_decibels.take(),
			voice_probability: self.voice_probability.take(),
			loudness: take_newest(&self.loudness),
			level_gain_decibels: take_newest(&self.level_gain_decibels),
		}
	}

	pub(crate) fn record_input(&self, block: &[f32]) {
		self.input_peak.record(peak_of(block));
	}

	pub(crate) fn record_output(&self, block: &[f32]) {
		self.output_peak.record(peak_of(block));
	}

	pub(crate) fn record_gain_reduction(&self, decibels: f32) {
		self.gain_reduction_decibels.record(decibels);
	}

	pub(crate) fn record_voice_probability(&self, probability: f32) {
		self.voice_probability.record(probability);
	}

	pub(crate) fn record_loudness(&self, loudness: f32) {
		self.loudness.store(loudness.to_bits(), Relaxed);
	}

	pub(crate) fn record_level_gain(&self, decibels: f32) {
		self.level_gain_decibels.store(decibels.to_bits(), Relaxed);
	}
}

fn peak_of(block: &[f32]) -> f32 {
	block.iter().fold(0.0, |peak, sample| peak.max(sample.abs()))
}
