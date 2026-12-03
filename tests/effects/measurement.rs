//! Signals and measurements for the effect tests.

use std::f64::consts::TAU;

use mic_processor::dsp::{EffectKind, EffectState};

pub const SAMPLE_RATE: f64 = 48_000.0;
pub const BLOCK_SIZE: usize = 480;

/// An effect with the given parameters, by their stable names.
pub fn effect_with(kind: EffectKind, parameters: &[(&str, f32)]) -> EffectState {
	let state = EffectState::new(kind);
	for (key, value) in parameters {
		set(&state, key, *value);
	}
	state
}

pub fn set(state: &EffectState, key: &str, value: f32) {
	let index = state
		.values()
		.parameters()
		.iter()
		.position(|parameter| parameter.key == key)
		.unwrap_or_else(|| panic!("{key} is no parameter"));
	state.values().set(index, value);
}

/// Runs a new effect over a whole signal in blocks of 10 ms.
pub fn process(state: &EffectState, signal: &[f32]) -> Vec<f32> {
	process_in_blocks(state, signal, BLOCK_SIZE)
}

pub fn process_in_blocks(
	state: &EffectState,
	signal: &[f32],
	block_size: usize,
) -> Vec<f32> {
	let mut effect = state.create_effect();
	effect.prepare(block_size);
	let mut output = signal.to_vec();
	for block in output.chunks_mut(block_size) {
		effect.process(block);
	}
	output
}

#[expect(
	clippy::cast_possible_truncation,
	reason = "The phase needs f64 precision, and the sample fits in f32."
)]
pub fn sine(frequency: f64, amplitude: f64, seconds: f64) -> Vec<f32> {
	(0..sample_count(seconds))
		.map(|index| {
			(amplitude * (TAU * frequency * index as f64 / SAMPLE_RATE).sin()) as f32
		})
		.collect()
}

#[expect(
	clippy::cast_possible_truncation,
	clippy::cast_sign_loss,
	reason = "Test durations are short and positive."
)]
pub fn sample_count(seconds: f64) -> usize {
	(seconds * SAMPLE_RATE).round() as usize
}

/// The amplitude of one frequency, from the Goertzel algorithm over a Hann
/// window.
pub fn amplitude_at(samples: &[f32], frequency: f64) -> f64 {
	let coefficient = 2.0 * (TAU * frequency / SAMPLE_RATE).cos();
	let window_length = samples.len() as f64;
	let (mut previous, mut before_previous) = (0.0, 0.0);
	for (index, &sample) in samples.iter().enumerate() {
		let window = 0.5 - 0.5 * (TAU * index as f64 / window_length).cos();
		let current =
			f64::from(sample) * window + coefficient * previous - before_previous;
		before_previous = previous;
		previous = current;
	}
	let power = previous * previous + before_previous * before_previous
		- coefficient * previous * before_previous;
	// The Hann window halves the amplitude of every tone.
	4.0 * power.max(0.0).sqrt() / window_length
}

/// Constant levels, as pairs of dBFS and seconds.
#[expect(clippy::cast_possible_truncation, reason = "The levels fit in f32.")]
pub fn steps(levels: &[(f64, f64)]) -> Vec<f32> {
	levels
		.iter()
		.flat_map(|(level, seconds)| {
			vec![amplitude_of(*level) as f32; sample_count(*seconds)]
		})
		.collect()
}

pub fn decibels(ratio: f64) -> f64 {
	20.0 * ratio.log10()
}

pub fn amplitude_of(decibels: f64) -> f64 {
	10_f64.powf(decibels / 20.0)
}

pub fn largest_step(samples: &[f32]) -> f32 {
	samples.windows(2).map(|pair| (pair[1] - pair[0]).abs()).fold(0.0, f32::max)
}

pub fn assert_decibels(actual: f64, expected: f64, tolerance: f64) {
	assert!((actual - expected).abs() <= tolerance, "{actual} dB is not {expected} dB");
}
