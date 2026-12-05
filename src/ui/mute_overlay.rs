use std::time::Duration;

use gpui::{
	App, Context, SharedString, TitlebarOptions, Window, WindowHandle, WindowKind,
	WindowOptions, div, prelude::*, px,
};

use super::{icons, native_window, theme, windows_text_scale};

const SHOWN_FOR: Duration = Duration::from_millis(1200);
/// A change while the overlay shows hides it this long first, so that the change
/// is visible and the new state is drawn before it shows.
const REPLACE_GAP: Duration = Duration::from_millis(80);

/// Shows the new mute state centered, three quarters down the screen, above games
/// in a window or borderless.
pub fn show(
	previous: Option<WindowHandle<MuteOverlay>>,
	is_muted: bool,
	icon_font: SharedString,
	cx: &mut App,
) -> Option<WindowHandle<MuteOverlay>> {
	let reused = previous.filter(|overlay| {
		overlay
			.update(cx, |overlay, window, cx| overlay.show(is_muted, window, cx))
			.is_ok()
	});
	if reused.is_some() {
		return reused;
	}
	let options = WindowOptions {
		kind: WindowKind::PopUp,
		show: false,
		focus: false,
		is_resizable: false,
		titlebar: Some(TitlebarOptions::default()),
		..WindowOptions::default()
	};
	let overlay = cx
		.open_window(options, |window, cx| {
			window.set_rem_size(px(theme::BASE_TEXT_SIZE * windows_text_scale()));
			cx.new(|_| MuteOverlay { is_muted, icon_font, shown_count: 0 })
		})
		.ok()?;
	// The overlay was just opened.
	let _ =
		overlay.update(cx, |overlay, window, cx| overlay.show(is_muted, window, cx));
	Some(overlay)
}

pub struct MuteOverlay {
	is_muted: bool,
	icon_font: SharedString,
	/// Only the timer of the latest show hides the overlay.
	shown_count: u32,
}

impl MuteOverlay {
	#[expect(
		clippy::cast_possible_truncation,
		reason = "The overlay is smaller than 32767 pixels, and the cast saturates."
	)]
	fn show(&mut self, is_muted: bool, window: &Window, cx: &mut Context<Self>) {
		self.is_muted = is_muted;
		cx.notify();
		let Some(handle) = native_window(window) else {
			return;
		};
		let rem_size = window.rem_size();
		let width = f32::from(theme::MUTE_OVERLAY_WIDTH.to_pixels(rem_size).ceil());
		let height = f32::from(theme::MUTE_OVERLAY_HEIGHT.to_pixels(rem_size).ceil());
		let was_visible = handle.is_visible();
		if was_visible {
			handle.hide();
		}
		self.shown_count = self.shown_count.wrapping_add(1);
		let shown_count = self.shown_count;
		cx.spawn(async move |this, cx| {
			if was_visible {
				cx.background_executor().timer(REPLACE_GAP).await;
				let is_latest =
					this.read_with(cx, |overlay, _| overlay.shown_count == shown_count);
				if !is_latest.unwrap_or(false) {
					return;
				}
			}
			handle.show_overlay(width as i16, height as i16);
			cx.background_executor().timer(SHOWN_FOR).await;
			let is_latest =
				this.read_with(cx, |overlay, _| overlay.shown_count == shown_count);
			if is_latest.unwrap_or(false) {
				handle.hide();
			}
		})
		.detach();
	}
}

impl Render for MuteOverlay {
	fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
		let (glyph, color, text) = if self.is_muted {
			(icons::MICROPHONE_OFF, theme::danger(), "Muted")
		} else {
			(icons::MICROPHONE, theme::text(), "Unmuted")
		};
		div()
			.size_full()
			.flex()
			.items_center()
			.justify_center()
			.gap_2()
			.rounded(theme::RADIUS)
			.border_1()
			.border_color(theme::control_border())
			.bg(theme::surface())
			.text_sm()
			.text_color(theme::text())
			.child(
				div()
					.font_family(self.icon_font.clone())
					.text_size(theme::MUTE_OVERLAY_ICON_SIZE)
					.text_color(color)
					.child(glyph),
			)
			.child(text)
	}
}
