use std::time::Duration;

use gpui::{
	App, AsyncApp, Context, TitlebarOptions, Window, WindowHandle, WindowKind,
	WindowOptions, div, prelude::*, px,
};

use super::assets::Icon;
use super::controls::icon;
use super::{native_window, theme, windows_text_scale};

const SHOWN_FOR: Duration = Duration::from_millis(1200);
/// A change while the overlay shows hides it this long first, so that the change
/// is visible and the new state is drawn before it shows.
const REPLACE_GAP: Duration = Duration::from_millis(80);

/// Shows the new mute state centered, three quarters down the screen, above games
/// in a window or borderless.
pub async fn show(
	previous: Option<WindowHandle<MuteOverlay>>,
	is_muted: bool,
	cx: &mut AsyncApp,
) -> Option<WindowHandle<MuteOverlay>> {
	let show_in = |overlay: WindowHandle<MuteOverlay>, cx: &mut App| {
		overlay
			.update(cx, |overlay, window, cx| overlay.show(is_muted, window, cx))
			.is_ok()
			.then_some(overlay)
	};
	let reused = previous.and_then(|overlay| cx.update(|cx| show_in(overlay, cx)));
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
		.open_window(options, move |window, cx| {
			window.set_rem_size(px(theme::BASE_TEXT_SIZE * windows_text_scale()));
			cx.new(|_| MuteOverlay { is_muted, shown_count: 0 })
		})
		.await
		.ok()?;
	cx.update(|cx| show_in(overlay, cx))
}

pub struct MuteOverlay {
	is_muted: bool,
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
		let width = f32::from(theme::mute_overlay::WIDTH.to_pixels(rem_size).ceil());
		let height = f32::from(theme::mute_overlay::HEIGHT.to_pixels(rem_size).ceil());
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
			// A hidden window does not draw, so its first frame comes now.
			let _ = this.update(cx, |_, cx| cx.notify());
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
		let (icon_name, color, text) = if self.is_muted {
			(Icon::MicrophoneOff, theme::danger(), "Muted")
		} else {
			(Icon::Microphone, theme::accent(), "Unmuted")
		};
		div()
			.size_full()
			.flex()
			.items_center()
			.justify_center()
			.gap_2p5()
			.border_1()
			.border_color(theme::menu_border())
			.bg(theme::menu_background())
			.font_family(theme::FONT)
			.font_weight(theme::WEIGHT_STRONG)
			.text_size(theme::TEXT_BODY)
			.text_color(theme::text())
			.child(icon(icon_name, theme::mute_overlay::ICON_SIZE, color))
			.child(text)
	}
}
