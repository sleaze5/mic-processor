//! Second-order filters from the Audio EQ Cookbook by Robert Bristow-Johnson. Its
//! bilinear transform warps the frequency, so that the center stays exact.

use std::f64::consts::{LN_2, PI};

use super::SAMPLE_RATE;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FilterShape {
	Peaking,
	LowShelf,
	HighShelf,
	HighPass,
	LowPass,
	Notch,
	BandPass,
}

/// The coefficients of one filter, with `a0` as 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Coefficients {
	b0: f64,
	b1: f64,
	b2: f64,
	a1: f64,
	a2: f64,
}

impl Coefficients {
	pub const IDENTITY: Self = Self { b0: 1.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0 };

	/// Coefficients that a standard gives, as `[b0, b1, b2]` and `[a1, a2]`.
	pub const fn from_values([b0, b1, b2]: [f64; 3], [a1, a2]: [f64; 2]) -> Self {
		Self { b0, b1, b2, a1, a2 }
	}

	pub fn new(shape: FilterShape, frequency: f32, gain_decibels: f32, q: f32) -> Self {
		let angle = angle_of(frequency);
		let (sine, cosine) = angle.sin_cos();
		let alpha = sine / (2.0 * f64::from(q));
		let amplitude = 10_f64.powf(f64::from(gain_decibels) / 40.0);
		let (b, a) = match shape {
			FilterShape::Peaking => (
				[1.0 + alpha * amplitude, -2.0 * cosine, 1.0 - alpha * amplitude],
				[1.0 + alpha / amplitude, -2.0 * cosine, 1.0 - alpha / amplitude],
			),
			FilterShape::LowShelf => shelf(amplitude, cosine, alpha, 1.0),
			FilterShape::HighShelf => shelf(amplitude, cosine, alpha, -1.0),
			FilterShape::HighPass => {
				let edge = f64::midpoint(1.0, cosine);
				([edge, -2.0 * edge, edge], pass_poles(cosine, alpha))
			},
			FilterShape::LowPass => {
				let edge = f64::midpoint(1.0, -cosine);
				([edge, 2.0 * edge, edge], pass_poles(cosine, alpha))
			},
			FilterShape::Notch => {
				([1.0, -2.0 * cosine, 1.0], pass_poles(cosine, alpha))
			},
			FilterShape::BandPass => ([alpha, 0.0, -alpha], pass_poles(cosine, alpha)),
		};
		Self {
			b0: b[0] / a[0],
			b1: b[1] / a[0],
			b2: b[2] / a[0],
			a1: a[1] / a[0],
			a2: a[2] / a[0],
		}
	}

	/// The gain of the filter at a frequency, as a linear magnitude.
	pub fn magnitude_at(&self, frequency: f32) -> f64 {
		let (sine, cosine) = angle_of(frequency).sin_cos();
		let (double_sine, double_cosine) = (2.0 * angle_of(frequency)).sin_cos();
		let magnitude = |c0: f64, c1: f64, c2: f64| {
			(c0 + c1 * cosine + c2 * double_cosine).hypot(c1 * sine + c2 * double_sine)
		};
		magnitude(self.b0, self.b1, self.b2) / magnitude(1.0, self.a1, self.a2)
	}
}

/// `direction` is 1 for a low shelf and -1 for a high shelf.
fn shelf(
	amplitude: f64,
	cosine: f64,
	alpha: f64,
	direction: f64,
) -> ([f64; 3], [f64; 3]) {
	let (sum, difference) = (amplitude + 1.0, amplitude - 1.0);
	let root = 2.0 * amplitude.sqrt() * alpha;
	let turn = direction * cosine;
	(
		[
			amplitude * (sum - difference * turn + root),
			2.0 * amplitude * direction * (difference - sum * turn),
			amplitude * (sum - difference * turn - root),
		],
		[
			sum + difference * turn + root,
			-2.0 * direction * (difference + sum * turn),
			sum + difference * turn - root,
		],
	)
}

fn pass_poles(cosine: f64, alpha: f64) -> [f64; 3] {
	[1.0 + alpha, -2.0 * cosine, 1.0 - alpha]
}

fn angle_of(frequency: f32) -> f64 {
	2.0 * PI * f64::from(frequency) / f64::from(SAMPLE_RATE)
}

/// The memory of one filter, in the transposed direct form 2.
#[derive(Clone, Copy, Default)]
pub(super) struct Biquad {
	first: f64,
	second: f64,
}

/// The memory of a filter below this size is about 240 dB below full scale.
const SILENT_MEMORY: f64 = 1e-12;

impl Biquad {
	/// Clears a memory that is too small to hear, and returns whether the memory
	/// is clear.
	pub fn clear_if_silent(&mut self) -> bool {
		let is_silent =
			self.first.abs() < SILENT_MEMORY && self.second.abs() < SILENT_MEMORY;
		if is_silent {
			*self = Self::default();
		}
		is_silent
	}

	pub fn next(&mut self, sample: f64, coefficients: &Coefficients) -> f64 {
		let output = coefficients.b0 * sample + self.first;
		self.first = coefficients.b1 * sample - coefficients.a1 * output + self.second;
		self.second = coefficients.b2 * sample - coefficients.a2 * output;
		output
	}
}

/// The quality factor of a bandwidth in octaves at a frequency. The warping of the
/// frequency is part of the conversion, so both describe the same response.
#[expect(clippy::cast_possible_truncation, reason = "A quality factor fits in f32.")]
pub fn octaves_to_q(octaves: f32, frequency: f32) -> f32 {
	let angle = angle_of(frequency);
	let half_width = LN_2 / 2.0 * f64::from(octaves) * angle / angle.sin();
	(1.0 / (2.0 * half_width.sinh())) as f32
}

#[expect(clippy::cast_possible_truncation, reason = "A bandwidth fits in f32.")]
pub fn q_to_octaves(q: f32, frequency: f32) -> f32 {
	let angle = angle_of(frequency);
	let half_width = (1.0 / (2.0 * f64::from(q))).asinh();
	(half_width * 2.0 / LN_2 * angle.sin() / angle) as f32
}
