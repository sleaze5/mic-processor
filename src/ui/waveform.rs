//! The waveforms of both signal taps over each other: the newest 10 ms at the
//! right edge, on a decibel scale that also shows quiet signals.

use gpui::{
	Bounds, Div, Pixels, Rgba, Window, canvas, div, fill, point, prelude::*, px,
	relative, size,
};
use mic_processor::engine::{SampleRange, WaveformSpan};

use super::meter::level_fraction;
use super::theme;

const GRID_DECIBELS: [i16; 3] = [-12, -24, -42];

/// The mixed input lies behind the translucent processed output, so that what
/// the chain removed stays visible.
pub fn waveform(spans: Vec<WaveformSpan>) -> Div {
	let plot = canvas(
		|_, _, _| {},
		move |bounds, (), window, _| {
			paint_grid(bounds, window);
			paint_ranges(
				bounds,
				spans.iter().map(|span| span.mixed_input),
				theme::waveform_input(),
				window,
			);
			paint_ranges(
				bounds,
				spans.iter().map(|span| span.processed_output),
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

fn paint_ranges(
	bounds: Bounds<Pixels>,
	ranges: impl DoubleEndedIterator<Item = SampleRange>,
	color: Rgba,
	window: &mut Window,
) {
	// Whole device pixels keep the columns free of seams while they scroll.
	let scale = window.scale_factor();
	let column_width = px(scale.round().max(1.0) / scale);
	let right = px((f32::from(bounds.right()) * scale).floor() / scale);
	let half_height = bounds.size.height / 2.0;
	let mut left = right;
	for range in ranges.rev() {
		left -= column_width;
		if left < bounds.left() {
			return;
		}
		let top = bounds.center().y - half_height * signed_fraction(range.maximum);
		let bottom = bounds.center().y - half_height * signed_fraction(range.minimum);
		let column = Bounds {
			origin: point(left, top),
			size: size(column_width, (bottom - top).max(px(1.0))),
		};
		let has_clipped = range.maximum >= 1.0 || range.minimum <= -1.0;
		let column_color = if has_clipped { theme::meter_clip() } else { color };
		window.paint_quad(fill(column, column_color));
	}
}

fn signed_fraction(sample: f32) -> f32 {
	level_fraction(sample.abs()).copysign(sample)
}
