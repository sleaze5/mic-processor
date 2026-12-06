use std::fmt;

use super::cable::is_vb_audio_cable;
use super::{Endpoint, EndpointDirection, EndpointId, find_endpoint, find_vb_audio_cable};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RouteSelection {
	pub input: EndpointId,
	pub output: EndpointId,
	pub virtual_microphone: Option<EndpointId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RouteBlocker {
	InputNotSelected,
	InputUnavailable,
	OutputNotSelected,
	OutputUnavailable,
	InputIsVirtualMicrophone,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SavedRoute<'a> {
	pub input: Option<&'a EndpointId>,
	pub output: Option<&'a EndpointId>,
	pub virtual_microphone: Option<&'a EndpointId>,
}

/// Keeps each saved device, also when it is unavailable, and fills only a missing one:
/// the input from the default microphone, and the output and the virtual microphone
/// from VB-CABLE.
pub fn select_route(
	saved: SavedRoute<'_>,
	endpoints: &[Endpoint],
	default_capture: Option<&EndpointId>,
) -> Result<RouteSelection, RouteBlocker> {
	let cable = find_vb_audio_cable(endpoints);
	let output = match saved.output {
		Some(output)
			if find_endpoint(endpoints, output, EndpointDirection::Render)
				.is_some() =>
		{
			output.clone()
		},
		Some(_) => return Err(RouteBlocker::OutputUnavailable),
		None => cable
			.as_ref()
			.map(|cable| cable.output.clone())
			.ok_or(RouteBlocker::OutputNotSelected)?,
	};
	let virtual_microphone = saved
		.virtual_microphone
		.cloned()
		.or_else(|| cable.map(|cable| cable.virtual_microphone));
	let input = match saved.input {
		Some(input)
			if find_endpoint(endpoints, input, EndpointDirection::Capture)
				.is_some() =>
		{
			input.clone()
		},
		Some(_) => return Err(RouteBlocker::InputUnavailable),
		None => default_capture
			.filter(|default_capture| {
				is_usable_default_input(
					endpoints,
					default_capture,
					virtual_microphone.as_ref(),
				)
			})
			.cloned()
			.ok_or(RouteBlocker::InputNotSelected)?,
	};
	if virtual_microphone.as_ref() == Some(&input) {
		return Err(RouteBlocker::InputIsVirtualMicrophone);
	}
	Ok(RouteSelection { input, output, virtual_microphone })
}

// Users often make the virtual microphone their default, which would feed back.
fn is_usable_default_input(
	endpoints: &[Endpoint],
	id: &EndpointId,
	virtual_microphone: Option<&EndpointId>,
) -> bool {
	virtual_microphone != Some(id)
		&& find_endpoint(endpoints, id, EndpointDirection::Capture)
			.is_some_and(|endpoint| !is_vb_audio_cable(endpoint))
}

impl fmt::Display for RouteBlocker {
	fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
		formatter.write_str(match self {
			Self::InputNotSelected => "Select an input device.",
			Self::InputUnavailable => "The input device is not connected.",
			Self::OutputNotSelected => "Install VB-CABLE, or select an output device.",
			Self::OutputUnavailable => "The output device is not connected.",
			Self::InputIsVirtualMicrophone => {
				"The input device is the virtual microphone. Select another input device."
			},
		})
	}
}
