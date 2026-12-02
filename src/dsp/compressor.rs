use std::sync::{Arc, LazyLock};

use super::dynamics::{
	LevelDetector, LookaheadDelay, OutputLevels, decay, detector_parameters,
	detector_settings, level_parameters, lookahead_parameter, to_samples,
};
use super::smoothing::SmoothedValue;
use super::{Effect, EffectMeters, Parameter, ParameterValues, Unit, decibels_to_gain};

pub(super) static PARAMETERS: LazyLock<Vec<Parameter>> = LazyLock::new(|| {
	let mut parameters = vec![
		Parameter::number(
			"threshold",
			"Threshold",
			Unit::DecibelsFullScale,
			(-60.0, 0.0),
			-20.0,
		)
		.in_group("Curve")
		.described("Compression starts at this level."),
		Parameter::number("ratio", "Ratio", Unit::Ratio, (1.0, 100.0), 4.0)
			.logarithmic()
			.in_group("Curve")
			.described("How much of the level above the threshold remains."),
		Parameter::number("knee", "Knee", Unit::Decibels, (0.0, 24.0), 6.0)
			.in_group("Curve")
			.described("The width of the soft start around the threshold."),
		Parameter::number("attack", "Attack", Unit::Milliseconds, (0.1, 500.0), 5.0)
			.logarithmic()
			.in_group("Timing")
			.described("How fast compression increases."),
		Parameter::number(
			"release",
			"Release",
			Unit::Milliseconds,
			(5.0, 5000.0),
			120.0,
		)
		.logarithmic()
		.in_group("Timing")
		.described("How fast compression decreases."),
		Parameter::switch("automatic_release", "Automatic release", false)
			.in_group("Timing")
			.described(
				"Releases slower after long loud passages than after short peaks.",
			),
		lookahead_parameter(0.0, 0.0),
	];
	parameters.extend(detector_parameters());
	parameters.extend([
		Parameter::number("makeup", "Makeup gain", Unit::Decibels, (-20.0, 40.0), 0.0)
			.in_group("Output")
			.described("Raises the compressed signal."),
		Parameter::switch("automatic_makeup", "Automatic makeup", false)
			.in_group("Output")
			.described("Adds half of the compression of a full-scale signal."),
	]);
	parameters.extend(level_parameters());
	parameters
});
const THRESHOLD: usize = 0;
const RATIO: usize = 1;
const KNEE: usize = 2;
const ATTACK: usize = 3;
const RELEASE: usize = 4;
const AUTOMATIC_RELEASE: usize = 5;
const LOOKAHEAD: usize = 6;
const DETECTOR: usize = 7;
const RMS_WINDOW: usize = 8;
const MAKEUP: usize = 9;
const AUTOMATIC_MAKEUP: usize = 10;
const WET: usize = 11;
const DRY: usize = 12;

/// The slow envelope of the automatic release follows long loud passages.
const SLOW_ATTACK_MILLISECONDS: f32 = 400.0;
const SLOW_RELEASE_MILLISECONDS: f32 = 1500.0;

pub(super) struct Compressor {
	values: Arc<ParameterValues>,
	meters: Arc<EffectMeters>,
	detector: LevelDetector,
	lookahead: LookaheadDelay,
	lookahead_samples: usize,
	reduction: f32,
	slow_reduction: f32,
	makeup: SmoothedValue,
	levels: OutputLevels,
}

impl Compressor {
	pub fn new(values: Arc<ParameterValues>, meters: Arc<EffectMeters>) -> Self {
		Self {
			detector: LevelDetector::default(),
			lookahead: LookaheadDelay::default(),
			lookahead_samples: to_samples(values.get(LOOKAHEAD)),
			reduction: 0.0,
			slow_reduction: 0.0,
			makeup: SmoothedValue::new(makeup_gain(&values)),
			levels: OutputLevels::new(values.get(WET), values.get(DRY)),
			values,
			meters,
		}
	}
}

/// The reduction in dB of a steady level, with a quadratic knee.
fn static_reduction(level: f32, threshold: f32, ratio: f32, knee: f32) -> f32 {
	let slope = 1.0 - 1.0 / ratio;
	let excess = level - threshold;
	if 2.0 * excess <= -knee {
		0.0
	} else if 2.0 * excess < knee {
		slope * (excess + knee / 2.0).powi(2) / (2.0 * knee)
	} else {
		slope * excess
	}
}

/// The output level for a steady input level, without the output levels.
pub(super) fn transfer_decibels(values: &ParameterValues, input: f32) -> f32 {
	input
		- static_reduction(
			input,
			values.get(THRESHOLD),
			values.get(RATIO),
			values.get(KNEE),
		)
}

fn makeup_gain(values: &ParameterValues) -> f32 {
	let automatic = if values.is_on(AUTOMATIC_MAKEUP) {
		static_reduction(
			0.0,
			values.get(THRESHOLD),
			values.get(RATIO),
			values.get(KNEE),
		) / 2.0
	} else {
		0.0
	};
	decibels_to_gain(values.get(MAKEUP) + automatic)
}

impl Effect for Compressor {
	fn prepare(&mut self, _: usize) {
		self.lookahead.prepare(self.lookahead_samples);
	}

	fn process(&mut self, block: &mut [f32]) {
		let values = &self.values;
		let settings = detector_settings(values, DETECTOR, RMS_WINDOW);
		let (threshold, ratio, knee) =
			(values.get(THRESHOLD), values.get(RATIO), values.get(KNEE));
		let attack = decay(values.get(ATTACK));
		let release = decay(values.get(RELEASE));
		let slow_attack = decay(SLOW_ATTACK_MILLISECONDS);
		let slow_release = decay(SLOW_RELEASE_MILLISECONDS);
		let has_automatic_release = values.is_on(AUTOMATIC_RELEASE);
		self.makeup.set_target(makeup_gain(values));
		self.levels.set_targets(values.get(WET), values.get(DRY));
		let mut largest_reduction = 0.0_f32;
		for sample in block {
			let level = self.detector.next_decibels(*sample, settings);
			let target = static_reduction(level, threshold, ratio, knee);
			self.reduction = follow(self.reduction, target, attack, release);
			self.slow_reduction =
				follow(self.slow_reduction, target, slow_attack, slow_release);
			let reduction = if has_automatic_release {
				self.reduction.max(self.slow_reduction)
			} else {
				self.reduction
			};
			largest_reduction = largest_reduction.max(reduction);
			let delayed = self.lookahead.next(*sample);
			let compressed =
				delayed * decibels_to_gain(-reduction) * self.makeup.next();
			*sample = self.levels.mix(compressed, delayed);
		}
		self.meters.record_gain_reduction(largest_reduction);
	}

	fn reset(&mut self) {
		self.detector.reset();
		self.lookahead.reset();
		self.reduction = 0.0;
		self.slow_reduction = 0.0;
		self.makeup.finish();
		self.levels.finish();
	}

	fn latency_samples(&self) -> usize {
		self.lookahead_samples
	}
}

/// Moves a reduction toward its target, with one factor per sample for an
/// increase and another for a decrease.
fn follow(current: f32, target: f32, attack: f32, release: f32) -> f32 {
	let factor = if target > current { attack } else { release };
	target + (current - target) * factor
}
