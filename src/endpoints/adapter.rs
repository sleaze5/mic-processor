use windows::Win32::Devices::DeviceAndDriverInstallation::{
	CM_Get_DevNode_PropertyW, CM_LOCATE_DEVNODE_NORMAL, CM_Locate_DevNodeW, CR_SUCCESS,
};
use windows::Win32::Devices::Properties::{
	DEVPKEY_Device_HardwareIds, DEVPROP_TYPE_STRING_LIST, DEVPROPTYPE,
};
use windows::Win32::Media::Audio::{IDeviceTopology, IMMDevice};
use windows::Win32::System::Com::{CLSCTX_ALL, CoTaskMemFree};
use windows::core::HSTRING;

/// The hardware device behind an endpoint. Every endpoint of one device has the same
/// adapter, which renaming in Windows never changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Adapter {
	/// In capitals, such as `ROOT\MEDIA\0000`.
	pub instance_id: String,
	pub hardware_ids: Vec<String>,
}

pub(super) fn read_adapter(device: &IMMDevice) -> Option<Adapter> {
	let instance_id = adapter_instance_id(&read_adapter_device_id(device)?)?;
	let hardware_ids = read_hardware_ids(&instance_id).unwrap_or_default();
	Some(Adapter { instance_id, hardware_ids })
}

/// Reads the instance ID from the device interface path that the endpoint connects
/// to, such as `{2}.\\?\root#media#0000#{6994ad04-93ef-11d0-a3cc-00a0c9223196}\wave`.
pub fn adapter_instance_id(device_id: &str) -> Option<String> {
	let (_, interface_path) = device_id.split_once(r"\\?\")?;
	let (instance_path, _) = interface_path.split_once("#{")?;
	Some(instance_path.replace('#', r"\").to_ascii_uppercase())
}

fn read_adapter_device_id(device: &IMMDevice) -> Option<String> {
	// SAFETY: The device is a live endpoint, and IDeviceTopology is an interface
	// that every endpoint can activate.
	let topology: IDeviceTopology =
		unsafe { device.Activate(CLSCTX_ALL, None) }.ok()?;
	// SAFETY: An endpoint has exactly one connector, at index 0.
	let connector = unsafe { topology.GetConnector(0) }.ok()?;
	// SAFETY: The connector belongs to the live topology above.
	let device_id = unsafe { connector.GetDeviceIdConnectedTo() }.ok()?;
	// SAFETY: Windows returns a null-terminated string that the caller frees.
	let text = unsafe { device_id.to_string() }.ok();
	// SAFETY: The string came from the COM allocator and is not used after this.
	unsafe { CoTaskMemFree(Some(device_id.as_ptr().cast())) };
	text
}

fn read_hardware_ids(instance_id: &str) -> Option<Vec<String>> {
	let instance_id = HSTRING::from(instance_id);
	let mut device_node = 0;
	// SAFETY: Both pointers are valid for the duration of the call.
	let located = unsafe {
		CM_Locate_DevNodeW(&raw mut device_node, &instance_id, CM_LOCATE_DEVNODE_NORMAL)
	};
	if located != CR_SUCCESS {
		return None;
	}
	let mut property_type = DEVPROPTYPE::default();
	let mut size_bytes = 0;
	// This call reports CR_BUFFER_SMALL, and the second call checks the outcome.
	// SAFETY: A call without a buffer only writes the size that the value needs.
	let _ = unsafe {
		CM_Get_DevNode_PropertyW(
			device_node,
			&DEVPKEY_Device_HardwareIds,
			&raw mut property_type,
			None,
			&raw mut size_bytes,
			0,
		)
	};
	let mut buffer = vec![0_u8; usize::try_from(size_bytes).ok()?];
	// SAFETY: The buffer holds the size that the first call reported.
	let read = unsafe {
		CM_Get_DevNode_PropertyW(
			device_node,
			&DEVPKEY_Device_HardwareIds,
			&raw mut property_type,
			Some(buffer.as_mut_ptr()),
			&raw mut size_bytes,
			0,
		)
	};
	(read == CR_SUCCESS && property_type == DEVPROP_TYPE_STRING_LIST)
		.then(|| split_string_list(&buffer))
}

/// A string list holds UTF-16 strings that each end with a null, and a final null.
fn split_string_list(bytes: &[u8]) -> Vec<String> {
	let (pairs, _) = bytes.as_chunks::<2>();
	let units: Vec<u16> = pairs.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
	units
		.split(|unit| *unit == 0)
		.filter(|string| !string.is_empty())
		.map(String::from_utf16_lossy)
		.collect()
}
