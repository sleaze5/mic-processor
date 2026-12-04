use gpui::{AnyElement, Context, Div, SharedString, Window, div, prelude::*};
use mic_processor::endpoints::{Endpoint, EndpointDirection, EndpointId, is_vb_audio_cable};

use super::controls::{
	SelectOption, SelectSetup, button, field, muted_text, notice, select, switch,
	text_tooltip,
};
use super::{MainWindow, SelectId, formats, theme};

impl MainWindow {
	pub(super) fn render_devices(
		&mut self,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Div {
		let settings = self.controller.settings();
		let input = settings.input.clone();
		let output = settings.cable.as_ref().map(|cable| cable.output.clone());
		let output_endpoint = self.controller.endpoint(output.as_ref());
		let details =
			self.controller.engine().map(mic_processor::engine::Engine::details);
		let input_period = details.map(|details| {
			formats::period(
				details.capture_period_frames,
				details.input_format.sample_rate,
			)
		});
		let output_period = details.map(|details| {
			formats::period(
				details.render_period_frames,
				details.output_format.sample_rate,
			)
		});
		div()
			.flex()
			.flex_col()
			.gap_3()
			.child(field(
				"Input device",
				div()
					.flex()
					.flex_col()
					.gap_1()
					.child(self.render_input_picker(window, cx))
					.child(device_facts("input-facts", input_period, input.as_ref())),
			))
			.child(field(
				"Output device",
				div()
					.flex()
					.flex_col()
					.gap_1()
					.child(self.render_output_picker(window, cx))
					.child(device_facts("output-facts", output_period, output.as_ref())),
			))
			.when(output_endpoint.is_some_and(|output| !is_vb_audio_cable(output)), |group| {
				group.child(notice(
					&self.icon_font,
					"The output device is not a VB-Audio cable. If it plays through speakers, the microphone can pick it up and feed back.",
				))
			})
			.child(self.render_default_microphone(window, cx))
	}

	fn render_default_microphone(
		&self,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Div {
		let settings = self.controller.settings();
		let roles = self.controller.default_roles();
		let has_virtual_microphone = settings
			.cable
			.as_ref()
			.is_some_and(|cable| cable.virtual_microphone.is_some());
		let is_default_while_running = settings.is_default_while_running;
		let has_split_roles =
			self.controller.default_microphone().is_some() && !roles.is_every_role();
		div()
			.flex()
			.flex_col()
			.gap_3()
			.child(field(
				"Default microphone in Windows",
				div()
					.flex()
					.flex_col()
					.gap_1()
					.child(self.render_default_microphone_select(window, cx))
					.child(muted_text(
						"Other apps record this device unless you select another one in them.",
					)),
			))
			.when(has_virtual_microphone, |group| {
				group.child(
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
			.when(has_split_roles, |group| {
				group.child(notice(
					&self.icon_font,
					format!("{}. Windows uses another microphone for the rest.", partial_roles_text(roles)),
				))
			})
	}

	fn render_input_picker(
		&self,
		window: &Window,
		cx: &mut Context<Self>,
	) -> AnyElement {
		let inputs: Vec<Endpoint> =
			self.controller.endpoints_in(EndpointDirection::Capture).cloned().collect();
		let selected_input = self.controller.settings().input.clone();
		let selected_endpoint = self.controller.endpoint(selected_input.as_ref());
		let detail = match (self.controller.engine(), selected_endpoint) {
			(Some(engine), _) => formats::stream_format(engine.details().input_format),
			(None, Some(endpoint)) => formats::endpoint_format(endpoint),
			(None, None) => String::new(),
		};
		let setup = SelectSetup {
			id: "input-select".into(),
			selected_label: self
				.endpoint_label(selected_input.as_ref(), "Select an input device"),
			selected_detail: Some(detail.into()),
			selected_index: inputs
				.iter()
				.position(|input| Some(&input.id) == selected_input.as_ref()),
			options: inputs.iter().map(endpoint_option).collect(),
			empty_text: "No input devices. Connect a microphone.",
			open_menu: self.open_menu_of(SelectId::Input),
			should_open_upward: false,
			icon_font: self.icon_font.clone(),
		};
		select(
			setup,
			move |main_window: &mut Self, event, window, cx| {
				if let Some(index) =
					main_window.follow_select_event(SelectId::Input, event, window, cx)
				{
					main_window.is_custom_mix = false;
					main_window.controller.select_input(inputs[index].id.clone());
				}
			},
			window,
			cx,
		)
	}

	pub(super) fn endpoint_label(
		&self,
		id: Option<&EndpointId>,
		placeholder: &'static str,
	) -> SharedString {
		match (id, self.controller.endpoint(id)) {
			(_, Some(endpoint)) => endpoint.name.clone().into(),
			(Some(_), None) => "Not connected".into(),
			(None, None) => placeholder.into(),
		}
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

pub(super) fn endpoint_option(endpoint: &Endpoint) -> SelectOption {
	SelectOption {
		label: endpoint.name.clone().into(),
		detail: formats::endpoint_format(endpoint).into(),
		..SelectOption::default()
	}
}

/// The period of the running stream, and the endpoint ID, which the tooltip shows
/// whole.
fn device_facts(
	id: &'static str,
	period: Option<String>,
	endpoint: Option<&EndpointId>,
) -> impl IntoElement {
	let endpoint_text = endpoint.map(|endpoint| endpoint.as_str().to_owned());
	div()
		.id(id)
		.flex()
		.gap_3()
		.text_xs()
		.font_family(theme::MONOSPACE_FONT)
		.text_color(theme::text_faint())
		.children(
			period.map(|period| div().flex_none().child(format!("Period {period}"))),
		)
		.children(
			endpoint_text.clone().map(|text| div().min_w_0().truncate().child(text)),
		)
		.when_some(endpoint_text, |facts, text| {
			facts.tooltip(text_tooltip(format!("Endpoint ID {text}")))
		})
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
