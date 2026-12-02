use std::fmt;

use super::{Endpoint, EndpointDirection, EndpointId};

/// Why monitoring cannot play with the current endpoints and settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MonitorBlocker {
	/// Windows has no default playback device.
	NoDefaultDevice,
	Unavailable,
	/// The monitor device already plays the processed signal as the output device.
	IsOutputDevice,
}

/// Chooses the monitor device: the saved one, or the default playback device of
/// Windows. It never replaces a saved device that is unavailable.
pub fn select_monitor(
	saved_monitor: Option<&EndpointId>,
	default_playback: Option<&EndpointId>,
	output: &EndpointId,
	endpoints: &[Endpoint],
) -> Result<EndpointId, MonitorBlocker> {
	let monitor =
		saved_monitor.or(default_playback).ok_or(MonitorBlocker::NoDefaultDevice)?;
	if monitor == output {
		return Err(MonitorBlocker::IsOutputDevice);
	}
	let is_active = endpoints.iter().any(|endpoint| {
		endpoint.id == *monitor && endpoint.direction == EndpointDirection::Render
	});
	if is_active { Ok(monitor.clone()) } else { Err(MonitorBlocker::Unavailable) }
}

impl fmt::Display for MonitorBlocker {
	fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
		formatter.write_str(match self {
			Self::NoDefaultDevice => "Select a monitor device.",
			Self::Unavailable => "The monitor device is not connected.",
			Self::IsOutputDevice => {
				"The monitor device is the output device. Select another monitor device."
			},
		})
	}
}
