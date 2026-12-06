use gpui::{
	Bounds, Div, Hsla, Pixels, Rgba, SharedString, Window, canvas, div, fill, point,
	prelude::*, px, relative, size,
};
use mic_processor::dsp::{decibels_to_gain, level_decibels};
use mic_processor::engine::SignalLevel;

use super::theme;

const FLOOR_DECIBELS: f32 = -60.0;
const INPUT_BAR_HEIGHT: Pixels = px(4.0);
const WARNING_DECIBELS: f32 = -20.0;
const DANGER_DECIBELS: f32 = -9.0;
const MAX_REDUCTION_DECIBELS: f32 = 24.0;
const SCALE_DECIBELS: [i16; 11] = [-60, -54, -48, -42, -36, -30, -24, -18, -12, -6, 0];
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

pub fn level_bar(level: DisplayedLevel) -> Div {
	div().h(theme::METER_HEIGHT).child(
		canvas(
			|_, _, _| {},
			move |bounds, (), window, _| {
				let warning = decibel_fraction(WARNING_DECIBELS);
				let danger = decibel_fraction(DANGER_DECIBELS);
				let zones = [
					(0.0, warning, theme::meter_safe_dim(), theme::meter_safe()),
					(
						warning,
						danger,
						theme::meter_warning_dim(),
						theme::meter_warning(),
					),
					(danger, 1.0, theme::meter_danger_dim(), theme::meter_clip()),
				];
				paint_bar(bounds, level, &zones, window);
			},
		)
		.size_full(),
	)
}

/// A thinner bar in the gray of the input signal tap, so that it never reads as a
/// second channel of the output. Only its danger zone is red.
pub fn input_level_bar(level: DisplayedLevel) -> Div {
	div().h(INPUT_BAR_HEIGHT).child(
		canvas(
			|_, _, _| {},
			move |bounds, (), window, _| {
				let danger = decibel_fraction(DANGER_DECIBELS);
				let zones = [
					(0.0, danger, theme::control(), theme::waveform_input()),
					(danger, 1.0, theme::meter_danger_dim(), theme::meter_clip()),
				];
				paint_bar(bounds, level, &zones, window);
			},
		)
		.size_full(),
	)
}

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
				.w(theme::LINE_WIDTH)
				.bg(theme::text_faint()),
		)
}

/// Gray below the voice threshold, where RNNoise silences the sound, and green
/// above it, where the sound counts as voice and passes.
pub fn voice_bar(probability: f32, threshold: f32) -> Div {
	let probability = probability.clamp(0.0, 1.0);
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
	div()
		.relative()
		.h(theme::METER_HEIGHT)
		.child(zone(0.0, threshold, theme::control()))
		.child(zone(threshold, 1.0, theme::meter_safe_dim()))
		.child(zone(0.0, probability.min(threshold), theme::text_faint()))
		.child(zone(threshold, probability, theme::meter_safe()))
}

pub fn level_scale() -> Div {
	let last = SCALE_DECIBELS.len() - 1;
	div().relative().h(theme::METER_SCALE_HEIGHT).children(
		SCALE_DECIBELS.into_iter().enumerate().map(|(index, decibels)| {
			let tick = div()
				.w(theme::LINE_WIDTH)
				.h(theme::METER_TICK_HEIGHT)
				.bg(theme::text_faint());
			let text = div()
				.text_size(theme::METER_LABEL_SIZE)
				.line_height(theme::METER_LABEL_SIZE)
				.text_color(theme::text_muted())
				.child(decibels.to_string());
			let label = div().absolute().flex().flex_col().w(theme::METER_LABEL_WIDTH);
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

/// Each zone has its start, its end, its color, and its color under the peak.
fn paint_bar(
	bounds: Bounds<Pixels>,
	level: DisplayedLevel,
	zones: &[(f32, f32, Rgba, Rgba)],
	window: &mut Window,
) {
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
	let peak = level_fraction(level.peak);
	for &(start, end, dim_color, bright_color) in zones {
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
