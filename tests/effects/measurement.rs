use std::f64::consts::TAU;

use mic_processor::dsp::{EffectKind, EffectState};

pub const SAMPLE_RATE: f64 = 48_000.0;
pub const BLOCK_SIZE: usize = 480;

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

// The Goertzel algorithm over a Hann window.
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

#[expect(clippy::cast_possible_truncation, reason = "The levels fit in f32.")]
pub fn steps(dbfs_and_seconds: &[(f64, f64)]) -> Vec<f32> {
	dbfs_and_seconds
		.iter()
		.flat_map(|(dbfs, seconds)| {
			vec![amplitude_of(*dbfs) as f32; sample_count(*seconds)]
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

pub fn noise(amplitude: f32, seconds: f64) -> Vec<f32> {
	let mut state = 0x5EED_u32;
	(0..sample_count(seconds))
		.map(|_| {
			state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
			((state >> 16) as f32 / 32_768.0 - 1.0) * amplitude
		})
		.collect()
}

#[expect(clippy::cast_possible_truncation, reason = "The sum fits in f32.")]
pub fn voice(amplitude: f64, seconds: f64) -> Vec<f32> {
	let mut phase = 0.0;
	(0..sample_count(seconds))
		.map(|index| {
			let time = index as f64 / SAMPLE_RATE;
			let pitch = 130.0 + 15.0 * (TAU * 1.3 * time).sin();
			phase += TAU * pitch / SAMPLE_RATE;
			let sum: f64 = (1..=24)
				.map(|harmonic| {
					let frequency = f64::from(harmonic) * pitch;
					let resonance: f64 =
						[(600.0, 90.0), (1100.0, 110.0), (2500.0, 160.0)]
							.iter()
							.map(|(center, width)| {
								1.0 / (1.0 + ((frequency - center) / width).powi(2))
							})
							.sum();
					(resonance + 0.02) * (f64::from(harmonic) * phase).sin()
				})
				.sum();
			let syllables = 0.55 + 0.45 * (TAU * 3.5 * time).sin();
			(sum * amplitude * syllables) as f32
		})
		.collect()
}

pub fn energy_decibels(samples: &[f32]) -> f64 {
	let square_sum: f64 = samples.iter().map(|sample| f64::from(*sample).powi(2)).sum();
	10.0 * (square_sum / samples.len() as f64).log10()
}
