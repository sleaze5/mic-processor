use gpui::{AnyElement, Context, div, prelude::*};
use mic_processor::updates::{Release, UpdateCheck, check_for_update};

use super::MainWindow;
use super::controls::{Tone, button, toned_text};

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
	pub(super) fn render_update_check(&self, cx: &mut Context<Self>) -> AnyElement {
		let status = match &self.update_check {
			UpdateCheckState::NotChecked | UpdateCheckState::Available(_) => None,
			UpdateCheckState::Checking => {
				Some(toned_text("Checking for updates…", Tone::Neutral))
			},
			UpdateCheckState::UpToDate => Some(toned_text("Up to date", Tone::Neutral)),
			UpdateCheckState::Failed => {
				Some(toned_text("Could not check for updates", Tone::Warning))
			},
		};
		let action = match &self.update_check {
			UpdateCheckState::Checking => None,
			UpdateCheckState::Available(release) => {
				let page_url = release.page_url.clone();
				Some(
					button("update-download", format!("Download {}", release.tag))
						.on_click(
							cx.listener(move |_, _, _, cx| cx.open_url(&page_url)),
						),
				)
			},
			UpdateCheckState::NotChecked
			| UpdateCheckState::UpToDate
			| UpdateCheckState::Failed => {
				Some(button("update-check", "Check for updates").on_click(cx.listener(
					|main_window, _, _, cx| main_window.check_for_updates(cx),
				)))
			},
		};
		div()
			.flex()
			.flex_none()
			.items_center()
			.gap_2()
			.px_2()
			.children(status)
			.children(action)
			.into_any_element()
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
