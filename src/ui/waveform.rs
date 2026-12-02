//! The waveform of one signal tap: the newest 10 ms at the right edge, on a
//! decibel scale that also shows quiet signals.

use gpui::{
	Bounds, IntoElement, Pixels, Rgba, Window, canvas, fill, point, prelude::*, px,
	size,
};
use mic_processor::engine::SampleRange;

use super::signal_dock::level_fraction;
use super::theme;

const GRID_DECIBELS: [f32; 2] = [-20.0, -40.0];

pub fn waveform(ranges: Vec<SampleRange>, color: Rgba) -> impl IntoElement {
	canvas(
		|_, _, _| {},
		move |bounds, (), window, _| {
			paint_grid(bounds, window);
			paint_ranges(bounds, &ranges, color, window);
		},
	)
	.size_full()
}

/// Lines at 0, and at -20 dBFS and -40 dBFS of both polarities.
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
		let offset = half_height * level_fraction(10_f32.powf(decibels / 20.0));
		paint_line(offset, window);
		paint_line(-offset, window);
	}
}

fn paint_ranges(
	bounds: Bounds<Pixels>,
	ranges: &[SampleRange],
	color: Rgba,
	window: &mut Window,
) {
	// Whole device pixels keep the columns free of seams while they scroll.
	let scale = window.scale_factor();
	let column_width = px(scale.round().max(1.0) / scale);
	let right = px((f32::from(bounds.right()) * scale).floor() / scale);
	let half_height = bounds.size.height / 2.0;
	let mut left = right;
	for range in ranges.iter().rev() {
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
