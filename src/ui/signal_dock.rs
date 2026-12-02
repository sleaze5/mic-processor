//! The dock at the bottom of the window: the level of each signal tap, the
//! formats along the route, the latency, and dropouts.

use gpui::{Div, SharedString, div, prelude::*, relative};
use mic_processor::engine::RouteDetails;

use super::controls::{muted_text, text_tooltip};
use super::{DisplayedLevel, MainWindow, formats, theme};

/// Meters show levels from -60 dBFS to 0 dBFS.
const METER_FLOOR_DECIBELS: f32 = -60.0;

impl MainWindow {
	pub(super) fn render_signal_dock(&self) -> Div {
		let content = div()
			.w_full()
			.max_w(theme::CONTENT_MAX_WIDTH)
			.mx_auto()
			.flex()
			.flex_col()
			.gap_2()
			.px_4()
			.py_3();
		let dock = div()
			.flex_none()
			.bg(theme::chrome())
			.border_t_1()
			.border_color(theme::border());
		let Some(engine) = self.controller.engine() else {
			return dock.child(content.child(muted_text("The route is not running.")));
		};
		let [unmixed_input, mixed_input, processed_output] = self.displayed_levels;
		let meters = engine.meters();
		let dropout_count = meters.underrun_count() + meters.overrun_count();
		let latency = engine.latency_parts(self.controller.settings().block_size);
		dock.child(
			content
				.child(
					div()
						.flex()
						.gap_6()
						.child(level_meter("Unmixed input", unmixed_input))
						.child(level_meter("Mixed input", mixed_input))
						.child(level_meter("Processed output", processed_output)),
				)
				.child(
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
									row.child(div().text_xs().text_color(theme::warning()).child(format!(
										"{dropout_count} dropouts"
									)))
								})
								.child(
									div()
										.id("latency")
										.text_xs()
										.text_color(theme::text_muted())
										.tooltip(text_tooltip(
											"Block, effects, queue, resampling, and device periods. Diagnostics lists each part. The cable and the recording app add their own buffers.",
										))
										.child(format!("Latency {}", formats::milliseconds(latency.total()))),
								),
						),
				),
		)
	}
}

/// A bar of the RMS level with a marker at the peak, the peak in dBFS, and a clip
/// light that stays on for 2 seconds after the peak reached full scale.
fn level_meter(label: &'static str, level: DisplayedLevel) -> Div {
	let peak_decibels = decibels(level.peak);
	let readout = if peak_decibels <= METER_FLOOR_DECIBELS {
		"-inf".to_owned()
	} else {
		format!("{peak_decibels:.1}")
	};
	let level_color =
		if level.is_clipping() { theme::meter_clip() } else { theme::accent() };
	div()
		.flex()
		.flex_1()
		.min_w_0()
		.flex_col()
		.gap_1()
		.child(
			div()
				.flex()
				.justify_between()
				.gap_2()
				.text_xs()
				.child(div().truncate().text_color(theme::text_muted()).child(label))
				.child(
					div()
						.flex()
						.gap_2()
						.font_family(theme::MONOSPACE_FONT)
						.when(level.is_clipping(), |readouts| {
							readouts.child(
								div().text_color(theme::meter_clip()).child("CLIP"),
							)
						})
						.child(format!("{readout} dBFS")),
				),
		)
		.child(
			div()
				.relative()
				.h(theme::METER_HEIGHT)
				.rounded_sm()
				.overflow_hidden()
				.bg(theme::meter_track())
				.child(
					div()
						.h_full()
						.w(relative(meter_fraction(level.rms)))
						.bg(level_color),
				)
				.when(peak_decibels > METER_FLOOR_DECIBELS, |meter| {
					meter.child(
						div()
							.absolute()
							.top_0()
							.h_full()
							.left(relative(meter_fraction(level.peak)))
							.ml(-theme::METER_PEAK_WIDTH)
							.w(theme::METER_PEAK_WIDTH)
							.bg(theme::text()),
					)
				}),
		)
}

fn meter_fraction(level: f32) -> f32 {
	((decibels(level) - METER_FLOOR_DECIBELS) / -METER_FLOOR_DECIBELS).clamp(0.0, 1.0)
}

fn decibels(level: f32) -> f32 {
	20.0 * level.max(1e-6).log10()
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
