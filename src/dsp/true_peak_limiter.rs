use std::collections::VecDeque;
use std::f64::consts::PI;
use std::sync::{Arc, LazyLock};

use super::dynamics::{LookaheadDelay, decay, lookahead_parameter, to_samples};
use super::smoothing::SmoothedValue;
use super::{
	Effect, EffectMeters, Parameter, ParameterValues, Preset, Unit, decibels_to_gain,
};

pub(super) static PARAMETERS: LazyLock<Vec<Parameter>> = LazyLock::new(|| {
	vec![
		Parameter::number(
			"input_gain",
			"Input gain",
			Unit::Decibels,
			(-24.0, 36.0),
			0.0,
		)
		.in_group("Level")
		.described("Multiplies the signal before the limiter. A higher gain pushes more peaks into the ceiling, which makes the voice louder and denser."),
		Parameter::number(
			"ceiling",
			"Ceiling",
			Unit::DecibelsTruePeak,
			(-30.0, 0.0),
			-1.0,
		)
		.in_group("Level")
		.described("The highest level that the output reaches, including the peaks between samples, which the limiter finds at 8 points per sample as ITU-R BS.1770 describes. A later resampler of Windows can still make new peaks slightly above it, so -1 dBTP leaves room."),
		Parameter::number(
			"release",
			"Release",
			Unit::Milliseconds,
			(1.0, 5000.0),
			100.0,
		)
		.logarithmic()
		.in_group("Timing")
		.described("How fast the gain returns after a peak. After this time, 63% of the gain reduction is gone. A short release sounds louder but can distort low voices. A long release sounds smoother."),
		Parameter::switch("automatic_release", "Automatic release", false)
			.in_group("Timing")
			.described(
				"Adds a slow gain that follows long passages of limiting: it falls in 400 ms and returns in 1500 ms. The limiter uses the lower gain, so a short peak returns with Release, and a long loud passage returns slowly without pumping.",
			),
		lookahead_parameter(1.0, DEFAULT_LOOKAHEAD_MILLISECONDS),
	]
});
const INPUT_GAIN: usize = 0;
const CEILING: usize = 1;
const RELEASE: usize = 2;
const AUTOMATIC_RELEASE: usize = 3;
const LOOKAHEAD: usize = 4;
/// The slow gain of the automatic release follows long passages of limiting.
const SLOW_ATTACK_MILLISECONDS: f32 = 400.0;
const SLOW_RELEASE_MILLISECONDS: f32 = 1500.0;

pub(super) const PRESETS: &[Preset] = &[
	Preset {
		name: "Safety",
		description: "Catches only the peaks above -1 dBTP.",
		values: &[],
	},
	Preset {
		name: "Loud and clear",
		description: "Raises the voice by 6 dB into the ceiling.",
		values: &[("input_gain", 6.0), ("release", 60.0), ("automatic_release", 1.0)],
	},
	Preset {
		name: "Streaming",
		description: "Raises the voice by 3 dB, and keeps 2 dB below full scale for encoders.",
		values: &[
			("input_gain", 3.0),
			("ceiling", -2.0),
			("release", 150.0),
			("automatic_release", 1.0),
		],
	},
];
const DEFAULT_LOOKAHEAD_MILLISECONDS: f32 = 5.0;

const OVERSAMPLING_FACTOR: usize = 8;
const TAP_COUNT: usize = 24;
/// The newest interval that the detector measures ends this many samples late.
const DETECTOR_DELAY_SAMPLES: usize = TAP_COUNT / 2 - 1;
/// Covers what the detector can miss between its 8 points per sample.
const DETECTOR_MARGIN: f32 = 1.02;

type DetectorTaps = [[f32; TAP_COUNT]; OVERSAMPLING_FACTOR];

pub(super) struct TruePeakLimiter {
	values: Arc<ParameterValues>,
	meters: Arc<EffectMeters>,
	lookahead_samples: usize,
	detector: TruePeakDetector,
	delay: LookaheadDelay,
	/// The candidates for the lowest required gain in the lookahead window: the
	/// position and the gain, in increasing order of both.
	held_gains: VecDeque<(usize, f32)>,
	released_gain: f32,
	slow_gain: f32,
	/// The released gains in the lookahead window, for their average.
	window: Vec<f32>,
	window_sum: f64,
	window_slot: usize,
	position: usize,
	input_gain: SmoothedValue,
	ceiling: SmoothedValue,
}

impl TruePeakLimiter {
	pub fn new(values: Arc<ParameterValues>, meters: Arc<EffectMeters>) -> Self {
		Self {
			lookahead_samples: to_samples(values.get(LOOKAHEAD)).max(1),
			detector: TruePeakDetector::new(),
			delay: LookaheadDelay::default(),
			held_gains: VecDeque::new(),
			released_gain: 1.0,
			slow_gain: 1.0,
			window: Vec::new(),
			window_sum: 0.0,
			window_slot: 0,
			position: 0,
			input_gain: SmoothedValue::new(decibels_to_gain(values.get(INPUT_GAIN))),
			ceiling: SmoothedValue::new(decibels_to_gain(values.get(CEILING))),
			values,
			meters,
		}
	}

	/// The lowest required gain in the window that ends at this sample.
	fn hold(&mut self, required_gain: f32) -> f32 {
		while self.held_gains.back().is_some_and(|(_, gain)| *gain >= required_gain) {
			self.held_gains.pop_back();
		}
		self.held_gains.push_back((self.position, required_gain));
		while self.held_gains.front().is_some_and(|(position, _)| {
			position + self.lookahead_samples <= self.position
		}) {
			self.held_gains.pop_front();
		}
		self.held_gains.front().map_or(1.0, |(_, gain)| *gain)
	}

	/// The average over the window reaches a held gain exactly when its peak leaves
	/// the delay.
	fn average(&mut self, gain: f32) -> f32 {
		let slot = self.window_slot;
		self.window_sum += f64::from(gain) - f64::from(self.window[slot]);
		self.window[slot] = gain;
		self.window_slot =
			if slot + 1 == self.lookahead_samples { 0 } else { slot + 1 };
		#[expect(clippy::cast_possible_truncation, reason = "A gain fits in f32.")]
		let average = (self.window_sum / self.lookahead_samples as f64) as f32;
		average
	}
}

impl Effect for TruePeakLimiter {
	fn prepare(&mut self, _: usize) {
		self.delay.prepare(self.latency_samples());
		self.held_gains = VecDeque::with_capacity(self.lookahead_samples + 1);
		self.window = vec![1.0; self.lookahead_samples];
		self.reset();
	}

	fn process(&mut self, block: &mut [f32]) {
		self.input_gain.set_target(decibels_to_gain(self.values.get(INPUT_GAIN)));
		self.ceiling.set_target(decibels_to_gain(self.values.get(CEILING)));
		let release_factor = decay(self.values.get(RELEASE));
		let has_automatic_release = self.values.is_on(AUTOMATIC_RELEASE);
		let slow_attack_factor = decay(SLOW_ATTACK_MILLISECONDS);
		let slow_release_factor = decay(SLOW_RELEASE_MILLISECONDS);
		let mut lowest_gain = 1.0_f32;
		for sample in block {
			let input = *sample * self.input_gain.next();
			let ceiling = self.ceiling.next();
			let peak = self.detector.next_peak(input, ceiling) * DETECTOR_MARGIN;
			let required_gain = if peak > ceiling { ceiling / peak } else { 1.0 };
			let held_gain = self.hold(required_gain);
			self.released_gain = if held_gain < self.released_gain {
				held_gain
			} else {
				held_gain + (self.released_gain - held_gain) * release_factor
			};
			let factor = if held_gain < self.slow_gain {
				slow_attack_factor
			} else {
				slow_release_factor
			};
			self.slow_gain = held_gain + (self.slow_gain - held_gain) * factor;
			// A lower gain never lets a peak through, so the slow gain keeps the
			// ceiling.
			let released_gain = if has_automatic_release {
				self.released_gain.min(self.slow_gain)
			} else {
				self.released_gain
			};
			let gain = self.average(released_gain);
			lowest_gain = lowest_gain.min(gain);
			*sample = self.delay.next(input) * gain;
			self.position += 1;
		}
		self.meters.record_gain_reduction(-20.0 * lowest_gain.max(1e-6).log10());
	}

	fn reset(&mut self) {
		self.detector.reset();
		self.delay.reset();
		self.held_gains.clear();
		self.released_gain = 1.0;
		self.slow_gain = 1.0;
		self.window.fill(1.0);
		self.window_sum = self.lookahead_samples as f64;
		self.window_slot = 0;
		self.position = 0;
		self.input_gain.finish();
		self.ceiling.finish();
	}

	fn latency_samples(&self) -> usize {
		self.lookahead_samples - 1 + DETECTOR_DELAY_SAMPLES
	}
}

/// Finds the peaks between the samples, with the interpolation that ITU-R
/// BS.1770 describes, at 8 points per sample.
struct TruePeakDetector {
	taps: Box<DetectorTaps>,
	/// Every sample is written twice, so that the last ones are contiguous.
	history: [f32; 2 * TAP_COUNT],
	position: usize,
	/// The largest magnitude in the history, and how many samples ago it arrived.
	largest_magnitude: f32,
	largest_age: usize,
	previous_peak: f32,
	/// The largest factor by which a point can exceed the largest sample.
	largest_overshoot: f32,
}

impl TruePeakDetector {
	fn new() -> Self {
		let taps = Box::new(interpolation_taps());
		let largest_overshoot = taps
			.iter()
			.map(|phase| phase.iter().map(|tap| tap.abs()).sum::<f32>())
			.fold(1.0, f32::max);
		Self {
			taps,
			history: [0.0; 2 * TAP_COUNT],
			position: 0,
			largest_magnitude: 0.0,
			largest_age: 0,
			previous_peak: 0.0,
			largest_overshoot,
		}
	}

	fn reset(&mut self) {
		self.history.fill(0.0);
		self.largest_magnitude = 0.0;
		self.largest_age = 0;
		self.previous_peak = 0.0;
	}

	/// Follows the largest magnitude of the history after `sample` arrived. It
	/// searches the history only when the largest one leaves it.
	fn follow_largest_magnitude(&mut self, sample: f32) {
		if sample.abs() >= self.largest_magnitude {
			self.largest_magnitude = sample.abs();
			self.largest_age = 0;
			return;
		}
		self.largest_age += 1;
		if self.largest_age < TAP_COUNT {
			return;
		}
		let history = &self.history[self.position..self.position + TAP_COUNT];
		let (oldest_index, magnitude) = history
			.iter()
			.map(|past| past.abs())
			.enumerate()
			.fold((0, 0.0), |largest, (index, magnitude)| {
				if magnitude >= largest.1 { (index, magnitude) } else { largest }
			});
		self.largest_magnitude = magnitude;
		self.largest_age = TAP_COUNT - 1 - oldest_index;
	}

	/// The true peak around one delayed sample, or a smaller value when no point
	/// can reach the ceiling. The second case skips the interpolation.
	fn next_peak(&mut self, sample: f32, ceiling: f32) -> f32 {
		self.history[self.position] = sample;
		self.history[self.position + TAP_COUNT] = sample;
		self.position =
			if self.position + 1 == TAP_COUNT { 0 } else { self.position + 1 };
		self.follow_largest_magnitude(sample);
		let history = &self.history[self.position..self.position + TAP_COUNT];
		let can_reach_ceiling =
			self.largest_magnitude * self.largest_overshoot * DETECTOR_MARGIN > ceiling;
		let peak = if can_reach_ceiling {
			self.taps
				.iter()
				.map(|phase| {
					phase
						.iter()
						.zip(history)
						.map(|(tap, past)| tap * past)
						.sum::<f32>()
						.abs()
				})
				.fold(0.0, f32::max)
		} else {
			0.0
		};
		// A sample takes part in the intervals on both of its sides.
		let surrounding_peak = peak.max(self.previous_peak);
		self.previous_peak = peak;
		surrounding_peak
	}
}

/// Hann-windowed sinc taps for each point between two samples.
fn interpolation_taps() -> DetectorTaps {
	let half_width = (TAP_COUNT / 2 + 1) as f64;
	let mut taps = [[0.0; TAP_COUNT]; OVERSAMPLING_FACTOR];
	for (phase, phase_taps) in taps.iter_mut().enumerate() {
		let mut exact = [0.0_f64; TAP_COUNT];
		for (index, tap) in exact.iter_mut().enumerate() {
			let distance = (TAP_COUNT - 1 - DETECTOR_DELAY_SAMPLES) as f64
				- index as f64
				+ phase as f64 / OVERSAMPLING_FACTOR as f64;
			let angle = PI * distance;
			let sinc = if distance == 0.0 { 1.0 } else { angle.sin() / angle };
			*tap = sinc * 0.5 * (1.0 + (angle / half_width).cos());
		}
		let sum: f64 = exact.iter().sum();
		for (tap, exact_tap) in phase_taps.iter_mut().zip(exact) {
			#[expect(clippy::cast_possible_truncation, reason = "A tap fits in f32.")]
			let rounded = (exact_tap / sum) as f32;
			*tap = rounded;
		}
	}
	taps
}
