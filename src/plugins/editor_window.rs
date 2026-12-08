use std::cell::Cell;
use std::sync::{Arc, OnceLock};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows::Win32::UI::WindowsAndMessaging::{
	CW_USEDEFAULT, CallNextHookEx, CreateWindowExW, DefWindowProcW, DestroyWindow,
	GA_ROOT, GCW_ATOM, GWL_EXSTYLE, GWL_STYLE, GWLP_USERDATA, GetAncestor,
	GetClassLongPtrW, GetWindowLongPtrW, GetWindowRect, IDC_ARROW, KillTimer,
	LoadCursorW, MSG, PM_REMOVE, RegisterClassW, SIZE_MINIMIZED, SW_SHOW,
	SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
	SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos, SetWindowsHookExW,
	ShowWindow, TranslateMessage, USER_DEFAULT_SCREEN_DPI, WH_GETMESSAGE,
	WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLOSE, WM_DESTROY, WM_DPICHANGED, WM_KEYDOWN,
	WM_SIZE, WM_SYSKEYDOWN, WM_TIMER, WNDCLASSW, WS_CAPTION, WS_CLIPCHILDREN,
	WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU, WS_THICKFRAME,
};
use windows::core::{HSTRING, PCWSTR, w};

use super::processing::SharedInstance;
use super::{EditorSize, PluginError};

const CLASS_NAME: PCWSTR = w!("MicProcessorPluginEditor");
const IDLE_TIMER_ID: usize = 1;
// VST2 editors draw on their idle calls, so they need the refresh rate of a display.
const IDLE_INTERVAL_MILLISECONDS: u32 = 1000 / 60;
/// How far the editor opens from the top left corner of the window of the app, in
/// pixels at 96 DPI.
const OWNER_OFFSET: i32 = 48;

thread_local! {
	static HAS_KEY_TRANSLATION: Cell<bool> = const { Cell::new(false) };
}

struct WindowContext {
	shared: Arc<SharedInstance>,
	is_open: Cell<bool>,
	is_attached: Cell<bool>,
}

/// A native window that holds the editor of a plugin. It must stay on the UI thread,
/// because the message loop of GPUI dispatches its messages there.
pub(super) struct EditorWindow {
	window: HWND,
	context: Box<WindowContext>,
}

impl EditorWindow {
	pub fn open(
		shared: Arc<SharedInstance>,
		owner: isize,
		title: &str,
	) -> Result<Self, PluginError> {
		let class = register_class().ok_or(PluginError::NoEditor)?;
		translate_keys_of_editors();
		let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
		let context = Box::new(WindowContext {
			shared,
			is_open: Cell::new(true),
			is_attached: Cell::new(false),
		});
		let owner = HWND(owner as *mut _);
		let (x, y) = position_near(owner);
		// SAFETY: The class exists, and the owner is the window of the app.
		let window = unsafe {
			CreateWindowExW(
				WINDOW_EX_STYLE(0),
				PCWSTR(usize::from(class) as *const u16),
				&HSTRING::from(title),
				style | WS_CLIPCHILDREN,
				x,
				y,
				CW_USEDEFAULT,
				CW_USEDEFAULT,
				Some(owner),
				None,
				GetModuleHandleW(None).ok().map(Into::into),
				None,
			)
		}
		.map_err(|_| PluginError::NoEditor)?;
		// SAFETY: The context outlives the window, because `drop` destroys the window
		// first.
		unsafe {
			SetWindowLongPtrW(
				window,
				GWLP_USERDATA,
				std::ptr::from_ref(context.as_ref()) as isize,
			);
		}
		let editor = Self { window, context };
		let size = editor
			.context
			.shared
			.instance()
			.attach_editor(window, window_scale(window))?;
		editor.context.is_attached.set(true);
		// A VST3 editor tells whether it can resize only once it is attached.
		if editor.context.shared.instance().can_resize_editor() {
			let resizable = style | WS_CLIPCHILDREN | WS_THICKFRAME | WS_MAXIMIZEBOX;
			// SAFETY: The window exists. `resize_editor_window` applies the new frame.
			unsafe {
				SetWindowLongPtrW(
					window,
					GWL_STYLE,
					isize::try_from(resizable.0).unwrap_or(0),
				)
			};
		}
		resize_editor_window(window.0 as isize, size);
		// SAFETY: The window exists. The results are the old visibility and the timer
		// ID, and a missing timer only stops the idle calls.
		unsafe {
			SetTimer(Some(window), IDLE_TIMER_ID, IDLE_INTERVAL_MILLISECONDS, None);
			let _ = ShowWindow(window, SW_SHOW);
		}
		Ok(editor)
	}

	pub fn is_open(&self) -> bool {
		self.context.is_open.get()
	}

	pub fn bring_to_front(&self) {
		// SAFETY: An open window exists. A refusal of Windows leaves it behind.
		let _ = unsafe { SetForegroundWindow(self.window) };
	}
}

impl Drop for EditorWindow {
	fn drop(&mut self) {
		if self.is_open() {
			close(self.window, &self.context);
		}
	}
}

/// Opens the editor on the monitor of the window of the app, so that it starts at the
/// scale of that monitor.
fn position_near(owner: HWND) -> (i32, i32) {
	let mut bounds = RECT::default();
	// SAFETY: A stale handle only fails, and the default position serves.
	if unsafe { GetWindowRect(owner, &raw mut bounds) }.is_err() {
		return (CW_USEDEFAULT, CW_USEDEFAULT);
	}
	let offset = scaled(OWNER_OFFSET, window_scale(owner));
	(bounds.left + offset, bounds.top + offset)
}

/// The scale of the monitor of `window`, 1.0 at 96 DPI.
fn window_scale(window: HWND) -> f32 {
	// SAFETY: A stale handle only gives 0.
	let dpi = unsafe { GetDpiForWindow(window) };
	if dpi == 0 { 1.0 } else { dpi as f32 / USER_DEFAULT_SCREEN_DPI as f32 }
}

#[expect(
	clippy::cast_possible_truncation,
	reason = "The offset and the scale are small, so the product fits an i32."
)]
fn scaled(pixels: i32, scale: f32) -> i32 {
	(pixels as f32 * scale).round() as i32
}

/// Resizes the window so that its client area has `size`. Returns whether it did.
pub(super) fn resize_editor_window(window: isize, size: EditorSize) -> bool {
	if size.width <= 0 || size.height <= 0 {
		return false;
	}
	let window = HWND(window as *mut _);
	let mut bounds = RECT { left: 0, top: 0, right: size.width, bottom: size.height };
	// SAFETY: A stale handle only fails.
	unsafe {
		let style = WINDOW_STYLE(
			u32::try_from(GetWindowLongPtrW(window, GWL_STYLE)).unwrap_or(0),
		);
		let extended_style = WINDOW_EX_STYLE(
			u32::try_from(GetWindowLongPtrW(window, GWL_EXSTYLE)).unwrap_or(0),
		);
		if AdjustWindowRectExForDpi(
			&raw mut bounds,
			style,
			false,
			extended_style,
			GetDpiForWindow(window),
		)
		.is_err()
		{
			return false;
		}
		SetWindowPos(
			window,
			None,
			0,
			0,
			bounds.right - bounds.left,
			bounds.bottom - bounds.top,
			SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
		)
		.is_ok()
	}
}

fn close(window: HWND, context: &WindowContext) {
	if context.is_attached.replace(false) {
		context.shared.instance().detach_editor();
	}
	// SAFETY: The window belongs to this thread. A failure means it is already gone.
	let _ = unsafe { DestroyWindow(window) };
}

/// Returns the atom of the window class.
fn register_class() -> Option<u16> {
	static CLASS_ATOM: OnceLock<u16> = OnceLock::new();
	let atom = *CLASS_ATOM.get_or_init(|| {
		// SAFETY: The class only names this file's procedure and the arrow cursor.
		unsafe {
			let class = WNDCLASSW {
				lpfnWndProc: Some(follow_message),
				hInstance: GetModuleHandleW(None).map_or_default(Into::into),
				hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
				lpszClassName: CLASS_NAME,
				..WNDCLASSW::default()
			};
			RegisterClassW(&raw const class)
		}
	});
	(atom != 0).then_some(atom)
}

/// GPUI translates keys only for its own windows, so a plugin editor would get no
/// characters. This hook translates the keys of every editor window on the UI thread.
fn translate_keys_of_editors() {
	if HAS_KEY_TRANSLATION.replace(true) {
		return;
	}
	// SAFETY: The hook runs only on this thread, and stays for the life of the app.
	let hook = unsafe {
		SetWindowsHookExW(
			WH_GETMESSAGE,
			Some(translate_editor_key),
			None,
			GetCurrentThreadId(),
		)
	};
	if hook.is_err() {
		HAS_KEY_TRANSLATION.set(false);
	}
}

extern "system" fn translate_editor_key(
	code: i32,
	wparam: WPARAM,
	lparam: LPARAM,
) -> LRESULT {
	if code >= 0 && wparam.0 == PM_REMOVE.0 as usize {
		// SAFETY: `WH_GETMESSAGE` passes the message in `lparam`.
		let message = unsafe { &*(lparam.0 as *const MSG) };
		if matches!(message.message, WM_KEYDOWN | WM_SYSKEYDOWN)
			&& is_in_editor_window(message.hwnd)
		{
			// SAFETY: The message is the one that the loop dispatches next. The result
			// only says whether a character followed.
			let _ = unsafe { TranslateMessage(message) };
		}
	}
	// SAFETY: The hook passes the message on unchanged.
	unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

fn is_in_editor_window(window: HWND) -> bool {
	let Some(class_atom) = register_class() else {
		return false;
	};
	// SAFETY: A stale handle only gives no root and atom 0.
	unsafe {
		let root = GetAncestor(window, GA_ROOT);
		!root.is_invalid()
			&& GetClassLongPtrW(root, GCW_ATOM) == usize::from(class_atom)
	}
}

extern "system" fn follow_message(
	window: HWND,
	message: u32,
	wparam: WPARAM,
	lparam: LPARAM,
) -> LRESULT {
	// SAFETY: The user data is 0 or the context, which outlives the window.
	let context = unsafe {
		(GetWindowLongPtrW(window, GWLP_USERDATA) as *const WindowContext).as_ref()
	};
	match (message, context) {
		(WM_TIMER, Some(context)) if wparam.0 == IDLE_TIMER_ID => {
			context.shared.instance().idle_editor();
			LRESULT(0)
		},
		(WM_SIZE, Some(context))
			if context.is_attached.get() && wparam.0 != SIZE_MINIMIZED as usize =>
		{
			let (width, height) = client_size(lparam);
			context.shared.instance().resize_editor(EditorSize { width, height });
			LRESULT(0)
		},
		(WM_DPICHANGED, Some(context)) => {
			follow_scale_change(window, context, lparam);
			LRESULT(0)
		},
		(WM_CLOSE, Some(context)) => {
			close(window, context);
			LRESULT(0)
		},
		(WM_DESTROY, Some(context)) => {
			context.is_open.set(false);
			// SAFETY: The window exists until this message returns. A missing timer
			// needs no cleanup.
			unsafe {
				let _ = KillTimer(Some(window), IDLE_TIMER_ID);
				SetWindowLongPtrW(window, GWLP_USERDATA, 0);
			}
			LRESULT(0)
		},
		// SAFETY: Every other message gets the default handling.
		_ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
	}
}

/// Moves the window where Windows suggests on the new monitor, and sizes it for the
/// size that the editor has at the new scale. The suggested size would stretch an
/// editor that keeps its size.
fn follow_scale_change(window: HWND, context: &WindowContext, lparam: LPARAM) {
	// SAFETY: `WM_DPICHANGED` passes the suggested bounds in `lparam`.
	let suggested = unsafe { &*(lparam.0 as *const RECT) };
	// SAFETY: The window exists. A failure leaves it where it is.
	let _ = unsafe {
		SetWindowPos(
			window,
			None,
			suggested.left,
			suggested.top,
			0,
			0,
			SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
		)
	};
	if !context.is_attached.get() {
		return;
	}
	if let Some(size) = context.shared.instance().rescale_editor(window_scale(window)) {
		resize_editor_window(window.0 as isize, size);
	}
}

/// `WM_SIZE` packs the width in the low word and the height in the high word.
fn client_size(lparam: LPARAM) -> (i32, i32) {
	let [width_low, width_high, height_low, height_high, ..] = lparam.0.to_le_bytes();
	(
		i32::from(u16::from_le_bytes([width_low, width_high])),
		i32::from(u16::from_le_bytes([height_low, height_high])),
	)
}
