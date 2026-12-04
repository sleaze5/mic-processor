use wasapi::{Direction, Role};
use windows::Win32::Media::Audio::{eCommunications, eConsole, eMultimedia};

use super::enumeration::create_enumerator;
use super::policy_config::set_default_endpoint;
use super::{EndpointId, EndpointListError};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DefaultRoles {
	pub is_console_default: bool,
	pub is_multimedia_default: bool,
	pub is_communications_default: bool,
}

impl DefaultRoles {
	pub fn is_every_role(self) -> bool {
		self.is_console_default
			&& self.is_multimedia_default
			&& self.is_communications_default
	}
}

pub fn read_default_microphone_roles(
	endpoint: &EndpointId,
) -> Result<DefaultRoles, EndpointListError> {
	let enumerator = create_enumerator()?;
	let is_default_for = |role| {
		enumerator
			.get_default_device_for_role(Direction::Capture, role)
			.and_then(|device| device.get_id())
			.is_ok_and(|id| id == endpoint.as_str())
	};
	Ok(DefaultRoles {
		is_console_default: is_default_for(Role::Console),
		is_multimedia_default: is_default_for(Role::Multimedia),
		is_communications_default: is_default_for(Role::Communications),
	})
}

pub fn set_default_microphone(
	endpoint: &EndpointId,
) -> Result<DefaultRoles, EndpointListError> {
	// Initializes COM for `IPolicyConfig`.
	create_enumerator()?;
	for role in [eConsole, eMultimedia, eCommunications] {
		// A refused role reads as false below.
		let _ = set_default_endpoint(endpoint.as_str(), role);
	}
	read_default_microphone_roles(endpoint)
}
