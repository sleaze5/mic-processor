//! The loudness of the processed output, as ITU-R BS.1770 and EBU R 128 measure
//! it: momentary over 400 ms and short-term over 3 s, updated every 100 ms.

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use crate::dsp::loudness::{KWeighting, loudness_of};

use super::PROCESSING_SAMPLE_RATE;

const STEP_SAMPLES: usize = PROCESSING_SAMPLE_RATE as usize / 10;
const MOMENTARY_STEPS: usize = 4;
const SHORT_TERM_STEPS: usize = 30;

/// The newest loudness of the processed output, in LUFS.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Loudness {
	pub momentary: f32,
	pub short_term: f32,
}

/// The loudness that the capture thread publishes for the UI. Each `f32` is
/// stored as its bits.
pub(crate) struct PublishedLoudness {
	momentary_bits: AtomicU32,
	short_term_bits: AtomicU32,
}

impl Default for PublishedLoudness {
	fn default() -> Self {
		Self {
			momentary_bits: AtomicU32::new(f32::NAN.to_bits()),
			short_term_bits: AtomicU32::new(f32::NAN.to_bits()),
		}
	}
}

impl PublishedLoudness {
	/// The newest loudness, or `None` before the first 100 ms of audio.
	pub fn read(&self) -> Option<Loudness> {
		let loudness = Loudness {
			momentary: f32::from_bits(self.momentary_bits.load(Relaxed)),
			short_term: f32::from_bits(self.short_term_bits.load(Relaxed)),
		};
		(!loudness.momentary.is_nan()).then_some(loudness)
	}

	fn store(&self, loudness: Loudness) {
		self.momentary_bits.store(loudness.momentary.to_bits(), Relaxed);
		self.short_term_bits.store(loudness.short_term.to_bits(), Relaxed);
	}
}

/// Measures the loudness on the capture thread. The time before the start of
/// the route counts as silence.
pub(crate) struct LoudnessMeter {
	weighting: KWeighting,
	step_energy: f64,
	step_samples: usize,
	/// The weighted energy of each of the last steps, in a ring.
	step_energies: [f64; SHORT_TERM_STEPS],
	/// Where the next step goes, which is also the oldest step.
	position: usize,
}

impl LoudnessMeter {
	pub fn new() -> Self {
		Self {
			weighting: KWeighting::default(),
			step_energy: 0.0,
			step_samples: 0,
			step_energies: [0.0; SHORT_TERM_STEPS],
			position: 0,
		}
	}

	pub fn record(&mut self, block: &[f32], published: &PublishedLoudness) {
		for &sample in block {
			self.step_energy += self.weighting.next_square(sample);
			self.step_samples += 1;
			if self.step_samples == STEP_SAMPLES {
				self.finish_step(published);
			}
		}
	}

	fn finish_step(&mut self, published: &PublishedLoudness) {
		self.step_energies[self.position] = self.step_energy;
		self.position = (self.position + 1) % SHORT_TERM_STEPS;
		self.step_energy = 0.0;
		self.step_samples = 0;
		// Summing the steps again avoids the rounding drift of a running sum.
		let newest_first = (1..=SHORT_TERM_STEPS).map(|age| {
			self.step_energies
				[(self.position + SHORT_TERM_STEPS - age) % SHORT_TERM_STEPS]
		});
		let mut short_term_energy = 0.0;
		let mut momentary_energy = 0.0;
		for (age, energy) in newest_first.enumerate() {
			short_term_energy += energy;
			if age < MOMENTARY_STEPS {
				momentary_energy += energy;
			}
		}
		published.store(Loudness {
			momentary: loudness_of(momentary_energy / samples_in(MOMENTARY_STEPS)),
			short_term: loudness_of(short_term_energy / samples_in(SHORT_TERM_STEPS)),
		});
	}
}

#[expect(clippy::cast_precision_loss, reason = "A window is a small integer.")]
fn samples_in(steps: usize) -> f64 {
	(steps * STEP_SAMPLES) as f64
}
