use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use windows::Win32::Media::Audio::Endpoints::{
	IAudioEndpointVolume, IAudioEndpointVolumeCallback,
};
use windows::Win32::System::Com::CLSCTX_ALL;
use windows::core::{BOOL, GUID};

use super::enumeration::create_enumerator;
use super::{EndpointId, EndpointListError};
use volume_changes::ChangeFlag;

// Marks the app's own volume changes, so the mute keeper ignores them.
const APP_CONTEXT: GUID = GUID::from_u128(0x6d1c_43b9_8a1e_4f53_b0d2_2f8e_7c51_9a04);
// A missed notification still gets muted again within this time.
const MUTE_CHECK_INTERVAL: Duration = Duration::from_secs(1);
// Half a step of the whole percentages that the UI shows.
const VOLUME_TOLERANCE: f32 = 0.005;

/// The volume and mute of an endpoint in Windows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VolumeState {
	/// From 0 to 1.
	pub volume_scalar: f32,
	pub is_muted: bool,
}

/// What an `EndpointVolume` restores each time another app or Windows changes the
/// endpoint. `None` lets the value change.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FrozenVolume {
	pub volume_percent: Option<f32>,
	pub is_muted: Option<bool>,
}

/// Follows the volume and mute of an endpoint, changes them, and restores the
/// frozen values.
pub struct EndpointVolume {
	endpoint: EndpointId,
	frozen: FrozenVolume,
	volume: WatchedVolume,
	state: VolumeState,
}

impl EndpointVolume {
	pub fn start(
		endpoint: &EndpointId,
		frozen: FrozenVolume,
	) -> Result<Self, EndpointListError> {
		// The first follow reads the state.
		let volume = WatchedVolume::start(endpoint, Changes::All, true)?;
		let mut endpoint_volume = Self {
			endpoint: endpoint.clone(),
			frozen,
			volume,
			state: VolumeState::default(),
		};
		endpoint_volume.follow_changes();
		Ok(endpoint_volume)
	}

	pub fn endpoint(&self) -> &EndpointId {
		&self.endpoint
	}

	pub fn state(&self) -> VolumeState {
		self.state
	}

	pub fn set_frozen(&mut self, frozen: FrozenVolume) {
		self.frozen = frozen;
		self.restore_frozen();
	}

	pub fn set_volume_scalar(
		&mut self,
		volume_scalar: f32,
	) -> Result<(), EndpointListError> {
		let volume_scalar = volume_scalar.clamp(0.0, 1.0);
		set_volume_scalar(&self.volume.interface, volume_scalar)?;
		self.state.volume_scalar = volume_scalar;
		Ok(())
	}

	pub fn set_muted(&mut self, is_muted: bool) -> Result<(), EndpointListError> {
		set_mute(&self.volume.interface, is_muted)?;
		self.state.is_muted = is_muted;
		Ok(())
	}

	/// Returns whether the volume or the mute changed.
	pub fn follow_changes(&mut self) -> bool {
		if !self.volume.take_change() {
			return false;
		}
		self.restore_frozen();
		let Some(state) = self.read_state() else {
			// A failure keeps the change until the next one.
			self.volume.is_changed.store(true, Relaxed);
			return false;
		};
		let has_changed = state != self.state;
		self.state = state;
		has_changed
	}

	fn read_state(&self) -> Option<VolumeState> {
		let volume = &self.volume.interface;
		// SAFETY: The interface is valid while `self` lives.
		unsafe {
			Some(VolumeState {
				volume_scalar: volume.GetMasterVolumeLevelScalar().ok()?,
				is_muted: volume.GetMute().ok()?.as_bool(),
			})
		}
	}

	fn restore_frozen(&mut self) {
		let Some(state) = self.read_state() else {
			return;
		};
		if let Some(percent) = self.frozen.volume_percent {
			let volume_scalar = percent / 100.0;
			if (state.volume_scalar - volume_scalar).abs() > VOLUME_TOLERANCE {
				// A failure keeps the change until the next one.
				let _ = self.set_volume_scalar(volume_scalar);
			}
		}
		if let Some(is_muted) = self.frozen.is_muted
			&& state.is_muted != is_muted
		{
			let _ = self.set_muted(is_muted);
		}
	}
}

/// Keeps an endpoint muted and at zero volume while it lives.
pub struct MuteKeeper {
	endpoint: EndpointId,
	volume: WatchedVolume,
	last_check: Instant,
	volume_before: f32,
}

impl MuteKeeper {
	pub fn start(endpoint: &EndpointId) -> Result<Self, EndpointListError> {
		let volume = WatchedVolume::start(endpoint, Changes::OfOtherApps, false)?;
		// SAFETY: The interface is valid in this scope.
		let volume_before = unsafe { volume.interface.GetMasterVolumeLevelScalar() }?;
		let keeper = Self {
			endpoint: endpoint.clone(),
			volume,
			last_check: Instant::now(),
			volume_before,
		};
		keeper.silence()?;
		Ok(keeper)
	}

	pub fn endpoint(&self) -> &EndpointId {
		&self.endpoint
	}

	/// The volume scalar from 0 to 1 that the endpoint had before the keeper started.
	pub fn volume_before(&self) -> f32 {
		self.volume_before
	}

	/// Returns whether another app had unmuted the endpoint or raised its volume.
	pub fn follow_changes(&mut self) -> bool {
		let is_check_due = self.last_check.elapsed() >= MUTE_CHECK_INTERVAL;
		if !self.volume.take_change() && !is_check_due {
			return false;
		}
		self.last_check = Instant::now();
		let volume = &self.volume.interface;
		// SAFETY: The interface is valid while `self` lives.
		let is_silent = unsafe {
			volume.GetMute().is_ok_and(BOOL::as_bool)
				&& volume.GetMasterVolumeLevelScalar().is_ok_and(|level| level <= 0.0)
		};
		// A failure leaves it audible until the next check.
		!is_silent && self.silence().is_ok()
	}

	fn silence(&self) -> Result<(), EndpointListError> {
		set_volume_scalar(&self.volume.interface, 0.0)?;
		set_mute(&self.volume.interface, true)
	}
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Changes {
	All,
	OfOtherApps,
}

/// The volume interface of an endpoint with a flag that Windows raises on a change.
struct WatchedVolume {
	interface: IAudioEndpointVolume,
	callback: IAudioEndpointVolumeCallback,
	is_changed: Arc<AtomicBool>,
}

impl WatchedVolume {
	fn start(
		endpoint: &EndpointId,
		changes: Changes,
		starts_changed: bool,
	) -> Result<Self, EndpointListError> {
		let interface = activate_volume(endpoint)?;
		let is_changed = Arc::new(AtomicBool::new(starts_changed));
		let callback: IAudioEndpointVolumeCallback = ChangeFlag {
			is_changed: Arc::clone(&is_changed),
			ignores_app: changes == Changes::OfOtherApps,
		}
		.into();
		// SAFETY: The interface holds the callback until drop unregisters it.
		unsafe { interface.RegisterControlChangeNotify(&callback) }?;
		Ok(Self { interface, callback, is_changed })
	}

	fn take_change(&self) -> bool {
		self.is_changed.swap(false, Relaxed)
	}
}

impl Drop for WatchedVolume {
	fn drop(&mut self) {
		// SAFETY: The callback was registered with this interface.
		// A failure only keeps a callback whose flag nobody reads.
		let _ = unsafe { self.interface.UnregisterControlChangeNotify(&self.callback) };
	}
}

/// Sets the volume scalar from 0 to 1, when one is given, and unmutes the endpoint.
pub fn unmute_endpoint(
	endpoint: &EndpointId,
	volume_scalar: Option<f32>,
) -> Result<(), EndpointListError> {
	let volume = activate_volume(endpoint)?;
	if let Some(volume_scalar) = volume_scalar {
		set_volume_scalar(&volume, volume_scalar.clamp(0.0, 1.0))?;
	}
	set_mute(&volume, false)
}

/// Marks the change as the app's own.
fn set_volume_scalar(
	volume: &IAudioEndpointVolume,
	volume_scalar: f32,
) -> Result<(), EndpointListError> {
	// SAFETY: The caller holds the interface for the duration of the call.
	unsafe { volume.SetMasterVolumeLevelScalar(volume_scalar, &APP_CONTEXT) }?;
	Ok(())
}

/// Marks the change as the app's own.
fn set_mute(
	volume: &IAudioEndpointVolume,
	is_muted: bool,
) -> Result<(), EndpointListError> {
	// SAFETY: The caller holds the interface for the duration of the call.
	unsafe { volume.SetMute(is_muted, &APP_CONTEXT) }?;
	Ok(())
}

fn activate_volume(
	endpoint: &EndpointId,
) -> Result<IAudioEndpointVolume, EndpointListError> {
	let device = create_enumerator()?.get_device(endpoint.as_str())?;
	// SAFETY: The device outlives the call. Every endpoint has this interface.
	let volume = unsafe { device.as_immdevice().Activate(CLSCTX_ALL, None) }?;
	Ok(volume)
}

#[expect(
	clippy::inline_always,
	clippy::ref_as_ptr,
	reason = "The implement macro of windows generates this code."
)]
mod volume_changes {
	use std::sync::Arc;
	use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

	use windows::Win32::Media::Audio::AUDIO_VOLUME_NOTIFICATION_DATA;
	use windows::Win32::Media::Audio::Endpoints::{
		IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
	};
	use windows_core::implement;

	use super::APP_CONTEXT;

	// Windows calls it on its own thread, so it only raises a flag. The owner reads
	// the state itself, so a change by the app causes no new change.
	#[implement(IAudioEndpointVolumeCallback)]
	pub(super) struct ChangeFlag {
		pub is_changed: Arc<AtomicBool>,
		pub ignores_app: bool,
	}

	impl IAudioEndpointVolumeCallback_Impl for ChangeFlag_Impl {
		fn OnNotify(
			&self,
			notification: *mut AUDIO_VOLUME_NOTIFICATION_DATA,
		) -> windows::core::Result<()> {
			// SAFETY: Windows passes valid data for the duration of the call.
			if let Some(notification) = unsafe { notification.as_ref() }
				&& !(self.ignores_app && notification.guidEventContext == APP_CONTEXT)
			{
				self.is_changed.store(true, Relaxed);
			}
			Ok(())
		}
	}
}
