use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
	AnyElement, Context, Div, MouseMoveEvent, Rems, Rgba, SharedString, Stateful,
	Window, canvas, div, prelude::*,
};
use mic_processor::dsp::{HIGHEST_AUDIBLE_HERTZ, LOWEST_AUDIBLE_HERTZ};
use mic_processor::engine::{
	Engine, Loudness, PROCESSING_SAMPLE_RATE, ProcessorUsage, RouteDetails,
	StreamFormat,
};
use mic_processor::settings::{SignalTap, SignalView};

use super::controls::{Tone, badge, muted_text, segmented, switch, text_tooltip};
use super::formats::rate_and_channels;
use super::meter::{DisplayedLevel, decibel_text, input_level_bar, level_bar, level_scale};
use super::plot_axes::{
	AxisLabel, PlotPointer, horizontal_axis, pointer_marker, vertical_axis,
};
use super::spectrogram::{
	spectrogram_frequency_labels, spectrogram_legend, spectrogram_readout,
	spectrogram_time_labels, spectrogram_view,
};
use super::spectrum::{
	spectrum_frequency_labels, spectrum_level_labels, spectrum_readout, spectrum_view,
};
use super::waveform::{
	WINDOW_SECONDS, waveform, waveform_level_labels, waveform_readout,
	waveform_time_labels,
};
use super::{MainWindow, formats, theme};

const SIGNAL_VIEWS: [SignalView; 3] =
	[SignalView::Waveform, SignalView::Spectrum, SignalView::Spectrogram];
const SIGNAL_VIEW_LABELS: [&str; 3] = ["Waveform", "Spectrum", "Spectrogram"];
const SIGNAL_TAPS: [SignalTap; 2] = [SignalTap::MixedInput, SignalTap::ProcessedOutput];
const SIGNAL_TAP_LABELS: [&str; 2] = ["Input", "Output"];

// Fits "10k Hz" and "0 dB" beside the plot.
const GUTTER_WIDTH: Rems = Rems(3.0);

// The absolute gate of ITU-R BS.1770.
const SILENT_LOUDNESS: f32 = -70.0;

const USAGE_INTERVAL: Duration = Duration::from_millis(500);

pub(super) struct UsageReadout {
	processor_usage: ProcessorUsage,
	last_reading: Instant,
	app_share: Option<f64>,
	processing_share: Option<f64>,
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
					.child(
						div()
							.flex()
							.items_center()
							.gap_3()
							.when(self.controller.is_output_muted(), |row| {
								row.child(badge("Muted", Tone::Danger))
							})
							.child(
								match self.controller.engine() {
									Some(engine) => self.render_route_facts(engine),
									None => muted_text("The route is not running."),
								}
								.flex_1()
								.min_w_0(),
							),
					),
			)
	}

	fn render_signals(&self, cx: &Context<Self>) -> Div {
		let [mixed_input, processed_output] = self.displayed_levels;
		let plot = self.signal_plot();
		div()
			.flex()
			.flex_col()
			.gap_2()
			.child(
				div()
					.flex()
					.flex_wrap()
					.items_center()
					.gap_x_4()
					.gap_y_2()
					.child(
						div()
							.flex()
							.flex_wrap()
							.items_center()
							.gap_x_4()
							.gap_y_2()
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
					.child(self.render_signal_view_controls(cx)),
			)
			.child(
				div()
					.flex()
					.flex_col()
					.gap_1()
					.child(
						gutter_row(
							div()
								.id("signal-axis")
								.size_full()
								.tooltip(text_tooltip(plot.tooltip))
								.child(vertical_axis(plot.vertical_labels)),
							self.render_plot_area(plot.graph, plot.readout, cx),
						)
						.h(theme::SIGNAL_PLOT_HEIGHT),
					)
					.child(gutter_row(div(), horizontal_axis(plot.horizontal_labels))),
			)
			.child(
				div()
					.id("levels")
					.flex()
					.flex_col()
					.gap(theme::METER_GAP)
					.tooltip(text_tooltip(
						"In: the mixed input. Out: the processed output, with its green, yellow, and red zones. The bar is the peak, the dark mark is the RMS level, and the bright mark is the held peak",
					))
					.child(gutter_row(muted_text("In"), input_level_bar(mixed_input)))
					.child(gutter_row(muted_text("Out"), level_bar(processed_output)))
					.child(gutter_row(div(), level_scale())),
			)
	}

	fn render_signal_view_controls(&self, cx: &Context<Self>) -> Div {
		let settings = self.controller.settings();
		let signal_view = settings.signal_view;
		let signal_tap = settings.spectrogram_tap;
		let is_mixed_input_shown = !settings.is_mixed_input_hidden;
		let signal_choice = if signal_view == SignalView::Spectrogram {
			div()
				.flex()
				.items_center()
				.gap_3()
				.child(spectrogram_legend(signal_tap))
				.child(segmented(
					"spectrogram-tap",
					&SIGNAL_TAP_LABELS,
					SIGNAL_TAPS.iter().position(|tap| *tap == signal_tap),
					|main_window: &mut Self, index, cx| {
						main_window
							.controller
							.select_spectrogram_tap(SIGNAL_TAPS[index]);
						cx.notify();
					},
					cx,
				))
				.into_any_element()
		} else {
			div()
				.id("mixed-input-shown")
				.tooltip(text_tooltip(
					"Shows the mixed input in gray behind the processed output",
				))
				.child(
					switch("mixed-input-switch", "Input", is_mixed_input_shown)
						.on_click(cx.listener(move |main_window, _, _, cx| {
							main_window
								.controller
								.set_mixed_input_hidden(is_mixed_input_shown);
							cx.notify();
						})),
				)
				.into_any_element()
		};
		div()
			.ml_auto()
			.flex()
			.flex_wrap()
			.justify_end()
			.items_center()
			.gap_x_4()
			.gap_y_2()
			.child(signal_choice)
			.child(segmented(
				"signal-view",
				&SIGNAL_VIEW_LABELS,
				SIGNAL_VIEWS.iter().position(|view| *view == signal_view),
				|main_window: &mut Self, index, cx| {
					main_window.controller.select_signal_view(SIGNAL_VIEWS[index]);
					cx.notify();
				},
				cx,
			))
	}

	fn render_plot_area(
		&self,
		graph: Div,
		readout: Option<(PlotPointer, String, bool)>,
		cx: &Context<Self>,
	) -> impl IntoElement {
		let bounds_for_layout = Rc::clone(&self.plot_bounds);
		div()
			.id("signal-plot")
			.relative()
			.size_full()
			.rounded(theme::RADIUS)
			.overflow_hidden()
			.bg(theme::inset())
			.border_1()
			.border_color(theme::border())
			.on_mouse_move(cx.listener(|main_window, event: &MouseMoveEvent, _, cx| {
				main_window.plot_pointer = Some(event.position);
				cx.notify();
			}))
			.on_hover(cx.listener(|main_window, is_hovered: &bool, _, cx| {
				if !*is_hovered {
					main_window.plot_pointer = None;
					cx.notify();
				}
			}))
			.child(graph)
			.child(
				canvas(
					move |bounds, _, _| bounds_for_layout.set(bounds),
					|_, (), _, _| {},
				)
				.absolute()
				.top_0()
				.left_0()
				.size_full(),
			)
			.children(readout.map(|(pointer, text, has_horizontal_line)| {
				pointer_marker(pointer, text, has_horizontal_line)
			}))
	}

	fn signal_plot(&self) -> SignalPlot {
		let settings = self.controller.settings();
		let is_mixed_input_shown = !settings.is_mixed_input_hidden;
		let pointer = self
			.plot_pointer
			.and_then(|position| PlotPointer::new(position, self.plot_bounds.get()));
		match settings.signal_view {
			SignalView::Waveform => SignalPlot {
				graph: waveform(&self.waveform, is_mixed_input_shown),
				vertical_labels: waveform_level_labels(),
				horizontal_labels: waveform_time_labels(),
				readout: pointer.map(|pointer| {
					let text =
						waveform_readout(&self.waveform, pointer, is_mixed_input_shown);
					(pointer, text, false)
				}),
				tooltip: format!(
					"The last {WINDOW_SECONDS} seconds, on a dBFS scale. Each column is the lowest and highest sample of its time. Gray is what the chain removed"
				),
			},
			SignalView::Spectrum => SignalPlot {
				graph: spectrum_view(&self.spectrum, is_mixed_input_shown),
				vertical_labels: spectrum_level_labels(),
				horizontal_labels: spectrum_frequency_labels(),
				readout: pointer.map(|pointer| {
					let text =
						spectrum_readout(&self.spectrum, pointer, is_mixed_input_shown);
					(pointer, text, false)
				}),
				tooltip: format!(
					"The level in dB of each frequency, from {LOWEST_AUDIBLE_HERTZ} Hz to {} kHz, where a full-scale sine reads 0 dB. Gray is the mixed input, green the processed output, and the line the held peaks of the output. Gray above green is what the chain removed",
					HIGHEST_AUDIBLE_HERTZ / 1000.0
				),
			},
			SignalView::Spectrogram => SignalPlot {
				graph: spectrogram_view(&self.spectrogram),
				vertical_labels: spectrogram_frequency_labels(),
				horizontal_labels: spectrogram_time_labels(),
				readout: pointer.map(|pointer| {
					let text = spectrogram_readout(
						&self.spectrogram,
						pointer,
						settings.spectrogram_tap,
					);
					(pointer, text, true)
				}),
				tooltip: format!(
					"The level of each frequency in Hz over the last {WINDOW_SECONDS} seconds, as a color from dark to bright. Input or Output selects the signal tap"
				),
			},
		}
	}
	fn render_route_facts(&self, engine: &Engine) -> Div {
		let meters = engine.meters();
		let (underrun_count, overrun_count) =
			(meters.output().underrun_count(), meters.overrun_count());
		let dropout_count = underrun_count + overrun_count;
		let latency = engine.latency_parts();
		let latency_text = format!(
			"Block {}, effects {}, queue {}, resampling {}, and device periods {}. Drift correction {:+.1} ppm. The cable and the recording app add their own buffers",
			formats::milliseconds(latency.block),
			formats::milliseconds(latency.effects),
			formats::milliseconds(latency.queue),
			formats::milliseconds(latency.resampling),
			formats::milliseconds(latency.device_periods),
			meters.output().drift_correction_ppm(),
		);
		let mut facts = Vec::new();
		if dropout_count > 0 {
			facts.push(
				fact(
					"dropouts",
					format!("{dropout_count} dropouts"),
					format!(
						"{underrun_count} underruns, when the output found the queue empty, and {overrun_count} overruns, when the capture side found the queue full"
					),
				)
				.text_color(theme::warning()),
			);
		}
		if let Some(loudness) = meters.loudness() {
			facts.extend(loudness_facts(loudness));
		}
		facts.extend(self.usage_facts());
		facts.push(fact(
			"latency",
			format!("Latency {:>5.1} ms", latency.total().as_secs_f64() * 1000.0),
			latency_text,
		));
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
					.flex_wrap()
					.items_center()
					.gap_x_2()
					.gap_y_1()
					.children(separated(facts)),
			)
	}

	fn usage_facts(&self) -> Vec<Stateful<Div>> {
		const PROCESSING_TOOLTIP: &str = "The time that the audio threads take to mix, resample, and process the audio, as a share of the time that the audio lasts. Peak is the slowest device period in the last half second. Near 100%, the device drops audio";
		let usage = &self.usage;
		let mut facts = vec![fact(
			"app-usage",
			format!(
				"CPU {}",
				usage
					.app_share
					.map_or_else(|| format!("{:>6}", "-"), formats::percentage)
			),
			"The processor time of the whole app, with the window, as a share of all logical processors, as Task Manager shows it",
		)];
		if let Some(share) = usage.processing_share {
			facts.push(fact(
				"processing-load",
				format!("Processing {}", formats::percentage(share)),
				PROCESSING_TOOLTIP,
			));
			facts.push(fact(
				"processing-peak",
				format!(
					"Peak {}",
					formats::percentage(f64::from(usage.largest_packet_share))
				),
				PROCESSING_TOOLTIP,
			));
		}
		facts
	}
}

/// One fact of the route row, in the monospace font with a fixed-width value,
/// so that the row does not shift as the values change.
fn fact(
	id: &'static str,
	text: String,
	tooltip: impl Into<SharedString>,
) -> Stateful<Div> {
	div()
		.id(id)
		.text_xs()
		.font_family(theme::MONOSPACE_FONT)
		.text_color(theme::text_muted())
		.tooltip(text_tooltip(tooltip))
		.child(text)
}

/// The facts with a " · " between each pair.
fn separated(facts: Vec<Stateful<Div>>) -> Vec<AnyElement> {
	let mut elements = Vec::with_capacity(facts.len() * 2);
	for (index, fact) in facts.into_iter().enumerate() {
		if index > 0 {
			elements.push(
				div()
					.text_xs()
					.text_color(theme::text_muted())
					.child("·")
					.into_any_element(),
			);
		}
		elements.push(fact.into_any_element());
	}
	elements
}

fn loudness_facts(loudness: Loudness) -> [Stateful<Div>; 2] {
	const TOOLTIP: &str = "The loudness of the processed output, as ITU-R BS.1770 measures it. Short-term is the last 3 seconds and momentary the last 400 ms. Streams often aim for -14 to -16 LUFS and voice calls near -20 LUFS";
	let text = |value: f32| {
		if value <= SILENT_LOUDNESS {
			format!("{:>5}", "-inf")
		} else {
			format!("{value:>5.1}")
		}
	};
	[
		fact(
			"loudness-short-term",
			format!("Short-term {} LUFS", text(loudness.short_term)),
			TOOLTIP,
		),
		fact(
			"loudness-momentary",
			format!("Momentary {} LUFS", text(loudness.momentary)),
			TOOLTIP,
		),
	]
}

struct SignalPlot {
	graph: Div,
	/// For the gutter left of the plot, from the top.
	vertical_labels: Vec<AxisLabel>,
	horizontal_labels: Vec<AxisLabel>,
	/// The pointer, its values, and whether its marker has a horizontal line.
	readout: Option<(PlotPointer, String, bool)>,
	tooltip: String,
}

/// A row with the gutter of the plot, which holds the axis labels and the meter
/// names right-aligned, and the content in the width of the plot.
fn gutter_row(gutter: impl IntoElement, content: impl IntoElement) -> Div {
	div()
		.flex()
		.items_center()
		.gap_2()
		.child(
			div()
				.flex_none()
				.w(GUTTER_WIDTH)
				.h_full()
				.flex()
				.items_center()
				.justify_end()
				.child(gutter),
		)
		.child(
			div()
				.flex_1()
				.min_w_0()
				.h_full()
				.flex()
				.flex_col()
				.justify_center()
				.child(content),
		)
}

fn level_readout(label: &'static str, color: Rgba, level: DisplayedLevel) -> Div {
	div()
		.flex_none()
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
