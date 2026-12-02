//! The dock at the bottom of the window: the waveform and the level of each
//! signal tap, monitoring, the formats along the route, the latency, and dropouts.

use gpui::{Context, Div, Rgba, SharedString, Window, div, prelude::*, relative};
use mic_processor::engine::{Engine, RouteDetails, SampleRange, WaveformSpan};

use super::controls::{muted_text, text_tooltip};
use super::waveform::waveform;
use super::{DisplayedLevel, MainWindow, formats, theme};

/// Meters and waveforms show levels from -60 dBFS to 0 dBFS.
const METER_FLOOR_DECIBELS: f32 = -60.0;

impl MainWindow {
	pub(super) fn render_signal_dock(
		&self,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Div {
		let [mixed_input, processed_output] = self.displayed_levels;
		let is_narrow = window.viewport_size().width
			< theme::DOCK_ROW_MIN_WIDTH.to_pixels(window.rem_size());
		let signals = div()
			.flex()
			.flex_1()
			.min_w_0()
			.gap_4()
			.child(self.render_signal(
				"Mixed input",
				mixed_input,
				theme::text_muted(),
				|span| span.mixed_input,
			))
			.child(self.render_signal(
				"Processed output",
				processed_output,
				theme::accent(),
				|span| span.processed_output,
			));
		let monitoring = self.render_monitoring(window, cx);
		let main_row = if is_narrow {
			div()
				.flex()
				.flex_col()
				.gap_3()
				.child(signals)
				.child(monitoring.pt_3().border_t_1().border_color(theme::border()))
		} else {
			div().flex().gap_4().child(signals).child(
				monitoring
					.flex_none()
					.w(theme::MONITORING_WIDTH)
					.pl_4()
					.border_l_1()
					.border_color(theme::border()),
			)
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
					.px_4()
					.py_3()
					.child(main_row)
					.child(match self.controller.engine() {
						Some(engine) => self.render_route_facts(engine),
						None => muted_text("The route is not running."),
					}),
			)
	}

	fn render_signal(
		&self,
		label: &'static str,
		level: DisplayedLevel,
		color: Rgba,
		range_of: impl Fn(&WaveformSpan) -> SampleRange,
	) -> Div {
		let ranges = self.waveform_spans.iter().map(range_of).collect();
		div()
			.flex()
			.flex_1()
			.min_w_0()
			.flex_col()
			.gap_2()
			.child(level_readout(label, level))
			.child(
				div()
					.id(label)
					.h(theme::WAVEFORM_HEIGHT)
					.rounded_md()
					.overflow_hidden()
					.bg(theme::inset())
					.border_1()
					.border_color(theme::border())
					.tooltip(text_tooltip(
						"Each column is 10 ms. The lines mark -20 dBFS and -40 dBFS",
					))
					.child(waveform(ranges, color)),
			)
			.child(level_meter(level))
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

/// The peak in dBFS, and a clip light that stays on for 2 seconds after the peak
/// reached full scale.
fn level_readout(label: &'static str, level: DisplayedLevel) -> Div {
	let peak_decibels = decibels(level.peak);
	let readout = if peak_decibels <= METER_FLOOR_DECIBELS {
		"-inf".to_owned()
	} else {
		format!("{peak_decibels:.1}")
	};
	div()
		.flex()
		.justify_between()
		.gap_2()
		.text_xs()
		.child(div().truncate().child(label))
		.child(
			div()
				.flex()
				.flex_none()
				.gap_2()
				.font_family(theme::MONOSPACE_FONT)
				.when(level.is_clipping(), |readouts| {
					readouts.child(div().text_color(theme::meter_clip()).child("CLIP"))
				})
				.child(format!("{readout} dBFS")),
		)
}

/// A bar of the RMS level with a marker at the peak.
fn level_meter(level: DisplayedLevel) -> Div {
	let level_color =
		if level.is_clipping() { theme::meter_clip() } else { theme::accent() };
	div()
		.relative()
		.h(theme::METER_HEIGHT)
		.rounded_sm()
		.overflow_hidden()
		.bg(theme::meter_track())
		.child(div().h_full().w(relative(level_fraction(level.rms))).bg(level_color))
		.when(level_fraction(level.peak) > 0.0, |meter| {
			meter.child(
				div()
					.absolute()
					.top_0()
					.h_full()
					.left(relative(level_fraction(level.peak)))
					.ml(-theme::METER_PEAK_WIDTH)
					.w(theme::METER_PEAK_WIDTH)
					.bg(theme::text()),
			)
		})
}

/// The share of a meter or of half a waveform that a level fills.
pub fn level_fraction(level: f32) -> f32 {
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
