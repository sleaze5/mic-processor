use std::collections::VecDeque;

use gpui::{
	Bounds, Div, Pixels, Rgba, SharedString, Window, canvas, div, fill, point,
	prelude::*, px, size,
};
use mic_processor::dsp::decibels_to_gain;
use mic_processor::engine::{
	PROCESSING_SAMPLE_RATE, SampleRange, WAVEFORM_SPAN_SAMPLES, WaveformSpan,
};

use super::meter::{decibel_text, level_fraction};
use super::playhead::Playhead;
use super::plot_axes::{
	AxisLabel, PlotPointer, paint_time_lines, seconds_ago_text, time_labels,
};
use super::theme;

const GRID_DECIBELS: [i16; 2] = [-24, -48];
pub const WINDOW_SECONDS: f64 = 5.0;
const SPANS_PER_SECOND: f64 =
	PROCESSING_SAMPLE_RATE as f64 / WAVEFORM_SPAN_SAMPLES as f64;
#[expect(
	clippy::cast_possible_truncation,
	clippy::cast_sign_loss,
	reason = "5 seconds of spans is a small positive count."
)]
const WINDOW_SPANS: usize = (WINDOW_SECONDS * SPANS_PER_SECOND) as usize;
// One extra second covers the lag of the playhead.
#[expect(
	clippy::cast_possible_truncation,
	clippy::cast_sign_loss,
	reason = "1 second of spans is a small positive count."
)]
const CAPACITY_SPANS: usize = WINDOW_SPANS + SPANS_PER_SECOND as usize;

pub struct WaveformHistory {
	spans: VecDeque<WaveformSpan>,
	playhead: Playhead,
}

impl WaveformHistory {
	pub fn new() -> Self {
		Self {
			spans: VecDeque::with_capacity(CAPACITY_SPANS),
			playhead: Playhead::new(SPANS_PER_SECOND),
		}
	}

	pub fn push(&mut self, span: WaveformSpan) {
		if self.spans.len() == CAPACITY_SPANS {
			self.spans.pop_front();
		}
		self.spans.push_back(span);
		self.playhead.receive_column();
	}

	pub fn advance(&mut self, seconds: f64, block_size: usize) {
		self.playhead
			.advance(seconds, block_size as f64 / f64::from(PROCESSING_SAMPLE_RATE));
	}

	fn first_index(&self) -> u64 {
		self.playhead.received_count() - self.spans.len() as u64
	}

	fn visible(&self) -> VisibleSpans {
		VisibleSpans {
			spans: self.spans.iter().copied().collect(),
			first_index: self.first_index(),
			playhead: self.playhead.position(),
		}
	}

	/// The lowest and highest samples of the time under one point of the plot.
	#[expect(
		clippy::cast_possible_truncation,
		clippy::cast_sign_loss,
		reason = "Span positions are small positive values."
	)]
	fn span_at(&self, pointer: PlotPointer) -> Option<WaveformSpan> {
		let spans_per_point = WINDOW_SPANS as f64 / f64::from(pointer.plot_width);
		let center =
			self.playhead.position() - f64::from(1.0 - pointer.x) * WINDOW_SPANS as f64;
		let first = (center - spans_per_point / 2.0).floor().max(0.0) as u64;
		let last = (center + spans_per_point / 2.0).floor().max(0.0) as u64;
		let first = first.max(self.first_index());
		(first..=last)
			.filter_map(|index| self.spans.get((index - self.first_index()) as usize))
			.copied()
			.reduce(|merged, span| WaveformSpan {
				mixed_input: merged_range(merged.mixed_input, span.mixed_input),
				processed_output: merged_range(
					merged.processed_output,
					span.processed_output,
				),
			})
	}
}

fn merged_range(first: SampleRange, second: SampleRange) -> SampleRange {
	SampleRange {
		minimum: first.minimum.min(second.minimum),
		maximum: first.maximum.max(second.maximum),
	}
}

struct VisibleSpans {
	spans: Vec<WaveformSpan>,
	first_index: u64,
	playhead: f64,
}

pub fn waveform(history: &WaveformHistory, is_mixed_input_shown: bool) -> Div {
	let visible = history.visible();
	let plot = canvas(
		|_, _, _| {},
		move |bounds, (), window, _| {
			paint_grid(bounds, window);
			if is_mixed_input_shown {
				paint_columns(
					bounds,
					&visible,
					|span| span.mixed_input,
					theme::input_signal_dim(),
					window,
				);
			}
			paint_columns(
				bounds,
				&visible,
				|span| span.processed_output,
				theme::output_signal(),
				window,
			);
		},
	);
	div().size_full().child(plot.size_full())
}

pub fn waveform_level_labels() -> Vec<AxisLabel> {
	let mut labels = vec![AxisLabel::new(0.0, "0 dB"), AxisLabel::new(1.0, "0")];
	for decibels in GRID_DECIBELS {
		let offset = grid_fraction(decibels) / 2.0;
		let text = SharedString::from(decibels.to_string());
		labels.push(AxisLabel::new(0.5 - offset, text.clone()));
		labels.push(AxisLabel::new(0.5 + offset, text));
	}
	labels
}

pub fn waveform_time_labels() -> Vec<AxisLabel> {
	time_labels(WINDOW_SECONDS)
}

pub fn waveform_readout(
	history: &WaveformHistory,
	pointer: PlotPointer,
	is_mixed_input_shown: bool,
) -> String {
	let span = history.span_at(pointer).unwrap_or_default();
	let peak =
		|range: SampleRange| decibel_text(range.minimum.abs().max(range.maximum.abs()));
	let input = if is_mixed_input_shown {
		format!(" · In {} dB", peak(span.mixed_input))
	} else {
		String::new()
	};
	format!(
		"{} · Out {} dB{input}",
		seconds_ago_text(pointer.x, WINDOW_SECONDS),
		peak(span.processed_output)
	)
}

fn paint_grid(bounds: Bounds<Pixels>, window: &mut Window) {
	let half_height = bounds.size.height / 2.0;
	let paint_line = |offset: Pixels, color: Rgba, window: &mut Window| {
		let line = Bounds {
			origin: point(bounds.left(), bounds.center().y + offset),
			size: size(bounds.size.width, theme::LINE_WIDTH),
		};
		window.paint_quad(fill(line, color));
	};
	for decibels in GRID_DECIBELS {
		let offset = half_height * grid_fraction(decibels);
		paint_line(offset, theme::plot_line(), window);
		paint_line(-offset, theme::plot_line(), window);
	}
	paint_time_lines(bounds, WINDOW_SECONDS, window);
	paint_line(px(0.0), theme::plot_line_strong(), window);
}

fn grid_fraction(decibels: i16) -> f32 {
	level_fraction(decibels_to_gain(f32::from(decibels)))
}

// Columns belong to fixed times, so they scroll without shimmer.
#[expect(
	clippy::cast_possible_truncation,
	clippy::cast_sign_loss,
	reason = "Widths in device pixels and counts of spans are small positive values."
)]
fn paint_columns(
	bounds: Bounds<Pixels>,
	visible: &VisibleSpans,
	range_of: impl Fn(&WaveformSpan) -> SampleRange,
	color: Rgba,
	window: &mut Window,
) {
	let device_width = (f32::from(bounds.size.width) * window.scale_factor()).floor();
	if device_width < 1.0 {
		return;
	}
	let column_count = (device_width as usize).min(WINDOW_SPANS);
	let column_width = bounds.size.width / column_count as f32;
	let spans_per_column = WINDOW_SPANS as f64 / column_count as f64;
	let half_height = bounds.size.height / 2.0;
	let column_left = |column: u64| {
		let spans_to_right_edge = visible.playhead - column as f64 * spans_per_column;
		bounds.right() - column_width * (spans_to_right_edge / spans_per_column) as f32
	};
	let paint = |column: u64,
	             range: SampleRange,
	             has_clipped: bool,
	             window: &mut Window| {
		let top = bounds.center().y - half_height * signed_fraction(range.maximum);
		let bottom = bounds.center().y - half_height * signed_fraction(range.minimum);
		let quad = Bounds {
			origin: point(column_left(column), top),
			size: size(column_width, (bottom - top).max(theme::LINE_WIDTH)),
		};
		window
			.paint_quad(fill(quad, if has_clipped { theme::danger() } else { color }));
	};
	let mut current: Option<(u64, SampleRange, bool)> = None;
	for (offset, span) in visible.spans.iter().enumerate().rev() {
		let index = visible.first_index + offset as u64;
		if index as f64 >= visible.playhead {
			continue;
		}
		let column = (index as f64 / spans_per_column) as u64;
		let range = range_of(span);
		let has_clipped = range.maximum >= 1.0 || range.minimum <= -1.0;
		match &mut current {
			Some((current_column, merged, merged_clip))
				if *current_column == column =>
			{
				merged.minimum = merged.minimum.min(range.minimum);
				merged.maximum = merged.maximum.max(range.maximum);
				*merged_clip |= has_clipped;
			},
			_ => {
				if let Some((done_column, merged, merged_clip)) = current {
					paint(done_column, merged, merged_clip, window);
				}
				if column_left(column) + column_width < bounds.left() {
					return;
				}
				current = Some((column, range, has_clipped));
			},
		}
	}
	if let Some((column, merged, has_clipped)) = current {
		paint(column, merged, has_clipped, window);
	}
}

fn signed_fraction(sample: f32) -> f32 {
	level_fraction(sample.abs()).copysign(sample)
}
