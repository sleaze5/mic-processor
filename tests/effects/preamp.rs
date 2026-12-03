use mic_processor::dsp::EffectKind;

use crate::measurement::{
	BLOCK_SIZE, amplitude_at, assert_decibels, decibels, effect_with, largest_step,
	process, sample_count, set, sine,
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

#[test]
fn dc_offset_removal_removes_the_offset_and_keeps_the_sound() {
	let preamp = effect_with(EffectKind::Preamp, &[("remove_dc_offset", 1.0)]);
	let signal: Vec<f32> =
		sine(1000.0, 0.1, 2.0).iter().map(|sample| sample + 0.2).collect();

	let output = process(&preamp, &signal);

	let settled = &output[sample_count(1.0)..];
	let mean = settled.iter().map(|sample| f64::from(*sample)).sum::<f64>()
		/ settled.len() as f64;
	assert!(mean.abs() < 1e-5, "{mean}");
	assert_decibels(decibels(amplitude_at(settled, 1000.0) / 0.1), 0.0, 0.01);
	// A high pass of the first order at 2 Hz lowers 20 Hz by
	// 10 log10(1 + (2 / 20)^2) = 0.043 dB.
	let low = process(&preamp, &sine(20.0, 0.1, 3.0));
	let settled = &low[sample_count(1.0)..];
	assert_decibels(decibels(amplitude_at(settled, 20.0) / 0.1), -0.043, 0.01);
}

#[test]
fn dc_offset_removal_turns_on_and_off_without_a_step() {
	let preamp = effect_with(EffectKind::Preamp, &[]);
	let mut effect = preamp.create_effect();
	effect.prepare(BLOCK_SIZE);
	let mut output = Vec::new();
	for block_index in 0..100 {
		match block_index {
			2 => set(&preamp, "remove_dc_offset", 1.0),
			60 => set(&preamp, "remove_dc_offset", 0.0),
			_ => {},
		}
		let mut block = vec![0.5; BLOCK_SIZE];
		effect.process(&mut block);
		output.extend_from_slice(&block);
	}

	// A hard switch would step by 0.5. A ramp of 20 ms steps by 0.5 / 960.
	assert!(largest_step(&output) < 0.6 / 960.0, "{}", largest_step(&output));
	assert!(output[sample_count(0.55)].abs() < 1e-3);
	assert_eq!(*output.last().unwrap(), 0.5);
}
