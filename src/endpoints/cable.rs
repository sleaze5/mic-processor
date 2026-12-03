use serde::{Deserialize, Serialize};

use super::{Endpoint, EndpointDirection, EndpointId};

/// A virtual audio cable: what plays into its output device comes out of its
/// virtual microphone, which other apps record. The virtual microphone is
/// unknown for an output device that the app does not detect as a cable.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cable {
	pub output: EndpointId,
	pub virtual_microphone: Option<EndpointId>,
}

/// Finds the cables of VB-Audio, such as CABLE Input and CABLE Output of
/// VB-CABLE. Both endpoints of one cable share an interface name, such as
/// "VB-Audio Virtual Cable". Users can rename endpoints, but not interfaces.
pub fn find_vb_audio_cables(endpoints: &[Endpoint]) -> Vec<Cable> {
	endpoints
		.iter()
		.filter(|endpoint| is_vb_audio_cable(endpoint))
		.filter(|endpoint| endpoint.direction == EndpointDirection::Render)
		.filter_map(|output| {
			let virtual_microphone = find_single_endpoint(
				endpoints,
				&output.interface_name,
				EndpointDirection::Capture,
			)?;
			find_single_endpoint(
				endpoints,
				&output.interface_name,
				EndpointDirection::Render,
			)?;
			Some(Cable {
				output: output.id.clone(),
				virtual_microphone: Some(virtual_microphone.id.clone()),
			})
		})
		.collect()
}

/// VB-Audio also makes Voicemeeter, whose endpoints pass through its mixer and
/// are no cable.
pub fn is_vb_audio_cable(endpoint: &Endpoint) -> bool {
	endpoint.interface_name.starts_with("VB-Audio")
		&& endpoint.interface_name.contains("Cable")
}

fn find_single_endpoint<'a>(
	endpoints: &'a [Endpoint],
	interface_name: &str,
	direction: EndpointDirection,
) -> Option<&'a Endpoint> {
	let mut matches = endpoints.iter().filter(|endpoint| {
		endpoint.direction == direction && endpoint.interface_name == interface_name
	});
	match (matches.next(), matches.next()) {
		(Some(endpoint), None) => Some(endpoint),
		_ => None,
	}
}
