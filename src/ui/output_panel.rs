use gpui::{AnyElement, Context, Window, div, prelude::*};
use mic_processor::endpoints::{Endpoint, EndpointDirection, is_vb_audio_cable};

use super::controls::{
	Panel, SelectSetup, Tone, badge, button, card, card_header, field, muted_text,
	notice, select, switch, text_tooltip,
};
use super::input_panel::endpoint_option;
use super::{MainWindow, SelectId, formats, icons};

impl MainWindow {
	pub(super) fn render_output(
		&self,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Panel {
		let settings = self.controller.settings();
		let output = self
			.controller
			.endpoint(settings.cable.as_ref().map(|cable| &cable.output));
		let roles = self.controller.default_roles();
		let has_virtual_microphone = settings
			.cable
			.as_ref()
			.is_some_and(|cable| cable.virtual_microphone.is_some());
		let keeps_full_volume = settings.keeps_full_volume;
		let is_default_while_running = settings.is_default_while_running;
		let has_split_roles =
			self.controller.default_microphone().is_some() && !roles.is_every_role();
		card(card_header(&self.icon_font, icons::SPEAKERS, "Output", self.render_mute(cx)))
			.child(self.render_output_picker(window, cx))
			.child(self.render_mute_shortcut(cx))
			.when(has_virtual_microphone, |card| {
				card.child(
					div()
						.id("full-volume")
						.flex()
						.tooltip(text_tooltip(
							"Raises the recording volume of the virtual microphone in Windows to 100% each time an app or Windows lowers it, so that apps record the processed level. It never changes the mute",
						))
						.child(
							switch("full-volume-switch", "Keep the virtual microphone at 100%", keeps_full_volume)
								.on_click(cx.listener(move |main_window, _, _, cx| {
									main_window.controller.set_keeps_full_volume(!keeps_full_volume);
									cx.notify();
								})),
						),
				)
			})
			.when(output.is_some_and(|output| !is_vb_audio_cable(output)), |card| {
				card.child(notice(
					&self.icon_font,
					"The output device is not a VB-Audio cable. If it plays through speakers, the microphone can pick it up and feed back.",
				))
			})
			.child(field(
				"Default microphone in Windows",
				self.render_default_microphone_select(window, cx),
			))
			.child(muted_text(
				"Other apps record this device unless you select another one in them.",
			))
			.when(has_virtual_microphone, |card| {
				card.child(
					div()
						.id("default-while-running")
						.flex()
						.tooltip(text_tooltip(
							"At each start, after the route runs, Windows uses the virtual microphone as its default for every role. At exit, each role that still uses it gets its previous microphone back. A change that you make in the meantime stays",
						))
						.child(
							switch(
								"default-while-running-switch",
								"Make it the default while the app runs",
								is_default_while_running,
							)
							.on_click(cx.listener(move |main_window, _, _, cx| {
								main_window
									.controller
									.set_default_while_running(!is_default_while_running);
								cx.notify();
							})),
						),
				)
			})
			.child(div().flex().child(
				button("open-sound-settings", "Open Sound settings").on_click(
					cx.listener(|main_window, _, _, cx| {
						main_window.controller.open_sound_settings();
						cx.notify();
					}),
				),
			))
			.when(has_split_roles, |card| {
				card.child(notice(
					&self.icon_font,
					format!("{}. Windows uses another microphone for the rest.", partial_roles_text(roles)),
				))
			})
	}

	fn render_mute(&self, cx: &mut Context<Self>) -> impl IntoElement {
		let is_muted = self.controller.is_output_muted();
		let (label, tooltip) = if is_muted {
			(
				"Unmute output",
				"Sends the processed signal again and unmutes the output device and the virtual microphone in Windows",
			)
		} else {
			(
				"Mute output",
				"Sends silence to the output device and mutes it and the virtual microphone in Windows. They stay muted when another app unmutes them. Monitoring still plays",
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
			id: "output-select".into(),
			selected_label: self
				.endpoint_label(selected_output.as_ref(), "Select an output device"),
			selected_detail: Some(detail.into()),
			selected_index: outputs
				.iter()
				.position(|output| Some(&output.id) == selected_output.as_ref()),
			options: outputs.iter().map(endpoint_option).collect(),
			empty_text: "No output devices. Install VB-CABLE.",
			open_menu: self.open_menu_of(SelectId::Output),
			should_open_upward: false,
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

	fn render_default_microphone_select(
		&self,
		window: &Window,
		cx: &mut Context<Self>,
	) -> AnyElement {
		let microphones: Vec<Endpoint> =
			self.controller.endpoints_in(EndpointDirection::Capture).cloned().collect();
		let default_microphone = self.controller.default_microphone();
		let is_default_for_every_role = self.controller.default_roles().is_every_role();
		let setup = SelectSetup {
			id: "default-microphone-select".into(),
			selected_label: self
				.endpoint_label(default_microphone, "Select the default microphone"),
			selected_detail: None,
			selected_index: microphones
				.iter()
				.position(|microphone| Some(&microphone.id) == default_microphone)
				.filter(|_| is_default_for_every_role),
			options: microphones.iter().map(endpoint_option).collect(),
			empty_text: "No recording devices.",
			open_menu: self.open_menu_of(SelectId::DefaultMicrophone),
			should_open_upward: false,
			icon_font: self.icon_font.clone(),
		};
		select(
			setup,
			move |main_window: &mut Self, event, window, cx| {
				if let Some(index) = main_window.follow_select_event(
					SelectId::DefaultMicrophone,
					event,
					window,
					cx,
				) {
					main_window
						.controller
						.set_default_microphone(&microphones[index].id);
				}
			},
			window,
			cx,
		)
	}
}

fn partial_roles_text(roles: mic_processor::endpoints::DefaultRoles) -> String {
	let role_names: Vec<&str> = [
		(roles.is_console_default, "console"),
		(roles.is_multimedia_default, "multimedia"),
		(roles.is_communications_default, "communications"),
	]
	.into_iter()
	.filter_map(|(is_default, role)| is_default.then_some(role))
	.collect();
	format!("Default for {}", role_names.join(" and "))
}
