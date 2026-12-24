use gpui::{Context, Div, div, prelude::*};
use mic_processor::metadata;

use super::controls::{button, property_row, section, switch};
use super::help::Help;
use super::{MainWindow, theme};

impl MainWindow {
	/// The settings of the app itself, which no profile changes.
	pub(super) fn render_app_settings(&self, cx: &Context<Self>) -> Div {
		const STARTUP: &str = "Start with Windows";
		let starts_with_windows = self.controller.starts_with_windows();
		let startup = switch("start-with-windows", STARTUP, starts_with_windows)
			.help(Help::new(
				STARTUP,
				"Starts the app hidden in the notification area when you sign in to Windows.",
			))
			.on_click(cx.listener(move |main_window, _, _, cx| {
				main_window.controller.set_start_with_windows(!starts_with_windows);
				cx.notify();
			}));
		let sound_settings = button("open-sound-settings", "Open Sound settings")
			.help(Help::new(
				"Open Sound settings",
				"Opens the recording devices of Windows, such as to rename or disable one.",
			))
			.on_click(cx.listener(|main_window, _, _, cx| {
				main_window.controller.open_sound_settings();
				cx.notify();
			}));
		section("App", div())
			.child(property_row(
				"Mute shortcut",
				theme::LABEL_WIDTH,
				self.render_mute_shortcut(cx),
			))
			.children(self.render_shortcut_problem())
			.child(row(STARTUP).child(startup))
			.child(
				row(format!("Version {}", metadata::VERSION))
					.child(self.render_update_check(cx)),
			)
			.child(div().flex().flex_col().child(sound_settings))
	}
}

fn row(label: impl Into<gpui::SharedString>) -> Div {
	div()
		.flex()
		.items_center()
		.justify_between()
		.gap_2()
		.min_h(theme::CONTROL_HEIGHT)
		.child(div().text_color(theme::text_muted()).child(label.into()))
}
