use gpui::{Div, Rems, div, prelude::*};
use mic_processor::dsp::deep_filter_net_suppression::{
	self, HIGHEST_SIGNAL_TO_NOISE_DB, LOWEST_SIGNAL_TO_NOISE_DB,
};
use mic_processor::dsp::{EffectKind, EffectState, ModelState, noise_suppression};

use super::controls::{Tone, measurement, toned_text};
use super::effect_section::{BuiltInView, DisplayedEffect, EffectView};
use super::formats::{decibels, loudness};
use super::help::{Explained, Help};
use super::meter::{
	DisplayedLevel, decibel_text, level_bar, level_gain_bar, reduction_bar,
	threshold_bar,
};
use super::theme;

/// The level at the output of an effect. The number shows `shown_level`, which changes
/// more slowly than the bar.
pub fn effect_level(
	view: &EffectView,
	level: DisplayedLevel,
	shown_level: DisplayedLevel,
	bar_width: Rems,
) -> Explained {
	// An effect that is off passes the signal without measuring it.
	let (bar, text) = if view.is_bypassed {
		let off = div().text_color(theme::text_muted()).child("Off");
		(level_bar(DisplayedLevel::default(), theme::accent()), off)
	} else {
		let decibels = decibel_text(shown_level.held_peak);
		(level_bar(level, theme::accent()), measurement(&format!("{decibels} dB")))
	};
	let help = Help::new(
		"Level",
		"The peak level at the output of the effect. The white mark holds the highest peak for a moment.",
	);
	Explained::new(view.key.element_id("level"), help, |row| {
		row.flex()
			.flex_none()
			.items_center()
			.gap_2()
			.h(theme::EFFECT_HEADER_HEIGHT)
			.child(bar.w(bar_width))
			.child(meter_text(text))
	})
}

fn meter_text(text: Div) -> Div {
	div()
		.flex()
		.flex_none()
		.justify_end()
		.w(theme::METER_TEXT_WIDTH)
		.text_size(theme::TEXT_SMALL)
		.child(text)
}

/// What the effect does to the signal now, or `None` when only its level tells. The
/// numbers show `shown_values`, which change more slowly than the bars.
pub fn effect_meters(
	view: &BuiltInView,
	levels: DisplayedEffect,
	shown_values: DisplayedEffect,
	column_count: usize,
	name_width: Rems,
) -> Option<Div> {
	let row = |name: &'static str, help: &'static str, bar: Div, text: String| {
		Explained::new(
			view.key.element_id(&format!("meter-{name}")),
			Help::new(name, help),
			|row| {
				row.flex()
					.flex_1()
					.items_center()
					.gap_2()
					.min_h(theme::FACT_HEIGHT)
					.child(
						div()
							.flex_none()
							.w(name_width)
							.text_color(theme::text_muted())
							.child(name),
					)
					.child(bar.flex_1())
					.child(meter_text(measurement(&text)))
			},
		)
	};
	let rows = match view.state.kind() {
		EffectKind::Compressor
		| EffectKind::NoiseGate
		| EffectKind::TruePeakLimiter
		| EffectKind::DeEsser => vec![row(
			"Reduction",
			"How much the effect lowers the signal now.",
			reduction_bar(levels.gain_reduction_decibels),
			decibels(shown_values.gain_reduction_decibels),
		)],
		EffectKind::Leveler => vec![
			row(
				"Gain",
				"How much the leveler raises or lowers the signal now. The middle is 0 dB.",
				level_gain_bar(levels.level_gain_decibels),
				format!("{:+.1} dB", shown_values.level_gain_decibels),
			),
			row(
				"Loudness",
				"The loudness that the leveler measures and moves toward the target.",
				div(),
				loudness(shown_values.loudness.unwrap_or(f32::NEG_INFINITY)),
			),
		],
		EffectKind::NoiseSuppression => vec![row(
			"Voice",
			"How sure RNNoise is that it hears a voice. Sound in the gray part, below the voice threshold, is lowered.",
			threshold_bar(levels.voice_probability, voice_threshold(&view.state)),
			format!("{:.0} %", shown_values.voice_probability * 100.0),
		)],
		EffectKind::DeepFilterNetSuppression => vec![row(
			"SNR",
			"The signal-to-noise ratio that the model estimates. Sound in the gray part, below the noise threshold, counts as noise.",
			threshold_bar(
				levels.signal_to_noise_decibels.map_or(0.0, signal_to_noise_fraction),
				signal_to_noise_fraction(
					view.state
						.values()
						.get(deep_filter_net_suppression::NOISE_THRESHOLD),
				),
			),
			shown_values
				.signal_to_noise_decibels
				.map_or_else(String::new, |ratio| format!("{ratio:.0} dB")),
		)],
		EffectKind::Preamp | EffectKind::ParametricEq => return None,
	};
	let status = (view.state.kind() == EffectKind::DeepFilterNetSuppression)
		.then(|| render_model_status(levels))
		.flatten();
	// A column without a meter keeps the others as wide as the parameters below them.
	let empty_count = rows.len().next_multiple_of(column_count) - rows.len();
	let mut rows = rows
		.into_iter()
		.map(IntoElement::into_any_element)
		.chain((0..empty_count).map(|_| div().flex_1().into_any_element()));
	let lines = std::iter::from_fn(|| {
		let line: Vec<_> = rows.by_ref().take(column_count).collect();
		(!line.is_empty()).then(|| div().flex().gap(theme::EFFECT_GAP).children(line))
	});
	Some(div().flex().flex_col().gap_1().children(lines).children(status))
}

fn signal_to_noise_fraction(decibels: f32) -> f32 {
	(decibels - LOWEST_SIGNAL_TO_NOISE_DB)
		/ (HIGHEST_SIGNAL_TO_NOISE_DB - LOWEST_SIGNAL_TO_NOISE_DB)
}

fn render_model_status(levels: DisplayedEffect) -> Option<Div> {
	let late_milliseconds =
		levels.late_frame_count * deep_filter_net_suppression::FRAME_MILLISECONDS;
	match levels.model_state {
		ModelState::Loading => Some(toned_text("Loading the model…", Tone::Neutral)),
		ModelState::Failed => Some(toned_text(
			"Could not run the model. Remove the effect and add it again.",
			Tone::Warning,
		)),
		ModelState::Ready if late_milliseconds > 0 => Some(toned_text(
			format!(
				"{late_milliseconds} ms passed unprocessed because the model was late. Raise Headroom."
			),
			Tone::Warning,
		)),
		ModelState::Ready => None,
	}
}

/// The share from 0 to 1 that RNNoise must rate as voice for the sound to pass.
fn voice_threshold(state: &EffectState) -> f32 {
	state.values().get(noise_suppression::VOICE_THRESHOLD) / 100.0
}
