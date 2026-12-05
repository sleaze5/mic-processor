use gpui::{Bounds, Pixels, Window, fill, point, size};

use super::theme;

pub const LOWEST_HERTZ: f32 = 20.0;
pub const HIGHEST_HERTZ: f32 = 20_000.0;

/// The position of a frequency on a logarithmic axis from 20 Hz to 20 kHz.
pub fn frequency_fraction(frequency: f32) -> f32 {
	(frequency / LOWEST_HERTZ).ln() / (HIGHEST_HERTZ / LOWEST_HERTZ).ln()
}

pub fn frequency_at(fraction: f32) -> f32 {
	LOWEST_HERTZ * (HIGHEST_HERTZ / LOWEST_HERTZ).powf(fraction)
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
		window.paint_quad(fill(line, theme::border()));
	}
}
