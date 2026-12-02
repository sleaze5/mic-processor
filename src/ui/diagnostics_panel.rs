//! The diagnostics card: exact formats, timing, and health of the route for
//! power users. It is collapsed by default.

use gpui::{Context, Div, div, prelude::*};
use mic_processor::engine::{BlockSize, Engine, PROCESSING_SAMPLE_RATE};

use super::controls::{card, card_header, fact, icon, muted_text};
use super::keyboard::Control;
use super::input_panel::capture_mode_label;
use super::{MainWindow, formats, icons, theme};

impl MainWindow {
	pub(super) fn render_diagnostics(&self, cx: &mut Context<Self>) -> Div {
		let chevron = if self.is_diagnostics_open {
			icons::CHEVRON_DOWN
		} else {
			icons::CHEVRON_RIGHT
		};
		let header = Control::new("diagnostics-header", |header| {
			header.cursor_pointer().child(card_header(
				&self.icon_font,
				icons::INFO,
				"Diagnostics",
				icon(&self.icon_font, chevron, theme::text_muted()),
			))
		})
		.on_click(cx.listener(|main_window, _, _, cx| {
			main_window.is_diagnostics_open = !main_window.is_diagnostics_open;
			cx.notify();
		}));
		let diagnostics = card().child(header);
		if !self.is_diagnostics_open {
			return diagnostics;
		}
		let Some(engine) = self.controller.engine() else {
			return diagnostics
				.child(muted_text("The route is not running."))
				.child(self.render_endpoint_ids());
		};
		diagnostics
			.child(render_streams(engine, self.controller.settings().capture_mode))
			.child(render_timing(engine, self.controller.settings().block_size))
			.child(self.render_endpoint_ids())
	}

	fn render_endpoint_ids(&self) -> Div {
		let settings = self.controller.settings();
		let id_text = |id: Option<&mic_processor::endpoints::EndpointId>| {
			id.map_or_else(|| "None".to_owned(), |id| id.as_str().to_owned())
		};
		group(
			"Endpoint IDs",
			div()
				.flex()
				.flex_col()
				.gap_2()
				.child(fact("Input device", id_text(settings.input.as_ref())))
				.child(fact(
					"Output device",
					id_text(settings.cable.as_ref().map(|cable| &cable.output)),
				))
				.child(fact(
					"Virtual microphone",
					id_text(
						settings
							.cable
							.as_ref()
							.and_then(|cable| cable.virtual_microphone.as_ref()),
					),
				)),
		)
	}
}

fn render_streams(
	engine: &Engine,
	requested_mode: mic_processor::engine::CaptureMode,
) -> Div {
	let details = engine.details();
	group(
		"Streams",
		div()
			.flex()
			.flex_wrap()
			.gap_3()
			.child(fact(
				"Capture mode",
				format!(
					"{} · requested {}",
					capture_mode_label(details.active_capture_mode),
					capture_mode_label(requested_mode)
				),
			))
			.child(fact("Input format", formats::stream_format(details.input_format)))
			.child(fact(
				"Input period",
				formats::period(
					details.capture_period_frames,
					details.input_format.sample_rate,
				),
			))
			.child(fact("Output format", formats::stream_format(details.output_format)))
			.child(fact(
				"Output period",
				formats::period(
					details.render_period_frames,
					details.output_format.sample_rate,
				),
			))
			.child(fact(
				"Processing",
				format!("{} kHz · mono · 32-bit float", PROCESSING_SAMPLE_RATE / 1000),
			)),
	)
}

fn render_timing(engine: &Engine, block_size: BlockSize) -> Div {
	let latency = engine.latency_parts(block_size);
	let meters = engine.meters();
	group(
		"Timing",
		div()
			.flex()
			.flex_wrap()
			.gap_3()
			.child(fact("Engine latency", formats::milliseconds(latency.total())))
			.child(fact("Block", formats::milliseconds(latency.block)))
			.child(fact("Effects", formats::milliseconds(latency.effects)))
			.child(fact("Queue", formats::milliseconds(latency.queue)))
			.child(fact("Resampling", formats::milliseconds(latency.resampling)))
			.child(fact(
				"Device periods",
				formats::milliseconds(latency.device_periods),
			))
			.child(fact(
				"Drift correction",
				format!("{:+.1} ppm", meters.drift_correction_ppm()),
			))
			.child(fact("Underruns", meters.underrun_count().to_string()))
			.child(fact("Overruns", meters.overrun_count().to_string())),
	)
}

/// A titled group of facts inside the diagnostics card.
fn group(title: &'static str, facts: Div) -> Div {
	div()
		.flex()
		.flex_col()
		.gap_2()
		.pt_3()
		.border_t_1()
		.border_color(theme::border())
		.child(
			div()
				.text_xs()
				.font_weight(gpui::FontWeight::SEMIBOLD)
				.text_color(theme::text_muted())
				.child(title),
		)
		.child(facts)
}
