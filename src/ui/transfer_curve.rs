//! The transfer curve of an effect: the output level for each input level, and
//! where the current input is.

use gpui::{
	Bounds, Div, PathBuilder, Pixels, Point, Window, canvas, div, fill, point,
	prelude::*, px, size,
};
use mic_processor::dsp::EffectState;

use super::meter::level_fraction;
use super::theme;

/// Both axes show this level to 0 dBFS.
const FLOOR_DECIBELS: f32 = -60.0;
const GRID_DECIBELS: [f32; 3] = [-45.0, -30.0, -15.0];
/// The curve has a point at every 2 pixels.
const CURVE_STEP: f32 = 2.0;

/// `input_peak` is the linear level of the mark on the curve.
pub fn transfer_curve(state: EffectState, input_peak: f32) -> Div {
	div()
		.flex_none()
		.size(theme::TRANSFER_CURVE_SIZE)
		.rounded(theme::RADIUS)
		.overflow_hidden()
		.bg(theme::chrome())
		.border_1()
		.border_color(theme::border())
		.child(
			canvas(
				|_, _, _| {},
				move |bounds, (), window, _| {
					paint_grid(bounds, window);
					paint_curve(bounds, &state, window);
					paint_mark(bounds, &state, input_peak, window);
				},
			)
			.size_full(),
		)
}

fn position(bounds: Bounds<Pixels>, input: f32, output: f32) -> Point<Pixels> {
	let fraction = |decibels: f32| (decibels - FLOOR_DECIBELS) / -FLOOR_DECIBELS;
	point(
		bounds.left() + bounds.size.width * fraction(input),
		bounds.bottom() - bounds.size.height * fraction(output),
	)
}

fn paint_grid(bounds: Bounds<Pixels>, window: &mut Window) {
	for decibels in GRID_DECIBELS {
		let place = position(bounds, decibels, decibels);
		for line in [
			Bounds {
				origin: point(place.x, bounds.top()),
				size: size(px(1.0), bounds.size.height),
			},
			Bounds {
				origin: point(bounds.left(), place.y),
				size: size(bounds.size.width, px(1.0)),
			},
		] {
			window.paint_quad(fill(line, theme::border()));
		}
	}
}

fn paint_curve(bounds: Bounds<Pixels>, state: &EffectState, window: &mut Window) {
	let mut path = PathBuilder::stroke(px(2.0));
	let mut offset = px(0.0);
	while offset <= bounds.size.width {
		let input = FLOOR_DECIBELS * (1.0 - offset / bounds.size.width);
		let Some(output) = state.transfer_decibels(input) else {
			return;
		};
		let place = position(bounds, input, output);
		if offset == px(0.0) {
			path.move_to(place);
		} else {
			path.line_to(place);
		}
		offset += px(CURVE_STEP);
	}
	// A path that cannot be built is not painted in this frame.
	if let Ok(path) = path.build() {
		window.paint_path(path, theme::accent());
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
		window.paint_quad(fill(mark, theme::text()));
	}
}
