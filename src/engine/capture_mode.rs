use serde::{Deserialize, Serialize};

/// How the engine opens the input device.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaptureMode {
	/// Shares the device with other apps, with the Windows signal processing of
	/// the device.
	Shared,
	/// Shares the device with other apps, without the optional Windows signal
	/// processing. Falls back to Shared when the device does not support it.
	#[default]
	SharedRaw,
	/// Takes the device for this app alone. Never falls back.
	Exclusive,
}
