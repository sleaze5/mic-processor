use std::sync::{Arc, LazyLock};

use super::biquad::{Biquad, Coefficients, FilterShape};
use super::dynamics::{ReductionGain, decay, follow};
use super::smoothing::SmoothedValue;
use super::{
	Effect, EffectMeters, Parameter, ParameterValues, Preset, Unit, decibels_to_gain,
};

pub(super) static PARAMETERS: LazyLock<Vec<Parameter>> = LazyLock::new(|| {
	vec![
		Parameter::number("threshold_db", "Threshold", Unit::Decibels, (-30.0, 0.0), -12.0)
			.in_group("Curve")
			.described("How close the sound above the frequency may come to the level of the whole signal before the de-esser acts. A vowel is usually 20 to 30 dB below, and an \"s\" 0 to 10 dB below. Each dB above the threshold is lowered by 1 dB, up to Range. A lower threshold catches softer sibilance."),
		Parameter::number("range_db", "Range", Unit::Decibels, (0.0, 24.0), 8.0)
			.in_group("Curve")
			.described("The most that the de-esser lowers the sibilance. Above 10 dB, an \"s\" can start to sound like a lisp."),
		Parameter::choice(
			"mode",
			"Mode",
			&["Split band", "Wideband"],
			&["split_band", "wideband"],
			0,
		)
			.in_group("Curve")
			.described("What the de-esser lowers.")
			.describing_options(&[
				"Lowers only the sound above the frequency, with a high shelf, so that the voice keeps its body. The cut is half of the reduction at the frequency and full above it.",
				"Lowers the whole signal during sibilance, like a compressor that only hears the sibilance. It sounds more natural on dull voices but dips the whole voice.",
			]),
		Parameter::number("release_ms", "Release", Unit::Milliseconds, (10.0, 500.0), 60.0)
			.logarithmic()
			.with_decimals(0)
			.in_group("Timing")
			.described("How fast the reduction returns after the sibilance. After this time, 63% of the reduction is gone. The detector averages 5 ms and the reduction starts within 0.5 ms of it, so the de-esser adds no latency."),
		Parameter::number("frequency_hz", "Frequency", Unit::Hertz, (2000.0, 16_000.0), 6000.0)
			.logarithmic()
			.with_decimals(0)
			.in_group("Detection")
			.described("The detector hears the sound above this frequency through a high pass of 12 dB per octave, and the split band lowers the sound above it. Sibilance of most voices lies between 4 and 10 kHz. Look for it in the spectrum of the dock."),
	]
});

const THRESHOLD: usize = 0;
const RANGE: usize = 1;
const MODE: usize = 2;
const RELEASE: usize = 3;
const FREQUENCY: usize = 4;
const WIDEBAND: usize = 1;

pub(super) const PRESETS: &[Preset] = &[
	Preset {
		name: "Gentle",
		description: "Softens only the sharpest sibilance.",
		values: &[("threshold_db", -9.0), ("range_db", 4.0)],
	},
	Preset {
		name: "Voice",
		description: "Lowers sibilance by up to 8 dB above 6 kHz.",
		values: &[],
	},
	Preset {
		name: "Strong",
		description: "Tames a harsh microphone or a voice with strong sibilance.",
		values: &[("threshold_db", -16.0), ("range_db", 12.0)],
	},
	Preset {
		name: "Low voice",
		description: "Sibilance of a deep voice starts lower.",
		values: &[("frequency_hz", 4500.0)],
	},
];

const ATTACK_MILLISECONDS: f32 = 0.5;
// A power average, because a peak detector reads high frequencies low.
const AVERAGE_MILLISECONDS: f32 = 5.0;
const BUTTERWORTH_Q: f32 = std::f32::consts::FRAC_1_SQRT_2;
const SHELF_UPDATE_INTERVAL_SAMPLES: usize = 16;
// -120 dBFS.
const SILENT_POWER: f32 = 1e-12;

pub(super) struct DeEsser {
	values: Arc<ParameterValues>,
	meters: Arc<EffectMeters>,
	detector_high_pass: Biquad,
	detector_coefficients: Coefficients,
	detector_frequency: f32,
	full_power: f32,
	high_power: f32,
	reduction_decibels: f32,
	shelf: Biquad,
	shelf_coefficients: Coefficients,
	shelf_reduction_decibels: f32,
	wideband_gain: ReductionGain,
	wideband_share: SmoothedValue,
	update_position: usize,
}

impl DeEsser {
	pub fn new(values: Arc<ParameterValues>, meters: Arc<EffectMeters>) -> Self {
		let frequency = values.get(FREQUENCY);
		Self {
			detector_high_pass: Biquad::default(),
			detector_coefficients: high_pass(frequency),
			detector_frequency: frequency,
			full_power: 0.0,
			high_power: 0.0,
			reduction_decibels: 0.0,
			shelf: Biquad::default(),
			shelf_coefficients: Coefficients::IDENTITY,
			shelf_reduction_decibels: 0.0,
			wideband_gain: ReductionGain::default(),
			wideband_share: SmoothedValue::new(wideband_share(&values)),
			update_position: 0,
			values,
			meters,
		}
	}

	#[expect(
		clippy::float_cmp,
		reason = "Only a bitwise equal reduction can keep its coefficients."
	)]
	fn update_shelf(&mut self, frequency: f32) {
		if self.reduction_decibels == self.shelf_reduction_decibels {
			return;
		}
		self.shelf_reduction_decibels = self.reduction_decibels;
		self.shelf_coefficients = if self.reduction_decibels == 0.0 {
			self.shelf = Biquad::default();
			Coefficients::IDENTITY
		} else {
			Coefficients::new(
				FilterShape::HighShelf,
				frequency,
				-self.reduction_decibels,
				BUTTERWORTH_Q,
			)
		};
	}
}

fn high_pass(frequency: f32) -> Coefficients {
	Coefficients::new(FilterShape::HighPass, frequency, 0.0, BUTTERWORTH_Q)
}

fn wideband_share(values: &ParameterValues) -> f32 {
	f32::from(values.choice(MODE) == WIDEBAND)
}

impl Effect for DeEsser {
	fn prepare(&mut self, _: usize) {}

	#[expect(
		clippy::float_cmp,
		reason = "Only a changed frequency needs new coefficients."
	)]
	fn process(&mut self, block: &mut [f32]) {
		let values = Arc::clone(&self.values);
		let frequency = values.get(FREQUENCY);
		if frequency != self.detector_frequency {
			self.detector_frequency = frequency;
			self.detector_coefficients = high_pass(frequency);
			// NaN forces the next shelf update.
			self.shelf_reduction_decibels = f32::NAN;
		}
		let threshold_power = decibels_to_gain(2.0 * values.get(THRESHOLD));
		let average_share = 1.0 - decay(AVERAGE_MILLISECONDS);
		let range = values.get(RANGE);
		let attack_factor = decay(ATTACK_MILLISECONDS);
		let release_factor = decay(values.get(RELEASE));
		self.wideband_share.set_target(wideband_share(&values));
		let mut largest_reduction_decibels = 0.0_f32;
		for sample in block {
			let input = *sample;
			#[expect(
				clippy::cast_possible_truncation,
				reason = "A sample fits in f32."
			)]
			let high = self
				.detector_high_pass
				.next(f64::from(input), &self.detector_coefficients) as f32;
			self.full_power += (input * input - self.full_power) * average_share;
			self.high_power += (high * high - self.high_power) * average_share;
			let limit = self.full_power * threshold_power;
			let target = if self.full_power < SILENT_POWER || self.high_power <= limit {
				0.0
			} else {
				(10.0 * (self.high_power / limit).log10()).min(range)
			};
			self.reduction_decibels =
				follow(self.reduction_decibels, target, attack_factor, release_factor);
			largest_reduction_decibels =
				largest_reduction_decibels.max(self.reduction_decibels);

			if self.update_position == 0 {
				self.update_shelf(frequency);
			}
			self.update_position =
				(self.update_position + 1) % SHELF_UPDATE_INTERVAL_SAMPLES;
			let share = self.wideband_share.next();
			let split = if share < 1.0 {
				#[expect(
					clippy::cast_possible_truncation,
					reason = "A sample fits in f32."
				)]
				let shelved = self.shelf.next(f64::from(input), &self.shelf_coefficients) as f32;
				shelved
			} else {
				input
			};
			let wideband = if share > 0.0 {
				input * self.wideband_gain.of(self.reduction_decibels)
			} else {
				input
			};
			*sample = split + (wideband - split) * share;
		}
		self.meters.record_gain_reduction(largest_reduction_decibels);
	}

	fn reset(&mut self) {
		self.detector_high_pass = Biquad::default();
		self.full_power = 0.0;
		self.high_power = 0.0;
		self.reduction_decibels = 0.0;
		self.shelf = Biquad::default();
		self.shelf_coefficients = Coefficients::IDENTITY;
		self.shelf_reduction_decibels = 0.0;
		self.wideband_share.finish();
		self.update_position = 0;
	}

	fn latency_samples(&self) -> usize {
		0
	}
}
