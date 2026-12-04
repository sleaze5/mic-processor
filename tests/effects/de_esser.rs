use mic_processor::dsp::EffectKind;

use crate::measurement::{
	amplitude_at, assert_decibels, decibels, effect_with, largest_step, process,
	sample_count, set, sine,
};

fn two_tones(low: (f64, f64), high: (f64, f64), seconds: f64) -> Vec<f32> {
	sine(low.0, low.1, seconds)
		.iter()
		.zip(sine(high.0, high.1, seconds))
		.map(|(low, high)| low + high)
		.collect()
}

fn settled(output: &[f32]) -> &[f32] {
	&output[sample_count(0.5)..]
}

#[test]
fn voice_without_sibilance_passes_unchanged() {
	let de_esser = effect_with(EffectKind::DeEsser, &[]);
	let signal = sine(300.0, 0.5, 1.0);

	let output = process(&de_esser, &signal);

	// Any onset holds high frequencies for a moment, like a click.
	assert_eq!(settled(&output), settled(&signal));
}

#[test]
fn split_band_lowers_sibilance_by_its_range_and_keeps_the_body() {
	let de_esser = effect_with(EffectKind::DeEsser, &[("range_db", 8.0)]);
	// The sibilance is far above the -12 dB threshold.
	let signal = two_tones((200.0, 0.05), (14_000.0, 0.2), 1.0);

	let output = process(&de_esser, &signal);

	assert_decibels(decibels(amplitude_at(settled(&output), 200.0) / 0.05), 0.0, 0.05);
	// At 14 kHz the 6 kHz shelf reaches nearly its full cut.
	assert_decibels(
		decibels(amplitude_at(settled(&output), 14_000.0) / 0.2),
		-8.0,
		0.3,
	);
	assert_decibels(
		f64::from(de_esser.meters().take().gain_reduction_decibels),
		8.0,
		0.01,
	);
}

#[test]
fn reduction_is_the_excess_above_the_threshold() {
	let de_esser =
		effect_with(EffectKind::DeEsser, &[("mode", 1.0), ("range_db", 24.0)]);
	// A tone far above the frequency is all sibilance, 12 dB above the threshold.
	let signal = sine(12_000.0, 0.3, 1.0);

	let output = process(&de_esser, &signal);

	assert_decibels(
		decibels(amplitude_at(settled(&output), 12_000.0) / 0.3),
		-12.0,
		0.2,
	);
}

#[test]
fn wideband_lowers_the_whole_signal() {
	let de_esser =
		effect_with(EffectKind::DeEsser, &[("mode", 1.0), ("range_db", 6.0)]);
	let signal = two_tones((200.0, 0.05), (14_000.0, 0.2), 1.0);

	let output = process(&de_esser, &signal);

	assert_decibels(decibels(amplitude_at(settled(&output), 200.0) / 0.05), -6.0, 0.1);
	assert_decibels(
		decibels(amplitude_at(settled(&output), 14_000.0) / 0.2),
		-6.0,
		0.1,
	);
}

#[test]
fn sibilance_bursts_and_mode_changes_never_click() {
	let de_esser = effect_with(EffectKind::DeEsser, &[("range_db", 12.0)]);
	let mut effect = de_esser.create_effect();
	effect.prepare(480);
	let body = sine(200.0, 0.3, 3.0);
	let hiss = sine(7000.0, 0.2, 3.0);
	let burst_samples = sample_count(0.1);
	let mut output: Vec<f32> = body
		.iter()
		.zip(&hiss)
		.enumerate()
		.map(|(index, (body, hiss))| {
			if (index / burst_samples).is_multiple_of(3) { body + hiss } else { *body }
		})
		.collect();
	let dry = output.clone();
	for (index, block) in output.chunks_mut(480).enumerate() {
		if index == 150 {
			set(&de_esser, "mode", 1.0);
		}
		effect.process(block);
	}

	// 0.01 is the slope that a 12 dB cut within 0.5 ms adds to the 0.2 hiss.
	assert!(
		largest_step(&output) <= largest_step(&dry) + 0.01,
		"{}",
		largest_step(&output)
	);
}
