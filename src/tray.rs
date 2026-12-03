//! The tray icon, which keeps the app running after its window closes, the
//! single instance of the app, and the resume of Windows after sleep.

use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use mic_processor::metadata;
use windows::Win32::Foundation::{
	ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
	GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::{
	NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_SETVERSION,
	NIN_SELECT, NOTIFYICON_VERSION_4, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
	AllowSetForegroundWindow, CreateWindowExW, DefWindowProcW, DispatchMessageW,
	FindWindowW, GWL_STYLE, GetMessageW, GetSystemMetrics, GetWindowThreadProcessId,
	HICON, HWND_TOPMOST, IMAGE_ICON, IsIconic, IsWindowVisible, LR_SHARED, LoadImageW,
	MSG, PBT_APMRESUMEAUTOMATIC, PostMessageW, PostQuitMessage, RegisterClassW,
	RegisterWindowMessageW, SM_CXSMICON, SM_CYSMICON, SW_HIDE, SW_RESTORE, SW_SHOW,
	SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOSIZE, SWP_SHOWWINDOW, SetForegroundWindow,
	SetWindowLongPtrW, SetWindowPos, ShowWindowAsync, USER_DEFAULT_SCREEN_DPI,
	WINDOW_EX_STYLE, WM_APP, WM_CONTEXTMENU, WM_POWERBROADCAST, WM_USER, WNDCLASSW,
	WS_OVERLAPPED, WS_POPUP,
};
use windows::core::{HSTRING, PCWSTR, w};

const CLASS_NAME: PCWSTR = w!("MicProcessorTray");
const ICON_ID: u32 = 1;
/// The resource of the icon in the executable, as `build.rs` embeds it.
const ICON_RESOURCE: PCWSTR = PCWSTR(std::ptr::without_provenance(1));
const ICON_MESSAGE: u32 = WM_APP + 1;
/// Another instance sends this message when the user starts the app again.
const OPEN_MESSAGE: u32 = WM_APP + 2;
const EXIT_MESSAGE: u32 = WM_APP + 3;
/// Carries the menu window and its size.
const SHOW_MENU_MESSAGE: u32 = WM_APP + 4;
/// Windows sends this event when the user selects the icon with the keyboard.
const NIN_KEYSELECT: u32 = WM_USER + 1;
/// A running instance that still starts has no tray window yet.
const FIND_ATTEMPTS: u32 = 20;
const FIND_INTERVAL: Duration = Duration::from_millis(100);

/// A window of the app, as Windows identifies it.
#[derive(Clone, Copy)]
pub struct WindowHandle(pub isize);

impl WindowHandle {
	pub fn hide(self) {
		// SAFETY: A stale handle only makes the call fail. The result is whether the
		// window was visible.
		let _ = unsafe { ShowWindowAsync(self.hwnd(), SW_HIDE) };
	}

	pub fn is_visible(self) -> bool {
		// SAFETY: A stale handle only gives false.
		unsafe { IsWindowVisible(self.hwnd()).as_bool() }
	}

	/// Whether the window is on the screen: visible and not minimized.
	pub fn is_shown(self) -> bool {
		// SAFETY: A stale handle only gives false.
		self.is_visible() && !unsafe { IsIconic(self.hwnd()).as_bool() }
	}

	fn show(self) {
		// SAFETY: A stale handle only makes the calls fail. Windows may refuse the
		// foreground, and then the window flashes in the taskbar.
		unsafe {
			let command =
				if IsIconic(self.hwnd()).as_bool() { SW_RESTORE } else { SW_SHOW };
			let _ = ShowWindowAsync(self.hwnd(), command);
			let _ = SetForegroundWindow(self.hwnd());
		}
	}

	fn hwnd(self) -> HWND {
		HWND(std::ptr::with_exposed_provenance_mut(self.0.cast_unsigned()))
	}
}

/// What the user asked for at the icon.
#[derive(Default)]
struct Requests {
	is_menu_requested: AtomicBool,
	is_exit_requested: AtomicBool,
	/// Windows resumed from sleep or hibernation.
	has_resumed: AtomicBool,
}

pub struct Tray {
	window: WindowHandle,
	requests: Arc<Requests>,
}

impl Tray {
	/// Adds the tray icon. Returns `None` when Windows refuses it, so that the
	/// window must not hide.
	pub fn start(main_window: WindowHandle) -> Option<Self> {
		let requests = Arc::new(Requests::default());
		let (started_sender, started) = mpsc::channel();
		thread::Builder::new()
			.name("tray".to_owned())
			.spawn({
				let requests = Arc::clone(&requests);
				move || run_tray_thread(main_window, requests, &started_sender)
			})
			.ok()?;
		Some(Self { window: started.recv().ok()??, requests })
	}

	/// Whether the user selected Exit.
	pub fn is_exit_requested(&self) -> bool {
		self.requests.is_exit_requested.load(Relaxed)
	}

	/// Whether Windows resumed from sleep since the last call.
	pub fn take_resume(&self) -> bool {
		self.requests.has_resumed.swap(false, Relaxed)
	}

	/// Whether the user asked for the menu since the last call.
	pub fn take_menu_request(&self) -> bool {
		self.requests.is_menu_requested.swap(false, Relaxed)
	}

	/// Shows a hidden window as the menu at the icon. Its size is in logical pixels.
	pub fn show_menu(&self, menu: WindowHandle, width: i16, height: i16) {
		let size = (isize::from(height) << 16) | isize::from(width);
		self.post(SHOW_MENU_MESSAGE, WPARAM(menu.0.cast_unsigned()), LPARAM(size));
	}

	pub fn open_main_window(&self) {
		self.post(OPEN_MESSAGE, WPARAM::default(), LPARAM::default());
	}

	/// Removes the icon, then requests the exit.
	pub fn exit(&self) {
		self.post(EXIT_MESSAGE, WPARAM::default(), LPARAM::default());
	}

	fn post(&self, message: u32, wparam: WPARAM, lparam: LPARAM) {
		// SAFETY: The message carries plain values, and a stale handle only makes the
		// call fail.
		let _ =
			unsafe { PostMessageW(Some(self.window.hwnd()), message, wparam, lparam) };
	}
}

/// Opens the window of an instance that already runs. Returns `false` when this is
/// the only instance, which it stays until the process ends.
pub fn open_running_instance() -> bool {
	let name = HSTRING::from(format!("Local\\{}", metadata::IDENTIFIER));
	// SAFETY: The name is a valid string. Windows closes the handle with the process.
	let is_running = unsafe {
		CreateMutexW(None, false, &name).is_ok()
			&& GetLastError() == ERROR_ALREADY_EXISTS
	};
	if !is_running {
		return false;
	}
	for _ in 0..FIND_ATTEMPTS {
		// SAFETY: The class name is a valid string, and the calls fail on a window that
		// closed in between.
		unsafe {
			if let Ok(tray_window) = FindWindowW(CLASS_NAME, None) {
				let mut process_id = 0;
				GetWindowThreadProcessId(tray_window, Some(&raw mut process_id));
				// Without the foreground right, the window flashes in the taskbar.
				let _ = AllowSetForegroundWindow(process_id);
				let _ = PostMessageW(
					Some(tray_window),
					OPEN_MESSAGE,
					WPARAM::default(),
					LPARAM::default(),
				);
				break;
			}
		}
		thread::sleep(FIND_INTERVAL);
	}
	true
}

struct TrayState {
	main_window: WindowHandle,
	requests: Arc<Requests>,
	/// Where the user asked for the menu, in physical pixels.
	menu_anchor: POINT,
	/// Windows sends this message after Explorer restarted, without the icons.
	taskbar_created_message: u32,
}

thread_local! {
	static STATE: RefCell<Option<TrayState>> = const { RefCell::new(None) };
}

fn run_tray_thread(
	main_window: WindowHandle,
	requests: Arc<Requests>,
	started: &mpsc::Sender<Option<WindowHandle>>,
) {
	// SAFETY: The message name is a valid string.
	let taskbar_created_message =
		unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
	STATE.set(Some(TrayState {
		main_window,
		requests,
		menu_anchor: POINT::default(),
		taskbar_created_message,
	}));
	let tray_window =
		create_tray_window().ok().filter(|tray_window| add_icon(*tray_window).is_ok());
	// The window that waits for the result may already be closed.
	let _ =
		started
			.send(tray_window.map(|window| {
				WindowHandle(window.0.expose_provenance().cast_signed())
			}));
	if tray_window.is_none() {
		return;
	}
	let mut message = MSG::default();
	// SAFETY: The message outlives each call. The loop ends with the thread.
	unsafe {
		while GetMessageW(&raw mut message, None, 0, 0).as_bool() {
			DispatchMessageW(&raw const message);
		}
	}
}

/// The window is never shown. A message-only window would miss the restart of
/// Explorer.
fn create_tray_window() -> windows::core::Result<HWND> {
	// SAFETY: The class and its name live as long as the process, and the window
	// belongs to this thread.
	unsafe {
		let module = GetModuleHandleW(None)?;
		let class = WNDCLASSW {
			lpfnWndProc: Some(follow_message),
			hInstance: module.into(),
			lpszClassName: CLASS_NAME,
			..WNDCLASSW::default()
		};
		RegisterClassW(&raw const class);
		CreateWindowExW(
			WINDOW_EX_STYLE::default(),
			CLASS_NAME,
			PCWSTR::null(),
			WS_OVERLAPPED,
			0,
			0,
			0,
			0,
			None,
			None,
			Some(module.into()),
			None,
		)
	}
}

extern "system" fn follow_message(
	tray_window: HWND,
	message: u32,
	wparam: WPARAM,
	lparam: LPARAM,
) -> LRESULT {
	let (main_window, taskbar_created_message) = STATE.with_borrow(|state| {
		state.as_ref().map_or((None, 0), |state| {
			(Some(state.main_window), state.taskbar_created_message)
		})
	});
	if message == taskbar_created_message && message != 0 {
		// The app stays reachable by a second start if the icon is refused.
		let _ = add_icon(tray_window);
		return LRESULT(0);
	}
	match (message, main_window) {
		(ICON_MESSAGE, Some(main_window)) => {
			match u32::from(low_word(lparam.0)) {
				NIN_SELECT | NIN_KEYSELECT => main_window.show(),
				WM_CONTEXTMENU => request_menu(wparam),
				_ => {},
			}
			LRESULT(0)
		},
		(OPEN_MESSAGE, Some(main_window)) => {
			main_window.show();
			LRESULT(0)
		},
		(EXIT_MESSAGE, _) => {
			exit(tray_window);
			LRESULT(0)
		},
		// Windows sends it to every top-level window, also a hidden one.
		(WM_POWERBROADCAST, _) => {
			if wparam.0 == PBT_APMRESUMEAUTOMATIC as usize {
				STATE.with_borrow(|state| {
					if let Some(state) = state {
						state.requests.has_resumed.store(true, Relaxed);
					}
				});
			}
			// SAFETY: The arguments are those that Windows passed.
			unsafe { DefWindowProcW(tray_window, message, wparam, lparam) }
		},
		(SHOW_MENU_MESSAGE, _) => {
			let anchor = STATE.with_borrow(|state| {
				state.as_ref().map_or_else(POINT::default, |state| state.menu_anchor)
			});
			let menu = WindowHandle(wparam.0.cast_signed());
			let (width, height) = (low_word(lparam.0), low_word(lparam.0 >> 16));
			show_menu(menu, width.into(), height.into(), anchor);
			LRESULT(0)
		},
		// SAFETY: The arguments are those that Windows passed.
		_ => unsafe { DefWindowProcW(tray_window, message, wparam, lparam) },
	}
}

#[expect(clippy::cast_sign_loss, reason = "The mask keeps 16 bits.")]
#[expect(clippy::cast_possible_truncation, reason = "The mask keeps 16 bits.")]
fn low_word(value: isize) -> u16 {
	(value & 0xFFFF) as u16
}

/// The words are the signed position of the icon or the pointer.
fn request_menu(position: WPARAM) {
	let position = position.0.cast_signed();
	STATE.with_borrow_mut(|state| {
		if let Some(state) = state {
			state.menu_anchor = POINT {
				x: low_word(position).cast_signed().into(),
				y: low_word(position >> 16).cast_signed().into(),
			};
			state.requests.is_menu_requested.store(true, Relaxed);
		}
	});
}

/// Shows the menu window of the app at the icon. Its size is in logical pixels.
fn show_menu(menu: WindowHandle, width: i32, height: i32, anchor: POINT) {
	// SAFETY: A stale handle only makes the calls fail, and the output values outlive
	// each call.
	unsafe {
		let monitor = MonitorFromPoint(anchor, MONITOR_DEFAULTTONEAREST);
		let mut monitor_info = MONITORINFO {
			cbSize: u32::try_from(size_of::<MONITORINFO>()).unwrap_or(0),
			..MONITORINFO::default()
		};
		if !GetMonitorInfoW(monitor, &raw mut monitor_info).as_bool() {
			return;
		}
		let (mut dpi, mut dpi_y) = (USER_DEFAULT_SCREEN_DPI, 0);
		// Without the scale of the monitor, the menu has its size at 100%.
		let _ =
			GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &raw mut dpi, &raw mut dpi_y);
		let area = monitor_info.rcWork;
		let scaled = |length: i32| {
			length * dpi.cast_signed() / USER_DEFAULT_SCREEN_DPI.cast_signed()
		};
		let width = scaled(width).min(area.right - area.left);
		let height = scaled(height).min(area.bottom - area.top);
		let x = anchor.x.clamp(area.left, area.right - width);
		let y = (anchor.y - height).clamp(area.top, area.bottom - height);
		// GPUI gives every window a frame.
		SetWindowLongPtrW(
			menu.hwnd(),
			GWL_STYLE,
			isize::try_from(WS_POPUP.0).unwrap_or(0),
		);
		// The first move lets the window follow the scale of the monitor, which
		// changes its size.
		let _ = SetWindowPos(
			menu.hwnd(),
			Some(HWND_TOPMOST),
			x,
			y,
			0,
			0,
			SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
		);
		let _ = SetWindowPos(
			menu.hwnd(),
			Some(HWND_TOPMOST),
			x,
			y,
			width,
			height,
			SWP_SHOWWINDOW,
		);
		// The menu closes when it loses the foreground.
		let _ = SetForegroundWindow(menu.hwnd());
	}
}

fn exit(tray_window: HWND) {
	let icon = icon_of(tray_window);
	// SAFETY: The icon data outlives the call. Without the removal, the icon would
	// stay until the pointer moves over it.
	unsafe {
		let _ = Shell_NotifyIconW(NIM_DELETE, &raw const icon);
		PostQuitMessage(0);
	}
	STATE.with_borrow(|state| {
		if let Some(state) = state {
			state.requests.is_exit_requested.store(true, Relaxed);
		}
	});
}

fn add_icon(tray_window: HWND) -> windows::core::Result<()> {
	let mut icon = icon_of(tray_window);
	icon.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP;
	icon.uCallbackMessage = ICON_MESSAGE;
	icon.hIcon = load_icon()?;
	// The last element stays 0, which ends the text.
	let capacity = icon.szTip.len() - 1;
	for (target, unit) in
		icon.szTip[..capacity].iter_mut().zip(metadata::DISPLAY_NAME.encode_utf16())
	{
		*target = unit;
	}
	icon.Anonymous.uVersion = NOTIFYICON_VERSION_4;
	// SAFETY: The icon data outlives both calls.
	unsafe {
		Shell_NotifyIconW(NIM_ADD, &raw const icon).ok()?;
		Shell_NotifyIconW(NIM_SETVERSION, &raw const icon).ok()
	}
}

fn icon_of(tray_window: HWND) -> NOTIFYICONDATAW {
	NOTIFYICONDATAW {
		cbSize: u32::try_from(size_of::<NOTIFYICONDATAW>()).unwrap_or(0),
		hWnd: tray_window,
		uID: ICON_ID,
		..NOTIFYICONDATAW::default()
	}
}

fn load_icon() -> windows::core::Result<HICON> {
	// SAFETY: The resource belongs to the executable, and a shared icon lives as long
	// as the process.
	let icon = unsafe {
		LoadImageW(
			Some(GetModuleHandleW(None)?.into()),
			ICON_RESOURCE,
			IMAGE_ICON,
			GetSystemMetrics(SM_CXSMICON),
			GetSystemMetrics(SM_CYSMICON),
			LR_SHARED,
		)?
	};
	Ok(HICON(icon.0))
}
