mod adapter;
mod cable;
mod default_microphone;
mod enumeration;
mod monitor_selection;
mod policy_config;
mod route_selection;
mod volume;
mod watcher;

use serde::{Deserialize, Serialize};

pub use adapter::{Adapter, adapter_instance_id};
pub use cable::{Cable, find_vb_audio_cable, is_vb_audio_cable};
pub use default_microphone::{
	DefaultRoles, read_default_microphone_roles, set_default_microphone,
};
pub use enumeration::{
	EndpointListError, find_default_capture_endpoint, find_default_render_endpoint,
	list_endpoints,
};
pub use monitor_selection::{MonitorBlocker, select_monitor};
pub use route_selection::{RouteBlocker, RouteSelection, SavedRoute, select_route};
pub use volume::{EndpointVolume, FrozenVolume, MuteKeeper, VolumeState, unmute_endpoint};
pub use watcher::EndpointWatcher;

// Windows keeps it across restarts and reconnection, unlike the name.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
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

#[derive(Clone, Debug, PartialEq)]
pub struct Endpoint {
	pub id: EndpointId,
	pub name: String,
	/// `None` when Windows does not report the hardware of the endpoint.
	pub adapter: Option<Adapter>,
	pub direction: EndpointDirection,
	pub sample_rate: Option<u32>,
	pub channel_count: Option<usize>,
}

fn find_endpoint<'a>(
	endpoints: &'a [Endpoint],
	id: &EndpointId,
	direction: EndpointDirection,
) -> Option<&'a Endpoint> {
	endpoints
		.iter()
		.find(|endpoint| endpoint.id == *id && endpoint.direction == direction)
}
