use gpui::{Context, Div, Stateful, Window, div, prelude::*};

use super::controls::{
	Panel, Tone, badge, button, card, card_header, group_panel, switch, text_tooltip,
};
use super::{MainWindow, icons, theme};
use crate::app::RouteController;

impl MainWindow {
	pub(super) fn render_route(
		&mut self,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Panel {
		let trailing = div()
			.flex()
			.items_center()
			.gap_2()
			.when(self.has_fallen_back_to_shared(), |row| {
				row.child(badge("Fell back to Shared", Tone::Warning))
			})
			.child(self.render_mute(cx));
		let devices = ("Devices", self.render_devices(window, cx));
		let capture = ("Capture", self.render_capture(window, cx));
		let volume = ("Mute and volume in Windows", self.render_volume(cx));
		let column_width = theme::GROUP_MIN_WIDTH.to_pixels(window.rem_size());
		let fits = |column_count: f32| {
			window.viewport_size().width >= column_width * column_count
		};
		// Devices is the tallest group, so the other two share a column beside it.
		let columns = if fits(3.0) {
			vec![vec![devices], vec![capture], vec![volume]]
		} else if fits(2.0) {
			vec![vec![devices], vec![capture, volume]]
		} else {
			vec![vec![devices, capture, volume]]
		};
		card(card_header(&self.icon_font, icons::MICROPHONE, "Route", trailing)).child(
			div().flex().gap_2().children(columns.into_iter().map(|groups| {
				div().flex().flex_col().flex_1().min_w_0().gap_2().children(
					groups
						.into_iter()
						.map(|(title, rows)| group_panel(title).child(rows)),
				)
			})),
		)
	}

	fn render_mute(&self, cx: &mut Context<Self>) -> impl IntoElement {
		let is_muted = self.controller.is_output_muted();
		let (label, tooltip) = if is_muted {
			(
				"Unmute",
				"Sends the processed signal again, and gives the input device, the output device, and the virtual microphone in Windows their volume back and unmutes them",
			)
		} else {
			(
				"Mute",
				"Sends silence to the output device, and mutes the input device, the output device, and the virtual microphone in Windows at zero volume. They stay muted when another app unmutes them",
			)
		};
		div()
			.flex()
			.items_center()
			.gap_2()
			.when(is_muted, |row| row.child(badge("Muted", Tone::Warning)))
			.child(div().id("output-mute").tooltip(text_tooltip(tooltip)).child(
				button("output-mute-button", label).on_click(cx.listener(
					move |main_window, _, _, cx| {
						main_window.controller.set_output_muted(!is_muted);
						cx.notify();
					},
				)),
			))
	}

	fn render_volume(&self, cx: &mut Context<Self>) -> Div {
		let settings = self.controller.settings();
		let has_virtual_microphone = settings
			.cable
			.as_ref()
			.is_some_and(|cable| cable.virtual_microphone.is_some());
		div()
			.flex()
			.flex_col()
			.gap_3()
			.child(self.render_mute_shortcut(cx))
			.child(kept_switch(
				"input-full-volume",
				"Keep the microphone at 100%",
				"Raises the recording volume of the microphone in Windows to 100% each time an app or Windows lowers it, so that the effects get its full level. It waits while the output is muted",
				settings.keeps_input_full_volume,
				RouteController::set_keeps_input_full_volume,
				cx,
			))
			.child(kept_switch(
				"input-unmuted",
				"Keep the microphone unmuted",
				"Unmutes the microphone in Windows each time an app or Windows mutes it. It waits while the output is muted",
				settings.keeps_input_unmuted,
				RouteController::set_keeps_input_unmuted,
				cx,
			))
			.when(has_virtual_microphone, |group| {
				group
					.child(kept_switch(
						"virtual-microphone-full-volume",
						"Keep the virtual microphone at 100%",
						"Raises the recording volume of the virtual microphone in Windows to 100% each time an app or Windows lowers it, so that apps record the processed level. It waits while the output is muted",
						settings.keeps_full_volume,
						RouteController::set_keeps_full_volume,
						cx,
					))
					.child(kept_switch(
						"virtual-microphone-unmuted",
						"Keep the virtual microphone unmuted",
						"Unmutes the virtual microphone in Windows each time an app or Windows mutes it. It waits while the output is muted",
						settings.keeps_virtual_microphone_unmuted,
						RouteController::set_keeps_virtual_microphone_unmuted,
						cx,
					))
			})
	}
}

fn kept_switch(
	id: &'static str,
	label: &'static str,
	tooltip: &'static str,
	is_on: bool,
	set: fn(&mut RouteController, bool),
	cx: &mut Context<MainWindow>,
) -> Stateful<Div> {
	div().id(id).flex().tooltip(text_tooltip(tooltip)).child(
		switch((id, 1_usize), label, is_on).on_click(cx.listener(
			move |main_window, _, _, cx| {
				set(&mut main_window.controller, !is_on);
				cx.notify();
			},
		)),
	)
}
