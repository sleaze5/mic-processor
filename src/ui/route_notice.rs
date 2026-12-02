//! The notices above the cards: why the route does not run, and the result of
//! the last action.

use gpui::{Context, Div, prelude::*};

use super::MainWindow;
use super::controls::{button, notice};
use crate::app::RouteStatus;

impl MainWindow {
	pub(super) fn render_route_notice(&self, cx: &Context<Self>) -> Option<Div> {
		let (text, action_label) = match self.controller.status() {
			RouteStatus::Running => return None,
			RouteStatus::Blocked(blocker) => (blocker.to_string(), "Refresh devices"),
			RouteStatus::Failed(error) => (error.clone(), "Try again"),
		};
		let action = button("restart-route", action_label).on_click(cx.listener(
			|main_window, _, _, cx| {
				main_window.controller.refresh_endpoints();
				cx.notify();
			},
		));
		Some(notice(&self.icon_font, text).child(action))
	}

	pub(super) fn render_action_notice(&self, cx: &Context<Self>) -> Option<Div> {
		let text = self.controller.notice()?.to_owned();
		let dismiss = button("dismiss-notice", "Dismiss").on_click(cx.listener(
			|main_window, _, _, cx| {
				main_window.controller.dismiss_notice();
				cx.notify();
			},
		));
		Some(notice(&self.icon_font, text).child(dismiss))
	}
}
