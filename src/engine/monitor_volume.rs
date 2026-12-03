use serde::{Deserialize, Serialize};

/// The gain of monitoring in dB. It changes only the monitor device, never the
/// output device.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "f32", into = "f32")]
pub struct MonitorVolume(f32);

impl MonitorVolume {
	pub const LOWEST_DECIBELS: f32 = -60.0;
	/// Monitoring never raises the processed output, so that it never clips more
	/// than the output.
	pub const HIGHEST_DECIBELS: f32 = 0.0;

	/// The volume nearest to `decibels`.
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
		10.0_f32.powf(self.0 / 20.0)
	}
}

impl TryFrom<f32> for MonitorVolume {
	type Error = String;

	fn try_from(decibels: f32) -> Result<Self, Self::Error> {
		if (Self::LOWEST_DECIBELS..=Self::HIGHEST_DECIBELS).contains(&decibels) {
			Ok(Self(decibels))
		} else {
			Err(format!("{decibels} dB is outside the monitoring volume"))
		}
	}
}

impl From<MonitorVolume> for f32 {
	fn from(volume: MonitorVolume) -> Self {
		volume.0
	}
}
