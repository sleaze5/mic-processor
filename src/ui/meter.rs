use gpui::{
	Bounds, Div, Pixels, Rgba, SharedString, Window, canvas, div, fill, point,
	prelude::*, relative, size,
};
use mic_processor::dsp::{decibels_to_gain, level_decibels};
use mic_processor::engine::SignalLevel;

use super::plot_axes::{AxisLabel, vertical_axis};
use super::theme;

const FLOOR_DECIBELS: f32 = -60.0;
const MAX_REDUCTION_DECIBELS: f32 = 24.0;
const SCALE_DECIBELS: [i16; 6] = [0, -12, -24, -36, -48, -60];
const PEAK_FALL_DECIBELS_PER_SECOND: f32 = 20.0;
const RMS_TIME_CONSTANT_SECONDS: f32 = 0.1;
const PEAK_HOLD_SECONDS: f32 = 1.5;
const CLIP_HOLD_SECONDS: f32 = 2.0;

#[derive(Clone, Copy, Debug, Default)]
pub struct DisplayedLevel {
	pub peak: f32,
	pub rms: f32,
	pub held_peak: f32,
	hold_seconds_left: f32,
	clip_seconds_left: f32,
}

impl DisplayedLevel {
	pub fn follow(self, measured: SignalLevel, seconds: f32) -> Self {
		let peak_fall = decibels_to_gain(-PEAK_FALL_DECIBELS_PER_SECOND * seconds);
		let (held_peak, hold_seconds_left) = if measured.peak >= self.held_peak {
			(measured.peak, PEAK_HOLD_SECONDS)
		} else if self.hold_seconds_left > 0.0 {
			(self.held_peak, self.hold_seconds_left - seconds)
		} else {
			(self.held_peak * peak_fall, 0.0)
		};
		let rms_share = 1.0 - (-seconds / RMS_TIME_CONSTANT_SECONDS).exp();
		Self {
			held_peak,
			hold_seconds_left,
			peak: measured.peak.max(self.peak * peak_fall),
			rms: self.rms + (measured.rms - self.rms) * rms_share,
			clip_seconds_left: if measured.peak >= 1.0 {
				CLIP_HOLD_SECONDS
			} else {
				(self.clip_seconds_left - seconds).max(0.0)
			},
		}
	}

	pub fn is_clipping(self) -> bool {
		self.clip_seconds_left > 0.0
	}
}

pub fn level_fraction(level: f32) -> f32 {
	decibel_fraction(level_decibels(level))
}

pub fn decibel_text(level: f32) -> SharedString {
	let decibels = level_decibels(level);
	if decibels <= FLOOR_DECIBELS {
		"-inf".into()
	} else {
		format!("{decibels:.1}").into()
	}
}

/// The peak level from left to right, with a mark at the held peak.
pub fn level_bar(level: DisplayedLevel, color: Rgba) -> Div {
	let color = if level.is_clipping() { theme::danger() } else { color };
	let held_peak = level_fraction(level.held_peak);
	bar_track()
		.child(div().h_full().w(relative(level_fraction(level.peak))).bg(color))
		.when(held_peak > 0.0, |bar| {
			bar.child(
				div()
					.absolute()
					.top_0()
					.h_full()
					.left(relative(held_peak))
					.ml(-theme::BAR_MARK_WIDTH)
					.w(theme::BAR_MARK_WIDTH)
					.bg(theme::text()),
			)
		})
}

fn bar_track() -> Div {
	div().relative().h(theme::BAR_HEIGHT).bg(theme::field_track()).overflow_hidden()
}

/// Grows from the right, the way that the gain goes down.
pub fn reduction_bar(decibels: f32) -> Div {
	bar_track().child(
		div()
			.absolute()
			.right_0()
			.h_full()
			.w(relative((decibels / MAX_REDUCTION_DECIBELS).clamp(0.0, 1.0)))
			.bg(theme::text()),
	)
}

pub fn level_gain_bar(decibels: f32) -> Div {
	let share = (decibels.abs() / MAX_REDUCTION_DECIBELS).clamp(0.0, 1.0) / 2.0;
	let bar = div().absolute().h_full().w(relative(share)).bg(theme::text());
	let bar = if decibels >= 0.0 {
		bar.left(relative(0.5))
	} else {
		bar.right(relative(0.5))
	};
	bar_track().child(bar).child(
		div()
			.absolute()
			.left(relative(0.5))
			.h_full()
			.w(theme::LINE_WIDTH)
			.bg(theme::text_low()),
	)
}

/// Gray below the threshold, where the effect lowers the sound, and green above it,
/// where the sound passes. Both values are fractions of the bar.
pub fn threshold_bar(value: f32, threshold: f32) -> Div {
	let value = value.clamp(0.0, 1.0);
	let threshold = threshold.clamp(0.0, 1.0);
	let zone = |start: f32, end: f32, color| {
		div()
			.absolute()
			.top_0()
			.h_full()
			.left(relative(start))
			.w(relative((end - start).max(0.0)))
			.bg(color)
	};
	bar_track()
		.child(zone(threshold, 1.0, theme::accent_surface()))
		.child(zone(0.0, value.min(threshold), theme::input_signal()))
		.child(zone(threshold, value, theme::accent()))
}

/// The colors of a level column: the peak, and the part up to the RMS level.
#[derive(Clone, Copy)]
pub struct LevelColors {
	pub peak: Rgba,
	pub rms: Rgba,
}

/// The level from the bottom to the top, with a mark at the held peak.
pub fn level_column(level: DisplayedLevel, colors: LevelColors) -> Div {
	div().w(theme::LEVEL_BAR_WIDTH).h_full().child(
		canvas(
			|_, _, _| {},
			move |bounds, (), window, _| paint_column(bounds, level, colors, window),
		)
		.size_full(),
	)
}

fn paint_column(
	bounds: Bounds<Pixels>,
	level: DisplayedLevel,
	colors: LevelColors,
	window: &mut Window,
) {
	let mut paint_span = |bottom: f32, top: f32, color: Rgba| {
		if top > bottom {
			let span = Bounds {
				origin: point(
					bounds.left(),
					bounds.bottom() - bounds.size.height * top,
				),
				size: size(bounds.size.width, bounds.size.height * (top - bottom)),
			};
			window.paint_quad(fill(span, color));
		}
	};
	let (peak, rms) = (level_fraction(level.peak), level_fraction(level.rms));
	paint_span(0.0, 1.0, theme::field_track());
	paint_span(rms, peak, colors.peak);
	paint_span(0.0, rms, colors.rms);
	let held_peak = level_fraction(level.held_peak);
	if held_peak > 0.0 {
		let mark = theme::BAR_MARK_WIDTH / bounds.size.height;
		let color = if level.is_clipping() { theme::danger() } else { theme::text() };
		paint_span((held_peak - mark).max(0.0), held_peak.max(mark), color);
	}
}

/// The dB scale of a level column.
pub fn level_scale() -> Div {
	vertical_axis(
		SCALE_DECIBELS
			.into_iter()
			.map(|decibels| {
				AxisLabel::new(
					1.0 - decibel_fraction(f32::from(decibels)),
					decibels.to_string(),
				)
			})
			.collect(),
	)
}

fn decibel_fraction(decibels: f32) -> f32 {
	((decibels - FLOOR_DECIBELS) / -FLOOR_DECIBELS).clamp(0.0, 1.0)
}
