//! Loudness as ITU-R BS.1770 measures it: the mean square of K-weighted samples.

use super::biquad::{Biquad, Coefficients};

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

/// Weights mono samples at 48 kHz like the ear.
#[derive(Default)]
pub struct KWeighting {
	head_shelf: Biquad,
	ear_high_pass: Biquad,
}

impl KWeighting {
	/// The square of the next weighted sample.
	pub fn next_square(&mut self, sample: f32) -> f64 {
		let weighted = self
			.ear_high_pass
			.next(self.head_shelf.next(f64::from(sample), &HEAD_SHELF), &EAR_HIGH_PASS);
		weighted * weighted
	}
}

/// The loudness in LUFS of a mean square of K-weighted samples. A mono signal
/// has one channel of weight 1.
#[expect(clippy::cast_possible_truncation, reason = "A loudness fits in f32.")]
pub fn loudness_of(mean_square: f64) -> f32 {
	(-0.691 + 10.0 * mean_square.max(1e-12).log10()) as f32
}
