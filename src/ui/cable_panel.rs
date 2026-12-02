//! The cable card: the output device, the virtual microphone, and the default
//! microphone of Windows.

use gpui::{AnyElement, Context, Div, Window, div, prelude::*};
use mic_processor::endpoints::{Endpoint, EndpointDirection, is_vb_audio_cable};

use super::controls::{
	SelectSetup, Tone, badge, button, card, card_header, field, icon, muted_text,
	notice, primary_button, select,
};
use super::input_panel::endpoint_option;
use super::{MainWindow, SelectId, formats, icons, theme};

impl MainWindow {
	pub(super) fn render_cable(&self, window: &Window, cx: &mut Context<Self>) -> Div {
		let settings = self.controller.settings();
		let output = self
			.controller
			.endpoint(settings.cable.as_ref().map(|cable| &cable.output));
		let has_virtual_microphone = settings
			.cable
			.as_ref()
			.is_some_and(|cable| cable.virtual_microphone.is_some());
		let roles = self.controller.default_roles();
		let status = match (
			has_virtual_microphone,
			roles.is_every_role(),
			roles.is_any_role(),
		) {
			(false, _, _) => badge("No virtual microphone", Tone::Warning),
			(true, true, _) => badge("Default microphone", Tone::Good),
			(true, false, true) => badge(partial_roles_text(roles), Tone::Warning),
			(true, false, false) => badge("Not the default microphone", Tone::Neutral),
		};
		card()
			.child(card_header(&self.icon_font, icons::SPEAKERS, "Cable", status))
			.child(
				div()
					.flex()
					.flex_wrap()
					.items_end()
					.gap_3()
					.child(
						div()
							.flex_grow()
							.flex_basis(theme::PICKER_MIN_WIDTH)
							.min_w_0()
							.child(field("Output device", self.render_output_picker(window, cx))),
					)
					.child(
						div()
							.flex()
							.flex_grow()
							.flex_basis(theme::PICKER_MIN_WIDTH)
							.min_w_0()
							.items_end()
							.gap_3()
							.child(
								icon(
									&self.icon_font,
									icons::ARROW_RIGHT,
									theme::text_faint(),
								)
								.h(theme::PICKER_HEIGHT),
							)
							.child(div().flex_1().min_w_0().child(field(
								"Virtual microphone",
								self.render_virtual_microphone_picker(window, cx),
							))),
					),
			)
			.child(muted_text(
				"The app plays into the output device. Discord, OBS, and other apps record the virtual microphone.",
			))
			.when(output.is_some_and(|output| !is_vb_audio_cable(output)), |card| {
				card.child(notice(
					&self.icon_font,
					"The output device is not a VB-Audio cable. If it plays through speakers, the microphone can pick it up and feed back.",
				))
			})
			.child(
				div()
					.flex()
					.flex_wrap()
					.gap_2()
					.when(has_virtual_microphone && !roles.is_every_role(), |actions| {
						actions.child(
							primary_button("set-default-microphone", "Set as default microphone")
								.on_click(cx.listener(|main_window, _, _, cx| {
									main_window.controller.set_virtual_microphone_as_default();
									cx.notify();
								})),
						)
					})
					.child(button("open-sound-settings", "Open Sound settings").on_click(
						cx.listener(|main_window, _, _, cx| {
							main_window.controller.open_sound_settings();
							cx.notify();
						}),
					)),
			)
	}

	fn render_output_picker(
		&self,
		window: &Window,
		cx: &mut Context<Self>,
	) -> AnyElement {
		let outputs: Vec<Endpoint> =
			self.controller.endpoints_in(EndpointDirection::Render).cloned().collect();
		let selected_output =
			self.controller.settings().cable.as_ref().map(|cable| cable.output.clone());
		let detail = match (
			self.controller.engine(),
			self.controller.endpoint(selected_output.as_ref()),
		) {
			(Some(engine), _) => formats::stream_format(engine.details().output_format),
			(None, Some(endpoint)) => formats::endpoint_format(endpoint),
			(None, None) => String::new(),
		};
		let setup = SelectSetup {
			id: "output-select",
			selected_label: self
				.endpoint_label(selected_output.as_ref(), "Select an output device"),
			selected_detail: Some(detail.into()),
			selected_index: outputs
				.iter()
				.position(|output| Some(&output.id) == selected_output.as_ref()),
			options: outputs.iter().map(endpoint_option).collect(),
			empty_text: "No output devices. Install VB-CABLE.",
			open_menu: self.open_menu_of(SelectId::Output),
			icon_font: self.icon_font.clone(),
		};
		select(
			setup,
			move |main_window: &mut Self, event, window, cx| {
				if let Some(index) =
					main_window.follow_select_event(SelectId::Output, event, window, cx)
				{
					main_window.controller.select_output(outputs[index].id.clone());
				}
			},
			window,
			cx,
		)
	}

	fn render_virtual_microphone_picker(
		&self,
		window: &Window,
		cx: &mut Context<Self>,
	) -> AnyElement {
		let microphones: Vec<Endpoint> =
			self.controller.endpoints_in(EndpointDirection::Capture).cloned().collect();
		let selected_microphone = self
			.controller
			.settings()
			.cable
			.as_ref()
			.and_then(|cable| cable.virtual_microphone.clone());
		let detail = self
			.controller
			.endpoint(selected_microphone.as_ref())
			.map(formats::endpoint_format)
			.unwrap_or_default();
		let setup = SelectSetup {
			id: "virtual-microphone-select",
			selected_label: self.endpoint_label(
				selected_microphone.as_ref(),
				"Select the virtual microphone",
			),
			selected_detail: Some(detail.into()),
			selected_index: microphones.iter().position(|microphone| {
				Some(&microphone.id) == selected_microphone.as_ref()
			}),
			options: microphones.iter().map(endpoint_option).collect(),
			empty_text: "No recording devices.",
			open_menu: self.open_menu_of(SelectId::VirtualMicrophone),
			icon_font: self.icon_font.clone(),
		};
		select(
			setup,
			move |main_window: &mut Self, event, window, cx| {
				if let Some(index) = main_window.follow_select_event(
					SelectId::VirtualMicrophone,
					event,
					window,
					cx,
				) {
					main_window
						.controller
						.select_virtual_microphone(microphones[index].id.clone());
				}
			},
			window,
			cx,
		)
	}
}

fn partial_roles_text(roles: mic_processor::endpoints::DefaultRoles) -> String {
	let role_names: Vec<&str> = [
		(roles.console, "console"),
		(roles.multimedia, "multimedia"),
		(roles.communications, "communications"),
	]
	.into_iter()
	.filter_map(|(is_default, role)| is_default.then_some(role))
	.collect();
	format!("Default for {}", role_names.join(" and "))
}
