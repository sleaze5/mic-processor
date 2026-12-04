use std::f64::consts::{PI, TAU};

use mic_processor::dsp::EffectKind;

use crate::measurement::{
	SAMPLE_RATE, amplitude_at, assert_decibels, decibels, effect_with, process,
	sample_count, sine,
};

const CEILING_TOLERANCE_DECIBELS: f64 = 0.02;

// Finer than the detector of the limiter, which uses 8 points and 24 taps.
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

#[expect(clippy::cast_possible_truncation, reason = "The sum fits in f32.")]
fn dense_multitone(amplitude: f64, seconds: f64) -> Vec<f32> {
	let tones: Vec<(f64, f64)> = (0..40)
		.map(|index| {
			let frequency = 150.0 * 1.13_f64.powi(index);
			(frequency.min(19_900.0 - f64::from(index)), f64::from(index * index) * 0.7)
		})
		.collect();
	let mut signal = sine(100.0, 0.0, seconds);
	let syllable_samples = sample_count(0.05);
	for (index, sample) in signal.iter_mut().enumerate() {
		let time = index as f64 / SAMPLE_RATE;
		let sum: f64 = tones
			.iter()
			.map(|(frequency, phase)| (TAU * frequency * time + phase).sin())
			.sum();
		let envelope =
			if (index / syllable_samples).is_multiple_of(2) { 1.0 } else { 0.1 };
		*sample = (sum * amplitude * envelope) as f32;
	}
	signal
}

#[test]
fn true_peaks_stay_below_the_ceiling() {
	for (ceiling, release, lookahead) in [(-1.0, 100.0, 5.0), (-6.0, 1.0, 1.0)] {
		let limiter = effect_with(
			EffectKind::TruePeakLimiter,
			&[
				("ceiling_dbtp", ceiling),
				("release_ms", release),
				("lookahead_ms", lookahead),
			],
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
	// A 12 kHz tone sampled at 45 degrees misses its peaks by 3 dB.
	for frequency in [11_999.0, 15_000.0, 19_000.0] {
		let limiter =
			effect_with(EffectKind::TruePeakLimiter, &[("ceiling_dbtp", -3.0)]);

		let output = process(&limiter, &sine(frequency, 1.2, 0.5));

		let settled = &output[9600..];
		let peak = true_peak_decibels(settled);
		assert!(peak <= -3.0 + CEILING_TOLERANCE_DECIBELS, "{peak} at {frequency}");
		// The detector margin costs at most 0.3 dB.
		assert!(peak > -3.3, "{peak} at {frequency}");
	}
}

#[test]
fn signal_below_the_ceiling_passes_with_only_the_latency() {
	let limiter = effect_with(EffectKind::TruePeakLimiter, &[("ceiling_dbtp", -1.0)]);
	let signal = sine(997.0, 0.8, 0.2);

	let output = process(&limiter, &signal);

	// 240 samples of 5 ms lookahead, plus 10 of the detector.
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
		&[("input_gain_db", 12.0), ("ceiling_dbtp", -2.0), ("release_ms", 1000.0)],
	);

	let output = process(&limiter, &sine(1000.0, 0.5, 1.0));

	let level = decibels(amplitude_at(&output[24_000..], 1000.0));
	// The ceiling minus the detector margin of 20 log10(1.02) = 0.17 dB.
	assert_decibels(level, -2.17, 0.05);
}

#[test]
fn automatic_release_keeps_the_ceiling() {
	let limiter = effect_with(
		EffectKind::TruePeakLimiter,
		&[("ceiling_dbtp", -1.0), ("release_ms", 5.0), ("automatic_release", 1.0)],
	);

	let output = process(&limiter, &dense_multitone(0.3, 0.3));

	let peak = true_peak_decibels(&output);
	assert!(peak <= -1.0 + CEILING_TOLERANCE_DECIBELS, "{peak} dBTP");
}

#[test]
fn automatic_release_holds_longer_after_long_limiting() {
	let reduction_after = |automatic_release: f32, loud_seconds: f64| {
		let limiter = effect_with(
			EffectKind::TruePeakLimiter,
			&[
				("ceiling_dbtp", -6.0),
				("release_ms", 50.0),
				("automatic_release", automatic_release),
			],
		);
		let mut signal = sine(1000.0, 1.0, loud_seconds);
		signal.extend(sine(1000.0, 0.1, 0.5));
		let output = process(&limiter, &signal);
		let quiet_dbfs = -20.0;
		let start = sample_count(loud_seconds + 0.25);
		let quiet = &output[start..start + sample_count(0.1)];
		quiet_dbfs - decibels(amplitude_at(quiet, 1000.0))
	};

	assert!(reduction_after(0.0, 3.0) < 0.05, "{}", reduction_after(0.0, 3.0));
	// A 1.5 s recovery from 6.2 dB leaves about 4.6 dB after 0.3 s.
	assert!(reduction_after(1.0, 3.0) > 3.5, "{}", reduction_after(1.0, 3.0));
	assert!(reduction_after(1.0, 0.02) < 1.0, "{}", reduction_after(1.0, 0.02));
}
