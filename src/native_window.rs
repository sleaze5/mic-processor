use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
	GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY,
	MONITORINFO, MonitorFromPoint, MonitorFromWindow,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
	GWL_EXSTYLE, GWL_STYLE, GetForegroundWindow, GetWindowLongPtrW, HWND_TOPMOST,
	IsIconic, IsWindowVisible, LWA_ALPHA, SW_HIDE, SW_RESTORE, SW_SHOW,
	SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOSIZE, SWP_SHOWWINDOW, SetForegroundWindow,
	SetLayeredWindowAttributes, SetWindowLongPtrW, SetWindowPos, ShowWindowAsync,
	USER_DEFAULT_SCREEN_DPI, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TRANSPARENT,
	WS_POPUP,
};

#[derive(Clone, Copy)]
pub struct NativeWindow(pub isize);

impl NativeWindow {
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

	/// Shows the window above the anchor, inside the work area of its monitor.
	pub fn show_above(self, anchor: POINT, logical_width: i32, logical_height: i32) {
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
		place_popup(
			self,
			RECT { left: x, top: y, right: x + width, bottom: y + height },
		);
		// SAFETY: A stale handle only fails. The menu closes when it loses the
		// foreground.
		let _ = unsafe { SetForegroundWindow(self.hwnd()) };
	}

	pub fn show(self) {
		// SAFETY: A stale handle only fails. A refused foreground only flashes.
		unsafe {
			let command =
				if IsIconic(self.hwnd()).as_bool() { SW_RESTORE } else { SW_SHOW };
			let _ = ShowWindowAsync(self.hwnd(), command);
			let _ = SetForegroundWindow(self.hwnd());
		}
	}

	pub fn hwnd(self) -> HWND {
		HWND(std::ptr::with_exposed_provenance_mut(self.0.cast_unsigned()))
	}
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
fn place_popup(window: NativeWindow, bounds: RECT) {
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
