use std::fmt;

use super::cable::is_vb_audio_cable;
use super::{
	Cable, Endpoint, EndpointDirection, EndpointId, find_endpoint, find_vb_audio_cables,
};

/// The endpoints that one route uses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RouteSelection {
	pub input: EndpointId,
	pub cable: Cable,
}

/// Why no route can run with the current endpoints and settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RouteBlocker {
	/// No input device is saved, and the default microphone of Windows is no
	/// usable input.
	InputNotSelected,
	InputUnavailable,
	/// No cable is saved, and no VB-Audio cable is installed.
	CableNotSelected,
	OutputUnavailable,
	/// The input device is the virtual microphone of the cable, so the route
	/// would capture its own output.
	InputIsVirtualMicrophone,
}

/// Chooses the route from the saved endpoints. Without saved endpoints, it uses
/// the default microphone of Windows and the first VB-Audio cable. It never
/// replaces a saved endpoint that is unavailable.
pub fn select_route(
	saved_input: Option<&EndpointId>,
	saved_cable: Option<&Cable>,
	endpoints: &[Endpoint],
	default_capture: Option<&EndpointId>,
) -> Result<RouteSelection, RouteBlocker> {
	let cable = match saved_cable {
		Some(cable)
			if find_endpoint(endpoints, &cable.output, EndpointDirection::Render)
				.is_some() =>
		{
			cable.clone()
		},
		Some(_) => return Err(RouteBlocker::OutputUnavailable),
		None => find_vb_audio_cables(endpoints)
			.into_iter()
			.next()
			.ok_or(RouteBlocker::CableNotSelected)?,
	};
	let input = match saved_input {
		Some(input)
			if find_endpoint(endpoints, input, EndpointDirection::Capture)
				.is_some() =>
		{
			input.clone()
		},
		Some(_) => return Err(RouteBlocker::InputUnavailable),
		None => default_capture
			.filter(|default_capture| {
				is_usable_default_input(endpoints, default_capture)
			})
			.cloned()
			.ok_or(RouteBlocker::InputNotSelected)?,
	};
	if cable.virtual_microphone.as_ref() == Some(&input) {
		return Err(RouteBlocker::InputIsVirtualMicrophone);
	}
	Ok(RouteSelection { input, cable })
}

/// Users often make a virtual microphone their default microphone, so that apps
/// record the processed signal. Capturing it would be a feedback loop.
fn is_usable_default_input(endpoints: &[Endpoint], id: &EndpointId) -> bool {
	find_endpoint(endpoints, id, EndpointDirection::Capture)
		.is_some_and(|endpoint| !is_vb_audio_cable(endpoint))
}

impl fmt::Display for RouteBlocker {
	fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
		formatter.write_str(match self {
			Self::InputNotSelected => "Select an input device.",
			Self::InputUnavailable => "The input device is not connected.",
			Self::CableNotSelected => "Install VB-CABLE, or select an output device.",
			Self::OutputUnavailable => "The output device is not connected.",
			Self::InputIsVirtualMicrophone => {
				"The input device records the output device. Select another input device."
			},
		})
	}
}
