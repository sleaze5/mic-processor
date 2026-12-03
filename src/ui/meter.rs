//! Level meters on a decibel scale, with a green, a yellow, and a red zone.

use gpui::{
	Bounds, Div, Hsla, Pixels, SharedString, Window, canvas, div, fill, point,
	prelude::*, px, relative, size,
};

use super::{DisplayedLevel, theme};

/// Meters and waveforms show levels from -60 dBFS to 0 dBFS.
const FLOOR_DECIBELS: f32 = -60.0;
const WARNING_DECIBELS: f32 = -20.0;
const DANGER_DECIBELS: f32 = -9.0;
const MAX_REDUCTION_DECIBELS: f32 = 24.0;
/// A label marks the scale at every 6 dB.
const SCALE_DECIBELS: [i16; 11] = [-60, -54, -48, -42, -36, -30, -24, -18, -12, -6, 0];

/// The share of a meter or of half a waveform that a linear level fills.
pub fn level_fraction(level: f32) -> f32 {
	decibel_fraction(decibels(level))
}

/// A level in dBFS, such as "-12.4", or "-inf" below the meter.
pub fn decibel_text(level: f32) -> SharedString {
	let decibels = decibels(level);
	if decibels <= FLOOR_DECIBELS {
		"-inf".into()
	} else {
		format!("{decibels:.1}").into()
	}
}

/// A bar that fills to the peak, with a dark mark at the RMS level and a bright
/// mark at the held peak. The zones behind the fill show the headroom.
pub fn level_bar(level: DisplayedLevel) -> Div {
	div().h(theme::METER_HEIGHT).child(
		canvas(
			|_, _, _| {},
			move |bounds, (), window, _| paint_bar(bounds, level, window),
		)
		.size_full(),
	)
}

/// A bar that grows from the right with the gain reduction, up to 24 dB.
pub fn reduction_bar(decibels: f32) -> Div {
	div().relative().h(theme::METER_HEIGHT).bg(theme::meter_warning_dim()).child(
		div()
			.absolute()
			.right_0()
			.h_full()
			.w(relative((decibels / MAX_REDUCTION_DECIBELS).clamp(0.0, 1.0)))
			.bg(theme::meter_warning()),
	)
}

/// A bar that grows from the middle with the gain of the leveler: to the right
/// while it raises the voice and to the left while it lowers it, up to 24 dB.
pub fn level_gain_bar(decibels: f32) -> Div {
	let share = (decibels.abs() / MAX_REDUCTION_DECIBELS).clamp(0.0, 1.0) / 2.0;
	let fill = div().absolute().h_full().w(relative(share)).bg(theme::meter_safe());
	let fill = if decibels >= 0.0 {
		fill.left(relative(0.5))
	} else {
		fill.right(relative(0.5))
	};
	div()
		.relative()
		.h(theme::METER_HEIGHT)
		.bg(theme::meter_safe_dim())
		.child(fill)
		.child(
			div()
				.absolute()
				.left(relative(0.5))
				.h_full()
				.w(px(1.0))
				.bg(theme::text_faint()),
		)
}

/// A bar of the probability of a voice, from 0 to 1.
pub fn voice_bar(probability: f32) -> Div {
	div().relative().h(theme::METER_HEIGHT).bg(theme::meter_safe_dim()).child(
		div().h_full().w(relative(probability.clamp(0.0, 1.0))).bg(theme::meter_safe()),
	)
}

/// The decibel labels that line up with the bars above them.
pub fn level_scale() -> Div {
	let last = SCALE_DECIBELS.len() - 1;
	div().relative().h(theme::METER_SCALE_HEIGHT).children(
		SCALE_DECIBELS.into_iter().enumerate().map(|(index, decibels)| {
			let tick =
				div().w(px(1.0)).h(theme::METER_TICK_HEIGHT).bg(theme::text_faint());
			let text = div()
				.text_size(theme::METER_LABEL_SIZE)
				.line_height(theme::METER_LABEL_SIZE)
				.text_color(theme::text_muted())
				.child(decibels.to_string());
			let label = div().absolute().flex().flex_col().w(theme::METER_LABEL_WIDTH);
			// The outer labels stay inside the scale.
			match index {
				0 => label.left_0().items_start(),
				index if index == last => label.right_0().items_end(),
				_ => label
					.left(relative(decibel_fraction(f32::from(decibels))))
					.ml(-theme::METER_LABEL_WIDTH / 2.0)
					.items_center(),
			}
			.child(tick)
			.child(text)
		}),
	)
}

fn paint_bar(bounds: Bounds<Pixels>, level: DisplayedLevel, window: &mut Window) {
	let mut paint_span = |start: f32, end: f32, color: Hsla| {
		let left = bounds.left() + bounds.size.width * start.max(0.0);
		let right = bounds.left() + bounds.size.width * end;
		if right > left {
			let span = Bounds {
				origin: point(left, bounds.top()),
				size: size(right - left, bounds.size.height),
			};
			window.paint_quad(fill(span, color));
		}
	};
	let warning = decibel_fraction(WARNING_DECIBELS);
	let danger = decibel_fraction(DANGER_DECIBELS);
	let peak = level_fraction(level.peak);
	for (start, end, dim_color, bright_color) in [
		(0.0, warning, theme::meter_safe_dim(), theme::meter_safe()),
		(warning, danger, theme::meter_warning_dim(), theme::meter_warning()),
		(danger, 1.0, theme::meter_danger_dim(), theme::meter_clip()),
	] {
		paint_span(start, end, dim_color.into());
		paint_span(start, peak.min(end), bright_color.into());
	}
	let mark_width = theme::METER_MARK_WIDTH / bounds.size.width;
	for (fraction, color) in [
		(level_fraction(level.rms), theme::chrome()),
		(level_fraction(level.held_peak), theme::text()),
	] {
		if fraction > 0.0 {
			paint_span(fraction - mark_width, fraction, color.into());
		}
	}
}

fn decibel_fraction(decibels: f32) -> f32 {
	((decibels - FLOOR_DECIBELS) / -FLOOR_DECIBELS).clamp(0.0, 1.0)
}

fn decibels(level: f32) -> f32 {
	20.0 * level.max(1e-6).log10()
}
