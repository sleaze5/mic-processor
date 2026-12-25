use gpui::{Context, Div, div, prelude::*};
use mic_processor::metadata;
use mic_processor::updates::{Release, UpdateCheck, check_for_update};

use super::MainWindow;
use super::assets::Icon;
use super::controls::{
	Tone, icon_button, muted_text, pane_row, primary_button, row_icon, toned_text,
};
use super::help::Help;

#[derive(Default)]
pub(super) enum UpdateCheckState {
	#[default]
	NotChecked,
	Checking,
	UpToDate,
	Available(Release),
	Failed,
}

impl MainWindow {
	/// The version, the result of the last check, and the next action.
	pub(super) fn render_update_check(&self, cx: &Context<Self>) -> Div {
		let version = format!("Version {}", metadata::VERSION);
		let row = pane_row(
			row_icon("Version", Icon::Info),
			div().flex_1().min_w_0().child(version),
		);
		let check = |label: &'static str| {
			icon_button("update-check", Icon::Refresh, label)
				.help(Help::new(
					"Check for updates",
					"Asks GitHub for the newest release. The app never asks on its own.",
				))
				.on_click(cx.listener(|main_window, _, _, cx| {
					main_window.check_for_updates(cx);
				}))
		};
		match &self.update_check {
			UpdateCheckState::NotChecked => row.child(check("Check for updates")),
			UpdateCheckState::Checking => row.child(muted_text("Checking…")),
			UpdateCheckState::UpToDate => row
				.child(toned_text("Up to date", Tone::Good))
				.child(check("Check again")),
			UpdateCheckState::Failed => row
				.child(toned_text("Could not check", Tone::Warning))
				.child(check("Try again")),
			UpdateCheckState::Available(release) => {
				let page_url = release.page_url.clone();
				let label = format!("Download {}", release.tag);
				row.child(
					primary_button("update-download", label.clone())
						.help(Help::new(
							label,
							"Opens the page of the release in your browser.",
						))
						.on_click(
							cx.listener(move |_, _, _, cx| cx.open_url(&page_url)),
						),
				)
			},
		}
	}

	fn check_for_updates(&mut self, cx: &mut Context<Self>) {
		self.update_check = UpdateCheckState::Checking;
		cx.notify();
		let check = cx.background_executor().spawn(async { check_for_update() });
		cx.spawn(async move |this, cx| {
			let outcome = check.await;
			this.update(cx, |main_window, cx| {
				main_window.controller.log_update_check(&outcome);
				main_window.update_check = match outcome {
					Ok(UpdateCheck::UpToDate) => UpdateCheckState::UpToDate,
					Ok(UpdateCheck::Available(release)) => {
						UpdateCheckState::Available(release)
					},
					Err(_) => UpdateCheckState::Failed,
				};
				cx.notify();
			})
			.ok();
		})
		.detach();
	}
}
