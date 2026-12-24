use gpui::{
	Bounds, Div, PathBuilder, Pixels, Point, Rgba, Window, canvas, fill, point,
	prelude::*, px, relative, size,
};
use mic_processor::dsp::EffectState;

use super::help::{Explained, Help};
use super::meter::level_fraction;
use super::plot_axes::axis_text;
use super::theme;
use crate::chain_editor::EffectKey;

const FLOOR_DECIBELS: f32 = -60.0;
const GRID_DECIBELS: [f32; 4] = [-12.0, -24.0, -36.0, -48.0];

pub fn transfer_curve(
	key: EffectKey,
	state: EffectState,
	input_peak: f32,
) -> Explained {
	let help = Help::new(
		"Curve",
		"The output level for each input level, in dBFS. The input goes from left to right and the output from the bottom to the top. On the gray diagonal, the effect changes nothing. The green mark is the level now.",
	);
	Explained::new(key.element_id("curve"), help, |curve| {
		curve
			.relative()
			.w_full()
			.h(theme::EFFECT_CURVE_HEIGHT)
			.overflow_hidden()
			.rounded(theme::RADIUS)
			.bg(theme::plot_background())
			.child(
				canvas(
					|_, _, _| {},
					move |bounds, (), window, _| {
						paint_grid(bounds, window);
						paint_curve(bounds, Some, theme::plot_line_strong(), window);
						paint_curve(
							bounds,
							|input| state.transfer_decibels(input),
							theme::text(),
							window,
						);
						paint_mark(bounds, &state, input_peak, window);
					},
				)
				.size_full(),
			)
			.children(labels())
	})
}

fn fraction(decibels: f32) -> f32 {
	(decibels - FLOOR_DECIBELS) / -FLOOR_DECIBELS
}

fn position(bounds: Bounds<Pixels>, input: f32, output: f32) -> Point<Pixels> {
	point(
		bounds.left() + bounds.size.width * fraction(input),
		bounds.bottom() - bounds.size.height * fraction(output),
	)
}

fn labels() -> impl Iterator<Item = Div> {
	GRID_DECIBELS.into_iter().map(|decibels| {
		axis_text(decibels.to_string())
			.absolute()
			.left_1()
			.bottom(relative(fraction(decibels)))
	})
}

fn paint_grid(bounds: Bounds<Pixels>, window: &mut Window) {
	for decibels in GRID_DECIBELS {
		let place = position(bounds, decibels, decibels);
		for line in [
			Bounds {
				origin: point(place.x, bounds.top()),
				size: size(theme::LINE_WIDTH, bounds.size.height),
			},
			Bounds {
				origin: point(bounds.left(), place.y),
				size: size(bounds.size.width, theme::LINE_WIDTH),
			},
		] {
			window.paint_quad(fill(line, theme::plot_line()));
		}
	}
}

fn paint_curve(
	bounds: Bounds<Pixels>,
	output_of: impl Fn(f32) -> Option<f32>,
	color: Rgba,
	window: &mut Window,
) {
	let mut path = PathBuilder::stroke(theme::CURVE_WIDTH);
	let mut offset = px(0.0);
	while offset <= bounds.size.width {
		let input = FLOOR_DECIBELS * (1.0 - offset / bounds.size.width);
		let Some(output) = output_of(input) else {
			return;
		};
		let place = position(bounds, input, output);
		if offset == px(0.0) {
			path.move_to(place);
		} else {
			path.line_to(place);
		}
		offset += theme::CURVE_STEP;
	}
	// A path that cannot be built is not painted in this frame.
	if let Ok(path) = path.build() {
		window.paint_path(path, color);
	}
}

fn paint_mark(
	bounds: Bounds<Pixels>,
	state: &EffectState,
	input_peak: f32,
	window: &mut Window,
) {
	let fraction = level_fraction(input_peak);
	if fraction <= 0.0 {
		return;
	}
	let input = FLOOR_DECIBELS * (1.0 - fraction);
	if let Some(output) = state.transfer_decibels(input) {
		let half = theme::CURVE_MARK_SIZE / 2.0;
		let place = position(bounds, input, output);
		let mark = Bounds {
			origin: point(place.x - half, place.y - half),
			size: size(theme::CURVE_MARK_SIZE, theme::CURVE_MARK_SIZE),
		};
		window.paint_quad(fill(mark, theme::accent()));
	}
}
