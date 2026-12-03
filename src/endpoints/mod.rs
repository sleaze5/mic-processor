//! Windows Core Audio endpoints: listing them, finding cables, and choosing the
//! route.

mod cable;
mod default_microphone;
mod enumeration;
mod monitor_selection;
mod policy_config;
mod route_selection;
mod volume;
mod watcher;

use serde::{Deserialize, Serialize};

pub use cable::{Cable, find_vb_audio_cables, is_vb_audio_cable};
pub use default_microphone::{
	DefaultMicrophones, DefaultRoles, read_default_microphone_roles,
	read_default_microphones, restore_default_microphones, set_default_microphone,
};
pub use enumeration::{
	EndpointListError, find_default_capture_endpoint, find_default_render_endpoint,
	list_endpoints,
};
pub use monitor_selection::{MonitorBlocker, select_monitor};
pub use route_selection::{RouteBlocker, RouteSelection, select_route};
pub use volume::FullVolumeKeeper;
pub use watcher::EndpointWatcher;

/// The stable ID that Windows gives an endpoint. It survives restarts and
/// reconnection, so settings store it instead of the name.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct EndpointId(String);

impl EndpointId {
	pub fn new(id: impl Into<String>) -> Self {
		Self(id.into())
	}

	pub fn as_str(&self) -> &str {
		&self.0
	}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndpointDirection {
	Capture,
	Render,
}

/// An active Windows audio endpoint, as Core Audio lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct Endpoint {
	pub id: EndpointId,
	/// The name in Windows Sound settings, such as "CABLE Input (VB-Audio Virtual
	/// Cable)". Users can rename it.
	pub name: String,
	/// The name of the audio device that the endpoint belongs to, such as
	/// "VB-Audio Virtual Cable".
	pub interface_name: String,
	pub direction: EndpointDirection,
	/// The default format in Windows Sound settings, when the endpoint reports
	/// one.
	pub sample_rate: Option<u32>,
	pub channel_count: Option<usize>,
}

/// The active endpoint with this ID and direction.
fn find_endpoint<'a>(
	endpoints: &'a [Endpoint],
	id: &EndpointId,
	direction: EndpointDirection,
) -> Option<&'a Endpoint> {
	endpoints
		.iter()
		.find(|endpoint| endpoint.id == *id && endpoint.direction == direction)
}
