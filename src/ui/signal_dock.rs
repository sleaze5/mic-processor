//! The dock at the bottom of the window: the waveforms and levels of the signal
//! taps, monitoring, the formats along the route, the loudness, the latency, and
//! dropouts.

use std::time::{Duration, Instant};

use gpui::{Context, Div, Rgba, SharedString, Window, div, prelude::*};
use mic_processor::engine::{
	Engine, Loudness, PROCESSING_SAMPLE_RATE, ProcessorUsage, RouteDetails,
	StreamFormat,
};
use mic_processor::settings::SignalView;

use super::controls::{muted_text, segmented, text_tooltip};
use super::formats::rate_and_channels;
use super::meter::{decibel_text, level_bar, level_scale};
use super::spectrum::spectrum_view;
use super::waveform::waveform;
use super::{DisplayedLevel, MainWindow, formats, theme};

const SIGNAL_VIEWS: [SignalView; 2] = [SignalView::Waveform, SignalView::Spectrum];
const SIGNAL_VIEW_LABELS: [&str; 2] = ["Waveform", "Spectrum"];

/// Loudness at or below this is silence, as the absolute gate of ITU-R BS.1770.
const SILENT_LOUDNESS: f32 = -70.0;

/// The readouts change twice per second, so that they stay readable.
const USAGE_INTERVAL: Duration = Duration::from_millis(500);

/// The processor time of the app and of the audio threads, as the dock shows it.
pub(super) struct UsageReadout {
	processor_usage: ProcessorUsage,
	last_reading: Instant,
	/// The share of all logical processors that the app used.
	app_share: Option<f64>,
	/// The share of one core that the audio threads used.
	processing_share: Option<f64>,
	/// The largest share of its own duration that one packet took.
	largest_packet_share: f32,
}

impl UsageReadout {
	pub fn new() -> Self {
		Self {
			processor_usage: ProcessorUsage::default(),
			last_reading: Instant::now(),
			app_share: None,
			processing_share: None,
			largest_packet_share: 0.0,
		}
	}

	/// Reads the usage again when the interval passed.
	pub fn follow(&mut self, engine: Option<&Engine>) {
		let elapsed = self.last_reading.elapsed();
		if elapsed < USAGE_INTERVAL {
			return;
		}
		self.last_reading = Instant::now();
		self.app_share = self.processor_usage.take();
		let load = engine.map(|engine| engine.meters().processing_load().take());
		self.processing_share =
			load.map(|load| load.busy.as_secs_f64() / elapsed.as_secs_f64());
		self.largest_packet_share = load.map_or(0.0, |load| load.largest_share);
	}
}

impl MainWindow {
	pub(super) fn render_signal_dock(
		&self,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Div {
		let is_narrow = window.viewport_size().width
			< theme::DOCK_ROW_MIN_WIDTH.to_pixels(window.rem_size());
		let signals = self.render_signals(cx).flex_1().min_w_0();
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

	fn render_signals(&self, cx: &Context<Self>) -> Div {
		let [mixed_input, processed_output] = self.displayed_levels;
		let signal_view = self.controller.settings().signal_view;
		let (graph, graph_tooltip) = match signal_view {
			SignalView::Waveform => (
				waveform(&self.waveform),
				"The last 5 seconds. Each column is the lowest and highest sample of its time. Gray is what the chain removed",
			),
			SignalView::Spectrum => (
				spectrum_view(&self.spectrum),
				"The level of each frequency, from 20 Hz to 20 kHz, where a full-scale sine reads 0 dB. Gray is the mixed input, green the processed output, and the line the held peaks of the output. Gray above green is what the chain removed",
			),
		};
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
					))
					.child(segmented(
						"signal-view",
						&SIGNAL_VIEW_LABELS,
						SIGNAL_VIEWS.iter().position(|view| *view == signal_view),
						|main_window: &mut Self, index, cx| {
							main_window.controller.select_signal_view(SIGNAL_VIEWS[index]);
							cx.notify();
						},
						cx,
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
					.tooltip(text_tooltip(graph_tooltip))
					.child(graph),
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
					.children(meters.loudness().map(loudness_readout))
					.child(self.render_usage())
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

impl MainWindow {
	/// The processor time of the app, as Task Manager shows it, and of the audio
	/// threads, against the time that the audio lasts.
	fn render_usage(&self) -> Div {
		let usage = &self.usage;
		let app_text = usage.app_share.map_or_else(
			|| "CPU".to_owned(),
			|share| format!("CPU {}", formats::percentage(share)),
		);
		let processing_text = usage.processing_share.map(|share| {
			format!(
				"Processing {}, peak {}",
				formats::percentage(share),
				formats::percentage(f64::from(usage.largest_packet_share))
			)
		});
		let readout = |id: &'static str, text: String, tooltip: &'static str| {
			div()
				.id(id)
				.text_xs()
				.font_family(theme::MONOSPACE_FONT)
				.text_color(theme::text_muted())
				.tooltip(text_tooltip(tooltip))
				.child(text)
		};
		div()
			.flex()
			.items_center()
			.gap_3()
			.child(readout(
				"app-usage",
				app_text,
				"The processor time of the whole app, with the window, as a share of all logical processors, as Task Manager shows it",
			))
			.children(processing_text.map(|text| {
				readout(
					"processing-load",
					text,
					"The time that the audio threads take to mix, resample, and process the audio, as a share of the time that the audio lasts. Peak is the slowest device period in the last half second. Near 100%, the device drops audio",
				)
			}))
	}
}

/// The short-term and momentary loudness of the processed output.
fn loudness_readout(loudness: Loudness) -> impl IntoElement {
	let text = |value: f32| {
		if value <= SILENT_LOUDNESS { "-inf".to_owned() } else { format!("{value:.1}") }
	};
	div()
		.id("loudness")
		.text_xs()
		.font_family(theme::MONOSPACE_FONT)
		.text_color(theme::text_muted())
		.tooltip(text_tooltip(
			"The loudness of the processed output, as ITU-R BS.1770 measures it. Short-term is the last 3 seconds and momentary the last 400 ms. Streams often aim for -14 to -16 LUFS and voice calls near -20 LUFS",
		))
		.child(format!(
			"Loudness {} LUFS, momentary {}",
			text(loudness.short_term),
			text(loudness.momentary)
		))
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
	let summary = |format: StreamFormat| {
		rate_and_channels(format.sample_rate, format.channel_count)
	};
	format!(
		"{}  →  {} kHz mono  →  {}",
		summary(details.input_format),
		PROCESSING_SAMPLE_RATE / 1000,
		summary(details.output_format)
	)
	.into()
}
