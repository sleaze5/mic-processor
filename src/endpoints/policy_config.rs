//! The undocumented `IPolicyConfig` interface, which Windows Sound settings uses
//! to set default endpoints. Windows has no documented API for this. The
//! interface kept this layout from Windows 7 to Windows 11, so only this module
//! depends on it.

#![expect(
	clippy::transmute_ptr_to_ptr,
	reason = "The interface macro of windows-rs generates the transmute."
)]

use std::ffi::c_void;

use windows::Win32::Media::Audio::ERole;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::core::{GUID, HRESULT, IUnknown, IUnknown_Vtbl, PCWSTR, interface};

/// The class of Windows that implements `IPolicyConfig`.
const POLICY_CONFIG_CLIENT: GUID =
	GUID::from_u128(0x870a_f99c_171d_4f9e_af0d_e63d_f40c_2bc9);

/// Windows matches the methods by their order, not their names. Only
/// `set_default_endpoint` is called. The other methods keep the layout.
#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
	fn get_mix_format(&self, device_id: PCWSTR, format: *mut *mut c_void) -> HRESULT;
	fn get_device_format(
		&self,
		device_id: PCWSTR,
		is_default: i32,
		format: *mut *mut c_void,
	) -> HRESULT;
	fn reset_device_format(&self, device_id: PCWSTR) -> HRESULT;
	fn set_device_format(
		&self,
		device_id: PCWSTR,
		endpoint_format: *mut c_void,
		mix_format: *mut c_void,
	) -> HRESULT;
	fn get_processing_period(
		&self,
		device_id: PCWSTR,
		is_default: i32,
		default_period: *mut i64,
		minimum_period: *mut i64,
	) -> HRESULT;
	fn set_processing_period(&self, device_id: PCWSTR, period: *mut i64) -> HRESULT;
	fn get_share_mode(&self, device_id: PCWSTR, mode: *mut c_void) -> HRESULT;
	fn set_share_mode(&self, device_id: PCWSTR, mode: *mut c_void) -> HRESULT;
	fn get_property_value(
		&self,
		device_id: PCWSTR,
		key: *const c_void,
		value: *mut c_void,
	) -> HRESULT;
	fn set_property_value(
		&self,
		device_id: PCWSTR,
		key: *const c_void,
		value: *mut c_void,
	) -> HRESULT;
	fn set_default_endpoint(&self, device_id: PCWSTR, role: ERole) -> HRESULT;
	fn set_endpoint_visibility(&self, device_id: PCWSTR, is_visible: i32) -> HRESULT;
}

/// Makes an endpoint the default of Windows for one role. COM must be
/// initialized on the calling thread.
pub(super) fn set_default_endpoint(
	endpoint_id: &str,
	role: ERole,
) -> windows::core::Result<()> {
	let wide_id: Vec<u16> =
		endpoint_id.encode_utf16().chain(std::iter::once(0)).collect();
	// SAFETY: The class implements this interface layout, and the ID is a
	// null-terminated string that outlives the call.
	unsafe {
		let policy_config: IPolicyConfig =
			CoCreateInstance(&POLICY_CONFIG_CLIENT, None, CLSCTX_ALL)?;
		policy_config.set_default_endpoint(PCWSTR(wide_id.as_ptr()), role).ok()
	}
}
