use serde::{Deserialize, Serialize};

use crate::dsp::decibels_to_gain;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "f32", into = "f32")]
pub struct MonitorVolume(f32);

impl MonitorVolume {
	pub const LOWEST_DECIBELS: f32 = -60.0;
	pub const HIGHEST_DECIBELS: f32 = 0.0;

	pub fn nearest(decibels: f32) -> Self {
		if decibels.is_nan() {
			return Self::default();
		}
		Self(decibels.clamp(Self::LOWEST_DECIBELS, Self::HIGHEST_DECIBELS))
	}

	pub const fn decibels(self) -> f32 {
		self.0
	}

	pub fn gain(self) -> f32 {
		decibels_to_gain(self.0)
	}
}

impl From<f32> for MonitorVolume {
	fn from(decibels: f32) -> Self {
		Self::nearest(decibels)
	}
}

impl From<MonitorVolume> for f32 {
	fn from(volume: MonitorVolume) -> Self {
		volume.0
	}
}
