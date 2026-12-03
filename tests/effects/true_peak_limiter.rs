use std::f64::consts::{PI, TAU};

use mic_processor::dsp::EffectKind;

use crate::measurement::{
	SAMPLE_RATE, amplitude_at, assert_decibels, decibels, effect_with, process, sine,
};

/// The detector can miss this much, as `DETECTOR_MARGIN` and these tests measure.
const CEILING_TOLERANCE_DECIBELS: f64 = 0.02;

/// An independent true peak meter: 32 points per sample from a sinc of 256 taps
/// with a Blackman window. The limiter uses 8 points and 24 taps with a Hann
/// window.
fn true_peak_decibels(samples: &[f32]) -> f64 {
	const HALF_LENGTH: usize = 128;
	const POINTS: usize = 32;
	let kernels: Vec<Vec<f64>> = (0..POINTS)
		.map(|point| {
			(0..2 * HALF_LENGTH)
				.map(|index| {
					let distance = index as f64
						- (HALF_LENGTH - 1) as f64
						- point as f64 / POINTS as f64;
					let window_phase = distance / HALF_LENGTH as f64;
					let window = 0.42
						+ 0.5 * (PI * window_phase).cos()
						+ 0.08 * (TAU * window_phase).cos();
					let sinc = if distance == 0.0 {
						1.0
					} else {
						(PI * distance).sin() / (PI * distance)
					};
					sinc * window
				})
				.collect()
		})
		.collect();
	let mut peak = 0.0_f64;
	for window in samples.windows(2 * HALF_LENGTH) {
		for kernel in &kernels {
			let value: f64 = kernel
				.iter()
				.zip(window)
				.map(|(tap, sample)| tap * f64::from(*sample))
				.sum();
			peak = peak.max(value.abs());
		}
	}
	decibels(peak)
}

/// Pseudo-random samples below 20 kHz, loud enough to need the limiter.
#[expect(clippy::cast_possible_truncation, reason = "The sum fits in f32.")]
fn dense_multitone(amplitude: f64, seconds: f64) -> Vec<f32> {
	let tones: Vec<(f64, f64)> = (0..40)
		.map(|index| {
			let frequency = 150.0 * 1.13_f64.powi(index);
			(frequency.min(19_900.0 - f64::from(index)), f64::from(index * index) * 0.7)
		})
		.collect();
	let mut signal = sine(100.0, 0.0, seconds);
	for (index, sample) in signal.iter_mut().enumerate() {
		let time = index as f64 / SAMPLE_RATE;
		let sum: f64 = tones
			.iter()
			.map(|(frequency, phase)| (TAU * frequency * time + phase).sin())
			.sum();
		// The level jumps up every 50 ms, like syllables.
		let envelope = if index / 2400 % 2 == 0 { 1.0 } else { 0.1 };
		*sample = (sum * amplitude * envelope) as f32;
	}
	signal
}

#[test]
fn true_peaks_stay_below_the_ceiling() {
	for (ceiling, release, lookahead) in [(-1.0, 100.0, 5.0), (-6.0, 1.0, 1.0)] {
		let limiter = effect_with(
			EffectKind::TruePeakLimiter,
			&[("ceiling", ceiling), ("release", release), ("lookahead", lookahead)],
		);

		let output = process(&limiter, &dense_multitone(0.3, 0.3));

		let peak = true_peak_decibels(&output);
		assert!(
			peak <= f64::from(ceiling) + CEILING_TOLERANCE_DECIBELS,
			"{peak} dBTP with a ceiling of {ceiling}"
		);
	}
}

#[test]
fn high_tone_between_the_samples_stays_below_the_ceiling() {
	// The samples of a 12 kHz tone at 45 degrees miss its peaks by 3 dB, so a
	// sample peak limiter would let it through.
	for frequency in [11_999.0, 15_000.0, 19_000.0] {
		let limiter = effect_with(EffectKind::TruePeakLimiter, &[("ceiling", -3.0)]);

		let output = process(&limiter, &sine(frequency, 1.2, 0.5));

		let settled = &output[9600..];
		let peak = true_peak_decibels(settled);
		assert!(peak <= -3.0 + CEILING_TOLERANCE_DECIBELS, "{peak} at {frequency}");
		// The margin of the detector costs at most 0.3 dB.
		assert!(peak > -3.3, "{peak} at {frequency}");
	}
}

#[test]
fn signal_below_the_ceiling_passes_with_only_the_latency() {
	let limiter = effect_with(EffectKind::TruePeakLimiter, &[("ceiling", -1.0)]);
	let signal = sine(997.0, 0.8, 0.2);

	let output = process(&limiter, &signal);

	// 5 ms of lookahead are 240 samples, and the detector adds 11 - 1.
	let latency = limiter.create_effect().latency_samples();
	assert_eq!(latency, 250);
	for (index, (delayed, sample)) in output[latency..].iter().zip(&signal).enumerate()
	{
		assert!((delayed - sample).abs() < 1e-5, "sample {index}");
	}
}

#[test]
fn input_gain_raises_the_signal_into_the_ceiling() {
	let limiter = effect_with(
		EffectKind::TruePeakLimiter,
		&[("input_gain", 12.0), ("ceiling", -2.0), ("release", 1000.0)],
	);

	let output = process(&limiter, &sine(1000.0, 0.5, 1.0));

	let level = decibels(amplitude_at(&output[24_000..], 1000.0));
	// The ceiling, lowered by the detector margin of 20 log10(1.02) = 0.17 dB.
	assert_decibels(level, -2.17, 0.05);
}
