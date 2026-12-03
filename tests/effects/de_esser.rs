use mic_processor::dsp::EffectKind;

use crate::measurement::{
	amplitude_at, assert_decibels, decibels, effect_with, largest_step, process,
	sample_count, set, sine,
};

/// Two tones together, after the envelopes settled.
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

	// The start of any sound holds high frequencies for a moment, like a click.
	assert_eq!(settled(&output), settled(&signal));
}

#[test]
fn split_band_lowers_sibilance_by_its_range_and_keeps_the_body() {
	let de_esser = effect_with(EffectKind::DeEsser, &[("range", 8.0)]);
	// The sibilance is louder than the body, far above the threshold of -12 dB.
	let signal = two_tones((200.0, 0.05), (14_000.0, 0.2), 1.0);

	let output = process(&de_esser, &signal);

	assert_decibels(decibels(amplitude_at(settled(&output), 200.0) / 0.05), 0.0, 0.05);
	// At 14 kHz, the shelf at 6 kHz reaches nearly its full cut.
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
	let de_esser = effect_with(EffectKind::DeEsser, &[("mode", 1.0), ("range", 24.0)]);
	// A tone far above the frequency is all sibilance: 0 dB against the whole
	// signal, 12 dB above the threshold.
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
	let de_esser = effect_with(EffectKind::DeEsser, &[("mode", 1.0), ("range", 6.0)]);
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
	let de_esser = effect_with(EffectKind::DeEsser, &[("range", 12.0)]);
	let mut effect = de_esser.create_effect();
	effect.prepare(480);
	// A voice with an "s" of 100 ms every 300 ms.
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

	// The output never steps further than the input does, plus the slope that a
	// reduction of 12 dB within 0.5 ms adds to the hiss of amplitude 0.2.
	assert!(
		largest_step(&output) <= largest_step(&dry) + 0.01,
		"{}",
		largest_step(&output)
	);
}
