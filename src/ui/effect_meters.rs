use gpui::{Div, div, prelude::*};
use mic_processor::dsp::deep_filter_net_suppression::{
	self, HIGHEST_SIGNAL_TO_NOISE_DB, LOWEST_SIGNAL_TO_NOISE_DB,
};
use mic_processor::dsp::{EffectKind, EffectState, ModelState, noise_suppression};

use super::controls::{Tone, measurement, small_text, toned_text};
use super::effect_section::{BuiltInView, DisplayedEffect};
use super::formats::{decibels, loudness};
use super::help::{Explained, Help};
use super::meter::{decibel_text, level_bar, level_gain_bar, reduction_bar, threshold_bar};
use super::theme;

/// What the effect does to the signal now. The numbers show `shown_values`, which
/// change more slowly than the bars.
pub fn effect_meters(
	view: &BuiltInView,
	levels: DisplayedEffect,
	shown_values: DisplayedEffect,
) -> Div {
	let kind = view.state.kind();
	let row = |name: &'static str, help: &'static str, bar: Div, text: String| {
		Explained::new(
			view.key.element_id(&format!("meter-{name}")),
			Help::new(name, help),
			|row| {
				row.flex()
					.items_center()
					.gap_2()
					.child(
						small_text(name)
							.flex_none()
							.w(theme::METER_NAME_WIDTH)
							.text_color(theme::text_muted()),
					)
					.child(bar.flex_1())
					.child(
						div()
							.flex()
							.flex_none()
							.justify_end()
							.w(theme::METER_TEXT_WIDTH)
							.text_size(theme::TEXT_SMALL)
							.child(measurement(&text)),
					)
			},
		)
	};
	let level = |peak: f32| format!("{} dB", decibel_text(peak));
	div()
		.flex()
		.flex_col()
		.gap_1()
		.child(row(
			"In",
			"The peak level at the input of the effect. The white mark holds the highest peak for a moment.",
			level_bar(levels.input, theme::input_signal()),
			level(shown_values.input.held_peak),
		))
		.child(row(
			"Out",
			"The peak level at the output of the effect. The white mark holds the highest peak for a moment.",
			level_bar(levels.output, theme::accent()),
			level(shown_values.output.held_peak),
		))
		.when(has_gain_reduction(kind), |meters| {
			meters.child(row(
				"Reduction",
				"How much the effect lowers the signal now.",
				reduction_bar(levels.gain_reduction_decibels),
				decibels(shown_values.gain_reduction_decibels),
			))
		})
		.when(kind == EffectKind::Leveler, |meters| {
			meters
				.child(row(
					"Gain",
					"How much the leveler raises or lowers the signal now. The middle is 0 dB.",
					level_gain_bar(levels.level_gain_decibels),
					format!("{:+.1} dB", shown_values.level_gain_decibels),
				))
				.child(row(
					"Loudness",
					"The loudness that the leveler measures and moves toward the target.",
					div(),
					loudness(shown_values.loudness.unwrap_or(f32::NEG_INFINITY)),
				))
		})
		.when(kind == EffectKind::NoiseSuppression, |meters| {
			meters.child(row(
				"Voice",
				"How sure RNNoise is that it hears a voice. Sound in the gray part, below the voice threshold, is lowered.",
				threshold_bar(
					levels.voice_probability,
					voice_threshold(&view.state),
				),
				format!("{:.0} %", shown_values.voice_probability * 100.0),
			))
		})
		.when(kind == EffectKind::DeepFilterNetSuppression, |meters| {
			let ratio = levels.signal_to_noise_decibels;
			meters
				.child(row(
					"SNR",
					"The signal-to-noise ratio that the model estimates. Sound in the gray part, below the noise threshold, counts as noise.",
					threshold_bar(
						ratio.map_or(0.0, signal_to_noise_fraction),
						signal_to_noise_fraction(
							view.state
								.values()
								.get(deep_filter_net_suppression::NOISE_THRESHOLD),
						),
					),
					shown_values
						.signal_to_noise_decibels
						.map_or_else(String::new, |ratio| format!("{ratio:.0} dB")),
				))
				.children(render_model_status(levels))
		})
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

fn has_gain_reduction(kind: EffectKind) -> bool {
	matches!(
		kind,
		EffectKind::Compressor
			| EffectKind::NoiseGate
			| EffectKind::TruePeakLimiter
			| EffectKind::DeEsser
	)
}
