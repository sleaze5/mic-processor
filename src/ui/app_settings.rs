use gpui::{Context, Div, div, prelude::*};

use super::MainWindow;
use super::assets::Icon;
use super::controls::{pane_row, row_icon, section, switch, warning_row};
use super::help::Help;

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
		section("App", div())
			.child(self.render_mute_shortcut(cx))
			.children(self.shortcut_problem().map(warning_row))
			.child(
				pane_row(
					row_icon("Startup", Icon::Power),
					div().flex_1().min_w_0().child(STARTUP),
				)
				.child(startup),
			)
			.child(self.render_update_check(cx))
	}
}
