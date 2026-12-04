use gpui::{AnyElement, Context, Div, SharedString, Window, div, prelude::*};
use mic_processor::dsp::noise_suppression::allows_low_latency;
use mic_processor::engine::{BlockSize, CaptureMode};

use super::controls::{
	SelectOption, SelectSetup, Tone, field, muted_text, notice, segmented, select,
};
use super::{MainWindow, SelectId, theme};

const CAPTURE_MODES: [CaptureMode; 3] =
	[CaptureMode::SharedRaw, CaptureMode::Shared, CaptureMode::Exclusive];
const CAPTURE_MODE_LABELS: [&str; 3] = ["Shared Raw", "Shared", "Exclusive"];

impl MainWindow {
	pub(super) fn render_capture(
		&mut self,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Div {
		let requested_mode = self.controller.settings().capture_mode;
		let has_fallen_back = self.has_fallen_back_to_shared();
		div()
			.flex()
			.flex_col()
			.gap_3()
			.child(field(
				"Capture mode",
				div()
					.flex()
					.flex_col()
					.gap_1()
					.child(div().flex().child(segmented(
						"capture-mode",
						&CAPTURE_MODE_LABELS,
						CAPTURE_MODES.iter().position(|mode| *mode == requested_mode),
						|main_window: &mut Self, index, cx| {
							main_window.controller.select_capture_mode(CAPTURE_MODES[index]);
							cx.notify();
						},
						cx,
					)))
					.child(muted_text(capture_mode_description(requested_mode))),
			))
			.when(has_fallen_back, |group| {
				group.child(notice(
					&self.icon_font,
					"This device does not support raw capture, so its APOs, such as Equalizer APO, still apply. Use Exclusive mode, or remove the APO from the device.",
				))
			})
			.child(field(
				"Block size",
				div()
					.flex()
					.flex_col()
					.gap_1()
					.child(
						div()
							.w(theme::PICKER_MIN_WIDTH)
							.child(self.render_block_size_select(window, cx)),
					)
					.child(muted_text("The samples that the effects process at once.")),
			))
			.child(self.render_channel_mix(window, cx))
	}

	pub(super) fn has_fallen_back_to_shared(&self) -> bool {
		let requested_mode = self.controller.settings().capture_mode;
		self.controller.engine().is_some_and(|engine| {
			engine.details().active_capture_mode != requested_mode
		})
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

fn block_size_label(block_size: BlockSize) -> SharedString {
	format!(
		"{} samples · {:.2} ms",
		block_size.sample_count(),
		block_size.duration_milliseconds()
	)
	.into()
}
