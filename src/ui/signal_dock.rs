//! The dock at the bottom of the window: the waveforms and levels of the signal
//! taps, monitoring, the formats along the route, the latency, and dropouts.

use gpui::{Context, Div, Rgba, SharedString, Window, div, prelude::*};
use mic_processor::engine::{Engine, RouteDetails};

use super::controls::{muted_text, text_tooltip};
use super::meter::{decibel_text, level_bar, level_scale};
use super::waveform::waveform;
use super::{DisplayedLevel, MainWindow, formats, theme};

impl MainWindow {
	pub(super) fn render_signal_dock(
		&self,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Div {
		let is_narrow = window.viewport_size().width
			< theme::DOCK_ROW_MIN_WIDTH.to_pixels(window.rem_size());
		let signals = self.render_signals().flex_1().min_w_0();
		let monitoring = self.render_monitoring(window, cx);
		let main_row = if is_narrow {
			div()
				.flex()
				.flex_col()
				.gap_3()
				.child(monitoring.pb_3().border_b_1().border_color(theme::border()))
				.child(signals)
		} else {
			div()
				.flex()
				.gap_4()
				.child(
					monitoring
						.flex_none()
						.w(theme::MONITORING_WIDTH)
						.pr_4()
						.border_r_1()
						.border_color(theme::border()),
				)
				.child(signals)
		};
		div()
			.flex_none()
			.bg(theme::chrome())
			.border_t_1()
			.border_color(theme::border())
			.child(
				div()
					.w_full()
					.max_w(theme::CONTENT_MAX_WIDTH)
					.mx_auto()
					.flex()
					.flex_col()
					.gap_3()
					.px_3()
					.py_3()
					.child(main_row)
					.child(match self.controller.engine() {
						Some(engine) => self.render_route_facts(engine),
						None => muted_text("The route is not running."),
					}),
			)
	}

	fn render_signals(&self) -> Div {
		let [mixed_input, processed_output] = self.displayed_levels;
		let spans = self.waveform_spans.iter().copied().collect();
		div()
			.flex()
			.flex_col()
			.gap_2()
			.child(
				div()
					.flex()
					.flex_wrap()
					.justify_between()
					.gap_x_4()
					.child(level_readout(
						"Mixed input",
						theme::waveform_input(),
						mixed_input,
					))
					.child(level_readout(
						"Processed output",
						theme::waveform_output(),
						processed_output,
					)),
			)
			.child(
				div()
					.id("waveform")
					.h(theme::WAVEFORM_HEIGHT)
					.rounded(theme::RADIUS)
					.overflow_hidden()
					.bg(theme::inset())
					.border_1()
					.border_color(theme::border())
					.tooltip(text_tooltip(
						"Each column is 10 ms. Gray is what the chain removed",
					))
					.child(waveform(spans)),
			)
			.child(
				div()
					.id("levels")
					.flex()
					.flex_col()
					.gap(theme::METER_GAP)
					.tooltip(text_tooltip(
						"Top: mixed input. Bottom: processed output. The bar is the peak, the dark mark is the RMS level, and the bright mark is the held peak",
					))
					.child(level_bar(mixed_input))
					.child(level_bar(processed_output))
					.child(level_scale()),
			)
	}

	fn render_route_facts(&self, engine: &Engine) -> Div {
		let meters = engine.meters();
		let dropout_count = meters.output().underrun_count() + meters.overrun_count();
		let latency = engine.latency_parts(self.controller.settings().block_size);
		div()
			.flex()
			.flex_wrap()
			.items_center()
			.justify_between()
			.gap_x_4()
			.gap_y_1()
			.child(
				div()
					.text_xs()
					.font_family(theme::MONOSPACE_FONT)
					.text_color(theme::text_muted())
					.child(route_formats(engine.details())),
			)
			.child(
				div()
					.flex()
					.items_center()
					.gap_3()
					.when(dropout_count > 0, |row| {
						row.child(
							div()
								.text_xs()
								.text_color(theme::warning())
								.child(format!("{dropout_count} dropouts")),
						)
					})
					.child(
						div()
							.id("latency")
							.text_xs()
							.text_color(theme::text_muted())
							.tooltip(text_tooltip(
								"Block, effects, queue, resampling, and device periods. Diagnostics lists each part. The cable and the recording app add their own buffers",
							))
							.child(format!(
								"Latency {}",
								formats::milliseconds(latency.total())
							)),
					),
			)
	}
}

/// The held peak and the RMS level in dBFS, and a clip light that stays on for 2
/// seconds after the peak reached full scale.
fn level_readout(label: &'static str, color: Rgba, level: DisplayedLevel) -> Div {
	div()
		.flex()
		.flex_wrap()
		.items_center()
		.gap_x_2()
		.text_xs()
		.child(div().size(theme::LEGEND_SIZE).rounded(theme::RADIUS).bg(color))
		.child(label)
		.child(
			div()
				.font_family(theme::MONOSPACE_FONT)
				.text_color(theme::text_muted())
				.child(format!(
					"{:>5} peak {:>5} RMS",
					decibel_text(level.held_peak),
					decibel_text(level.rms)
				)),
		)
		.when(level.is_clipping(), |readout| {
			readout.child(
				div()
					.font_family(theme::MONOSPACE_FONT)
					.text_color(theme::meter_clip())
					.child("CLIP"),
			)
		})
}

/// The sample rate and channels before and after the mono mix, such as
/// "44.1 kHz · 2 ch → 48 kHz mono → 48 kHz · 2 ch".
fn route_formats(details: RouteDetails) -> SharedString {
	let summary = |format: mic_processor::engine::StreamFormat| {
		format!(
			"{} kHz · {} ch",
			f64::from(format.sample_rate) / 1000.0,
			format.channel_count
		)
	};
	format!(
		"{}  →  48 kHz mono  →  {}",
		summary(details.input_format),
		summary(details.output_format)
	)
	.into()
}
