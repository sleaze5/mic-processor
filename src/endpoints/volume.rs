use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

use windows::Win32::Media::Audio::Endpoints::{
	IAudioEndpointVolume, IAudioEndpointVolumeCallback,
};
use windows::Win32::System::Com::CLSCTX_ALL;
use windows::core::{BOOL, GUID};

use volume_changes::{LoweredVolumeFlag, UnmutedFlag};

use super::enumeration::create_enumerator;
use super::{EndpointId, EndpointListError};

// Marks the app's own volume changes, so their notifications cause no new change.
const APP_CONTEXT: GUID = GUID::from_u128(0x6d1c_43b9_8a1e_4f53_b0d2_2f8e_7c51_9a04);
const FULL_VOLUME: f32 = 1.0;
// A missed notification still gets muted again within this time.
const MUTE_CHECK_INTERVAL: Duration = Duration::from_secs(1);

pub struct FullVolumeKeeper {
	endpoint: EndpointId,
	volume: IAudioEndpointVolume,
	callback: IAudioEndpointVolumeCallback,
	is_lowered: Arc<AtomicBool>,
}

impl FullVolumeKeeper {
	pub fn start(endpoint: &EndpointId) -> Result<Self, EndpointListError> {
		let volume = activate_volume(endpoint)?;
		let is_lowered = Arc::new(AtomicBool::new(true));
		let callback: IAudioEndpointVolumeCallback =
			LoweredVolumeFlag(Arc::clone(&is_lowered)).into();
		// SAFETY: The volume holds the callback until drop unregisters it.
		unsafe { volume.RegisterControlChangeNotify(&callback) }
			.map_err(wasapi::WasapiError::from)?;
		let keeper = Self { endpoint: endpoint.clone(), volume, callback, is_lowered };
		keeper.follow_changes();
		Ok(keeper)
	}

	pub fn endpoint(&self) -> &EndpointId {
		&self.endpoint
	}

	pub fn follow_changes(&self) {
		if !self.is_lowered.swap(false, Relaxed) {
			return;
		}
		// SAFETY: The interface is valid while `self` lives.
		unsafe {
			if self
				.volume
				.GetMasterVolumeLevelScalar()
				.is_ok_and(|level| level < FULL_VOLUME)
			{
				// A failure keeps the lowered volume until the next change.
				let _ =
					self.volume.SetMasterVolumeLevelScalar(FULL_VOLUME, &APP_CONTEXT);
			}
		}
	}
}

pub struct MuteKeeper {
	endpoint: EndpointId,
	volume: IAudioEndpointVolume,
	callback: IAudioEndpointVolumeCallback,
	is_unmuted: Arc<AtomicBool>,
	last_check: Instant,
}

impl MuteKeeper {
	pub fn start(endpoint: &EndpointId) -> Result<Self, EndpointListError> {
		let volume = activate_volume(endpoint)?;
		let is_unmuted = Arc::new(AtomicBool::new(false));
		let callback: IAudioEndpointVolumeCallback =
			UnmutedFlag(Arc::clone(&is_unmuted)).into();
		// SAFETY: The volume holds the callback until drop unregisters it.
		unsafe { volume.RegisterControlChangeNotify(&callback) }
			.map_err(wasapi::WasapiError::from)?;
		let keeper = Self {
			endpoint: endpoint.clone(),
			volume,
			callback,
			is_unmuted,
			last_check: Instant::now(),
		};
		keeper.mute()?;
		Ok(keeper)
	}

	pub fn endpoint(&self) -> &EndpointId {
		&self.endpoint
	}

	/// Returns whether another app had unmuted the endpoint.
	pub fn follow_changes(&mut self) -> bool {
		let is_check_due = self.last_check.elapsed() >= MUTE_CHECK_INTERVAL;
		if !self.is_unmuted.swap(false, Relaxed) && !is_check_due {
			return false;
		}
		self.last_check = Instant::now();
		// SAFETY: The interface is valid while `self` lives.
		let is_muted = unsafe { self.volume.GetMute() }.is_ok_and(BOOL::as_bool);
		// A failure leaves it unmuted until the next check.
		!is_muted && self.mute().is_ok()
	}

	fn mute(&self) -> Result<(), EndpointListError> {
		// SAFETY: The interface is valid while `self` lives.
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

pub fn set_endpoint_muted(
	endpoint: &EndpointId,
	is_muted: bool,
) -> Result<(), EndpointListError> {
	let volume = activate_volume(endpoint)?;
	// SAFETY: The interface is valid in this scope.
	unsafe { volume.SetMute(is_muted, &APP_CONTEXT) }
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

impl Drop for FullVolumeKeeper {
	fn drop(&mut self) {
		// SAFETY: The callback was registered with this volume.
		// A failure only keeps a callback whose flag nobody reads.
		let _ = unsafe { self.volume.UnregisterControlChangeNotify(&self.callback) };
	}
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

	use super::{APP_CONTEXT, FULL_VOLUME};

	// Windows calls these on its own thread, so they only raise a flag.
	#[implement(IAudioEndpointVolumeCallback)]
	pub(super) struct LoweredVolumeFlag(pub Arc<AtomicBool>);

	impl IAudioEndpointVolumeCallback_Impl for LoweredVolumeFlag_Impl {
		fn OnNotify(
			&self,
			notification: *mut AUDIO_VOLUME_NOTIFICATION_DATA,
		) -> windows::core::Result<()> {
			// SAFETY: Windows passes valid data for the duration of the call.
			if let Some(notification) = unsafe { notification.as_ref() }
				&& notification.guidEventContext != APP_CONTEXT
				&& notification.fMasterVolume < FULL_VOLUME
			{
				self.0.store(true, Relaxed);
			}
			Ok(())
		}
	}

	#[implement(IAudioEndpointVolumeCallback)]
	pub(super) struct UnmutedFlag(pub Arc<AtomicBool>);

	impl IAudioEndpointVolumeCallback_Impl for UnmutedFlag_Impl {
		fn OnNotify(
			&self,
			notification: *mut AUDIO_VOLUME_NOTIFICATION_DATA,
		) -> windows::core::Result<()> {
			// SAFETY: Windows passes valid data for the duration of the call.
			if let Some(notification) = unsafe { notification.as_ref() }
				&& notification.guidEventContext != APP_CONTEXT
				&& !notification.bMuted.as_bool()
			{
				self.0.store(true, Relaxed);
			}
			Ok(())
		}
	}
}
