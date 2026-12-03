//! The spectra of both signal taps over each other, from 20 Hz to 20 kHz on a
//! logarithmic scale, with the held peaks of the processed output.

use gpui::{
	Bounds, Div, PathBuilder, Pixels, Rgba, Window, canvas, div, fill, point,
	prelude::*, px, relative, size,
};
use mic_processor::engine::{
	SPECTRUM_BINS, SPECTRUM_FLOOR_DECIBELS, Spectrum, bin_frequency,
};

use super::theme;

const LOWEST_HERTZ: f32 = 20.0;
const HIGHEST_HERTZ: f32 = 20_000.0;
const LOWEST_DECIBELS: f32 = -90.0;
const GRID_HERTZ: [f32; 9] =
	[50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10_000.0, 20_000.0];
const LABELED_HERTZ: [(f32, &str); 3] =
	[(100.0, "100"), (1000.0, "1k"), (10_000.0, "10k")];
const GRID_DECIBELS: [f32; 3] = [-24.0, -48.0, -72.0];
/// A displayed level falls this fast, so that short sounds stay readable.
const FALL_DECIBELS_PER_SECOND: f32 = 40.0;
const HELD_FALL_DECIBELS_PER_SECOND: f32 = 10.0;
/// The curves have a point every 2 pixels.
const POINT_STEP: f32 = 2.0;

/// The levels that the view shows, with their ballistics.
pub struct DisplayedSpectrum {
	mixed_input: Vec<f32>,
	processed_output: Vec<f32>,
	held_output: Vec<f32>,
}

impl DisplayedSpectrum {
	pub fn new() -> Self {
		let silent = vec![SPECTRUM_FLOOR_DECIBELS; SPECTRUM_BINS];
		Self {
			mixed_input: silent.clone(),
			processed_output: silent.clone(),
			held_output: silent,
		}
	}

	/// The levels after `seconds`, in which the route measured `measured`, if it
	/// measured a spectrum. The motion depends on time alone.
	pub fn follow(&mut self, measured: Option<&Spectrum>, seconds: f32) {
		let fall = FALL_DECIBELS_PER_SECOND * seconds;
		let held_fall = HELD_FALL_DECIBELS_PER_SECOND * seconds;
		let silent = [SPECTRUM_FLOOR_DECIBELS; SPECTRUM_BINS];
		let (mixed_input, processed_output) = measured
			.map_or((&silent[..], &silent[..]), |spectrum| {
				(&spectrum.mixed_input[..], &spectrum.processed_output[..])
			});
		follow_levels(&mut self.mixed_input, mixed_input, fall);
		follow_levels(&mut self.processed_output, processed_output, fall);
		follow_levels(&mut self.held_output, processed_output, held_fall);
	}

	/// A copy for one frame.
	fn snapshot(&self) -> Self {
		Self {
			mixed_input: self.mixed_input.clone(),
			processed_output: self.processed_output.clone(),
			held_output: self.held_output.clone(),
		}
	}
}

fn follow_levels(displayed: &mut [f32], measured: &[f32], fall: f32) {
	for (displayed, measured) in displayed.iter_mut().zip(measured) {
		*displayed = measured.max(*displayed - fall).max(SPECTRUM_FLOOR_DECIBELS);
	}
}

/// The mixed input lies behind the translucent processed output, so that what
/// the chain removed stays visible, as in the waveforms.
pub fn spectrum_view(displayed: &DisplayedSpectrum) -> Div {
	let levels = displayed.snapshot();
	let plot = canvas(
		|_, _, _| {},
		move |bounds, (), window, _| {
			paint_grid(bounds, window);
			paint_area(bounds, &levels.mixed_input, theme::waveform_input(), window);
			paint_area(
				bounds,
				&levels.processed_output,
				theme::waveform_output(),
				window,
			);
			paint_line(bounds, &levels.held_output, theme::accent(), window);
		},
	);
	let label = |text: &'static str| {
		div()
			.absolute()
			.text_size(theme::METER_LABEL_SIZE)
			.line_height(theme::METER_LABEL_SIZE)
			.text_color(theme::text_muted())
			.child(text)
	};
	div()
		.relative()
		.size_full()
		.child(plot.size_full())
		.children(LABELED_HERTZ.into_iter().map(|(frequency, text)| {
			label(text)
				.bottom_0p5()
				.left(relative(frequency_fraction(frequency)))
				.ml_1()
		}))
		.children(GRID_DECIBELS.into_iter().zip(["-24", "-48", "-72"]).map(
			|(decibels, text)| {
				label(text).left_1().top(relative(level_fraction(decibels)))
			},
		))
}

/// The share of the width from the left edge at a frequency.
fn frequency_fraction(frequency: f32) -> f32 {
	(frequency / LOWEST_HERTZ).ln() / (HIGHEST_HERTZ / LOWEST_HERTZ).ln()
}

fn frequency_at(fraction: f32) -> f32 {
	LOWEST_HERTZ * (HIGHEST_HERTZ / LOWEST_HERTZ).powf(fraction)
}

/// The share of the height from the top edge at a level.
fn level_fraction(decibels: f32) -> f32 {
	(decibels / LOWEST_DECIBELS).clamp(0.0, 1.0)
}

/// The level that a span of frequencies shows: the loudest bin inside it, or,
/// where the span is narrower than a bin, the level between the closest bins.
#[expect(
	clippy::cast_possible_truncation,
	clippy::cast_sign_loss,
	clippy::cast_precision_loss,
	reason = "Bin positions are small positive values."
)]
fn level_between(levels: &[f32], low_hertz: f32, high_hertz: f32) -> f32 {
	let bin_width = bin_frequency(1.0);
	let first = (low_hertz / bin_width).ceil() as usize;
	let last = ((high_hertz / bin_width).floor() as usize).min(levels.len() - 1);
	if first <= last {
		return levels[first..=last]
			.iter()
			.copied()
			.fold(SPECTRUM_FLOOR_DECIBELS, f32::max);
	}
	let position = f32::midpoint(low_hertz, high_hertz) / bin_width;
	let below = (position.floor() as usize).min(levels.len() - 1);
	let above = (below + 1).min(levels.len() - 1);
	let share = position - below as f32;
	levels[below] + (levels[above] - levels[below]) * share
}

/// The points of a curve, from the left edge to the right edge.
fn curve_points(bounds: Bounds<Pixels>, levels: &[f32]) -> Vec<gpui::Point<Pixels>> {
	let width = f32::from(bounds.size.width);
	let mut points = Vec::new();
	let mut offset = 0.0;
	while offset <= width {
		let low = frequency_at(offset / width);
		let high = frequency_at(((offset + POINT_STEP) / width).min(1.0));
		let level = level_between(levels, low, high);
		points.push(point(
			bounds.left() + px(offset),
			bounds.top() + bounds.size.height * level_fraction(level),
		));
		offset += POINT_STEP;
	}
	points
}

fn paint_area(
	bounds: Bounds<Pixels>,
	levels: &[f32],
	color: Rgba,
	window: &mut Window,
) {
	let mut path = PathBuilder::fill();
	path.move_to(bounds.bottom_left());
	for point in curve_points(bounds, levels) {
		path.line_to(point);
	}
	path.line_to(bounds.bottom_right());
	path.close();
	// A path that cannot be built is not painted in this frame.
	if let Ok(path) = path.build() {
		window.paint_path(path, color);
	}
}

fn paint_line(
	bounds: Bounds<Pixels>,
	levels: &[f32],
	color: Rgba,
	window: &mut Window,
) {
	let mut path = PathBuilder::stroke(px(1.0));
	for (index, point) in curve_points(bounds, levels).into_iter().enumerate() {
		if index == 0 {
			path.move_to(point);
		} else {
			path.line_to(point);
		}
	}
	if let Ok(path) = path.build() {
		window.paint_path(path, color);
	}
}

/// Lines at each grid frequency and level.
fn paint_grid(bounds: Bounds<Pixels>, window: &mut Window) {
	for frequency in GRID_HERTZ {
		let line = Bounds {
			origin: point(
				bounds.left() + bounds.size.width * frequency_fraction(frequency),
				bounds.top(),
			),
			size: size(px(1.0), bounds.size.height),
		};
		window.paint_quad(fill(line, theme::border()));
	}
	for decibels in GRID_DECIBELS {
		let line = Bounds {
			origin: point(
				bounds.left(),
				bounds.top() + bounds.size.height * level_fraction(decibels),
			),
			size: size(bounds.size.width, px(1.0)),
		};
		window.paint_quad(fill(line, theme::border()));
	}
}
