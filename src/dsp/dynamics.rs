//! The parts that the compressor and the noise gate share: the level detector,
//! the envelope, the lookahead delay, and the output levels.

use super::smoothing::SmoothedValue;
use super::{Parameter, ParameterValues, SAMPLE_RATE, Unit, decibels_to_gain};

/// The peak detector falls to 37% in 10 ms, so that it does not follow the zero
/// crossings of a voice.
const PEAK_FALL_MILLISECONDS: f32 = 10.0;
const MAX_LOOKAHEAD_MILLISECONDS: f32 = 20.0;
/// A dry or wet level at its minimum is silent.
const SILENT_DECIBELS: f32 = -60.0;
/// The level of silence, so that its logarithm stays finite.
const FLOOR_LEVEL: f32 = 1e-6;

pub(super) const DETECTORS: &[&str] = &["Peak", "RMS"];

pub(super) fn detector_parameters() -> [Parameter; 2] {
	[
		Parameter::choice("detector", "Detector", DETECTORS, 0)
			.in_group("Detection")
			.described("Peak follows each peak. RMS follows the loudness."),
		Parameter::number(
			"rms_window",
			"RMS window",
			Unit::Milliseconds,
			(1.0, 300.0),
			10.0,
		)
		.logarithmic()
		.active_when("detector", 1)
		.in_group("Detection")
		.described("The time that the RMS detector averages."),
	]
}

pub(super) fn lookahead_parameter(minimum: f32, default: f32) -> Parameter {
	let range = (minimum, MAX_LOOKAHEAD_MILLISECONDS);
	Parameter::number("lookahead", "Lookahead", Unit::Milliseconds, range, default)
		.in_group("Timing")
		.described("Reacts this long before the sound. It adds the same latency.")
		.changing_latency()
}

pub(super) fn level_parameters() -> [Parameter; 2] {
	let level = |key, label, default, description| {
		Parameter::number(key, label, Unit::Decibels, (SILENT_DECIBELS, 12.0), default)
			.in_group("Output")
			.described(description)
	};
	[
		level(
			"wet",
			"Wet",
			0.0,
			"The level of the processed signal. The minimum is silent.",
		),
		level(
			"dry",
			"Dry",
			SILENT_DECIBELS,
			"The level of the unprocessed signal. The minimum is silent.",
		),
	]
}

/// Measures the level of a signal in dBFS.
#[derive(Default)]
pub(super) struct LevelDetector {
	peak: f32,
	mean_square: f32,
}

impl LevelDetector {
	pub fn next_decibels(&mut self, sample: f32, settings: DetectorSettings) -> f32 {
		self.peak = sample.abs().max(self.peak * settings.peak_fall);
		self.mean_square += (sample * sample - self.mean_square) * settings.rms_share;
		let level = if settings.is_rms { self.mean_square.sqrt() } else { self.peak };
		20.0 * level.max(FLOOR_LEVEL).log10()
	}

	pub fn reset(&mut self) {
		*self = Self::default();
	}
}

/// The settings of the detector for one block.
#[derive(Clone, Copy)]
pub(super) struct DetectorSettings {
	is_rms: bool,
	peak_fall: f32,
	rms_share: f32,
}

impl DetectorSettings {
	pub fn new(is_rms: bool, rms_window_milliseconds: f32) -> Self {
		Self {
			is_rms,
			peak_fall: decay(PEAK_FALL_MILLISECONDS),
			rms_share: 1.0 - decay(rms_window_milliseconds),
		}
	}
}

/// The factor per sample of a value that falls to 37% in this time.
pub(super) fn decay(milliseconds: f32) -> f32 {
	(-1000.0 / (milliseconds.max(0.01) * SAMPLE_RATE)).exp()
}

/// Delays the signal, so that the detector sees it earlier.
#[derive(Default)]
pub(super) struct LookaheadDelay {
	buffer: Vec<f32>,
	position: usize,
}

impl LookaheadDelay {
	pub fn prepare(&mut self, length: usize) {
		self.buffer = vec![0.0; length];
		self.position = 0;
	}

	pub fn next(&mut self, sample: f32) -> f32 {
		if self.buffer.is_empty() {
			return sample;
		}
		let delayed = std::mem::replace(&mut self.buffer[self.position], sample);
		self.position = (self.position + 1) % self.buffer.len();
		delayed
	}

	pub fn reset(&mut self) {
		self.buffer.fill(0.0);
	}
}

#[expect(
	clippy::cast_possible_truncation,
	clippy::cast_sign_loss,
	reason = "The ranges of the parameters keep durations short and positive."
)]
pub(super) fn to_samples(milliseconds: f32) -> usize {
	(milliseconds * SAMPLE_RATE / 1000.0).round() as usize
}

/// The gains of the processed and the unprocessed signal.
pub(super) struct OutputLevels {
	wet: SmoothedValue,
	dry: SmoothedValue,
}

impl OutputLevels {
	pub fn new(wet_decibels: f32, dry_decibels: f32) -> Self {
		Self {
			wet: SmoothedValue::new(level_gain(wet_decibels)),
			dry: SmoothedValue::new(level_gain(dry_decibels)),
		}
	}

	pub fn set_targets(&mut self, wet_decibels: f32, dry_decibels: f32) {
		self.wet.set_target(level_gain(wet_decibels));
		self.dry.set_target(level_gain(dry_decibels));
	}

	pub fn mix(&mut self, wet_sample: f32, dry_sample: f32) -> f32 {
		wet_sample * self.wet.next() + dry_sample * self.dry.next()
	}

	pub fn finish(&mut self) {
		self.wet.finish();
		self.dry.finish();
	}
}

fn level_gain(decibels: f32) -> f32 {
	if decibels <= SILENT_DECIBELS { 0.0 } else { decibels_to_gain(decibels) }
}

pub(super) fn detector_settings(
	values: &ParameterValues,
	detector: usize,
	rms_window: usize,
) -> DetectorSettings {
	DetectorSettings::new(values.choice(detector) == 1, values.get(rms_window))
}
