use serde::{Deserialize, Serialize};

use super::{Endpoint, EndpointDirection, EndpointId};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cable {
	#[serde(rename = "output_device_id")]
	pub output: EndpointId,
	#[serde(rename = "virtual_microphone_id")]
	pub virtual_microphone: Option<EndpointId>,
}

// Users can rename endpoints but not interfaces, so cables match by interface name.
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

// Excludes Voicemeeter, whose endpoints pass through its mixer.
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
