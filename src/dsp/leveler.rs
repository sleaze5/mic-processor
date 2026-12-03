//! The leveler: a slow gain that keeps the loudness of the voice near a target,
//! measured as ITU-R BS.1770 describes, and holds while the voice pauses.
//!
//! Only steps of 10 ms above the freeze level enter the measurement, like the
//! absolute gate of ITU-R BS.1770. Otherwise the fading end of each word would
//! read as a quiet voice and raise the gain.

use std::sync::{Arc, LazyLock};

use super::biquad::{Biquad, Coefficients};
use super::{
	Effect, EffectMeters, Parameter, ParameterValues, Preset, SAMPLE_RATE, Unit,
	decibels_to_gain,
};

pub(super) static PARAMETERS: LazyLock<Vec<Parameter>> = LazyLock::new(|| {
	vec![
		Parameter::number(
			"target",
			"Target loudness",
			Unit::LoudnessUnitsFullScale,
			(-36.0, -10.0),
			-20.0,
		)
		.in_group("Level")
		.described("The loudness that the leveler steers the voice toward. It measures the loudness over the last 400 ms of voice, without the pauses, as ITU-R BS.1770 describes, which weights the frequencies like the ear. -20 LUFS suits a voice before a compressor, and streams often end near -14 to -16 LUFS."),
		Parameter::number(
			"maximum_boost",
			"Maximum boost",
			Unit::Decibels,
			(0.0, 24.0),
			12.0,
		)
		.in_group("Level")
		.described("The most that the leveler raises the voice. A lower value keeps it from raising the room noise of a quiet voice."),
		Parameter::number("maximum_cut", "Maximum cut", Unit::Decibels, (0.0, 24.0), 12.0)
			.in_group("Level")
			.described("The most that the leveler lowers the voice."),
		Parameter::number("boost_time", "Boost time", Unit::Seconds, (0.5, 20.0), 3.0)
			.logarithmic()
			.in_group("Timing")
			.described("How fast the gain rises toward the target. After this time, it moved 63% of the way. A long time sounds natural, and a short time follows a voice that moves away from the microphone faster."),
		Parameter::number("cut_time", "Cut time", Unit::Seconds, (0.2, 20.0), 1.0)
			.logarithmic()
			.in_group("Timing")
			.described("How fast the gain falls toward the target. After this time, it moved 63% of the way. It is usually shorter than Boost time, so that a loud voice does not stay loud for long. The compressor and the limiter after the leveler catch short peaks."),
		Parameter::number(
			"freeze_below",
			"Freeze below",
			Unit::LoudnessUnitsFullScale,
			(-70.0, -20.0),
			-45.0,
		)
		.in_group("Detection")
		.described("Each 10 ms below this loudness counts as a pause: the gain holds still, and the pause stays out of the measurement, so that pauses, breaths, and room noise never raise the gain. Set it between the loudness of the room and the loudness of a quiet voice."),
	]
});

const TARGET: usize = 0;
const MAXIMUM_BOOST: usize = 1;
const MAXIMUM_CUT: usize = 2;
const BOOST_TIME: usize = 3;
const CUT_TIME: usize = 4;
const FREEZE_BELOW: usize = 5;

pub(super) const PRESETS: &[Preset] = &[
	Preset {
		name: "Gentle",
		description: "Evens out the distance to the microphone over several seconds.",
		values: &[("boost_time", 6.0), ("cut_time", 2.0), ("maximum_boost", 9.0)],
	},
	Preset {
		name: "Voice",
		description: "Keeps a voice near -20 LUFS before a compressor.",
		values: &[],
	},
	Preset {
		name: "Fast",
		description: "Follows a voice that moves a lot. It can sound like pumping.",
		values: &[("boost_time", 1.0), ("cut_time", 0.4)],
	},
];

/// The loudness is measured in steps of 10 ms over the last 400 ms of voice, as
/// the momentary loudness of ITU-R BS.1770.
const STEP_SAMPLES: usize = 480;
const STEPS_PER_WINDOW: usize = 40;
#[expect(clippy::cast_precision_loss, reason = "The step is a small integer.")]
const STEP_SECONDS: f32 = STEP_SAMPLES as f32 / SAMPLE_RATE;

/// The K-weighting of ITU-R BS.1770 at 48 kHz: a high shelf of 4 dB that models
/// the head, then a high pass that models the ear. The standard gives these
/// coefficients for 48 kHz exactly.
const HEAD_SHELF: Coefficients = Coefficients::from_values(
	[1.535_124_859_586_97, -2.691_696_189_406_38, 1.198_392_810_852_85],
	[-1.690_659_293_182_41, 0.732_480_774_215_85],
);
const EAR_HIGH_PASS: Coefficients = Coefficients::from_values(
	[1.0, -2.0, 1.0],
	[-1.990_047_454_833_98, 0.990_072_250_366_21],
);

pub(super) struct Leveler {
	values: Arc<ParameterValues>,
	meters: Arc<EffectMeters>,
	head_shelf: Biquad,
	ear_high_pass: Biquad,
	/// The weighted energy of the current step.
	step_energy: f64,
	step_samples: usize,
	/// The weighted energy of each of the last steps of voice, in a ring.
	window_energies: [f64; STEPS_PER_WINDOW],
	window_position: usize,
	window_energy: f64,
	/// The steps in the window, up to a whole window.
	window_steps: usize,
	gain_decibels: f32,
	/// The linear gain of the current sample, and its change per sample within
	/// the step.
	gain: f32,
	gain_step: f32,
}

impl Leveler {
	pub fn new(values: Arc<ParameterValues>, meters: Arc<EffectMeters>) -> Self {
		Self {
			values,
			meters,
			head_shelf: Biquad::default(),
			ear_high_pass: Biquad::default(),
			step_energy: 0.0,
			step_samples: 0,
			window_energies: [0.0; STEPS_PER_WINDOW],
			window_position: 0,
			window_energy: 0.0,
			window_steps: 0,
			gain_decibels: 0.0,
			gain: 1.0,
			gain_step: 0.0,
		}
	}

	/// Ends a step of 10 ms. A step of voice enters the window, sets the target
	/// from the loudness of the window, and moves the gain one step toward it
	/// over the next 10 ms. A pause holds the gain.
	fn finish_step(&mut self) {
		#[expect(clippy::cast_precision_loss, reason = "The step is a small integer.")]
		let step_loudness = momentary_loudness(self.step_energy / STEP_SAMPLES as f64);
		let step_energy = self.step_energy;
		self.step_energy = 0.0;
		let values = &self.values;
		let (maximum_cut, maximum_boost) =
			(values.get(MAXIMUM_CUT), values.get(MAXIMUM_BOOST));
		if step_loudness < values.get(FREEZE_BELOW) {
			// A changed limit applies at once, also while the gain holds.
			self.move_gain_to(
				self.gain_decibels.clamp(-maximum_cut, maximum_boost),
				0.0,
			);
			return;
		}
		let oldest = &mut self.window_energies[self.window_position];
		self.window_energy += step_energy - *oldest;
		*oldest = step_energy;
		self.window_position = (self.window_position + 1) % STEPS_PER_WINDOW;
		self.window_steps = (self.window_steps + 1).min(STEPS_PER_WINDOW);
		// Rounding can leave a tiny negative sum after loud audio.
		self.window_energy = self.window_energy.max(0.0);
		// Until 400 ms of voice arrived, the window holds fewer steps.
		#[expect(
			clippy::cast_precision_loss,
			reason = "The window is a small integer."
		)]
		let mean_square = self.window_energy / (STEP_SAMPLES * self.window_steps) as f64;
		let loudness = momentary_loudness(mean_square);
		self.meters.record_loudness(loudness);
		let target = (values.get(TARGET) - loudness).clamp(-maximum_cut, maximum_boost);
		let time = if target > self.gain_decibels {
			values.get(BOOST_TIME)
		} else {
			values.get(CUT_TIME)
		};
		let factor = (-STEP_SECONDS / time).exp();
		self.move_gain_to(target, factor);
	}

	/// Moves the gain toward `target`, keeping `factor` of the distance, and
	/// ramps the linear gain over the next step.
	fn move_gain_to(&mut self, target: f32, factor: f32) {
		self.gain_decibels = target + (self.gain_decibels - target) * factor;
		self.meters.record_level_gain(self.gain_decibels);
		#[expect(clippy::cast_precision_loss, reason = "The step is a small integer.")]
		let step_count = STEP_SAMPLES as f32;
		self.gain_step =
			(decibels_to_gain(self.gain_decibels) - self.gain) / step_count;
	}
}

/// The loudness in LUFS of a mean square of K-weighted samples. A mono signal
/// has one channel of weight 1.
#[expect(clippy::cast_possible_truncation, reason = "A loudness fits in f32.")]
fn momentary_loudness(mean_square: f64) -> f32 {
	(-0.691 + 10.0 * mean_square.max(1e-12).log10()) as f32
}

impl Effect for Leveler {
	fn prepare(&mut self, _: usize) {}

	fn process(&mut self, block: &mut [f32]) {
		for sample in block {
			let weighted = self.ear_high_pass.next(
				self.head_shelf.next(f64::from(*sample), &HEAD_SHELF),
				&EAR_HIGH_PASS,
			);
			self.step_energy += weighted * weighted;
			*sample *= self.gain;
			self.gain += self.gain_step;
			self.step_samples += 1;
			if self.step_samples == STEP_SAMPLES {
				self.step_samples = 0;
				// The ramp ends exactly at the gain of the step.
				self.gain = decibels_to_gain(self.gain_decibels);
				self.finish_step();
			}
		}
	}

	fn reset(&mut self) {
		self.head_shelf = Biquad::default();
		self.ear_high_pass = Biquad::default();
		self.step_energy = 0.0;
		self.step_samples = 0;
		self.window_energies = [0.0; STEPS_PER_WINDOW];
		self.window_energy = 0.0;
		self.window_steps = 0;
		self.gain_decibels = 0.0;
		self.gain = 1.0;
		self.gain_step = 0.0;
	}

	fn latency_samples(&self) -> usize {
		0
	}
}
