use gpui::{
	Bounds, Div, PathBuilder, Pixels, Rgba, Window, canvas, div, fill, point,
	prelude::*, px, size,
};
use mic_processor::dsp::LOWEST_AUDIBLE_HERTZ;
use mic_processor::engine::{
	SPECTRUM_BINS, SPECTRUM_FLOOR_DECIBELS, Spectrum, bin_frequency,
};

use super::frequency_scale::{frequency_at, frequency_fraction, paint_frequency_lines};
use super::plot_axes::{AxisLabel, PlotPointer, frequency_text};
use super::theme;

const LOWEST_DECIBELS: f32 = -90.0;
const GRID_HERTZ: [f32; 9] =
	[50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10_000.0, 20_000.0];
// The right edge has no label, so that the unit fits at the minimum width.
const LABELED_HERTZ: [(f32, &str); 9] = [
	(LOWEST_AUDIBLE_HERTZ, "20"),
	(50.0, "50"),
	(100.0, "100"),
	(200.0, "200"),
	(500.0, "500"),
	(1000.0, "1k"),
	(2000.0, "2k"),
	(5000.0, "5k"),
	(10_000.0, "10k Hz"),
];
const GRID_DECIBELS: [f32; 7] = [-12.0, -24.0, -36.0, -48.0, -60.0, -72.0, -84.0];
const LABELED_DECIBELS: [f32; 5] = [0.0, -24.0, -48.0, -72.0, LOWEST_DECIBELS];
const FALL_DECIBELS_PER_SECOND: f32 = 40.0;
const HELD_FALL_DECIBELS_PER_SECOND: f32 = 10.0;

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

	pub fn follow(&mut self, measured: &[Spectrum], seconds: f32) {
		fall(&mut self.mixed_input, FALL_DECIBELS_PER_SECOND * seconds);
		fall(&mut self.processed_output, FALL_DECIBELS_PER_SECOND * seconds);
		fall(&mut self.held_output, HELD_FALL_DECIBELS_PER_SECOND * seconds);
		for spectrum in measured {
			raise(&mut self.mixed_input, &spectrum.mixed_input);
			raise(&mut self.processed_output, &spectrum.processed_output);
			raise(&mut self.held_output, &spectrum.processed_output);
		}
	}

	fn snapshot(&self) -> Self {
		Self {
			mixed_input: self.mixed_input.clone(),
			processed_output: self.processed_output.clone(),
			held_output: self.held_output.clone(),
		}
	}
}

fn fall(displayed: &mut [f32], decibels: f32) {
	for level in displayed {
		*level = (*level - decibels).max(SPECTRUM_FLOOR_DECIBELS);
	}
}

fn raise(displayed: &mut [f32], measured: &[f32]) {
	for (displayed, measured) in displayed.iter_mut().zip(measured) {
		*displayed = displayed.max(*measured);
	}
}

pub fn spectrum_view(displayed: &DisplayedSpectrum, is_mixed_input_shown: bool) -> Div {
	let levels = displayed.snapshot();
	let plot = canvas(
		|_, _, _| {},
		move |bounds, (), window, _| {
			paint_grid(bounds, window);
			if is_mixed_input_shown {
				paint_area(
					bounds,
					&levels.mixed_input,
					theme::input_signal_dim(),
					window,
				);
			}
			paint_area(
				bounds,
				&levels.processed_output,
				theme::output_signal(),
				window,
			);
			paint_line(bounds, &levels.held_output, theme::accent(), window);
		},
	);
	div().size_full().child(plot.size_full())
}

pub fn spectrum_level_labels() -> Vec<AxisLabel> {
	LABELED_DECIBELS
		.into_iter()
		.map(|decibels| {
			let text =
				if decibels == 0.0 { "0 dB".to_owned() } else { decibels.to_string() };
			AxisLabel::new(level_fraction(decibels), text)
		})
		.collect()
}

pub fn spectrum_frequency_labels() -> Vec<AxisLabel> {
	LABELED_HERTZ
		.into_iter()
		.map(|(frequency, text)| AxisLabel::new(frequency_fraction(frequency), text))
		.collect()
}

pub fn spectrum_readout(
	displayed: &DisplayedSpectrum,
	pointer: PlotPointer,
	is_mixed_input_shown: bool,
) -> String {
	let step = f32::from(theme::CURVE_STEP) / f32::from(pointer.plot_width);
	let (low, high) =
		(frequency_at(pointer.x), frequency_at((pointer.x + step).min(1.0)));
	let level = |levels: &[f32]| level_text(level_between(levels, low, high));
	let input = if is_mixed_input_shown {
		format!(" · In {}", level(&displayed.mixed_input))
	} else {
		String::new()
	};
	format!(
		"{} · Out {}{input}",
		frequency_text(frequency_at(pointer.x)),
		level(&displayed.processed_output)
	)
}

pub fn level_text(decibels: f32) -> String {
	if decibels <= SPECTRUM_FLOOR_DECIBELS {
		"-inf dB".to_owned()
	} else {
		format!("{decibels:.1} dB")
	}
}

fn level_fraction(decibels: f32) -> f32 {
	(decibels / LOWEST_DECIBELS).clamp(0.0, 1.0)
}

#[expect(
	clippy::cast_possible_truncation,
	clippy::cast_sign_loss,
	reason = "Bin positions are small positive values."
)]
/// The highest level of the bins between two frequencies, or the level between
/// the two nearest bins when no bin is between them.
pub fn level_between(levels: &[f32], low_hertz: f32, high_hertz: f32) -> f32 {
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

fn curve_points(bounds: Bounds<Pixels>, levels: &[f32]) -> Vec<gpui::Point<Pixels>> {
	let width = f32::from(bounds.size.width);
	let step = f32::from(theme::CURVE_STEP);
	let mut points = Vec::new();
	let mut offset = 0.0;
	while offset <= width {
		let low = frequency_at(offset / width);
		let high = frequency_at(((offset + step) / width).min(1.0));
		let level = level_between(levels, low, high);
		points.push(point(
			bounds.left() + px(offset),
			bounds.top() + bounds.size.height * level_fraction(level),
		));
		offset += step;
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
	let mut path = PathBuilder::stroke(theme::LINE_WIDTH);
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

fn paint_grid(bounds: Bounds<Pixels>, window: &mut Window) {
	paint_frequency_lines(bounds, GRID_HERTZ, window);
	for decibels in GRID_DECIBELS {
		let line = Bounds {
			origin: point(
				bounds.left(),
				bounds.top() + bounds.size.height * level_fraction(decibels),
			),
			size: size(bounds.size.width, theme::LINE_WIDTH),
		};
		window.paint_quad(fill(line, theme::plot_line()));
	}
}
