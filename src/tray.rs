use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use mic_processor::metadata;
use windows::Win32::Foundation::{
	COLORREF, ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, RECT,
	WPARAM,
};
use windows::Win32::Graphics::Gdi::{
	GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY,
	MONITORINFO, MonitorFromPoint, MonitorFromWindow,
};
use windows::Win32::System::Com::{
	CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::{
	ITaskbarList3, NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE,
	NIM_MODIFY, NIM_SETVERSION, NIN_SELECT, NOTIFYICON_VERSION_4, NOTIFYICONDATAW,
	Shell_NotifyIconW, TaskbarList,
};
use windows::Win32::UI::WindowsAndMessaging::{
	AllowSetForegroundWindow, CreateWindowExW, DefWindowProcW, DispatchMessageW,
	FindWindowW, GWL_EXSTYLE, GWL_STYLE, GetForegroundWindow, GetMessageW,
	GetSystemMetrics, GetWindowLongPtrW, GetWindowThreadProcessId, HICON, HWND_TOPMOST,
	IMAGE_ICON, IsIconic, IsWindowVisible, LR_SHARED, LWA_ALPHA, LoadImageW, MSG,
	PBT_APMRESUMEAUTOMATIC, PostMessageW, PostQuitMessage, RegisterClassW,
	RegisterWindowMessageW, SM_CXSMICON, SM_CYSMICON, SW_HIDE, SW_RESTORE, SW_SHOW,
	SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOSIZE, SWP_SHOWWINDOW, SetForegroundWindow,
	SetLayeredWindowAttributes, SetWindowLongPtrW, SetWindowPos, ShowWindowAsync,
	USER_DEFAULT_SCREEN_DPI, WINDOW_EX_STYLE, WM_APP, WM_CONTEXTMENU,
	WM_POWERBROADCAST, WM_USER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
	WS_EX_TRANSPARENT, WS_OVERLAPPED, WS_POPUP,
};
use windows::core::{HSTRING, PCWSTR, w};

const CLASS_NAME: PCWSTR = w!("MicProcessorTray");
const ICON_ID: u32 = 1;
// `winresource` in `build.rs` embeds the icons as these resources.
const ICON_RESOURCE: PCWSTR = PCWSTR(std::ptr::without_provenance(1));
const MUTED_ICON_RESOURCE: PCWSTR = PCWSTR(std::ptr::without_provenance(2));
const MUTE_BADGE_RESOURCE: PCWSTR = PCWSTR(std::ptr::without_provenance(3));
const ICON_MESSAGE: u32 = WM_APP + 1;
const OPEN_MESSAGE: u32 = WM_APP + 2;
const EXIT_MESSAGE: u32 = WM_APP + 3;
const SHOW_MENU_MESSAGE: u32 = WM_APP + 4;
const MUTE_MESSAGE: u32 = WM_APP + 5;
/// A Shell constant that the `windows` crate lacks.
const NIN_KEYSELECT: u32 = WM_USER + 1;
/// A starting instance has no tray window yet.
const FIND_ATTEMPTS: u32 = 20;
const FIND_INTERVAL: Duration = Duration::from_millis(100);

#[derive(Clone, Copy)]
pub struct WindowHandle(pub isize);

impl WindowHandle {
	pub fn hide(self) {
		// SAFETY: A stale handle only fails. The result is the old visibility.
		let _ = unsafe { ShowWindowAsync(self.hwnd(), SW_HIDE) };
	}

	pub fn is_visible(self) -> bool {
		// SAFETY: A stale handle only gives false.
		unsafe { IsWindowVisible(self.hwnd()).as_bool() }
	}

	pub fn is_shown(self) -> bool {
		// SAFETY: A stale handle only gives false.
		self.is_visible() && !unsafe { IsIconic(self.hwnd()).as_bool() }
	}

	/// Shows the window in the middle of the screen of the foreground app, above it
	/// and without the focus. Clicks pass through to the windows below.
	pub fn show_overlay(self, logical_width: i16, logical_height: i16) {
		// SAFETY: Without a foreground window, the primary monitor serves.
		let monitor = unsafe {
			MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY)
		};
		let Some(layout) = MonitorLayout::of(monitor) else {
			return;
		};
		let area = layout.bounds;
		let width = layout.scaled(logical_width.into()).min(area.right - area.left);
		let height = layout.scaled(logical_height.into()).min(area.bottom - area.top);
		let x = area.left + (area.right - area.left - width) / 2;
		let y = (area.top + (area.bottom - area.top) * 3 / 4 - height / 2)
			.min(area.bottom - height);
		// SAFETY: A stale handle only fails.
		unsafe {
			let style = GetWindowLongPtrW(self.hwnd(), GWL_EXSTYLE);
			let click_through = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE;
			SetWindowLongPtrW(
				self.hwnd(),
				GWL_EXSTYLE,
				style | isize::try_from(click_through.0).unwrap_or(0),
			);
			let _ = SetLayeredWindowAttributes(
				self.hwnd(),
				COLORREF(0),
				u8::MAX,
				LWA_ALPHA,
			);
		}
		place_popup(
			self,
			RECT { left: x, top: y, right: x + width, bottom: y + height },
		);
	}

	fn show(self) {
		// SAFETY: A stale handle only fails. A refused foreground only flashes.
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

#[derive(Default)]
struct Requests {
	is_menu_requested: AtomicBool,
	is_exit_requested: AtomicBool,
	has_resumed: AtomicBool,
}

pub struct Tray {
	window: WindowHandle,
	requests: Arc<Requests>,
}

impl Tray {
	/// `None` when Windows refuses the icon, and then the window must not hide.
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

	pub fn is_exit_requested(&self) -> bool {
		self.requests.is_exit_requested.load(Relaxed)
	}

	pub fn take_resume(&self) -> bool {
		self.requests.has_resumed.swap(false, Relaxed)
	}

	pub fn take_menu_request(&self) -> bool {
		self.requests.is_menu_requested.swap(false, Relaxed)
	}

	pub fn show_menu(
		&self,
		menu: WindowHandle,
		logical_width: i16,
		logical_height: i16,
	) {
		let size = (isize::from(logical_height) << 16) | isize::from(logical_width);
		self.post(SHOW_MENU_MESSAGE, WPARAM(menu.0.cast_unsigned()), LPARAM(size));
	}

	/// Shows the mute on the tray icon and on the taskbar button of the main window.
	/// A hidden window loses its button, so call it again after each show.
	pub fn show_mute(&self, is_muted: bool) {
		self.post(MUTE_MESSAGE, WPARAM(usize::from(is_muted)), LPARAM::default());
	}

	pub fn open_main_window(&self) {
		self.post(OPEN_MESSAGE, WPARAM::default(), LPARAM::default());
	}

	pub fn exit(&self) {
		self.post(EXIT_MESSAGE, WPARAM::default(), LPARAM::default());
	}

	fn post(&self, message: u32, wparam: WPARAM, lparam: LPARAM) {
		// SAFETY: The values are plain, and a stale handle only fails.
		let _ =
			unsafe { PostMessageW(Some(self.window.hwnd()), message, wparam, lparam) };
	}
}

/// `false` when this is the only instance, which it stays until it exits.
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
		// SAFETY: The class name is valid, and a closed window only fails.
		unsafe {
			if let Ok(tray_window) = FindWindowW(CLASS_NAME, None) {
				let mut process_id = 0;
				GetWindowThreadProcessId(tray_window, Some(&raw mut process_id));
				// Without the foreground right, the window only flashes in the taskbar.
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
	menu_anchor: POINT,
	/// Explorer sends it after a restart, which drops the icons.
	taskbar_created_message: u32,
	is_muted: bool,
	taskbar: Option<ITaskbarList3>,
}

thread_local! {
	static STATE: RefCell<Option<TrayState>> = const { RefCell::new(None) };
}

fn run_tray_thread(
	main_window: WindowHandle,
	requests: Arc<Requests>,
	started: &mpsc::Sender<Option<WindowHandle>>,
) {
	// SAFETY: The message name is a valid string, and the apartment ends with the
	// thread.
	let taskbar_created_message = unsafe {
		let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
		RegisterWindowMessageW(w!("TaskbarCreated"))
	};
	STATE.set(Some(TrayState {
		main_window,
		requests,
		menu_anchor: POINT::default(),
		taskbar_created_message,
		is_muted: false,
		taskbar: None,
	}));
	let tray_window =
		create_tray_window().ok().filter(|tray_window| add_icon(*tray_window).is_ok());
	// The waiting window may already be closed.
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

/// A message-only window would miss the restart of Explorer.
fn create_tray_window() -> windows::core::Result<HWND> {
	// SAFETY: The class lives with the process, and the window belongs to this thread.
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
		// Windows sends it to every top-level window, hidden ones too.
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
		(MUTE_MESSAGE, Some(main_window)) => {
			show_mute(tray_window, main_window, wparam.0 != 0);
			LRESULT(0)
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

fn show_menu(
	menu: WindowHandle,
	logical_width: i32,
	logical_height: i32,
	anchor: POINT,
) {
	// SAFETY: A point always has a nearest monitor.
	let monitor = unsafe { MonitorFromPoint(anchor, MONITOR_DEFAULTTONEAREST) };
	let Some(layout) = MonitorLayout::of(monitor) else {
		return;
	};
	let area = layout.work_area;
	let width = layout.scaled(logical_width).min(area.right - area.left);
	let height = layout.scaled(logical_height).min(area.bottom - area.top);
	let x = anchor.x.clamp(area.left, area.right - width);
	let y = (anchor.y - height).clamp(area.top, area.bottom - height);
	place_popup(menu, RECT { left: x, top: y, right: x + width, bottom: y + height });
	// SAFETY: A stale handle only fails. The menu closes when it loses the foreground.
	let _ = unsafe { SetForegroundWindow(menu.hwnd()) };
}

struct MonitorLayout {
	bounds: RECT,
	work_area: RECT,
	dpi: u32,
}

impl MonitorLayout {
	fn of(monitor: HMONITOR) -> Option<Self> {
		let mut monitor_info = MONITORINFO {
			cbSize: u32::try_from(size_of::<MONITORINFO>()).unwrap_or(0),
			..MONITORINFO::default()
		};
		let (mut dpi, mut dpi_y) = (USER_DEFAULT_SCREEN_DPI, 0);
		// SAFETY: The outputs outlive each call. A stale monitor only fails.
		unsafe {
			if !GetMonitorInfoW(monitor, &raw mut monitor_info).as_bool() {
				return None;
			}
			// On failure, the default DPI keeps the size at 100%.
			let _ = GetDpiForMonitor(
				monitor,
				MDT_EFFECTIVE_DPI,
				&raw mut dpi,
				&raw mut dpi_y,
			);
		}
		Some(Self {
			bounds: monitor_info.rcMonitor,
			work_area: monitor_info.rcWork,
			dpi,
		})
	}

	fn scaled(&self, logical_length: i32) -> i32 {
		logical_length * self.dpi.cast_signed() / USER_DEFAULT_SCREEN_DPI.cast_signed()
	}
}

/// Places the window above all windows that are not topmost, without the focus.
fn place_popup(window: WindowHandle, bounds: RECT) {
	let (width, height) = (bounds.right - bounds.left, bounds.bottom - bounds.top);
	// SAFETY: A stale handle only fails.
	unsafe {
		// GPUI gives every window a frame.
		SetWindowLongPtrW(
			window.hwnd(),
			GWL_STYLE,
			isize::try_from(WS_POPUP.0).unwrap_or(0),
		);
		// The first move applies the scale of the monitor, which changes the size.
		let _ = SetWindowPos(
			window.hwnd(),
			Some(HWND_TOPMOST),
			bounds.left,
			bounds.top,
			0,
			0,
			SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
		);
		let _ = SetWindowPos(
			window.hwnd(),
			Some(HWND_TOPMOST),
			bounds.left,
			bounds.top,
			width,
			height,
			SWP_SHOWWINDOW | SWP_NOACTIVATE,
		);
	}
}

fn exit(tray_window: HWND) {
	let icon = icon_of(tray_window);
	// SAFETY: The data outlives the call. A dead icon stays until hovered.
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
	icon.hIcon = load_icon(tray_icon_resource(is_muted()))?;
	let length_before_terminator = icon.szTip.len() - 1;
	for (target, unit) in icon.szTip[..length_before_terminator]
		.iter_mut()
		.zip(metadata::DISPLAY_NAME.encode_utf16())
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

fn show_mute(tray_window: HWND, main_window: WindowHandle, is_muted: bool) {
	let taskbar = STATE.with_borrow_mut(|state| {
		let state = state.as_mut()?;
		state.is_muted = is_muted;
		if state.taskbar.is_none() {
			// SAFETY: The tray thread initialized COM.
			state.taskbar = unsafe {
				CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER)
					.and_then(|taskbar: ITaskbarList3| {
						taskbar.HrInit().map(|()| taskbar)
					})
					.ok()
			};
		}
		state.taskbar.clone()
	});
	let mut icon = icon_of(tray_window);
	icon.uFlags = NIF_ICON;
	// A failure keeps the previous icon until the next change.
	if let Ok(handle) = load_icon(tray_icon_resource(is_muted)) {
		icon.hIcon = handle;
		// SAFETY: The icon data outlives the call.
		let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &raw const icon) };
	}
	let Some(taskbar) = taskbar else {
		return;
	};
	let (badge, description) = if is_muted {
		(load_icon(MUTE_BADGE_RESOURCE).unwrap_or_default(), w!("Muted"))
	} else {
		(HICON::default(), PCWSTR::null())
	};
	// SAFETY: A stale window handle only fails, and the taskbar copies the badge.
	let _ = unsafe { taskbar.SetOverlayIcon(main_window.hwnd(), badge, description) };
}

fn is_muted() -> bool {
	STATE.with_borrow(|state| state.as_ref().is_some_and(|state| state.is_muted))
}

fn tray_icon_resource(is_muted: bool) -> PCWSTR {
	if is_muted { MUTED_ICON_RESOURCE } else { ICON_RESOURCE }
}

fn load_icon(resource: PCWSTR) -> windows::core::Result<HICON> {
	// SAFETY: The resource is in the executable, and a shared icon is never freed.
	let icon = unsafe {
		LoadImageW(
			Some(GetModuleHandleW(None)?.into()),
			resource,
			IMAGE_ICON,
			GetSystemMetrics(SM_CXSMICON),
			GetSystemMetrics(SM_CYSMICON),
			LR_SHARED,
		)?
	};
	Ok(HICON(icon.0))
}
