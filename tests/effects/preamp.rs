use mic_processor::dsp::EffectKind;

use crate::measurement::{
	BLOCK_SIZE, amplitude_at, assert_decibels, decibels, effect_with, largest_step,
	process, set, sine,
};

#[test]
fn gain_changes_the_level_by_its_decibels() {
	for gain in [-60.0, -6.0, 0.0, 12.0, 40.0] {
		let preamp = effect_with(EffectKind::Preamp, &[("gain", gain)]);

		let output = process(&preamp, &sine(1000.0, 0.1, 1.0));

		let level = decibels(amplitude_at(&output, 1000.0) / 0.1);
		assert_decibels(level, f64::from(gain), 0.01);
	}
}

#[test]
fn inverted_polarity_negates_every_sample() {
	let preamp = effect_with(EffectKind::Preamp, &[("invert_polarity", 1.0)]);
	let signal = sine(1000.0, 0.5, 0.1);

	let output = process(&preamp, &signal);

	let negated: Vec<f32> = signal.iter().map(|sample| -sample).collect();
	assert_eq!(output, negated);
}

#[test]
fn gain_change_ramps_over_20_ms() {
	let preamp = effect_with(EffectKind::Preamp, &[("gain", 0.0)]);
	let mut effect = preamp.create_effect();
	effect.prepare(BLOCK_SIZE);
	let mut output = Vec::new();
	for block_index in 0..6 {
		if block_index == 2 {
			set(&preamp, "gain", -60.0);
		}
		let mut block = vec![1.0; BLOCK_SIZE];
		effect.process(&mut block);
		output.extend_from_slice(&block);
	}

	assert!(largest_step(&output) < 1.1 / 960.0, "{}", largest_step(&output));
	assert!((output.last().unwrap() - 0.001).abs() < 1e-6);
}
