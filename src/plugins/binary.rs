use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows::Win32::Foundation::{FreeLibrary, HMODULE};
use windows::Win32::System::LibraryLoader::{
	GetProcAddress, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR,
	LoadLibraryExW,
};
use windows::core::{PCSTR, PCWSTR};

use super::PluginError;

/// The DLL of a plugin. It stays loaded until the value drops, so it must drop after
/// every object of the plugin.
pub(super) struct PluginBinary(HMODULE);

// SAFETY: A module handle stays valid on every thread until `FreeLibrary`.
unsafe impl Send for PluginBinary {}
// SAFETY: `GetProcAddress` is thread-safe, and the handle never changes.
unsafe impl Sync for PluginBinary {}

impl PluginBinary {
	pub fn load(path: &Path) -> Result<Self, PluginError> {
		let wide_path: Vec<u16> =
			path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
		// The folder of the plugin comes first, so that it finds the DLLs beside it.
		let flags = LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS;
		// SAFETY: The path ends with a null, and loading runs the DLL entry point,
		// which every host of plugins accepts.
		unsafe { LoadLibraryExW(PCWSTR(wide_path.as_ptr()), None, flags) }
			.map(Self)
			.map_err(|error| PluginError::NotLoadable(error.message()))
	}

	/// The address of an export with a null-terminated name.
	pub fn symbol(&self, name: &[u8]) -> Option<*const c_void> {
		debug_assert_eq!(name.last(), Some(&0));
		// SAFETY: The name ends with a null, and the module is loaded.
		unsafe { GetProcAddress(self.0, PCSTR(name.as_ptr())) }
			.map(|function| function as *const c_void)
	}
}

impl Drop for PluginBinary {
	fn drop(&mut self) {
		// SAFETY: Every object of the plugin dropped before its binary. A failure
		// leaves the DLL loaded, which only costs memory.
		let _ = unsafe { FreeLibrary(self.0) };
	}
}
