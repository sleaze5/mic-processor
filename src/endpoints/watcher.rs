use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use wasapi::{DeviceEventCallbacks, DeviceEventRegistration};

use super::EndpointListError;
use super::enumeration::create_enumerator;

/// Notices when an endpoint arrives, leaves, changes its state, or becomes a
/// default, through the notifications of Windows instead of polling.
pub struct EndpointWatcher {
	has_changed: Arc<AtomicBool>,
	_registration: DeviceEventRegistration,
}

impl EndpointWatcher {
	pub fn start() -> Result<Self, EndpointListError> {
		let enumerator = create_enumerator()?;
		let has_changed = Arc::new(AtomicBool::new(false));
		let mut callbacks = DeviceEventCallbacks::new();
		// Windows calls these on its own thread, so they only raise the flag.
		let flag = Arc::clone(&has_changed);
		callbacks.set_device_state_callback(move |_, _| flag.store(true, Relaxed));
		let flag = Arc::clone(&has_changed);
		callbacks.set_device_added_callback(move |_| flag.store(true, Relaxed));
		let flag = Arc::clone(&has_changed);
		callbacks.set_device_removed_callback(move |_| flag.store(true, Relaxed));
		let flag = Arc::clone(&has_changed);
		callbacks.set_default_device_callback(move |_, _, _| flag.store(true, Relaxed));
		let registration = enumerator.register_notification_callback(callbacks)?;
		Ok(Self { has_changed, _registration: registration })
	}

	/// Whether an endpoint changed since the last call.
	pub fn take_change(&self) -> bool {
		self.has_changed.swap(false, Relaxed)
	}
}
