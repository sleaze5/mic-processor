use gpui::{AnyElement, Context, SharedString, Window, div, prelude::*};
use mic_processor::dsp::noise_suppression::allows_low_latency;
use mic_processor::endpoints::{Endpoint, EndpointDirection};
use mic_processor::engine::{BlockSize, CaptureMode};

use super::controls::{
	Panel, SelectOption, SelectSetup, Tone, badge, card, card_header, field,
	muted_text, notice, segmented, select, switch, text_tooltip,
};
use super::{MainWindow, SelectId, formats, icons, theme};

const CAPTURE_MODES: [CaptureMode; 3] =
	[CaptureMode::SharedRaw, CaptureMode::Shared, CaptureMode::Exclusive];
const CAPTURE_MODE_LABELS: [&str; 3] = ["Shared Raw", "Shared", "Exclusive"];

impl MainWindow {
	pub(super) fn render_input(
		&self,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Panel {
		let requested_mode = self.controller.settings().capture_mode;
		let active_mode =
			self.controller.engine().map(|engine| engine.details().active_capture_mode);
		let status = match active_mode {
			Some(mode) if mode != requested_mode => {
				badge("Fell back to Shared", Tone::Warning)
			},
			Some(mode) => badge(capture_mode_label(mode), Tone::Good),
			None => div(),
		};
		let has_fallen_back = active_mode.is_some_and(|mode| mode != requested_mode);
		let keeps_full_volume = self.controller.settings().keeps_input_full_volume;
		card(card_header(&self.icon_font, icons::MICROPHONE, "Input", status))
			.child(self.render_input_picker(window, cx))
			.child(
				div()
					.id("input-full-volume")
					.flex()
					.tooltip(text_tooltip(
						"Raises the recording volume of the microphone in Windows to 100% each time an app or Windows lowers it, so that the effects get its full level. It never changes the mute, and it waits while the output is muted",
					))
					.child(
						switch(
							"input-full-volume-switch",
							"Keep the microphone at 100%",
							keeps_full_volume,
						)
						.on_click(cx.listener(move |main_window, _, _, cx| {
							main_window.controller.set_keeps_input_full_volume(!keeps_full_volume);
							cx.notify();
						})),
					),
			)
			.child(field(
				"Capture mode",
				div()
					.flex()
					.flex_wrap()
					.items_center()
					.gap_3()
					.child(segmented(
						"capture-mode",
						&CAPTURE_MODE_LABELS,
						CAPTURE_MODES.iter().position(|mode| *mode == requested_mode),
						|main_window: &mut Self, index, cx| {
							main_window.controller.select_capture_mode(CAPTURE_MODES[index]);
							cx.notify();
						},
						cx,
					))
					.child(muted_text(capture_mode_description(requested_mode))),
			))
			.when(has_fallen_back, |card| {
				card.child(notice(
					&self.icon_font,
					"This device does not support raw capture, so its APOs, such as Equalizer APO, still apply. Use Exclusive mode, or remove the APO from the device.",
				))
			})
			.child(field(
				"Block size",
				div()
					.flex()
					.flex_wrap()
					.items_center()
					.gap_3()
					.child(div().w(theme::PICKER_MIN_WIDTH).child(self.render_block_size_select(window, cx)))
					.child(muted_text("The samples that the effects process at once.")),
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

	fn render_block_size_select(
		&self,
		window: &Window,
		cx: &mut Context<Self>,
	) -> AnyElement {
		let block_size = self.controller.settings().block_size;
		let setup = SelectSetup {
			id: "block-size-select".into(),
			selected_label: block_size_label(block_size),
			selected_detail: None,
			selected_index: BlockSize::OPTIONS
				.iter()
				.position(|option| *option == block_size),
			options: BlockSize::OPTIONS
				.iter()
				.map(|option| {
					let fits_frames = allows_low_latency(option.sample_count());
					SelectOption {
						label: format!("{} samples", option.sample_count()).into(),
						detail: format!("{:.2} ms", option.duration_milliseconds())
							.into(),
						description: if fits_frames {
							"A multiple of the 480 samples of RNNoise, so Low latency saves 10 ms."
								.into()
						} else {
							SharedString::default()
						},
						tone: if fits_frames { Tone::Good } else { Tone::Neutral },
					}
				})
				.collect(),
			empty_text: "No block sizes.",
			open_menu: self.open_menu_of(SelectId::BlockSize),
			should_open_upward: false,
			icon_font: self.icon_font.clone(),
		};
		select(
			setup,
			|main_window: &mut Self, event, window, cx| {
				if let Some(index) = main_window.follow_select_event(
					SelectId::BlockSize,
					event,
					window,
					cx,
				) {
					main_window.controller.select_block_size(BlockSize::OPTIONS[index]);
				}
			},
			window,
			cx,
		)
	}

	pub(super) fn endpoint_label(
		&self,
		id: Option<&mic_processor::endpoints::EndpointId>,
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

pub(super) fn capture_mode_label(capture_mode: CaptureMode) -> &'static str {
	match capture_mode {
		CaptureMode::Shared => "Shared",
		CaptureMode::SharedRaw => "Shared Raw",
		CaptureMode::Exclusive => "Exclusive",
	}
}

fn capture_mode_description(capture_mode: CaptureMode) -> &'static str {
	match capture_mode {
		CaptureMode::SharedRaw => {
			"Skips Windows processing and APOs where the device allows it."
		},
		CaptureMode::Shared => "Applies Windows processing and APOs.",
		CaptureMode::Exclusive => "Takes the device for this app alone, without APOs.",
	}
}

pub(super) fn block_size_label(block_size: BlockSize) -> SharedString {
	format!(
		"{} samples · {:.2} ms",
		block_size.sample_count(),
		block_size.duration_milliseconds()
	)
	.into()
}
