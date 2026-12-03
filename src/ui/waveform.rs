//! The waveforms of both signal taps over each other for the last 5 seconds, on
//! a decibel scale that also shows quiet signals. They scroll smoothly at the
//! refresh rate of the monitor.

use std::collections::VecDeque;

use gpui::{
	Bounds, Div, Pixels, Rgba, Window, canvas, div, fill, point, prelude::*, px,
	relative, size,
};
use mic_processor::engine::{
	PROCESSING_SAMPLE_RATE, SampleRange, WAVEFORM_SPAN_SAMPLES, WaveformSpan,
};

use super::meter::level_fraction;
use super::theme;

const GRID_DECIBELS: [i16; 3] = [-12, -24, -42];
pub const WINDOW_SECONDS: f64 = 5.0;
#[expect(
	clippy::cast_precision_loss,
	reason = "The rate and the span length are small integers."
)]
const SPANS_PER_SECOND: f64 =
	PROCESSING_SAMPLE_RATE as f64 / WAVEFORM_SPAN_SAMPLES as f64;
#[expect(
	clippy::cast_possible_truncation,
	clippy::cast_sign_loss,
	reason = "5 seconds of spans is a small positive count."
)]
const WINDOW_SPANS: usize = (WINDOW_SECONDS * SPANS_PER_SECOND) as usize;
/// The history keeps 1 second more than it shows, for the lag of the playhead.
#[expect(
	clippy::cast_possible_truncation,
	clippy::cast_sign_loss,
	reason = "1 second of spans is a small positive count."
)]
const CAPACITY_SPANS: usize = WINDOW_SPANS + SPANS_PER_SECOND as usize;
/// The playhead stays this far behind the newest span, beyond one block, so that
/// it never waits for the next block.
const LAG_MARGIN_SECONDS: f64 = 0.015;
/// A playhead this far from its target jumps to it, such as after a pause.
const SNAP_SECONDS: f64 = 0.1;
/// The share of its distance to the target that the playhead closes per second.
/// It absorbs the drift between the device clock and the clock of the window
/// without a visible step.
const CORRECTION_PER_SECOND: f64 = 2.0;

/// The received spans and the time that the right edge of the waveforms shows.
pub struct WaveformHistory {
	/// The newest span is the last.
	spans: VecDeque<WaveformSpan>,
	/// The spans received since the window opened.
	received_count: u64,
	/// The time at the right edge, in spans since the window opened.
	playhead: f64,
}

impl WaveformHistory {
	pub fn new() -> Self {
		Self {
			spans: VecDeque::with_capacity(CAPACITY_SPANS),
			received_count: 0,
			playhead: 0.0,
		}
	}

	pub fn push(&mut self, span: WaveformSpan) {
		if self.spans.len() == CAPACITY_SPANS {
			self.spans.pop_front();
		}
		self.spans.push_back(span);
		self.received_count += 1;
	}

	/// Moves the playhead by `seconds` of the clock, toward one block and a margin
	/// behind the newest span. The spans arrive one block at a time, so the
	/// playhead moves evenly between them.
	#[expect(
		clippy::cast_precision_loss,
		reason = "Counts of spans and block sizes stay far below 2^52."
	)]
	pub fn advance(&mut self, seconds: f64, block_size: usize) {
		let lag_seconds =
			block_size as f64 / f64::from(PROCESSING_SAMPLE_RATE) + LAG_MARGIN_SECONDS;
		let target = self.received_count as f64 - lag_seconds * SPANS_PER_SECOND;
		let moved = self.playhead + seconds * SPANS_PER_SECOND;
		self.playhead = if (moved - target).abs() > SNAP_SECONDS * SPANS_PER_SECOND {
			target
		} else {
			moved + (target - moved) * (seconds * CORRECTION_PER_SECOND).min(1.0)
		};
	}

	/// The spans that the window shows, with the time of the first one.
	fn visible(&self) -> VisibleSpans {
		let first_index = self.received_count - self.spans.len() as u64;
		VisibleSpans {
			spans: self.spans.iter().copied().collect(),
			first_index,
			playhead: self.playhead,
		}
	}
}

/// A copy of the history for one frame.
struct VisibleSpans {
	spans: Vec<WaveformSpan>,
	first_index: u64,
	playhead: f64,
}

/// The mixed input lies behind the translucent processed output, so that what
/// the chain removed stays visible.
pub fn waveform(history: &WaveformHistory) -> Div {
	let visible = history.visible();
	let plot = canvas(
		|_, _, _| {},
		move |bounds, (), window, _| {
			paint_grid(bounds, window);
			paint_columns(
				bounds,
				&visible,
				|span| span.mixed_input,
				theme::waveform_input(),
				window,
			);
			paint_columns(
				bounds,
				&visible,
				|span| span.processed_output,
				theme::waveform_output(),
				window,
			);
		},
	);
	div().relative().size_full().child(plot.size_full()).children(
		GRID_DECIBELS.into_iter().map(|decibels| {
			div()
				.absolute()
				.left_1()
				.top(relative(0.5 - grid_fraction(decibels) / 2.0))
				.text_size(theme::METER_LABEL_SIZE)
				.line_height(theme::METER_LABEL_SIZE)
				.text_color(theme::text_muted())
				.child(decibels.to_string())
		}),
	)
}

/// Lines at silence, and at each grid level of both polarities.
fn paint_grid(bounds: Bounds<Pixels>, window: &mut Window) {
	let half_height = bounds.size.height / 2.0;
	let paint_line = |offset: Pixels, window: &mut Window| {
		let line = Bounds {
			origin: point(bounds.left(), bounds.center().y + offset),
			size: size(bounds.size.width, px(1.0)),
		};
		window.paint_quad(fill(line, theme::border()));
	};
	paint_line(px(0.0), window);
	for decibels in GRID_DECIBELS {
		let offset = half_height * grid_fraction(decibels);
		paint_line(offset, window);
		paint_line(-offset, window);
	}
}

fn grid_fraction(decibels: i16) -> f32 {
	level_fraction(10_f32.powf(f32::from(decibels) / 20.0))
}

/// One column per device pixel, or per span when the spans are fewer. Each
/// column holds the extremes of its spans. The columns belong to fixed times and
/// move by fractions of a pixel, so that they scroll smoothly without shimmer.
#[expect(
	clippy::cast_precision_loss,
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
	let paint =
		|column: u64, range: SampleRange, has_clipped: bool, window: &mut Window| {
			let top = bounds.center().y - half_height * signed_fraction(range.maximum);
			let bottom =
				bounds.center().y - half_height * signed_fraction(range.minimum);
			let quad = Bounds {
				origin: point(column_left(column), top),
				size: size(column_width, (bottom - top).max(px(1.0))),
			};
			window.paint_quad(fill(
				quad,
				if has_clipped { theme::meter_clip() } else { color },
			));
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
