use std::sync::atomic::{AtomicU8, AtomicU32, Ordering::Relaxed};

use super::AtomicMaximum;

const NO_NEW_VALUE: u32 = f32::NAN.to_bits();

pub struct EffectMeters {
	input_peak: AtomicMaximum,
	output_peak: AtomicMaximum,
	gain_reduction_decibels: AtomicMaximum,
	voice_probability: AtomicMaximum,
	loudness: AtomicU32,
	level_gain_decibels: AtomicU32,
	signal_to_noise_decibels: AtomicU32,
	late_frame_count: AtomicU32,
	model_state: AtomicU8,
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
			signal_to_noise_decibels: AtomicU32::new(NO_NEW_VALUE),
			late_frame_count: AtomicU32::new(0),
			model_state: AtomicU8::new(ModelState::Loading as u8),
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
	pub signal_to_noise_decibels: Option<f32>,
	/// Since the effect was created.
	pub late_frame_count: u32,
	pub model_state: ModelState,
}

/// The state of a neural network that loads on a worker thread.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ModelState {
	#[default]
	Loading,
	Ready,
	Failed,
}

impl ModelState {
	fn from_stored(stored: u8) -> Self {
		match stored {
			stored if stored == Self::Ready as u8 => Self::Ready,
			stored if stored == Self::Failed as u8 => Self::Failed,
			_ => Self::Loading,
		}
	}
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
			signal_to_noise_decibels: take_newest(&self.signal_to_noise_decibels),
			late_frame_count: self.late_frame_count.load(Relaxed),
			model_state: ModelState::from_stored(self.model_state.load(Relaxed)),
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

	pub(crate) fn record_signal_to_noise(&self, decibels: f32) {
		self.signal_to_noise_decibels.store(decibels.to_bits(), Relaxed);
	}

	pub(crate) fn record_late_frame(&self) {
		self.late_frame_count.fetch_add(1, Relaxed);
	}

	pub(crate) fn record_model_state(&self, state: ModelState) {
		self.model_state.store(state as u8, Relaxed);
	}

	/// Runs when a new instance of the effect starts, because the instances of one
	/// effect share its meters.
	pub(crate) fn restart_model(&self) {
		self.late_frame_count.store(0, Relaxed);
		self.signal_to_noise_decibels.store(NO_NEW_VALUE, Relaxed);
		self.record_model_state(ModelState::Loading);
	}
}

fn peak_of(block: &[f32]) -> f32 {
	block.iter().fold(0.0, |peak, sample| peak.max(sample.abs()))
}
