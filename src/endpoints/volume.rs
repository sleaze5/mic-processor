//! Keeps the recording volume of an endpoint at 100%, such as the virtual
//! microphone, so that apps that record it get the processed level unchanged.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use windows::Win32::Media::Audio::Endpoints::{
	IAudioEndpointVolume, IAudioEndpointVolumeCallback,
};
use windows::Win32::System::Com::CLSCTX_ALL;
use windows::core::GUID;

use lowered_volume::LoweredVolumeFlag;

use super::enumeration::create_enumerator;
use super::{EndpointId, EndpointListError};

/// Marks the volume changes of the app, so that its notifications never cause
/// another change.
const APP_CONTEXT: GUID = GUID::from_u128(0x6d1c_43b9_8a1e_4f53_b0d2_2f8e_7c51_9a04);
const FULL_VOLUME: f32 = 1.0;

/// Raises the volume of one endpoint to 100% now and each time another app or
/// the user lowers it. It never changes the mute. Dropping it stops.
pub struct FullVolumeKeeper {
	endpoint: EndpointId,
	volume: IAudioEndpointVolume,
	callback: IAudioEndpointVolumeCallback,
	is_lowered: Arc<AtomicBool>,
}

impl FullVolumeKeeper {
	pub fn start(endpoint: &EndpointId) -> Result<Self, EndpointListError> {
		let device = create_enumerator()?.get_device(endpoint.as_str())?;
		// SAFETY: The device lives during the call, and the interface is one that
		// every audio endpoint offers.
		let volume: IAudioEndpointVolume = unsafe {
			device
				.as_immdevice()
				.Activate(CLSCTX_ALL, None)
				.map_err(wasapi::WasapiError::from)?
		};
		let is_lowered = Arc::new(AtomicBool::new(true));
		let callback: IAudioEndpointVolumeCallback =
			LoweredVolumeFlag(Arc::clone(&is_lowered)).into();
		// SAFETY: The volume keeps a reference to the callback until it is
		// unregistered on drop.
		unsafe { volume.RegisterControlChangeNotify(&callback) }
			.map_err(wasapi::WasapiError::from)?;
		let keeper = Self { endpoint: endpoint.clone(), volume, callback, is_lowered };
		keeper.follow_changes();
		Ok(keeper)
	}

	pub fn endpoint(&self) -> &EndpointId {
		&self.endpoint
	}

	/// Raises the volume again when it was lowered since the last call.
	pub fn follow_changes(&self) {
		if !self.is_lowered.swap(false, Relaxed) {
			return;
		}
		// SAFETY: The interface is valid while `self` lives. A failure keeps the
		// lowered volume until the next change.
		unsafe {
			if self
				.volume
				.GetMasterVolumeLevelScalar()
				.is_ok_and(|level| level < FULL_VOLUME)
			{
				let _ =
					self.volume.SetMasterVolumeLevelScalar(FULL_VOLUME, &APP_CONTEXT);
			}
		}
	}
}

impl Drop for FullVolumeKeeper {
	fn drop(&mut self) {
		// SAFETY: The callback was registered with this volume. A failure only
		// keeps a callback that raises a flag nobody reads.
		let _ = unsafe { self.volume.UnregisterControlChangeNotify(&self.callback) };
	}
}

#[expect(
	clippy::inline_always,
	clippy::ref_as_ptr,
	reason = "The implement macro of windows generates this code."
)]
mod lowered_volume {
	use std::sync::Arc;
	use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

	use windows::Win32::Media::Audio::AUDIO_VOLUME_NOTIFICATION_DATA;
	use windows::Win32::Media::Audio::Endpoints::{
		IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
	};
	use windows_core::implement;

	use super::{APP_CONTEXT, FULL_VOLUME};

	/// Windows calls it on its own thread, so it only raises the flag.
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
}
