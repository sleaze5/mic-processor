use std::fmt;

use wasapi::{Device, DeviceEnumerator, Direction, Role, WasapiError};

use super::{Endpoint, EndpointDirection, EndpointId};

/// Lists the active render and capture endpoints.
pub fn list_endpoints() -> Result<Vec<Endpoint>, EndpointListError> {
	let enumerator = create_enumerator()?;
	let mut endpoints = Vec::new();
	for direction in [EndpointDirection::Render, EndpointDirection::Capture] {
		let collection =
			enumerator.get_device_collection(to_wasapi_direction(direction))?;
		for device in &collection {
			endpoints.push(read_endpoint(&device?, direction)?);
		}
	}
	Ok(endpoints)
}

/// The default microphone of Windows for the console role, if one exists.
pub fn find_default_capture_endpoint() -> Result<Option<EndpointId>, EndpointListError>
{
	find_default_endpoint(Direction::Capture)
}

/// The default playback device of Windows for the console role, if one exists.
pub fn find_default_render_endpoint() -> Result<Option<EndpointId>, EndpointListError> {
	find_default_endpoint(Direction::Render)
}

fn find_default_endpoint(
	direction: Direction,
) -> Result<Option<EndpointId>, EndpointListError> {
	let enumerator = create_enumerator()?;
	match enumerator.get_default_device_for_role(direction, Role::Console) {
		Ok(device) => Ok(Some(EndpointId::new(device.get_id()?))),
		Err(_) => Ok(None),
	}
}

pub(super) fn create_enumerator() -> Result<DeviceEnumerator, EndpointListError> {
	// GPUI may already have initialized COM on this thread as a single-threaded
	// apartment. Endpoint enumeration works in either apartment.
	let _ = wasapi::initialize_mta();
	Ok(DeviceEnumerator::new()?)
}

fn read_endpoint(
	device: &Device,
	direction: EndpointDirection,
) -> Result<Endpoint, WasapiError> {
	let format = device.get_device_format().ok();
	Ok(Endpoint {
		id: EndpointId::new(device.get_id()?),
		name: device.get_friendlyname()?,
		interface_name: device.get_interface_friendlyname()?,
		direction,
		sample_rate: format.as_ref().map(wasapi::WaveFormat::get_samplespersec),
		channel_count: format
			.as_ref()
			.map(|format| usize::from(format.get_nchannels())),
	})
}

fn to_wasapi_direction(direction: EndpointDirection) -> Direction {
	match direction {
		EndpointDirection::Capture => Direction::Capture,
		EndpointDirection::Render => Direction::Render,
	}
}

#[derive(Debug)]
pub struct EndpointListError(WasapiError);

impl From<WasapiError> for EndpointListError {
	fn from(error: WasapiError) -> Self {
		Self(error)
	}
}

impl fmt::Display for EndpointListError {
	fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
		formatter.write_str("Could not list the audio devices. Try again.")
	}
}

impl std::error::Error for EndpointListError {
	fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
		Some(&self.0)
	}
}
