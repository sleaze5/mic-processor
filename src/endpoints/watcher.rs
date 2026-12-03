use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, PoisonError};

use wasapi::{DeviceEventCallbacks, DeviceEventRegistration};
use windows::Win32::Media::Audio::PKEY_AudioEngine_DeviceFormat;

use super::enumeration::create_enumerator;
use super::{EndpointId, EndpointListError};

/// Notices when an endpoint arrives, leaves, changes its state or its format, or
/// becomes a default, through the notifications of Windows instead of polling.
pub struct EndpointWatcher {
	has_changed: Arc<AtomicBool>,
	/// The endpoints whose format the user changed, such as in Sound settings.
	format_changes: Arc<Mutex<Vec<EndpointId>>>,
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
		let format_changes = Arc::new(Mutex::new(Vec::new()));
		let changes = Arc::clone(&format_changes);
		callbacks.set_property_value_callback(move |id, key| {
			let format_key = PKEY_AudioEngine_DeviceFormat;
			if key.fmtid == format_key.fmtid && key.pid == format_key.pid {
				let mut changes =
					changes.lock().unwrap_or_else(PoisonError::into_inner);
				let id = EndpointId::new(id);
				if !changes.contains(&id) {
					changes.push(id);
				}
			}
		});
		let registration = enumerator.register_notification_callback(callbacks)?;
		Ok(Self { has_changed, format_changes, _registration: registration })
	}

	/// The endpoints whose format changed since the last call.
	pub fn take_format_changes(&self) -> Vec<EndpointId> {
		std::mem::take(
			&mut *self.format_changes.lock().unwrap_or_else(PoisonError::into_inner),
		)
	}

	/// Whether an endpoint changed since the last call.
	pub fn take_change(&self) -> bool {
		self.has_changed.swap(false, Relaxed)
	}
}
