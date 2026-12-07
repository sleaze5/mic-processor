use std::thread;

use mic_processor::dsp::{EffectKind, EffectLevels, EffectState, ModelState};

use crate::measurement::{
	assert_decibels, effect_with, energy_decibels, noise, process, sample_count, voice,
};

const FRAME_SAMPLES: usize = 480;
// The model loads in under a second and processes 10 ms in about 1 ms, far
// within this many yields.
const MAX_POLL_COUNT: usize = 100_000_000;
// Both thresholds at their lowest let every sound with an SNR estimate above
// -15 dB pass without processing.
const PASSING_THRESHOLDS: [(&str, f32); 2] =
	[("noise_threshold_db", -15.0), ("clean_threshold_db", -15.0)];

fn wait_for(state: &EffectState, is_done: impl Fn(EffectLevels) -> bool) {
	for _ in 0..MAX_POLL_COUNT {
		if is_done(state.meters().take()) {
			return;
		}
		thread::yield_now();
	}
	panic!("the model did not answer");
}

/// Waits for the model after each 10 ms, so that no frame is late. With blocks of
/// up to 480 samples, a block completes at most one frame.
fn process_on_time(state: &EffectState, signal: &[f32], block_size: usize) -> Vec<f32> {
	assert!(block_size <= FRAME_SAMPLES);
	let mut effect = state.create_effect();
	effect.prepare(block_size);
	wait_for(state, |levels| levels.model_state == ModelState::Ready);
	let mut output = signal.to_vec();
	let mut processed_sample_count = 0;
	for block in output.chunks_mut(block_size) {
		effect.process(block);
		let previous_frame_count = processed_sample_count / FRAME_SAMPLES;
		processed_sample_count += block.len();
		if processed_sample_count / FRAME_SAMPLES > previous_frame_count {
			wait_for(state, |levels| levels.signal_to_noise_decibels.is_some());
		}
	}
	assert_eq!(state.meters().take().late_frame_count, 0);
	output
}

fn latency_of(state: &EffectState) -> usize {
	let mut effect = state.create_effect();
	effect.prepare(FRAME_SAMPLES);
	effect.latency_samples()
}

fn largest_difference(first: &[f32], second: &[f32]) -> f32 {
	first
		.iter()
		.zip(second)
		.map(|(first, second)| (first - second).abs())
		.fold(0.0, f32::max)
}

#[test]
fn maximum_attenuation_limits_the_suppression_of_noise() {
	for limit in [0.0, 6.0, 20.0, 100.0] {
		let suppression = effect_with(
			EffectKind::DeepFilterNetSuppression,
			&[("maximum_attenuation_db", limit)],
		);
		let signal = noise(0.05, 3.0);

		let output = process_on_time(&suppression, &signal, FRAME_SAMPLES);

		let latency = latency_of(&suppression);
		let start = sample_count(1.0);
		let reduction = energy_decibels(&output[start + latency..])
			- energy_decibels(&signal[start..signal.len() - latency]);
		// The model silences sound below the noise threshold, so only the
		// unprocessed share at the maximum attenuation remains.
		assert_decibels(reduction, -f64::from(limit), 0.01);
	}
}

#[test]
fn dry_mix_is_the_input_with_the_reported_latency() {
	for (headroom, expected_latency) in [(0.0, 2400), (20.0, 3360)] {
		let suppression = effect_with(
			EffectKind::DeepFilterNetSuppression,
			&[("mix_percent", 0.0), ("headroom_ms", headroom)],
		);
		let signal = noise(0.5, 0.5);

		let output = process(&suppression, &signal);

		let latency = latency_of(&suppression);
		// 10 ms to collect a frame, 10 ms for the model to process it, 10 ms of
		// overlap, 20 ms of lookahead, and the headroom.
		assert_eq!(latency, expected_latency);
		assert_eq!(output[latency..], signal[..signal.len() - latency]);
	}
}

#[test]
fn latency_follows_the_block_size_and_the_headroom() {
	let cases = [
		(64, 0.0, 2400),
		(480, 0.0, 2400),
		(512, 0.0, 2880),
		(4096, 0.0, 6240),
		(480, 30.0, 3840),
	];
	for (block_size, headroom, latency) in cases {
		let suppression = effect_with(
			EffectKind::DeepFilterNetSuppression,
			&[("headroom_ms", headroom)],
		);
		let mut effect = suppression.create_effect();

		effect.prepare(block_size);

		// The model gets the frames of a block when the block ends, so the frames
		// are due one block later, rounded up to whole frames.
		assert_eq!(effect.latency_samples(), latency, "{block_size} samples");
	}
}

#[test]
fn clean_sound_passes_unchanged_with_the_reported_latency() {
	let suppression =
		effect_with(EffectKind::DeepFilterNetSuppression, &PASSING_THRESHOLDS);
	let signal = voice(0.2, 2.0);

	let output = process_on_time(&suppression, &signal, FRAME_SAMPLES);

	let latency = latency_of(&suppression);
	let start = sample_count(0.5);
	let difference = largest_difference(
		&output[start + latency..],
		&signal[start..signal.len() - latency],
	);
	assert!(difference < 1e-5, "{difference}");
}

#[test]
fn sound_after_silence_brings_back_no_old_audio() {
	let suppression =
		effect_with(EffectKind::DeepFilterNetSuppression, &PASSING_THRESHOLDS);
	let speech = voice(0.2, 1.0);
	let silence = vec![0.0; sample_count(0.5)];
	let signal = [speech.as_slice(), &silence, &speech].concat();

	let output = process_on_time(&suppression, &signal, FRAME_SAMPLES);

	let latency = latency_of(&suppression);
	let silence_end = sample_count(1.5);
	// 20 ms after the silence, the model estimates the SNR of the new sound.
	let start = silence_end + sample_count(0.02);
	let difference = largest_difference(
		&output[start + latency..],
		&signal[start..signal.len() - latency],
	);
	assert!(difference < 1e-5, "{difference}");
	let silent_output = &output[sample_count(1.1) + latency..silence_end + latency];
	// -120 dBFS. The old speech had -14 dBFS.
	assert!(silent_output.iter().all(|sample| sample.abs() < 1e-6));
}

#[test]
fn every_block_size_up_to_a_frame_gives_the_same_output() {
	let suppression = effect_with(EffectKind::DeepFilterNetSuppression, &[]);
	let signal: Vec<f32> = voice(0.2, 0.5)
		.iter()
		.zip(noise(0.02, 0.5))
		.map(|(voice, noise)| voice + noise)
		.collect();
	let expected = process_on_time(&suppression, &signal, FRAME_SAMPLES);

	for block_size in [1, 64, 100, 479] {
		let output = process_on_time(&suppression, &signal, block_size);

		assert_eq!(output, expected, "{block_size} samples");
	}
}
