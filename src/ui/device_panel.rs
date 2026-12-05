use gpui::{AnyElement, Context, SharedString, Window, div, prelude::*};
use mic_processor::endpoints::{Endpoint, EndpointDirection, EndpointId, is_vb_audio_cable};
use mic_processor::engine::StreamFormat;

use super::controls::{
	Panel, SelectOption, SelectSetup, device_box, field, flow_node, muted_text, notice,
	select, text_tooltip,
};
use super::route_panel::{node_facts, node_header};
use super::{MainWindow, SelectId, formats};
use crate::app::Microphone;

struct EndpointPicker {
	select_id: SelectId,
	id: &'static str,
	direction: EndpointDirection,
	selected: Option<EndpointId>,
	/// The format of the running stream, which replaces the one that Windows reports.
	running_format: Option<StreamFormat>,
	placeholder: &'static str,
	empty_text: &'static str,
}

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
		.child(self.render_windows_microphone(Microphone::Input, window, cx))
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
						window,
						cx,
					))
			},
			None => muted_text("This output device has no virtual microphone that apps can record."),
		})
	}

	fn render_input_picker(
		&self,
		window: &Window,
		cx: &mut Context<Self>,
	) -> AnyElement {
		let picker = EndpointPicker {
			select_id: SelectId::Input,
			id: "input-select",
			direction: EndpointDirection::Capture,
			selected: self.controller.settings().input.clone(),
			running_format: self
				.controller
				.engine()
				.map(|engine| engine.details().input_format),
			placeholder: "Select an input device",
			empty_text: "No input devices. Connect a microphone.",
		};
		self.render_endpoint_picker(
			&picker,
			|main_window, input| {
				main_window.is_custom_mix = false;
				main_window.controller.select_input(input);
			},
			window,
			cx,
		)
	}

	fn render_output_picker(
		&self,
		window: &Window,
		cx: &mut Context<Self>,
	) -> AnyElement {
		let picker = EndpointPicker {
			select_id: SelectId::Output,
			id: "output-select",
			direction: EndpointDirection::Render,
			selected: self
				.controller
				.settings()
				.cable
				.as_ref()
				.map(|cable| cable.output.clone()),
			running_format: self
				.controller
				.engine()
				.map(|engine| engine.details().output_format),
			placeholder: "Select an output device",
			empty_text: "No output devices. Install VB-CABLE.",
		};
		self.render_endpoint_picker(
			&picker,
			|main_window, output| main_window.controller.select_output(output),
			window,
			cx,
		)
	}

	fn render_endpoint_picker(
		&self,
		picker: &EndpointPicker,
		on_select: impl Fn(&mut Self, EndpointId) + 'static,
		window: &Window,
		cx: &mut Context<Self>,
	) -> AnyElement {
		let endpoints: Vec<Endpoint> =
			self.controller.endpoints_in(picker.direction).cloned().collect();
		let selected = picker.selected.as_ref();
		let detail = match (picker.running_format, self.controller.endpoint(selected)) {
			(Some(format), _) => formats::stream_format(format),
			(None, Some(endpoint)) => formats::endpoint_format(endpoint),
			(None, None) => String::new(),
		};
		let setup = SelectSetup {
			id: picker.id.into(),
			selected_label: self.endpoint_label(selected, picker.placeholder),
			selected_detail: Some(detail.into()),
			selected_index: endpoints
				.iter()
				.position(|endpoint| Some(&endpoint.id) == selected),
			options: endpoints.iter().map(endpoint_option).collect(),
			empty_text: picker.empty_text,
			open_menu: self.open_menu_of(picker.select_id),
			should_open_upward: false,
			icon_font: self.icon_font.clone(),
		};
		let select_id = picker.select_id;
		select(
			setup,
			move |main_window: &mut Self, event, window, cx| {
				if let Some(index) =
					main_window.follow_select_event(select_id, event, window, cx)
				{
					on_select(main_window, endpoints[index].id.clone());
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
