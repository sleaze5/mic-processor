use wasapi::{Direction, Role};
use windows::Win32::Media::Audio::{ERole, eCommunications, eConsole, eMultimedia};

use super::enumeration::create_enumerator;
use super::policy_config::set_default_endpoint;
use super::{EndpointId, EndpointListError};

/// The roles for which Windows uses one endpoint as its default microphone.
/// Apps pick the role: most use console or multimedia, and voice chat apps use
/// communications.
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

/// Reads which default microphone roles of Windows point to `endpoint`.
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

/// Makes `endpoint` the default microphone of Windows for every role, and reads
/// the roles again. A role that Windows refused stays false in the result.
pub fn set_default_microphone(
	endpoint: &EndpointId,
) -> Result<DefaultRoles, EndpointListError> {
	// The enumerator initializes COM on this thread for `IPolicyConfig` too.
	create_enumerator()?;
	for role in [eConsole, eMultimedia, eCommunications] {
		// A refused role shows in the roles that the next read returns.
		let _ = set_default_endpoint(endpoint.as_str(), role);
	}
	read_default_microphone_roles(endpoint)
}

/// The default microphone of Windows for each role, where one exists.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DefaultMicrophones {
	pub console: Option<EndpointId>,
	pub multimedia: Option<EndpointId>,
	pub communications: Option<EndpointId>,
}

impl DefaultMicrophones {
	fn by_role(&self) -> [(ERole, Option<&EndpointId>); 3] {
		[
			(eConsole, self.console.as_ref()),
			(eMultimedia, self.multimedia.as_ref()),
			(eCommunications, self.communications.as_ref()),
		]
	}
}

pub fn read_default_microphones() -> Result<DefaultMicrophones, EndpointListError> {
	let enumerator = create_enumerator()?;
	let default_for = |role| {
		enumerator
			.get_default_device_for_role(Direction::Capture, role)
			.and_then(|device| device.get_id())
			.ok()
			.map(EndpointId::new)
	};
	Ok(DefaultMicrophones {
		console: default_for(Role::Console),
		multimedia: default_for(Role::Multimedia),
		communications: default_for(Role::Communications),
	})
}

/// Makes each role that still points to `current` point to its microphone in
/// `previous` again. A role that the user changed in the meantime stays.
pub fn restore_default_microphones(
	previous: &DefaultMicrophones,
	current: &EndpointId,
) -> Result<(), EndpointListError> {
	let now = read_default_microphones()?;
	for ((role, previous), (_, now)) in
		previous.by_role().into_iter().zip(now.by_role())
	{
		if now == Some(current)
			&& let Some(previous) = previous.filter(|previous| *previous != current)
		{
			// A refused role keeps the virtual microphone, which the user can change
			// in Sound settings.
			let _ = set_default_endpoint(previous.as_str(), role);
		}
	}
	Ok(())
}
