use mic_processor::dsp::EffectKind;

use crate::measurement::{
	amplitude_at, assert_decibels, decibels, effect_with, largest_step, process,
	sample_count, sine,
};

/// ITU-R BS.1770 reads a full-scale sine at 1 kHz as -3.01 LUFS.
fn amplitude_of_loudness(loudness: f64) -> f64 {
	10_f64.powf((loudness + 3.01) / 20.0)
}

/// The gain of the leveler at the end of a signal, from a tone at 1 kHz.
fn final_gain_decibels(output: &[f32], amplitude: f64) -> f64 {
	let last = &output[output.len() - sample_count(0.5)..];
	decibels(amplitude_at(last, 1000.0) / amplitude)
}

#[test]
fn loudness_of_a_sine_follows_itu_r_bs_1770() {
	for loudness in [-40.0, -23.0, -10.0] {
		let leveler = effect_with(EffectKind::Leveler, &[]);

		process(&leveler, &sine(1000.0, amplitude_of_loudness(loudness), 1.0));

		let measured = leveler.meters().take().loudness.expect("400 ms passed");
		assert_decibels(f64::from(measured), loudness, 0.05);
	}
}

#[test]
fn quiet_voice_rises_to_the_target() {
	let leveler = effect_with(EffectKind::Leveler, &[("target", -20.0)]);
	let amplitude = amplitude_of_loudness(-30.0);

	let output = process(&leveler, &sine(1000.0, amplitude, 30.0));

	assert_decibels(final_gain_decibels(&output, amplitude), 10.0, 0.1);
}

#[test]
fn limits_bound_the_gain() {
	for (input_loudness, limit, expected) in
		[(-40.0, "maximum_boost", 6.0), (-6.0, "maximum_cut", -6.0)]
	{
		let leveler =
			effect_with(EffectKind::Leveler, &[("target", -20.0), (limit, 6.0)]);
		let amplitude = amplitude_of_loudness(input_loudness);

		let output = process(&leveler, &sine(1000.0, amplitude, 30.0));

		assert_decibels(final_gain_decibels(&output, amplitude), expected, 0.1);
	}
}

#[test]
fn gain_holds_while_the_sound_is_below_the_freeze_level() {
	let leveler = effect_with(EffectKind::Leveler, &[("target", -20.0)]);
	let voice = amplitude_of_loudness(-30.0);
	let room = amplitude_of_loudness(-60.0);
	let mut signal = sine(1000.0, voice, 30.0);
	signal.extend(sine(1000.0, room, 10.0));

	let output = process(&leveler, &signal);

	// The room sound is far below the target, but the gain stays at the 10 dB
	// of the voice instead of rising to the maximum boost of 12 dB.
	assert_decibels(final_gain_decibels(&output, room), 10.0, 0.1);
}

#[test]
fn gain_changes_never_click() {
	let leveler = effect_with(EffectKind::Leveler, &[("cut_time", 0.2)]);
	let mut signal = sine(1000.0, amplitude_of_loudness(-40.0), 10.0);
	signal.extend(sine(1000.0, amplitude_of_loudness(-6.0), 2.0));

	let output = process(&leveler, &signal);

	// The steepest slope of a 1 kHz sine of amplitude 1 is 2 pi 1000 / 48000 =
	// 0.131 per sample. At a boost of 12 dB, the loud part of amplitude 0.708
	// reaches 2.82 before the gain falls, a slope of 0.369. A jump of the gain
	// from 12 dB to 0 dB would step by 2.1.
	assert!(largest_step(&output) < 0.375, "{}", largest_step(&output));
}

#[test]
fn pauses_between_words_do_not_change_the_measured_loudness() {
	let leveler = effect_with(EffectKind::Leveler, &[("target", -20.0)]);
	let amplitude = amplitude_of_loudness(-30.0);
	// Words of 200 ms with pauses of 200 ms of digital silence.
	let word_samples = sample_count(0.2);
	let signal: Vec<f32> = sine(1000.0, amplitude, 30.2)
		.into_iter()
		.enumerate()
		.map(
			|(index, sample)| {
				if (index / word_samples).is_multiple_of(2) { sample } else { 0.0 }
			},
		)
		.collect();

	let output = process(&leveler, &signal);

	// The last word ends the signal, and the gain is the 10 dB of a steady voice.
	let last_word = &output[output.len() - word_samples..];
	assert_decibels(decibels(amplitude_at(last_word, 1000.0) / amplitude), 10.0, 0.2);
}
