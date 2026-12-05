use serde::{Deserialize, Deserializer, Serialize};

use super::PROCESSING_SAMPLE_RATE;
use crate::dsp::noise_suppression;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(into = "usize")]
pub struct BlockSize(usize);

impl BlockSize {
	pub const OPTIONS: [Self; 9] = [
		Self(64),
		Self(128),
		Self(256),
		Self(480),
		Self(512),
		Self(960),
		Self(1024),
		Self(2048),
		Self::LARGEST,
	];
	pub const LARGEST: Self = Self(4096);

	pub const fn sample_count(self) -> usize {
		self.0
	}

	pub fn nearest(samples: f64) -> Self {
		Self::OPTIONS
			.into_iter()
			.min_by(|a, b| {
				let distance = |option: Self| (option.0 as f64 - samples).abs();
				distance(*a).total_cmp(&distance(*b))
			})
			.unwrap_or_default()
	}

	pub fn duration_milliseconds(self) -> f64 {
		self.0 as f64 * 1000.0 / f64::from(PROCESSING_SAMPLE_RATE)
	}
}

impl Default for BlockSize {
	fn default() -> Self {
		Self(noise_suppression::FRAME_SAMPLES)
	}
}

impl TryFrom<usize> for BlockSize {
	type Error = String;

	fn try_from(samples: usize) -> Result<Self, Self::Error> {
		Self::OPTIONS
			.into_iter()
			.find(|option| option.0 == samples)
			.ok_or_else(|| format!("{samples} samples is not a block size option"))
	}
}

impl<'de> Deserialize<'de> for BlockSize {
	fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
		f64::deserialize(deserializer).map(Self::nearest)
	}
}

impl From<BlockSize> for usize {
	fn from(block_size: BlockSize) -> Self {
		block_size.0
	}
}
