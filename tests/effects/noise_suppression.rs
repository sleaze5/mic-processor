use std::f64::consts::TAU;

use mic_processor::dsp::EffectKind;
use mic_processor::dsp::noise_suppression::allows_low_latency;

use crate::measurement::{
	SAMPLE_RATE, assert_decibels, effect_with, process, process_in_blocks, sample_count,
};

/// Seeded noise with the amplitude of a loud fan.
fn noise(amplitude: f32, seconds: f64) -> Vec<f32> {
	let mut state = 0x5EED_u32;
	(0..sample_count(seconds))
		.map(|_| {
			state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
			((state >> 16) as f32 / 32_768.0 - 1.0) * amplitude
		})
		.collect()
}

/// A glottal buzz with 3 vowel resonances, whose pitch and loudness move like
/// speech.
#[expect(clippy::cast_possible_truncation, reason = "The sum fits in f32.")]
fn voice(amplitude: f64, seconds: f64) -> Vec<f32> {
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

fn energy_decibels(samples: &[f32]) -> f64 {
	let square_sum: f64 = samples.iter().map(|sample| f64::from(*sample).powi(2)).sum();
	10.0 * (square_sum / samples.len() as f64).log10()
}

#[test]
fn defaults_give_exactly_the_output_of_the_model() {
	let suppression = effect_with(EffectKind::NoiseSuppression, &[]);
	let signal = noise(0.05, 1.0);
	let mut model = nnnoiseless::DenoiseState::new();
	let mut expected = Vec::new();
	for frame in signal.as_chunks::<480>().0 {
		let scaled: Vec<f32> = frame.iter().map(|sample| sample * 32_768.0).collect();
		let mut denoised = [0.0; 480];
		model.process_frame(&mut denoised, &scaled);
		expected.extend(denoised.map(|sample| sample / 32_768.0));
	}

	let output = process(&suppression, &signal);

	// The effect needs 480 samples to collect a frame. Its voice gate opens over
	// the first frame.
	let mismatch = output[960..]
		.iter()
		.zip(&expected[480..])
		.map(|(actual, expected)| (actual - expected).abs())
		.fold(0.0, f32::max);
	// The maximum attenuation of 100 dB keeps 1/100000 of the dry signal.
	assert!(mismatch < 2e-6, "{mismatch}");
}

#[test]
fn maximum_attenuation_limits_the_suppression() {
	for limit in [0.0, 6.0, 12.0] {
		let suppression = effect_with(
			EffectKind::NoiseSuppression,
			// Nothing in the noise is a voice, so the suppressed part is silent.
			&[("maximum_attenuation", limit), ("voice_threshold", 99.0)],
		);
		let signal = noise(0.05, 3.0);

		let output = process(&suppression, &signal);

		let reduction =
			energy_decibels(&output[sample_count(1.0)..]) - energy_decibels(&signal);
		assert_decibels(reduction, -f64::from(limit), 0.1);
	}
}

#[test]
fn dry_mix_is_the_input_with_the_reported_latency() {
	for retroactive_grace in [0.0, 30.0] {
		let suppression = effect_with(
			EffectKind::NoiseSuppression,
			&[("mix", 0.0), ("retroactive_grace", retroactive_grace)],
		);
		let signal = noise(0.5, 0.5);

		let output = process(&suppression, &signal);

		let latency = suppression.create_effect().latency_samples();
		// 10 ms to collect a frame, 10 ms of overlap, and the grace period.
		assert_eq!(latency, if retroactive_grace > 0.0 { 2400 } else { 960 });
		assert_eq!(output[latency..], signal[..signal.len() - latency]);
	}
}

#[test]
fn voice_passes_aligned_with_the_dry_signal() {
	let suppression = effect_with(EffectKind::NoiseSuppression, &[]);
	let signal = voice(0.2, 4.0);

	let output = process(&suppression, &signal);

	let start = sample_count(2.0);
	let correlation_at = |delay: usize| -> f64 {
		output[start + delay..]
			.iter()
			.zip(&signal[start..])
			.map(|(output, input)| f64::from(*output) * f64::from(*input))
			.sum()
	};
	let best_delay = (860..1060)
		.max_by(|first, second| {
			correlation_at(*first).total_cmp(&correlation_at(*second))
		})
		.unwrap();
	// The high-pass filter of the model shifts low frequencies by a few samples.
	assert!(best_delay.abs_diff(960) <= 8, "delayed by {best_delay} samples");
	let level = energy_decibels(&output[start..]) - energy_decibels(&signal[start..]);
	assert!(level > -6.0, "the voice lost {level} dB");
	assert!(suppression.meters().take().voice_probability > 0.8);
}

#[test]
fn every_block_size_gives_the_same_output() {
	let suppression = effect_with(EffectKind::NoiseSuppression, &[]);
	let signal = voice(0.2, 0.5);
	let expected = process(&suppression, &signal);

	for block_size in [1, 64, 479, 512, 4096] {
		let output = process_in_blocks(&suppression, &signal, block_size);

		assert_eq!(output, expected, "{block_size} samples");
	}
}

#[test]
fn voice_threshold_silences_noise_after_the_grace_period() {
	let suppression = effect_with(
		EffectKind::NoiseSuppression,
		&[("voice_threshold", 99.0), ("grace_period", 0.0)],
	);

	let output = process(&suppression, &noise(0.05, 2.0));

	let level = energy_decibels(&output[sample_count(1.0)..]);
	assert!(level < -120.0, "{level} dB");
}

#[test]
fn low_latency_gives_the_same_sound_10_ms_earlier() {
	let signal = voice(0.2, 0.96);
	let normal = process(&effect_with(EffectKind::NoiseSuppression, &[]), &signal);

	for block_size in [480, 960] {
		let low_latency =
			effect_with(EffectKind::NoiseSuppression, &[("low_latency", 1.0)]);
		let mut effect = low_latency.create_effect();
		effect.prepare(block_size);

		let output = process_in_blocks(&low_latency, &signal, block_size);

		assert_eq!(effect.latency_samples(), 480, "{block_size} samples");
		assert_eq!(output[..output.len() - 480], normal[480..], "{block_size} samples");
	}
}

#[test]
fn low_latency_needs_blocks_of_whole_frames() {
	let low_latency = effect_with(
		EffectKind::NoiseSuppression,
		&[("low_latency", 1.0), ("retroactive_grace", 30.0)],
	);

	for (block_size, latency) in [(480, 1920), (960, 1920), (512, 2400), (240, 2400)] {
		let mut effect = low_latency.create_effect();
		effect.prepare(block_size);

		assert_eq!(effect.latency_samples(), latency, "{block_size} samples");
	}
	assert!(allows_low_latency(960));
	assert!(!allows_low_latency(1024));
}

#[test]
fn low_latency_dry_mix_is_the_input_with_the_reported_latency() {
	let suppression = effect_with(
		EffectKind::NoiseSuppression,
		&[("mix", 0.0), ("low_latency", 1.0)],
	);
	let signal = noise(0.5, 0.48);

	let output = process(&suppression, &signal);

	assert_eq!(output[480..], signal[..signal.len() - 480]);
}
