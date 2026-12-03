use std::sync::{Arc, LazyLock};

use super::dynamics::{
	DetectorSettings, LevelDetector, LookaheadDelay, OutputLevels, ReductionGain,
	decay, level_decibels, detector_parameters, follow, level_parameters,
	lookahead_parameter, to_samples,
};
use super::smoothing::SmoothedValue;
use super::{
	Effect, EffectMeters, Parameter, ParameterValues, Preset, Unit, decibels_to_gain,
};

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
		.described("The detected level at which compression starts, at the middle of the knee."),
		Parameter::number("ratio", "Ratio", Unit::Ratio, (1.0, 100.0), 4.0)
			.logarithmic()
			.in_group("Curve")
			.described("How many dB above the threshold go in for each dB that comes out. At 4:1, a level 8 dB above the threshold comes out 2 dB above it. At 20:1 and higher, it acts like a limiter."),
		Parameter::number("knee", "Knee", Unit::Decibels, (0.0, 24.0), 6.0)
			.in_group("Curve")
			.described("The width of the soft start, centered on the threshold. At 6 dB, compression starts 3 dB below the threshold and reaches the full ratio 3 dB above it. At 0 dB, it starts at once."),
		Parameter::number("attack", "Attack", Unit::Milliseconds, (0.1, 500.0), 5.0)
			.logarithmic()
			.in_group("Timing")
			.described("How fast compression increases. After this time, 63% of the gain reduction applies. A longer attack lets the start of words through, which keeps them clear."),
		Parameter::number(
			"release",
			"Release",
			Unit::Milliseconds,
			(5.0, 5000.0),
			120.0,
		)
		.logarithmic()
		.in_group("Timing")
		.described("How fast compression decreases. After this time, 63% of the gain reduction is gone. A short release sounds louder but can pump."),
		Parameter::switch("automatic_release", "Automatic release", false)
			.in_group("Timing")
			.described(
				"Adds a slow envelope that follows long loud passages: it rises in 400 ms and falls in 1500 ms. The compressor uses the larger reduction, so a short peak releases with Release, and a long loud passage releases slowly without pumping.",
			),
		lookahead_parameter(0.0, 0.0),
	];
	parameters.extend(detector_parameters());
	parameters.extend([
		Parameter::number("makeup", "Makeup gain", Unit::Decibels, (-20.0, 40.0), 0.0)
			.in_group("Output")
			.described("Multiplies the compressed signal, to bring back the level that compression took."),
		Parameter::switch("automatic_makeup", "Automatic makeup", false)
			.in_group("Output")
			.described("Adds half of the gain reduction that a signal at 0 dBFS gets, on top of Makeup gain. It follows Threshold, Ratio, and Knee."),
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
const MAKEUP: usize = 11;
const AUTOMATIC_MAKEUP: usize = 12;
const WET: usize = 13;
const DRY: usize = 14;

pub(super) const PRESETS: &[Preset] = &[
	Preset {
		name: "Gentle leveling",
		description: "Evens out the level of a voice with little audible compression.",
		values: &[
			("threshold", -24.0),
			("ratio", 2.0),
			("knee", 12.0),
			("attack", 20.0),
			("release", 250.0),
			("detector", 1.0),
			("rms_window", 30.0),
			("automatic_makeup", 1.0),
		],
	},
	Preset {
		name: "Voice",
		description: "Controls a speaking voice and ignores rumble below 80 Hz.",
		values: &[
			("threshold", -20.0),
			("ratio", 4.0),
			("knee", 6.0),
			("attack", 5.0),
			("release", 120.0),
			("automatic_release", 1.0),
			("detector_high_pass", 80.0),
			("makeup", 4.0),
		],
	},
	Preset {
		name: "Broadcast",
		description: "Keeps a voice dense and forward, as on the radio.",
		values: &[
			("threshold", -26.0),
			("ratio", 6.0),
			("knee", 6.0),
			("attack", 3.0),
			("release", 80.0),
			("automatic_release", 1.0),
			("detector_high_pass", 100.0),
			("makeup", 8.0),
		],
	},
	Preset {
		name: "Peak control",
		description: "Lowers only short, loud peaks, such as laughs and shouts.",
		values: &[
			("threshold", -12.0),
			("ratio", 10.0),
			("knee", 2.0),
			("attack", 0.5),
			("release", 50.0),
		],
	},
];

/// The slow envelope of the automatic release follows long loud passages.
const SLOW_ATTACK_MILLISECONDS: f32 = 400.0;
const SLOW_RELEASE_MILLISECONDS: f32 = 1500.0;

pub(super) struct Compressor {
	values: Arc<ParameterValues>,
	meters: Arc<EffectMeters>,
	detector: LevelDetector,
	lookahead: LookaheadDelay,
	lookahead_samples: usize,
	reduction_decibels: f32,
	slow_reduction_decibels: f32,
	reduction_gain: ReductionGain,
	makeup: SmoothedValue,
	levels: OutputLevels,
}

impl Compressor {
	pub fn new(values: Arc<ParameterValues>, meters: Arc<EffectMeters>) -> Self {
		Self {
			detector: LevelDetector::default(),
			lookahead: LookaheadDelay::default(),
			lookahead_samples: to_samples(values.get(LOOKAHEAD)),
			reduction_decibels: 0.0,
			slow_reduction_decibels: 0.0,
			reduction_gain: ReductionGain::default(),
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
		let settings = DetectorSettings::read(values, DETECTOR);
		let (threshold, ratio, knee) =
			(values.get(THRESHOLD), values.get(RATIO), values.get(KNEE));
		// Below the knee, the reduction is 0.
		let knee_start_level = decibels_to_gain(threshold - knee / 2.0);
		let attack_factor = decay(values.get(ATTACK));
		let release_factor = decay(values.get(RELEASE));
		let slow_attack_factor = decay(SLOW_ATTACK_MILLISECONDS);
		let slow_release_factor = decay(SLOW_RELEASE_MILLISECONDS);
		let has_automatic_release = values.is_on(AUTOMATIC_RELEASE);
		self.makeup.set_target(makeup_gain(values));
		self.levels.set_targets(values.get(WET), values.get(DRY));
		let mut largest_reduction_decibels = 0.0_f32;
		for sample in block {
			let level = self.detector.next_level(*sample, &settings);
			let target = if level <= knee_start_level {
				0.0
			} else {
				static_reduction(level_decibels(level), threshold, ratio, knee)
			};
			self.reduction_decibels =
				follow(self.reduction_decibels, target, attack_factor, release_factor);
			self.slow_reduction_decibels = follow(
				self.slow_reduction_decibels,
				target,
				slow_attack_factor,
				slow_release_factor,
			);
			let reduction_decibels = if has_automatic_release {
				self.reduction_decibels.max(self.slow_reduction_decibels)
			} else {
				self.reduction_decibels
			};
			largest_reduction_decibels =
				largest_reduction_decibels.max(reduction_decibels);
			let delayed = self.lookahead.next(*sample);
			let compressed = delayed
				* self.reduction_gain.of(reduction_decibels)
				* self.makeup.next();
			*sample = self.levels.mix(compressed, delayed);
		}
		self.meters.record_gain_reduction(largest_reduction_decibels);
	}

	fn reset(&mut self) {
		self.detector.reset();
		self.lookahead.reset();
		self.reduction_decibels = 0.0;
		self.slow_reduction_decibels = 0.0;
		self.makeup.finish();
		self.levels.finish();
	}

	fn latency_samples(&self) -> usize {
		self.lookahead_samples
	}
}
