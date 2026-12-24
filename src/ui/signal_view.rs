use std::rc::Rc;

use gpui::{Context, Div, MouseMoveEvent, SharedString, Stateful, div, prelude::*};
use mic_processor::dsp::{HIGHEST_AUDIBLE_HERTZ, LOWEST_AUDIBLE_HERTZ};
use mic_processor::settings::{SignalTap, SignalView};

use super::controls::{measure_bounds, measurement, option_button, small_text, switch};
use super::help::{Explained, Help};
use super::meter::{DisplayedLevel, LevelColors, decibel_text, level_column, level_scale};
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

const LOUDNESS_TARGETS: &str =
	"Streams often aim for -14 to -16 LUFS, and voice calls for -20 LUFS.";

struct SignalPlot {
	graph: Div,
	/// For the gutter left of the plot, from the top.
	vertical_labels: Vec<AxisLabel>,
	horizontal_labels: Vec<AxisLabel>,
	/// The pointer, its values, and whether its marker has a horizontal line.
	readout: Option<(PlotPointer, String, bool)>,
	help: Help,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MeterSide {
	Left,
	Right,
}

impl MainWindow {
	/// The plot between the levels of the mixed input and the processed output.
	pub(super) fn render_signals(&self, cx: &Context<Self>) -> Div {
		let [mixed_input, processed_output] = self.displayed_levels;
		let [shown_input, shown_output] = self.shown_values.levels;
		let input_colors =
			LevelColors { peak: theme::input_signal_dim(), rms: theme::input_signal() };
		// Green is what others hear.
		let output_colors = if self.controller.is_output_muted() {
			input_colors
		} else {
			LevelColors { peak: theme::output_signal_dim(), rms: theme::accent() }
		};
		div()
			.flex()
			.flex_none()
			.flex_col()
			.gap_2p5()
			.px(theme::PANE_PADDING)
			.pt_2p5()
			.pb_3()
			.border_b_1()
			.border_color(theme::separator())
			.child(self.render_signal_controls(cx))
			.child(
				div()
					.flex()
					.gap_2p5()
					.h(theme::SIGNAL_HEIGHT)
					.child(render_level(
						"In",
						"The level of the mixed input, before the effects.",
						[mixed_input, shown_input],
						input_colors,
						MeterSide::Left,
					))
					.child(self.render_plot(cx))
					.child(render_level(
						"Out",
						"The level of the processed output, after the effects. It is gray while the output is muted.",
						[processed_output, shown_output],
						output_colors,
						MeterSide::Right,
					)),
			)
	}

	fn render_signal_controls(&self, cx: &Context<Self>) -> Div {
		let settings = self.controller.settings();
		let views = SIGNAL_VIEWS.map(|(view, label, description)| {
			option_button(label, label, view == settings.signal_view)
				.help(Help::new(label, description))
				.on_click(cx.listener(move |main_window, _, _, cx| {
					main_window.controller.select_signal_view(view);
					cx.notify();
				}))
		});
		div()
			.flex()
			.flex_wrap()
			.items_center()
			.justify_between()
			.gap_x_4()
			.gap_y_1p5()
			.child(
				div()
					.flex()
					.flex_wrap()
					.items_center()
					.gap_x_4()
					.gap_y_1p5()
					.child(div().flex().gap_1().children(views))
					.child(if settings.signal_view == SignalView::Spectrogram {
						self.render_spectrogram_tap(cx)
					} else {
						self.render_mixed_input_switch(cx)
					}),
			)
			.children(self.render_loudness())
	}

	fn render_spectrogram_tap(&self, cx: &Context<Self>) -> Div {
		let selected = self.controller.settings().spectrogram_tap;
		let taps = SIGNAL_TAPS.map(|(tap, label, description)| {
			option_button(label, label, tap == selected)
				.help(Help::new(label, description))
				.on_click(cx.listener(move |main_window, _, _, cx| {
					main_window.controller.select_spectrogram_tap(tap);
					cx.notify();
				}))
		});
		div()
			.flex()
			.items_center()
			.gap_4()
			.child(div().flex().gap_1().children(taps))
			.child(spectrogram_legend(selected))
	}

	fn render_mixed_input_switch(&self, cx: &Context<Self>) -> Div {
		const LABEL: &str = "Mixed input";
		let is_shown = !self.controller.settings().is_mixed_input_hidden;
		div()
			.flex()
			.items_center()
			.gap_2()
			.child(div().text_color(theme::text_muted()).child(LABEL))
			.child(
				switch("mixed-input-switch", LABEL, is_shown)
					.help(Help::new(
						LABEL,
						"Shows the mixed input in gray behind the processed output.",
					))
					.on_click(cx.listener(move |main_window, _, _, cx| {
						main_window.controller.set_mixed_input_hidden(is_shown);
						cx.notify();
					})),
			)
	}

	fn render_loudness(&self) -> Option<Div> {
		let loudness = self.controller.engine()?.meters().loudness()?;
		let readout = |label: &'static str, value: f32, span: &str| {
			let help = Help::new(
				label,
				format!(
					"The loudness of the processed output over the last {span}, as ITU-R BS.1770 measures it. {LOUDNESS_TARGETS}"
				),
			);
			Explained::new(label, help, |readout| {
				readout
					.flex()
					.gap_2()
					.child(div().text_color(theme::text_muted()).child(label))
					.child(measurement(&formats::loudness(value)))
			})
		};
		Some(
			div()
				.flex()
				.flex_wrap()
				.gap_x_4()
				.child(readout("Short-term", loudness.short_term, "3 seconds"))
				.child(readout("Momentary", loudness.momentary, "400 ms")),
		)
	}

	fn render_plot(&self, cx: &Context<Self>) -> Explained {
		let plot = self.signal_plot();
		let area = div()
			.id("signal-plot")
			.relative()
			.flex_1()
			.min_w_0()
			.h_full()
			.overflow_hidden()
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
			.child(plot.graph)
			.child(measure_bounds(Rc::clone(&self.plot_bounds)))
			.children(plot.readout.map(|(pointer, text, has_horizontal_line)| {
				pointer_marker(pointer, text, has_horizontal_line)
			}));
		let gutter = || div().flex_none().w(theme::PLOT_GUTTER_WIDTH);
		Explained::new("signal-panel", plot.help, |panel| {
			panel
				.flex()
				.flex_1()
				.flex_col()
				.min_w_0()
				.gap_1()
				.px_2()
				.py_1p5()
				.rounded(theme::RADIUS)
				.bg(theme::plot_background())
				.child(
					div()
						.flex()
						.flex_1()
						.min_h_0()
						.gap_2()
						.child(
							gutter()
								.h_full()
								.child(vertical_axis(plot.vertical_labels)),
						)
						.child(area),
				)
				.child(
					div().flex().flex_none().gap_2().child(gutter()).child(
						div()
							.flex_1()
							.min_w_0()
							.child(horizontal_axis(plot.horizontal_labels)),
					),
				)
		})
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
				help: Help::new(
					"Waveform",
					format!(
						"The last {WINDOW_SECONDS} seconds in dBFS. Each column is the lowest and the highest sample of its time. Gray is what the chain removed."
					),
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
				help: Help::new(
					"Spectrum",
					format!(
						"The level in dB of each frequency from {LOWEST_AUDIBLE_HERTZ} Hz to {} kHz. Gray is the mixed input, green the processed output, and the line the held peaks of the output. Gray above green is what the chain removed.",
						HIGHEST_AUDIBLE_HERTZ / 1000.0
					),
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
				help: Help::new(
					"Spectrogram",
					format!(
						"The level of each frequency in Hz over the last {WINDOW_SECONDS} seconds, from dark for quiet to bright for loud."
					),
				),
			},
		}
	}
}

const SIGNAL_VIEWS: [(SignalView, &str, &str); 3] = [
	(SignalView::Waveform, "Waveform", "Shows how loud the signal is over time."),
	(SignalView::Spectrum, "Spectrum", "Shows how loud each frequency is now."),
	(
		SignalView::Spectrogram,
		"Spectrogram",
		"Shows how loud each frequency is over time.",
	),
];

const SIGNAL_TAPS: [(SignalTap, &str, &str); 2] = [
	(
		SignalTap::MixedInput,
		"Input",
		"Shows the spectrogram of the mixed input, before the effects.",
	),
	(
		SignalTap::ProcessedOutput,
		"Output",
		"Shows the spectrogram of the processed output, after the effects.",
	),
];

/// A tall level meter with its scale at the outer side. Its number shows the second
/// level.
fn render_level(
	name: &'static str,
	description: &str,
	[level, shown_level]: [DisplayedLevel; 2],
	colors: LevelColors,
	side: MeterSide,
) -> Explained {
	let text = format!(
		"{description} The bar is the RMS level, its dim part the peak, and the white mark holds the highest peak for a moment."
	);
	let help = Help::new(name, text).with_facts(move || {
		format!(
			"Peak {} dBFS · RMS {} dBFS",
			decibel_text(shown_level.held_peak),
			decibel_text(shown_level.rms)
		)
	});
	let scale = div().flex_1().h_full().child(level_scale());
	let bar = level_column(level, colors);
	let columns = div().flex().flex_1().min_h_0().gap_1();
	let columns = match side {
		MeterSide::Left => columns.child(scale).child(bar),
		MeterSide::Right => columns.child(bar).child(scale),
	};
	let (title, title_color): (SharedString, _) = if level.is_clipping() {
		("Clip".into(), theme::danger())
	} else {
		(name.into(), theme::text_muted())
	};
	let align = |line: Stateful<Div>| match side {
		MeterSide::Left => line.items_end(),
		MeterSide::Right => line.items_start(),
	};
	Explained::new(name, help, |meter| {
		align(meter.flex().flex_none().flex_col().w(theme::LEVEL_METER_WIDTH).gap_1())
			.child(small_text(title).text_color(title_color))
			.child(columns.w_full())
			.child(small_text(decibel_text(shown_level.held_peak)))
	})
}
