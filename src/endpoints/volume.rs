use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

use windows::Win32::Media::Audio::Endpoints::{
	IAudioEndpointVolume, IAudioEndpointVolumeCallback,
};
use windows::Win32::System::Com::CLSCTX_ALL;
use windows::core::{BOOL, GUID};

use serde::{Deserialize, Serialize};
use volume_changes::ChangeFlag;

use super::enumeration::create_enumerator;
use super::{EndpointId, EndpointListError};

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
	volume: IAudioEndpointVolume,
	callback: IAudioEndpointVolumeCallback,
	is_changed: Arc<AtomicBool>,
	state: VolumeState,
}

impl EndpointVolume {
	pub fn start(
		endpoint: &EndpointId,
		frozen: FrozenVolume,
	) -> Result<Self, EndpointListError> {
		let volume = activate_volume(endpoint)?;
		let is_changed = Arc::new(AtomicBool::new(true));
		let callback: IAudioEndpointVolumeCallback =
			ChangeFlag { is_changed: Arc::clone(&is_changed), ignores_app: false }
				.into();
		// SAFETY: The volume holds the callback until drop unregisters it.
		unsafe { volume.RegisterControlChangeNotify(&callback) }
			.map_err(wasapi::WasapiError::from)?;
		let mut endpoint_volume = Self {
			endpoint: endpoint.clone(),
			frozen,
			volume,
			callback,
			is_changed,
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
		// SAFETY: The interface is valid while `self` lives.
		unsafe { self.volume.SetMasterVolumeLevelScalar(volume_scalar, &APP_CONTEXT) }
			.map_err(wasapi::WasapiError::from)?;
		self.state.volume_scalar = volume_scalar;
		Ok(())
	}

	pub fn set_muted(&mut self, is_muted: bool) -> Result<(), EndpointListError> {
		// SAFETY: The interface is valid while `self` lives.
		unsafe { self.volume.SetMute(is_muted, &APP_CONTEXT) }
			.map_err(wasapi::WasapiError::from)?;
		self.state.is_muted = is_muted;
		Ok(())
	}

	/// Returns whether the volume or the mute changed.
	pub fn follow_changes(&mut self) -> bool {
		if !self.is_changed.swap(false, Relaxed) {
			return false;
		}
		self.restore_frozen();
		let Some(state) = self.read_state() else {
			// A failure keeps the change until the next one.
			self.is_changed.store(true, Relaxed);
			return false;
		};
		let has_changed = state != self.state;
		self.state = state;
		has_changed
	}

	fn read_state(&self) -> Option<VolumeState> {
		// SAFETY: The interface is valid while `self` lives.
		unsafe {
			Some(VolumeState {
				volume_scalar: self.volume.GetMasterVolumeLevelScalar().ok()?,
				is_muted: self.volume.GetMute().ok()?.as_bool(),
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

impl Drop for EndpointVolume {
	fn drop(&mut self) {
		// SAFETY: The callback was registered with this volume.
		// A failure only keeps a callback whose flag nobody reads.
		let _ = unsafe { self.volume.UnregisterControlChangeNotify(&self.callback) };
	}
}

/// Keeps an endpoint muted and at zero volume while it lives.
pub struct MuteKeeper {
	endpoint: EndpointId,
	volume: IAudioEndpointVolume,
	callback: IAudioEndpointVolumeCallback,
	is_changed: Arc<AtomicBool>,
	last_check: Instant,
	volume_before: f32,
}

impl MuteKeeper {
	pub fn start(endpoint: &EndpointId) -> Result<Self, EndpointListError> {
		let volume = activate_volume(endpoint)?;
		// SAFETY: The interface is valid in this scope.
		let volume_before = unsafe { volume.GetMasterVolumeLevelScalar() }
			.map_err(wasapi::WasapiError::from)?;
		let is_changed = Arc::new(AtomicBool::new(false));
		let callback: IAudioEndpointVolumeCallback =
			ChangeFlag { is_changed: Arc::clone(&is_changed), ignores_app: true }
				.into();
		// SAFETY: The volume holds the callback until drop unregisters it.
		unsafe { volume.RegisterControlChangeNotify(&callback) }
			.map_err(wasapi::WasapiError::from)?;
		let keeper = Self {
			endpoint: endpoint.clone(),
			volume,
			callback,
			is_changed,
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
		if !self.is_changed.swap(false, Relaxed) && !is_check_due {
			return false;
		}
		self.last_check = Instant::now();
		// SAFETY: The interface is valid while `self` lives.
		let is_silent = unsafe {
			self.volume.GetMute().is_ok_and(BOOL::as_bool)
				&& self
					.volume
					.GetMasterVolumeLevelScalar()
					.is_ok_and(|level| level <= 0.0)
		};
		// A failure leaves it audible until the next check.
		!is_silent && self.silence().is_ok()
	}

	fn silence(&self) -> Result<(), EndpointListError> {
		// SAFETY: The interface is valid while `self` lives.
		unsafe { self.volume.SetMasterVolumeLevelScalar(0.0, &APP_CONTEXT) }
			.map_err(wasapi::WasapiError::from)?;
		// SAFETY: As above.
		unsafe { self.volume.SetMute(true, &APP_CONTEXT) }
			.map_err(wasapi::WasapiError::from)?;
		Ok(())
	}
}

impl Drop for MuteKeeper {
	fn drop(&mut self) {
		// SAFETY: The callback was registered with this volume.
		// A failure only keeps a callback whose flag nobody reads.
		let _ = unsafe { self.volume.UnregisterControlChangeNotify(&self.callback) };
	}
}

/// Sets the volume scalar from 0 to 1, when one is given, and unmutes the endpoint.
pub fn unmute_endpoint(
	endpoint: &EndpointId,
	volume_scalar: Option<f32>,
) -> Result<(), EndpointListError> {
	let volume = activate_volume(endpoint)?;
	if let Some(volume_scalar) = volume_scalar {
		let volume_scalar = volume_scalar.clamp(0.0, 1.0);
		// SAFETY: The interface is valid in this scope.
		unsafe { volume.SetMasterVolumeLevelScalar(volume_scalar, &APP_CONTEXT) }
			.map_err(wasapi::WasapiError::from)?;
	}
	// SAFETY: As above.
	unsafe { volume.SetMute(false, &APP_CONTEXT) }
		.map_err(wasapi::WasapiError::from)?;
	Ok(())
}

fn activate_volume(
	endpoint: &EndpointId,
) -> Result<IAudioEndpointVolume, EndpointListError> {
	let device = create_enumerator()?.get_device(endpoint.as_str())?;
	// SAFETY: The device outlives the call. Every endpoint has this interface.
	let volume = unsafe {
		device
			.as_immdevice()
			.Activate(CLSCTX_ALL, None)
			.map_err(wasapi::WasapiError::from)?
	};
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
