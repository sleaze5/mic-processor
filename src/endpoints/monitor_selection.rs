use std::fmt;

use super::{Endpoint, EndpointDirection, EndpointId, find_endpoint};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MonitorBlocker {
	NoDefaultDevice,
	Unavailable,
	IsOutputDevice,
}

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
	find_endpoint(endpoints, monitor, EndpointDirection::Render)
		.map(|endpoint| endpoint.id.clone())
		.ok_or(MonitorBlocker::Unavailable)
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
