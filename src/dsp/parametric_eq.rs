use std::f64::consts::PI;
use std::sync::{Arc, LazyLock};

use super::biquad::{Biquad, Coefficients, FilterShape, octaves_to_q};
use super::smoothing::SmoothedValue;
use super::{Effect, Parameter, ParameterValues, Preset, Unit, decibels_to_gain};

pub const MAX_BANDS: usize = 16;
const BAND_TYPES: &[&str] = &[
	"Peaking",
	"Low shelf",
	"High shelf",
	"High pass",
	"Low pass",
	"Notch",
	"Band-pass",
];
/// What each type does, in the order of `BAND_TYPES`.
const BAND_TYPE_DESCRIPTIONS: &[&str] = &[
	"Raises or lowers a bell-shaped range around the frequency by Gain.",
	"Raises or lowers everything below the frequency by Gain, and half of Gain at the frequency.",
	"Raises or lowers everything above the frequency by Gain, and half of Gain at the frequency.",
	"Removes everything below the frequency, such as rumble. With the default Q, it is 3 dB lower at the frequency.",
	"Removes everything above the frequency, such as hiss. With the default Q, it is 3 dB lower at the frequency.",
	"Removes a narrow range at the frequency, such as hum at 50 or 60 Hz.",
	"Keeps only a range around the frequency, and removes the rest.",
];
pub const PEAKING: usize = 0;
/// The index of the octaves in the choice of the bandwidth unit.
pub const OCTAVES: usize = 1;
const SLOPES: &[&str] = &["12 dB", "24 dB", "36 dB", "48 dB"];
const MAX_STAGES: usize = 4;
/// The quality factor of a Butterworth filter of the second order.
const BUTTERWORTH_Q: f32 = std::f32::consts::FRAC_1_SQRT_2;
/// Coefficients follow their parameters in steps of 32 samples.
const UPDATE_SAMPLES: usize = 32;
/// A parameter moves 63% of the way to its target in 10 ms.
const SMOOTHING_PER_UPDATE: f32 = 0.0645;

/// The parameters of one band, in the order of their values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BandParameter {
	/// The band is in the list of the user.
	IsUsed,
	IsOn,
	Type,
	Frequency,
	Gain,
	BandwidthUnit,
	Q,
	Octaves,
	Slope,
}

const PARAMETERS_PER_BAND: usize = 9;
pub const OUTPUT_GAIN: usize = MAX_BANDS * PARAMETERS_PER_BAND;

/// The place of a parameter of a band in the values of the effect.
pub const fn band_parameter(band: usize, parameter: BandParameter) -> usize {
	band * PARAMETERS_PER_BAND + parameter as usize
}

/// The type and frequency of the bands that a new effect starts with.
const DEFAULT_BANDS: [(usize, f32); 4] =
	[(1, 100.0), (PEAKING, 300.0), (PEAKING, 2500.0), (2, 8000.0)];

pub(super) const PRESETS: &[Preset] = &[
	Preset { name: "Flat", description: "Every band at 0 dB.", values: &[] },
	Preset {
		name: "Rumble cut",
		description: "Removes rumble and handling noise below 80 Hz.",
		values: &[
			("band_1_type", 3.0),
			("band_1_frequency", 80.0),
			("band_1_slope", 1.0),
		],
	},
	Preset {
		name: "Voice clarity",
		description: "Removes rumble, lowers boxy sound at 300 Hz, and adds presence.",
		values: &[
			("band_1_type", 3.0),
			("band_1_frequency", 80.0),
			("band_1_slope", 1.0),
			("band_2_gain", -3.0),
			("band_2_q", 1.0),
			("band_3_frequency", 3000.0),
			("band_3_gain", 3.0),
			("band_3_q", 1.0),
			("band_4_frequency", 10_000.0),
			("band_4_gain", 2.0),
		],
	},
	Preset {
		name: "Warm",
		description: "Adds body below 150 Hz and softens harsh highs.",
		values: &[
			("band_1_frequency", 150.0),
			("band_1_gain", 3.0),
			("band_3_frequency", 3000.0),
			("band_3_gain", -1.5),
			("band_3_q", 1.0),
			("band_4_gain", -3.0),
		],
	},
	Preset {
		name: "Broadcast",
		description: "A full and forward voice, without rumble.",
		values: &[
			("band_1_type", 3.0),
			("band_1_frequency", 90.0),
			("band_1_slope", 1.0),
			("band_2_frequency", 200.0),
			("band_2_gain", 2.0),
			("band_2_q", 0.9),
			("band_3_frequency", 4000.0),
			("band_3_gain", 3.0),
			("band_3_q", 1.2),
			("band_4_frequency", 10_000.0),
			("band_4_gain", 1.5),
		],
	},
];

pub(super) static PARAMETERS: LazyLock<Vec<Parameter>> = LazyLock::new(|| {
	let mut parameters: Vec<Parameter> =
		(0..MAX_BANDS).flat_map(band_parameters).collect();
	parameters.push(Parameter::number(
		"output_gain",
		"Output gain",
		Unit::Decibels,
		(-30.0, 30.0),
		0.0,
	)
	.described("Raises or lowers the whole output of the equalizer, such as to make up for its boosts or cuts."));
	parameters
});

fn band_parameters(band: usize) -> [Parameter; PARAMETERS_PER_BAND] {
	let key = |name: &str| format!("band_{}_{name}", band + 1);
	let (band_type, frequency) =
		DEFAULT_BANDS.get(band).copied().unwrap_or((PEAKING, 1000.0));
	[
		Parameter::switch(key("is_used"), "Band", band < DEFAULT_BANDS.len())
			.described("Adds the band to the equalizer. An unused band costs no processing."),
		Parameter::switch(key("is_on"), "On", true).described(
			"Turns the band off without losing its values. A band that is off costs no processing.",
		),
		Parameter::choice(key("type"), "Type", BAND_TYPES, band_type)
			.described("The shape of the band.")
			.describing_options(BAND_TYPE_DESCRIPTIONS),
		Parameter::number(
			key("frequency"),
			"Frequency",
			Unit::Hertz,
			(20.0, 20_000.0),
			frequency,
		)
		.logarithmic()
		.with_decimals(0)
		.described(
			"The center of a peaking, notch, or band-pass band, the middle of a shelf, or the corner of a pass filter.",
		),
		Parameter::number(key("gain"), "Gain", Unit::Decibels, (-30.0, 30.0), 0.0)
			.described(
				"Peaking and shelves only. How much the band raises or lowers its range. A band at 0 dB costs no processing.",
			),
		Parameter::choice(key("bandwidth_unit"), "Bandwidth in", &["Q", "Octaves"], 0)
			.described("Whether the width is set as Q or in octaves. A change keeps the response."),
		Parameter::number(key("q"), "Q", Unit::None, (0.1, 40.0), BUTTERWORTH_Q)
			.logarithmic()
			.with_decimals(3)
			.described(
				"The width as a quality factor. A higher value makes the band narrower: Q 1.414 spans about 1 octave, and Q 4.3 about 1/3 octave. For a pass filter, 0.707 is flat, and a higher value adds a resonant peak at the frequency.",
			),
		Parameter::number(key("octaves"), "Bandwidth", Unit::Octaves, (0.03, 8.0), 1.9)
			.logarithmic()
			.with_decimals(3)
			.described("The width in octaves. 1 octave spans from 0.71 to 1.41 times the frequency. A higher value makes the band wider."),
		Parameter::choice(key("slope"), "Slope per octave", SLOPES, 0).described(
			"Pass filters only. How steeply the filter removes sound past the frequency, as a Butterworth filter: 12 dB is gentle, and 48 dB is steep.",
		),
	]
}

/// Whether the type has a gain. The others pass or remove a range.
pub fn has_gain(band_type: usize) -> bool {
	matches!(
		shape_of(band_type),
		FilterShape::Peaking | FilterShape::LowShelf | FilterShape::HighShelf
	)
}

pub fn has_slope(band_type: usize) -> bool {
	matches!(shape_of(band_type), FilterShape::HighPass | FilterShape::LowPass)
}

fn shape_of(band_type: usize) -> FilterShape {
	match band_type {
		1 => FilterShape::LowShelf,
		2 => FilterShape::HighShelf,
		3 => FilterShape::HighPass,
		4 => FilterShape::LowPass,
		5 => FilterShape::Notch,
		6 => FilterShape::BandPass,
		_ => FilterShape::Peaking,
	}
}

/// The response of the effect without the smoothing of its parameters, for the
/// graph. It calculates the coefficients once for every frequency.
pub struct Response {
	stages: Vec<Coefficients>,
	output_gain_decibels: f32,
}

impl Response {
	/// The response of the whole effect.
	pub fn of_effect(values: &ParameterValues) -> Self {
		let bands = (0..MAX_BANDS)
			.filter(|band| is_active(values, *band))
			.map(|band| BandTarget::read(values, band));
		Self {
			stages: bands.flat_map(BandTarget::active_coefficients).collect(),
			output_gain_decibels: values.get(OUTPUT_GAIN),
		}
	}

	/// The response of one band, also while it is off.
	pub fn of_band(values: &ParameterValues, band: usize) -> Self {
		Self {
			stages: BandTarget::read(values, band).active_coefficients().collect(),
			output_gain_decibels: 0.0,
		}
	}

	pub fn decibels_at(&self, frequency: f32) -> f32 {
		let magnitude: f64 =
			self.stages.iter().map(|stage| stage.magnitude_at(frequency)).product();
		to_decibels(magnitude) + self.output_gain_decibels
	}
}

#[expect(clippy::cast_possible_truncation, reason = "A level in dB fits in f32.")]
fn to_decibels(magnitude: f64) -> f32 {
	(20.0 * magnitude.max(1e-9).log10()) as f32
}

/// What makes a filter another filter, so that it must start again.
#[derive(Clone, Copy, PartialEq, Eq)]
struct FilterKind {
	shape: FilterShape,
	stage_count: usize,
}

/// The values that a band moves toward.
#[derive(Clone, Copy, PartialEq)]
struct BandTarget {
	kind: FilterKind,
	frequency: f32,
	gain_decibels: f32,
	q: f32,
}

impl BandTarget {
	fn read(values: &ParameterValues, band: usize) -> Self {
		let get = |parameter| values.get(band_parameter(band, parameter));
		let choice = |parameter| values.choice(band_parameter(band, parameter));
		let band_type = choice(BandParameter::Type);
		let frequency = get(BandParameter::Frequency);
		let q = if choice(BandParameter::BandwidthUnit) == OCTAVES {
			octaves_to_q(get(BandParameter::Octaves), frequency)
		} else {
			get(BandParameter::Q)
		};
		let stage_count =
			if has_slope(band_type) { choice(BandParameter::Slope) + 1 } else { 1 };
		Self {
			kind: FilterKind { shape: shape_of(band_type), stage_count },
			frequency,
			gain_decibels: get(BandParameter::Gain),
			q,
		}
	}

	/// The coefficients of each stage. A steeper slope is a Butterworth filter of a
	/// higher order, and Q lifts or lowers its resonant stage.
	fn coefficients(&self) -> [Coefficients; MAX_STAGES] {
		let mut stages = [Coefficients::IDENTITY; MAX_STAGES];
		let FilterKind { shape, stage_count } = self.kind;
		for (index, stage) in stages.iter_mut().take(stage_count).enumerate() {
			let q = if stage_count == 1 {
				self.q
			} else {
				let resonance = if index == 0 { self.q / BUTTERWORTH_Q } else { 1.0 };
				butterworth_q(index, stage_count) * resonance
			};
			*stage = Coefficients::new(shape, self.frequency, self.gain_decibels, q);
		}
		stages
	}

	fn active_coefficients(self) -> impl Iterator<Item = Coefficients> {
		self.coefficients().into_iter().take(self.kind.stage_count)
	}

	/// Whether the band passes every sample unchanged: a type with a gain at 0 dB.
	/// Its coefficients then have equal numerators and denominators, so its memory
	/// stays clear.
	fn is_identity(&self) -> bool {
		let FilterKind { shape, .. } = self.kind;
		matches!(
			shape,
			FilterShape::Peaking | FilterShape::LowShelf | FilterShape::HighShelf
		) && self.gain_decibels == 0.0
	}

	/// Moves toward the target. Returns whether anything changed.
	fn follow(&mut self, target: &Self) -> bool {
		if self == target {
			return false;
		}
		let step = |current: f32, goal: f32| {
			let next = current + (goal - current) * SMOOTHING_PER_UPDATE;
			if (goal - next).abs() < goal.abs() * 1e-4 + 1e-4 { goal } else { next }
		};
		self.frequency = step(self.frequency.ln(), target.frequency.ln()).exp();
		if (self.frequency - target.frequency).abs() < target.frequency * 1e-3 {
			self.frequency = target.frequency;
		}
		self.gain_decibels = step(self.gain_decibels, target.gain_decibels);
		self.q = step(self.q, target.q);
		true
	}
}

/// The quality factor of one stage of a Butterworth filter. The first stage is the
/// most resonant one.
#[expect(clippy::cast_possible_truncation, reason = "A quality factor fits in f32.")]
fn butterworth_q(index: usize, stage_count: usize) -> f32 {
	let angle = PI * (2 * index + 1) as f64 / (4 * stage_count) as f64;
	(1.0 / (2.0 * angle.sin())) as f32
}

struct Band {
	target: BandTarget,
	current: BandTarget,
	coefficients: [Coefficients; MAX_STAGES],
	stages: [Biquad; MAX_STAGES],
	is_active: bool,
	/// The share of the filtered signal. It fades out before the filter becomes
	/// another one.
	share: SmoothedValue,
}

impl Band {
	fn new(values: &ParameterValues, band: usize) -> Self {
		let target = BandTarget::read(values, band);
		let is_active = is_active(values, band);
		Self {
			target,
			current: target,
			coefficients: target.coefficients(),
			stages: [Biquad::default(); MAX_STAGES],
			is_active,
			share: SmoothedValue::new(f32::from(is_active)),
		}
	}

	fn update(&mut self, values: &ParameterValues, band: usize) {
		self.target = BandTarget::read(values, band);
		self.is_active = is_active(values, band);
		let is_same_filter = self.current.kind == self.target.kind;
		self.share.set_target(f32::from(self.is_active && is_same_filter));
	}

	fn process(&mut self, block: &mut [f32]) {
		if self.share.is_settled_at(0.0) {
			if !self.is_active {
				self.restart();
				return;
			}
			if self.current.kind != self.target.kind {
				self.restart();
				self.share.set_target(1.0);
			}
		}
		for piece in block.chunks_mut(UPDATE_SAMPLES) {
			let mut goal = self.target;
			goal.kind = self.current.kind;
			if self.current.follow(&goal) {
				self.coefficients = self.current.coefficients();
			}
			let stage_count = self.current.kind.stage_count;
			if self.share.is_settled_at(1.0)
				&& self.current.is_identity()
				&& self.stages[..stage_count].iter_mut().all(Biquad::clear_if_silent)
			{
				continue;
			}
			for sample in piece {
				let mut filtered = f64::from(*sample);
				for (stage, coefficients) in
					self.stages.iter_mut().zip(&self.coefficients).take(stage_count)
				{
					filtered = stage.next(filtered, coefficients);
				}
				#[expect(
					clippy::cast_possible_truncation,
					reason = "A sample fits in f32."
				)]
				let filtered = filtered as f32;
				*sample += (filtered - *sample) * self.share.next();
			}
		}
	}

	/// Starts the filter again at its target. The coefficients always belong to
	/// the current values, so they change only with them.
	fn restart(&mut self) {
		if self.current != self.target {
			self.current = self.target;
			self.coefficients = self.current.coefficients();
		}
		self.stages = [Biquad::default(); MAX_STAGES];
	}
}

fn is_active(values: &ParameterValues, band: usize) -> bool {
	values.is_on(band_parameter(band, BandParameter::IsUsed))
		&& values.is_on(band_parameter(band, BandParameter::IsOn))
}

pub(super) struct ParametricEq {
	values: Arc<ParameterValues>,
	bands: Vec<Band>,
	output_gain: SmoothedValue,
}

impl ParametricEq {
	pub fn new(values: Arc<ParameterValues>) -> Self {
		let output_gain = SmoothedValue::new(decibels_to_gain(values.get(OUTPUT_GAIN)));
		Self {
			bands: (0..MAX_BANDS).map(|band| Band::new(&values, band)).collect(),
			output_gain,
			values,
		}
	}
}

impl Effect for ParametricEq {
	fn prepare(&mut self, _: usize) {}

	fn process(&mut self, block: &mut [f32]) {
		for (index, band) in self.bands.iter_mut().enumerate() {
			band.update(&self.values, index);
			band.process(block);
		}
		self.output_gain.set_target(decibels_to_gain(self.values.get(OUTPUT_GAIN)));
		for sample in block {
			*sample *= self.output_gain.next();
		}
	}

	fn reset(&mut self) {
		for band in &mut self.bands {
			band.restart();
			band.share.finish();
		}
		self.output_gain.finish();
	}

	fn latency_samples(&self) -> usize {
		0
	}
}
