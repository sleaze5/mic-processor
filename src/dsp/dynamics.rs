//! The parts that the compressor and the noise gate share: the level detector,
//! the envelope, the lookahead delay, and the output levels.

use super::biquad::{Biquad, Coefficients, FilterShape};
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
/// What each detector does, in the order of `DETECTORS`.
const DETECTOR_DESCRIPTIONS: &[&str] = &[
	"Follows each peak, and falls to 37% in 10 ms. It reacts to consonants and plosives.",
	"Follows the average power over the RMS window, which is close to loudness. It reacts less to short peaks.",
];

/// The filters of the detector are off at the ends of the audible range.
const LOWEST_HERTZ: f32 = 20.0;
const HIGHEST_HERTZ: f32 = 20_000.0;
/// The quality factor of a Butterworth filter, with 12 dB per octave.
const FILTER_Q: f32 = std::f32::consts::FRAC_1_SQRT_2;

/// The places of the parameters of the detector after its first one.
const RMS_WINDOW_OFFSET: usize = 1;
const HIGH_PASS_OFFSET: usize = 2;
const LOW_PASS_OFFSET: usize = 3;

pub(super) fn detector_parameters() -> [Parameter; 4] {
	let filter = |key, label, default, description| {
		let range = (LOWEST_HERTZ, HIGHEST_HERTZ);
		Parameter::number(key, label, Unit::Hertz, range, default)
			.logarithmic()
			.with_decimals(0)
			.in_group("Detection")
			.described(description)
	};
	[
		Parameter::choice("detector", "Detector", DETECTORS, 0)
			.in_group("Detection")
			.described("The level that the effect compares with its threshold.")
			.describing_options(DETECTOR_DESCRIPTIONS),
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
		.described("RMS only. How long the power average takes to follow: after this time, it moved 63% of the way. A short window follows fast, and a long one is smoother."),
		filter(
			"detector_high_pass",
			"High pass",
			LOWEST_HERTZ,
			"Only the detector hears the signal through this high pass of 12 dB per octave, so rumble and plosives do not trigger it. The output keeps the full signal. At 20 Hz, it is off.",
		),
		filter(
			"detector_low_pass",
			"Low pass",
			HIGHEST_HERTZ,
			"Only the detector hears the signal through this low pass of 12 dB per octave, so hiss and sibilance do not trigger it. The output keeps the full signal. At 20000 Hz, it is off.",
		),
	]
}

pub(super) fn lookahead_parameter(minimum: f32, default: f32) -> Parameter {
	let range = (minimum, MAX_LOOKAHEAD_MILLISECONDS);
	Parameter::number("lookahead", "Lookahead", Unit::Milliseconds, range, default)
		.in_group("Timing")
		.described("The detector hears the signal this long before the output, so that the gain changes before a loud start arrives. It adds the same latency.")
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
			"The level of the processed signal in the output. At -60 dB, it is silent.",
		),
		level(
			"dry",
			"Dry",
			SILENT_DECIBELS,
			"The level of the unprocessed signal, delayed by the lookahead, that is added to the output. At -60 dB, it is silent. Raise it for parallel processing, which keeps the quiet details.",
		),
	]
}

/// Measures the level of a signal.
#[derive(Default)]
pub(super) struct LevelDetector {
	high_pass: Biquad,
	low_pass: Biquad,
	peak: f32,
	mean_square: f32,
}

impl LevelDetector {
	/// The linear level after `sample`, where 1 is full scale. The effects compare
	/// it with linear thresholds, so that only levels near a curve need a
	/// logarithm.
	pub fn next_level(&mut self, sample: f32, settings: &DetectorSettings) -> f32 {
		let sample = self.filter(sample, settings);
		self.peak = sample.abs().max(self.peak * settings.peak_fall);
		self.mean_square += (sample * sample - self.mean_square) * settings.rms_share;
		if settings.is_rms { self.mean_square.sqrt() } else { self.peak }
	}

	fn filter(&mut self, sample: f32, settings: &DetectorSettings) -> f32 {
		let mut filtered = f64::from(sample);
		if let Some(coefficients) = &settings.high_pass {
			filtered = self.high_pass.next(filtered, coefficients);
		}
		if let Some(coefficients) = &settings.low_pass {
			filtered = self.low_pass.next(filtered, coefficients);
		}
		#[expect(clippy::cast_possible_truncation, reason = "A sample fits in f32.")]
		let filtered = filtered as f32;
		filtered
	}

	pub fn reset(&mut self) {
		*self = Self::default();
	}
}

/// The level in dBFS of a linear level from the detector.
pub(super) fn level_decibels(level: f32) -> f32 {
	20.0 * level.max(FLOOR_LEVEL).log10()
}

/// The settings of the detector for one block.
pub(super) struct DetectorSettings {
	is_rms: bool,
	peak_fall: f32,
	rms_share: f32,
	high_pass: Option<Coefficients>,
	low_pass: Option<Coefficients>,
}

impl DetectorSettings {
	/// Reads the parameters of the detector, which start at `first`.
	pub fn read(values: &ParameterValues, first: usize) -> Self {
		let high_pass = values.get(first + HIGH_PASS_OFFSET);
		let low_pass = values.get(first + LOW_PASS_OFFSET);
		let filter =
			|shape, frequency| Coefficients::new(shape, frequency, 0.0, FILTER_Q);
		Self {
			is_rms: values.choice(first) == 1,
			peak_fall: decay(PEAK_FALL_MILLISECONDS),
			rms_share: 1.0 - decay(values.get(first + RMS_WINDOW_OFFSET)),
			high_pass: (high_pass > LOWEST_HERTZ)
				.then(|| filter(FilterShape::HighPass, high_pass)),
			low_pass: (low_pass < HIGHEST_HERTZ)
				.then(|| filter(FilterShape::LowPass, low_pass)),
		}
	}
}

/// A gain change this close to its target is at its target. The difference is
/// inaudible, and a settled envelope lets the effects skip the gain calculation.
const SETTLED_DECIBELS: f32 = 1e-4;

/// Moves a gain change in dB toward its target, with one factor per sample while
/// it rises and another while it falls.
pub(super) fn follow(
	current: f32,
	target: f32,
	rising_factor: f32,
	falling_factor: f32,
) -> f32 {
	let factor = if target > current { rising_factor } else { falling_factor };
	let next = target + (current - target) * factor;
	if (next - target).abs() < SETTLED_DECIBELS { target } else { next }
}

/// The linear gain of a gain change in dB. It calculates the gain again only when
/// the change differs from the previous sample, which is rare while an envelope
/// is settled.
pub(super) struct ReductionGain {
	reduction_decibels: f32,
	gain: f32,
}

impl Default for ReductionGain {
	fn default() -> Self {
		Self { reduction_decibels: 0.0, gain: 1.0 }
	}
}

impl ReductionGain {
	#[expect(
		clippy::float_cmp,
		reason = "Only a bitwise equal reduction can reuse its gain."
	)]
	pub fn of(&mut self, reduction_decibels: f32) -> f32 {
		if reduction_decibels != self.reduction_decibels {
			self.reduction_decibels = reduction_decibels;
			self.gain = decibels_to_gain(-reduction_decibels);
		}
		self.gain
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
	pub fn prepare(&mut self, delay_samples: usize) {
		self.buffer = vec![0.0; delay_samples];
		self.position = 0;
	}

	pub fn next(&mut self, sample: f32) -> f32 {
		if self.buffer.is_empty() {
			return sample;
		}
		let delayed = std::mem::replace(&mut self.buffer[self.position], sample);
		self.position += 1;
		if self.position == self.buffer.len() {
			self.position = 0;
		}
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
