use gpui::{AnyElement, Context, SharedString, Window, div, prelude::*};
use mic_processor::endpoints::{Endpoint, EndpointDirection, EndpointId, is_vb_audio_cable};

use super::controls::{
	Panel, SelectOption, SelectSetup, button, device_box, field, flow_node, muted_text,
	notice, select, text_tooltip,
};
use super::route_panel::{node_facts, node_header};
use super::{MainWindow, SelectId, formats};
use crate::app::Microphone;

impl MainWindow {
	pub(super) fn render_input_node(
		&mut self,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Panel {
		let input = self.controller.settings().input.clone();
		let period = self.controller.engine().map(|engine| {
			let details = engine.details();
			formats::period(
				details.capture_period_frames,
				details.input_format.sample_rate,
			)
		});
		let picker = self.render_input_picker(window, cx);
		let channel_mix = self.render_channel_mix(window, cx);
		flow_node(node_header(
			"Input",
			device_facts("input-facts", period, input.as_ref()),
		))
		.child(picker)
		.child(self.render_capture_mode(cx))
		.child(channel_mix)
		.child(self.render_windows_microphone(
			Microphone::Input,
			"In Windows".into(),
			window,
			cx,
		))
	}

	pub(super) fn render_cable_node(
		&self,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Panel {
		let cable = self.controller.settings().cable.clone();
		let output = cable.as_ref().map(|cable| cable.output.clone());
		let output_endpoint = self.controller.endpoint(output.as_ref());
		let period = self.controller.engine().map(|engine| {
			let details = engine.details();
			formats::period(
				details.render_period_frames,
				details.output_format.sample_rate,
			)
		});
		let virtual_microphone = cable.and_then(|cable| cable.virtual_microphone);
		flow_node(node_header(
			"Cable",
			device_facts("output-facts", period, output.as_ref()),
		))
		.child(field("Output device", self.render_output_picker(window, cx)))
		.when(output_endpoint.is_some_and(|output| !is_vb_audio_cable(output)), |node| {
			node.child(notice(
				&self.icon_font,
				"The output device is not a VB-Audio cable. If it plays through speakers, the microphone can pick it up and feed back.",
			))
		})
		.child(match &virtual_microphone {
			Some(virtual_microphone) => {
				let detail = self
					.controller
					.endpoint(Some(virtual_microphone))
					.map(formats::endpoint_format)
					.unwrap_or_default();
				div()
					.flex()
					.flex_col()
					.gap_3()
					.child(field(
						"Virtual microphone",
						div()
							.flex()
							.flex_col()
							.gap_1()
							.child(device_box(
								self.endpoint_label(Some(virtual_microphone), ""),
								detail.into(),
							))
							.child(muted_text(
								"The other end of the cable. Select it in the apps that record you.",
							)),
					))
					.child(self.render_windows_microphone(
						Microphone::Virtual,
						"In Windows".into(),
						window,
						cx,
					))
			},
			None => muted_text("This output device has no virtual microphone that apps can record."),
		})
		.child(div().flex().child(
			button("open-sound-settings", "Open Sound settings").on_click(
				cx.listener(|main_window, _, _, cx| {
					main_window.controller.open_sound_settings();
					cx.notify();
				}),
			),
		))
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
}

pub(super) fn endpoint_option(endpoint: &Endpoint) -> SelectOption {
	SelectOption {
		label: endpoint.name.clone().into(),
		detail: formats::endpoint_format(endpoint).into(),
		..SelectOption::default()
	}
}

/// The period of the running stream. Its tooltip shows the endpoint ID.
fn device_facts(
	id: &'static str,
	period: Option<String>,
	endpoint: Option<&EndpointId>,
) -> impl IntoElement {
	let endpoint_text =
		endpoint.map(|endpoint| format!("Endpoint ID {}", endpoint.as_str()));
	node_facts(period.unwrap_or_default())
		.id(id)
		.when_some(endpoint_text, |facts, text| facts.tooltip(text_tooltip(text)))
}
