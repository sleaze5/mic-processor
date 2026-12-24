use gpui::{Bounds, Pixels, Window, fill, point, size};
use mic_processor::dsp::{HIGHEST_AUDIBLE_HERTZ, LOWEST_AUDIBLE_HERTZ};

use super::theme;

/// The position of a frequency on a logarithmic axis from 20 Hz to 20 kHz.
pub fn frequency_fraction(frequency: f32) -> f32 {
	(frequency / LOWEST_AUDIBLE_HERTZ).ln()
		/ (HIGHEST_AUDIBLE_HERTZ / LOWEST_AUDIBLE_HERTZ).ln()
}

pub fn frequency_at(fraction: f32) -> f32 {
	LOWEST_AUDIBLE_HERTZ * (HIGHEST_AUDIBLE_HERTZ / LOWEST_AUDIBLE_HERTZ).powf(fraction)
}

pub fn paint_frequency_lines(
	bounds: Bounds<Pixels>,
	frequencies: impl IntoIterator<Item = f32>,
	window: &mut Window,
) {
	for frequency in frequencies {
		let line = Bounds {
			origin: point(
				bounds.left() + bounds.size.width * frequency_fraction(frequency),
				bounds.top(),
			),
			size: size(theme::LINE_WIDTH, bounds.size.height),
		};
		window.paint_quad(fill(line, theme::plot_line()));
	}
}
