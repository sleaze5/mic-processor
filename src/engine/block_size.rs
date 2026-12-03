use serde::{Deserialize, Serialize};

use super::PROCESSING_SAMPLE_RATE;

/// The number of samples that the effect chain processes at once.
///
/// The block size is independent of the device buffers and of the frame size of
/// each effect, so its duration is not the latency of the route.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "usize", into = "usize")]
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

	pub fn duration_milliseconds(self) -> f64 {
		self.0 as f64 * 1000.0 / f64::from(PROCESSING_SAMPLE_RATE)
	}
}

/// 480 samples are 10 ms, the frame size of RNNoise.
impl Default for BlockSize {
	fn default() -> Self {
		Self(480)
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

impl From<BlockSize> for usize {
	fn from(block_size: BlockSize) -> Self {
		block_size.0
	}
}
