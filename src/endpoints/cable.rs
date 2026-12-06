use super::{Endpoint, EndpointDirection, EndpointId};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cable {
	pub output: EndpointId,
	pub virtual_microphone: EndpointId,
}

// The VB-CABLE drivers register IDs such as VBAudioVACWDM, and Voicemeeter registers
// VBAudioVM IDs. Windows compares hardware IDs without case.
const VB_AUDIO_CABLE_HARDWARE_ID_PREFIX: &str = "VBAUDIOVAC";

/// The output device and the virtual microphone of the first VB-CABLE, matched by
/// the hardware of their driver.
pub fn find_vb_audio_cable(endpoints: &[Endpoint]) -> Option<Cable> {
	endpoints
		.iter()
		.filter(|endpoint| endpoint.direction == EndpointDirection::Render)
		.filter(|endpoint| is_vb_audio_cable(endpoint))
		.find_map(|output| {
			let adapter = output.adapter.as_ref()?;
			let virtual_microphone = endpoints.iter().find(|endpoint| {
				endpoint.direction == EndpointDirection::Capture
					&& endpoint
						.adapter
						.as_ref()
						.is_some_and(|other| other.instance_id == adapter.instance_id)
			})?;
			Some(Cable {
				output: output.id.clone(),
				virtual_microphone: virtual_microphone.id.clone(),
			})
		})
}

pub fn is_vb_audio_cable(endpoint: &Endpoint) -> bool {
	endpoint.adapter.as_ref().is_some_and(|adapter| {
		adapter.hardware_ids.iter().any(|hardware_id| {
			hardware_id
				.to_ascii_uppercase()
				.starts_with(VB_AUDIO_CABLE_HARDWARE_ID_PREFIX)
		})
	})
}
