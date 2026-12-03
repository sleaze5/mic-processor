use std::sync::{Arc, LazyLock};

use super::dynamics::{
	DetectorSettings, LevelDetector, LookaheadDelay, OutputLevels, ReductionGain,
	decay, level_decibels, detector_parameters, follow, level_parameters,
	lookahead_parameter, to_samples,
};
use super::{
	Effect, EffectMeters, Parameter, ParameterValues, Preset, Unit, decibels_to_gain,
};

pub(super) static PARAMETERS: LazyLock<Vec<Parameter>> = LazyLock::new(|| {
	let mut parameters = vec![
		Parameter::choice("mode", "Mode", &["Gate", "Expander"], 0)
			.in_group("Curve")
			.describing_options(&[
				"Below the threshold, it lowers the sound by Range.",
				"Below the threshold, it lowers the sound by Ratio, up to Range.",
			])
			.described(
				"What happens below the threshold. Gate lowers the sound by Range. Expander lowers it by Ratio, up to Range, which sounds more natural.",
			),
		Parameter::number(
			"threshold",
			"Threshold",
			Unit::DecibelsFullScale,
			(-90.0, 0.0),
			-45.0,
		)
		.in_group("Curve")
		.described("The gate opens when the detected level reaches this level. Set it between the level of the room noise and the quietest parts of the voice."),
		Parameter::number(
			"hysteresis",
			"Hysteresis",
			Unit::Decibels,
			(-24.0, 0.0),
			-4.0,
		)
		.in_group("Curve")
		.described(
			"An open gate closes only below the threshold plus this offset. At -4 dB and a threshold of -45 dBFS, the gate opens at -45 dBFS and closes at -49 dBFS. It keeps a level near the threshold from fluttering the gate.",
		),
		Parameter::number("ratio", "Ratio", Unit::Ratio, (1.0, 20.0), 3.0)
			.logarithmic()
			.active_when("mode", EXPANDER)
			.in_group("Curve")
			.described("Expander only. Each dB below the threshold comes out this many dB below it. At 3:1, a level 10 dB below the threshold comes out 30 dB below it, so it is lowered by 20 dB."),
		Parameter::number("range", "Range", Unit::Decibels, (0.0, 90.0), 40.0)
			.in_group("Curve")
			.described("The most that the gate lowers the sound. A gate with 40 dB lowers closed sound by 40 dB. A smaller range keeps some room sound, which sounds more natural."),
		Parameter::number("attack", "Attack", Unit::Milliseconds, (0.1, 200.0), 2.0)
			.logarithmic()
			.in_group("Timing")
			.described("How fast the gate opens. After this time, 63% of the attenuation is gone. A short attack keeps the start of words. Below 1 ms, it can click on low sounds."),
		Parameter::number("hold", "Hold", Unit::Milliseconds, (0.0, 2000.0), 100.0)
			.in_group("Timing")
			.described("How long the gate stays open after the level falls below the closing level, so that it does not close between syllables."),
		Parameter::number(
			"release",
			"Release",
			Unit::Milliseconds,
			(5.0, 5000.0),
			150.0,
		)
		.logarithmic()
		.in_group("Timing")
		.described("How fast the gate closes after Hold. After this time, 63% of the attenuation applies. A long release lets the ends of words fade naturally."),
		lookahead_parameter(0.0, 0.0),
	];
	parameters.extend(detector_parameters());
	parameters.extend(level_parameters());
	parameters
});
const MODE: usize = 0;
const THRESHOLD: usize = 1;
const HYSTERESIS: usize = 2;
const RATIO: usize = 3;
const RANGE: usize = 4;
const ATTACK: usize = 5;
const HOLD: usize = 6;
const RELEASE: usize = 7;
const LOOKAHEAD: usize = 8;
const DETECTOR: usize = 9;
const WET: usize = 13;
const DRY: usize = 14;
const EXPANDER: usize = 1;

pub(super) const PRESETS: &[Preset] = &[
	Preset {
		name: "Light expander",
		description: "Lowers quiet room sound by up to 12 dB between words.",
		values: &[
			("mode", 1.0),
			("threshold", -55.0),
			("ratio", 2.0),
			("range", 12.0),
			("attack", 2.0),
			("hold", 100.0),
			("release", 250.0),
		],
	},
	Preset {
		name: "Room noise",
		description: "Closes on steady room noise, such as a fan, and ignores rumble.",
		values: &[
			("threshold", -45.0),
			("hysteresis", -6.0),
			("range", 24.0),
			("attack", 1.0),
			("hold", 150.0),
			("release", 200.0),
			("detector_high_pass", 100.0),
		],
	},
	Preset {
		name: "Hard gate",
		description: "Silences everything between words. Speak close to the microphone.",
		values: &[
			("threshold", -40.0),
			("hysteresis", -4.0),
			("range", 80.0),
			("attack", 0.5),
			("hold", 80.0),
			("release", 80.0),
		],
	},
];

pub(super) struct NoiseGate {
	values: Arc<ParameterValues>,
	meters: Arc<EffectMeters>,
	detector: LevelDetector,
	lookahead: LookaheadDelay,
	lookahead_samples: usize,
	/// The samples until an open gate closes.
	open_samples_left: usize,
	is_open: bool,
	attenuation_decibels: f32,
	attenuation_gain: ReductionGain,
	levels: OutputLevels,
}

impl NoiseGate {
	pub fn new(values: Arc<ParameterValues>, meters: Arc<EffectMeters>) -> Self {
		Self {
			detector: LevelDetector::default(),
			lookahead: LookaheadDelay::default(),
			lookahead_samples: to_samples(values.get(LOOKAHEAD)),
			open_samples_left: 0,
			is_open: false,
			attenuation_decibels: 0.0,
			attenuation_gain: ReductionGain::default(),
			levels: OutputLevels::new(values.get(WET), values.get(DRY)),
			values,
			meters,
		}
	}

	/// The levels are linear: `opening_level` is the threshold, and `closing_level`
	/// is the threshold with the hysteresis.
	fn follow_level(
		&mut self,
		level: f32,
		opening_level: f32,
		closing_level: f32,
		hold_samples: usize,
	) {
		let is_loud =
			level >= opening_level || (self.is_open && level >= closing_level);
		if is_loud {
			self.is_open = true;
			self.open_samples_left = hold_samples;
		} else if self.open_samples_left > 0 {
			self.open_samples_left -= 1;
		} else {
			self.is_open = false;
		}
	}
}

/// What a closed gate does.
struct Curve {
	is_expander: bool,
	threshold: f32,
	ratio: f32,
	range: f32,
}

impl Curve {
	fn read(values: &ParameterValues) -> Self {
		Self {
			is_expander: values.choice(MODE) == EXPANDER,
			threshold: values.get(THRESHOLD),
			ratio: values.get(RATIO),
			range: values.get(RANGE),
		}
	}
}

fn closed_attenuation(level: f32, curve: &Curve) -> f32 {
	if curve.is_expander {
		((curve.threshold - level) * (curve.ratio - 1.0)).clamp(0.0, curve.range)
	} else {
		curve.range
	}
}

/// The output level for a steady input level that rises from silence, without the
/// output levels.
pub(super) fn transfer_decibels(values: &ParameterValues, input: f32) -> f32 {
	let curve = Curve::read(values);
	if input >= curve.threshold {
		input
	} else {
		input - closed_attenuation(input, &curve)
	}
}

impl Effect for NoiseGate {
	fn prepare(&mut self, _: usize) {
		self.lookahead.prepare(self.lookahead_samples);
	}

	fn process(&mut self, block: &mut [f32]) {
		let values = Arc::clone(&self.values);
		let settings = DetectorSettings::read(&values, DETECTOR);
		let threshold = values.get(THRESHOLD);
		let opening_level = decibels_to_gain(threshold);
		let closing_level = decibels_to_gain(threshold + values.get(HYSTERESIS));
		let curve = Curve::read(&values);
		let hold_samples = to_samples(values.get(HOLD));
		let attack_factor = decay(values.get(ATTACK));
		let release_factor = decay(values.get(RELEASE));
		self.levels.set_targets(values.get(WET), values.get(DRY));
		let mut largest_attenuation_decibels = 0.0_f32;
		for sample in block {
			let level = self.detector.next_level(*sample, &settings);
			self.follow_level(level, opening_level, closing_level, hold_samples);
			let target = if self.is_open {
				0.0
			} else if curve.is_expander {
				closed_attenuation(level_decibels(level), &curve)
			} else {
				curve.range
			};
			// More attenuation closes the gate, so it follows the release.
			self.attenuation_decibels = follow(
				self.attenuation_decibels,
				target,
				release_factor,
				attack_factor,
			);
			largest_attenuation_decibels =
				largest_attenuation_decibels.max(self.attenuation_decibels);
			let delayed = self.lookahead.next(*sample);
			let gated = delayed * self.attenuation_gain.of(self.attenuation_decibels);
			*sample = self.levels.mix(gated, delayed);
		}
		self.meters.record_gain_reduction(largest_attenuation_decibels);
	}

	fn reset(&mut self) {
		self.detector.reset();
		self.lookahead.reset();
		self.open_samples_left = 0;
		self.is_open = false;
		self.attenuation_decibels = 0.0;
		self.levels.finish();
	}

	fn latency_samples(&self) -> usize {
		self.lookahead_samples
	}
}
