use gpui::{AnyElement, Context, div, prelude::*};
use mic_processor::updates::{Release, UpdateCheck, check_for_update};

use super::MainWindow;
use super::controls::{Tone, button, muted_text, primary_button, toned_text};
use super::help::Help;
use super::keyboard::Control;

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
	/// The result of the last check, and the next action.
	pub(super) fn render_update_check(&self, cx: &Context<Self>) -> AnyElement {
		let check = |label: &'static str| {
			button("update-check", label)
				.help(Help::new(
					"Check for updates",
					"Asks GitHub for the newest release. The app never asks on its own.",
				))
				.on_click(cx.listener(|main_window, _, _, cx| {
					main_window.check_for_updates(cx);
				}))
		};
		match &self.update_check {
			UpdateCheckState::NotChecked => {
				check("Check for updates").into_any_element()
			},
			UpdateCheckState::Checking => muted_text("Checking…").into_any_element(),
			UpdateCheckState::UpToDate => {
				with_result("Up to date", Tone::Good, check("Check again"))
			},
			UpdateCheckState::Failed => {
				with_result("Could not check", Tone::Warning, check("Try again"))
			},
			UpdateCheckState::Available(release) => {
				let page_url = release.page_url.clone();
				let label = format!("Download {}", release.tag);
				primary_button("update-download", label.clone())
					.help(Help::new(
						label,
						"Opens the page of the release in your browser.",
					))
					.on_click(cx.listener(move |_, _, _, cx| cx.open_url(&page_url)))
					.into_any_element()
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

fn with_result(text: &'static str, tone: Tone, action: Control) -> AnyElement {
	div()
		.flex()
		.items_center()
		.gap_2p5()
		.child(toned_text(text, tone))
		.child(action)
		.into_any_element()
}
