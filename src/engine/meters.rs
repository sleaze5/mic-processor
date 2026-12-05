use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use std::time::Duration;

use super::PROCESSING_SAMPLE_RATE;
use super::load::ProcessingLoad;
use super::loudness::{Loudness, PublishedLoudness};
use super::route::frames_duration;

#[derive(Default)]
pub struct RouteMeters {
	pub(super) mixed_input: LevelMeter,
	pub(super) processed_output: LevelMeter,
	pub(super) output: Arc<OutputMeters>,
	pub(super) overrun_count: AtomicU64,
	pub(super) processing_load: Arc<ProcessingLoad>,
	pub(super) loudness: PublishedLoudness,
}

#[derive(Default)]
pub struct OutputMeters {
	pub(super) queued_frames: AtomicU32,
	pub(super) drift_correction_ppm_bits: AtomicU64,
	pub(super) underrun_count: AtomicU64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SignalLevel {
	pub peak: f32,
	pub rms: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SignalLevels {
	pub mixed_input: SignalLevel,
	pub processed_output: SignalLevel,
}

impl RouteMeters {
	pub fn take_levels(&self) -> SignalLevels {
		SignalLevels {
			mixed_input: self.mixed_input.take(),
			processed_output: self.processed_output.take(),
		}
	}

	pub fn loudness(&self) -> Option<Loudness> {
		self.loudness.read()
	}

	pub fn processing_load(&self) -> &ProcessingLoad {
		&self.processing_load
	}

	pub fn output(&self) -> &OutputMeters {
		&self.output
	}

	pub fn overrun_count(&self) -> u64 {
		self.overrun_count.load(Relaxed)
	}
}

impl OutputMeters {
	pub fn queue_latency(&self) -> Duration {
		frames_duration(
			self.queued_frames.load(Relaxed) as usize,
			PROCESSING_SAMPLE_RATE,
		)
	}

	pub fn drift_correction_ppm(&self) -> f64 {
		f64::from_bits(self.drift_correction_ppm_bits.load(Relaxed))
	}

	pub fn underrun_count(&self) -> u64 {
		self.underrun_count.load(Relaxed)
	}
}

#[derive(Clone, Copy, Default)]
pub(super) struct Measurement {
	peak: f32,
	square_sum: f32,
	sample_count: u64,
}

impl Measurement {
	pub(super) fn of(samples: &[f32]) -> Self {
		let mut measurement = Self::default();
		for &sample in samples {
			measurement.add(sample);
		}
		measurement
	}

	fn add(&mut self, sample: f32) {
		self.peak = self.peak.max(sample.abs());
		self.square_sum += sample * sample;
		self.sample_count += 1;
	}
}

// A positive `f32` orders like its bits, so the peak can use `fetch_max`.
#[derive(Default)]
pub(super) struct LevelMeter {
	peak: AtomicU32,
	square_sum: AtomicU32,
	sample_count: AtomicU64,
}

impl LevelMeter {
	pub(super) fn record(&self, measurement: Measurement) {
		if !measurement.peak.is_finite() || !measurement.square_sum.is_finite() {
			return;
		}
		self.peak.fetch_max(measurement.peak.to_bits(), Relaxed);
		self.square_sum.update(Relaxed, Relaxed, |bits| {
			(f32::from_bits(bits) + measurement.square_sum).to_bits()
		});
		self.sample_count.fetch_add(measurement.sample_count, Relaxed);
	}

	fn take(&self) -> SignalLevel {
		let peak = f32::from_bits(self.peak.swap(0, Relaxed));
		let square_sum = f32::from_bits(self.square_sum.swap(0, Relaxed));
		let sample_count = self.sample_count.swap(0, Relaxed);
		let rms = if sample_count == 0 {
			0.0
		} else {
			(square_sum / sample_count as f32).sqrt()
		};
		SignalLevel { peak, rms }
	}
}
