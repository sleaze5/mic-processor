//! Start with Windows: the per-user Run value, which starts the app minimized to
//! the tray when the user signs in.

use std::ffi::OsStr;
use std::fmt;
use std::os::windows::ffi::OsStrExt;

use mic_processor::metadata;
use windows::Win32::Foundation::{ERROR_SUCCESS, WIN32_ERROR};
use windows::Win32::System::Registry::{
	HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW,
	RegSetKeyValueW,
};
use windows::core::{HSTRING, PCWSTR};

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// The Run value passes this argument, so that the window stays in the tray.
const MINIMIZED_ARGUMENT: &str = "--minimized";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StartupError {
	is_turning_on: bool,
	code: WIN32_ERROR,
}

impl fmt::Display for StartupError {
	fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
		let action = if self.is_turning_on { "turn on" } else { "turn off" };
		write!(formatter, "Could not {action} Start with Windows. Try again.")
	}
}

impl std::error::Error for StartupError {}

/// Whether Windows started the app through the Run value.
pub fn is_started_minimized() -> bool {
	std::env::args().skip(1).any(|argument| argument == MINIMIZED_ARGUMENT)
}

/// Whether the Run value exists. It is the only record of the setting, so that
/// a change in the Startup apps of Windows shows here too.
pub fn starts_with_windows() -> bool {
	read_run_command().is_some()
}

pub fn set_start_with_windows(is_on: bool) -> Result<(), StartupError> {
	let code = if is_on {
		match run_command() {
			Some(command) => write_run_command(&command),
			None => windows::Win32::Foundation::ERROR_FILE_NOT_FOUND,
		}
	} else {
		// SAFETY: Both strings live during the call.
		unsafe {
			RegDeleteKeyValueW(
				HKEY_CURRENT_USER,
				&HSTRING::from(RUN_KEY),
				&HSTRING::from(metadata::NAME),
			)
		}
	};
	let is_deleted_already =
		!is_on && code == windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
	if code == ERROR_SUCCESS || is_deleted_already {
		Ok(())
	} else {
		Err(StartupError { is_turning_on: is_on, code })
	}
}

/// Points an existing Run value at this executable, after the user moved it.
pub fn follow_moved_executable() {
	if let (Some(saved), Some(current)) = (read_run_command(), run_command())
		&& saved != current
	{
		// A failure keeps the old value, which Windows skips when the file is gone.
		let _ = write_run_command(&current);
	}
}

/// The command of the Run value for this executable, as UTF-16 without the
/// final zero.
fn run_command() -> Option<Vec<u16>> {
	let executable = std::env::current_exe().ok()?;
	let mut command: Vec<u16> = OsStr::new("\"").encode_wide().collect();
	command.extend(executable.as_os_str().encode_wide());
	command.extend(OsStr::new(&format!("\" {MINIMIZED_ARGUMENT}")).encode_wide());
	Some(command)
}

fn write_run_command(command: &[u16]) -> WIN32_ERROR {
	let mut data = command.to_vec();
	data.push(0);
	let byte_count = u32::try_from(data.len() * 2).unwrap_or(u32::MAX);
	// SAFETY: Both strings and `data` live during the call, and `byte_count` is
	// the size of `data`.
	unsafe {
		RegSetKeyValueW(
			HKEY_CURRENT_USER,
			&HSTRING::from(RUN_KEY),
			&HSTRING::from(metadata::NAME),
			REG_SZ.0,
			Some(data.as_ptr().cast()),
			byte_count,
		)
	}
}

/// The command of the Run value without the final zero, or `None` when it does
/// not exist.
fn read_run_command() -> Option<Vec<u16>> {
	let key = HSTRING::from(RUN_KEY);
	let name = HSTRING::from(metadata::NAME);
	let mut byte_count = 0_u32;
	// SAFETY: Both strings live during the call, and Windows writes only the size.
	let code = unsafe {
		RegGetValueW(
			HKEY_CURRENT_USER,
			PCWSTR(key.as_ptr()),
			PCWSTR(name.as_ptr()),
			RRF_RT_REG_SZ,
			None,
			None,
			Some(&raw mut byte_count),
		)
	};
	if code != ERROR_SUCCESS {
		return None;
	}
	let mut data = vec![0_u16; (byte_count as usize).div_ceil(2)];
	// SAFETY: `data` holds `byte_count` bytes, and every pointer lives during the
	// call.
	let code = unsafe {
		RegGetValueW(
			HKEY_CURRENT_USER,
			PCWSTR(key.as_ptr()),
			PCWSTR(name.as_ptr()),
			RRF_RT_REG_SZ,
			None,
			Some(data.as_mut_ptr().cast()),
			Some(&raw mut byte_count),
		)
	};
	if code != ERROR_SUCCESS {
		return None;
	}
	data.truncate((byte_count as usize / 2).saturating_sub(1));
	Some(data)
}
