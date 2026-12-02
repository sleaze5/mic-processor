use mic_processor::dsp::EffectKind;

use crate::measurement::{
	amplitude_of, assert_decibels, decibels, effect_with, process, sample_count,
};

/// A constant level has no zero crossings, so it shows the curve exactly.
fn steady_output_decibels(parameters: &[(&str, f32)], input_decibels: f64) -> f64 {
	let compressor = effect_with(EffectKind::Compressor, parameters);
	let output = process(&compressor, &steps(&[(input_decibels, 3.0)]));
	decibels(f64::from(*output.last().unwrap()))
}

#[expect(clippy::cast_possible_truncation, reason = "The levels fit in f32.")]
fn steps(levels: &[(f64, f64)]) -> Vec<f32> {
	levels
		.iter()
		.flat_map(|(level, seconds)| {
			vec![amplitude_of(*level) as f32; sample_count(*seconds)]
		})
		.collect()
}

#[test]
fn steady_levels_follow_the_threshold_and_the_ratio() {
	let hard_knee = [("threshold", -20.0), ("ratio", 4.0), ("knee", 0.0)];
	for (input, expected) in [
		(-40.0, -40.0),
		(-20.0, -20.0),
		(-8.0, -17.0),
		(0.0, -15.0),
		// 20 dB above full scale keeps its headroom: -20 + 40 / 4.
		(20.0, -10.0),
	] {
		assert_decibels(steady_output_decibels(&hard_knee, input), expected, 0.02);
	}
}

#[test]
fn knee_compresses_a_quarter_of_the_slope_at_the_threshold() {
	// At the threshold, the reduction is slope * knee / 8 = 0.75 * 12 / 8 dB.
	let soft_knee = [("threshold", -20.0), ("ratio", 4.0), ("knee", 12.0)];

	assert_decibels(steady_output_decibels(&soft_knee, -20.0), -21.125, 0.02);
	assert_decibels(steady_output_decibels(&soft_knee, -26.0), -26.0, 0.02);
	assert_decibels(steady_output_decibels(&soft_knee, -8.0), -17.0, 0.02);
}

#[test]
fn makeup_wet_and_dry_set_the_output_level() {
	let base = [("threshold", -20.0), ("ratio", 4.0), ("knee", 0.0)];
	for (extra, expected) in [
		(&[("makeup", 6.0)][..], -11.0),
		// Half of the 15 dB that a full-scale signal loses.
		(&[("automatic_makeup", 1.0)], -9.5),
		(&[("wet", -60.0), ("dry", -3.0)], -11.0),
		// The sum of the amplitudes of -17 dB and -8 dB.
		(&[("dry", 0.0)], -5.366),
	] {
		let parameters = [&base[..], extra].concat();

		assert_decibels(steady_output_decibels(&parameters, -8.0), expected, 0.02);
	}
}

#[test]
fn attack_and_release_reach_63_percent_in_their_time() {
	let parameters = [
		("threshold", -20.0),
		("ratio", 2.0),
		("knee", 0.0),
		("attack", 50.0),
		("release", 200.0),
	];
	let compressor = effect_with(EffectKind::Compressor, &parameters);
	// The steady reduction of the loud part is 10 dB.
	let output = process(&compressor, &steps(&[(0.0, 1.0), (-30.0, 1.0)]));

	let after_attack = decibels(f64::from(output[sample_count(0.05)]));
	assert_decibels(after_attack, -6.32, 0.05);
	// The peak detector needs 23 ms to fall the 20 dB to the threshold.
	let after_release = decibels(f64::from(output[sample_count(1.223)]));
	assert_decibels(after_release, -30.0 - 3.68, 0.4);
}

#[test]
fn automatic_release_holds_longer_after_a_long_passage() {
	let reduction_after = |automatic_release, loud_seconds| {
		let compressor = effect_with(
			EffectKind::Compressor,
			&[
				("threshold", -20.0),
				("knee", 0.0),
				("release", 50.0),
				("automatic_release", automatic_release),
			],
		);
		let output = process(&compressor, &steps(&[(0.0, loud_seconds), (-30.0, 0.5)]));
		-30.0 - decibels(f64::from(*output.last().unwrap()))
	};

	assert!(reduction_after(0.0, 3.0) < 0.1);
	assert!(reduction_after(1.0, 3.0) > 8.0);
	assert!(reduction_after(1.0, 0.02) < 1.0);
}

#[test]
fn rms_detector_reads_a_sine_3_db_below_its_peak() {
	let reduction = |detector| {
		let compressor = effect_with(
			EffectKind::Compressor,
			&[
				("threshold", -20.0),
				("ratio", 100.0),
				("knee", 0.0),
				("detector", detector),
				("rms_window", 100.0),
				("release", 1000.0),
			],
		);
		process(&compressor, &crate::measurement::sine(1000.0, 1.0, 3.0));
		f64::from(compressor.meters().take().gain_reduction_decibels)
	};

	// A ratio of 100 removes 99% of the excess.
	assert_decibels(reduction(0.0), 19.8, 0.1);
	assert_decibels(reduction(1.0), (20.0 - 3.01) * 0.99, 0.1);
}

#[test]
fn lookahead_delays_the_signal_and_catches_the_first_peak() {
	let peak_of_step = |lookahead| {
		let compressor = effect_with(
			EffectKind::Compressor,
			&[
				("threshold", -20.0),
				("ratio", 100.0),
				("knee", 0.0),
				("attack", 1.0),
				("lookahead", lookahead),
			],
		);
		let output = process(&compressor, &steps(&[(-60.0, 0.5), (0.0, 0.5)]));
		let peak = output.iter().fold(0.0_f32, |peak, sample| peak.max(*sample));
		(compressor.create_effect().latency_samples(), decibels(f64::from(peak)))
	};

	let (latency, peak) = peak_of_step(0.0);
	assert_eq!(latency, 0);
	assert!(peak > -0.5, "{peak}");
	// 10 ms are 480 samples, and 10 times the attack.
	let (latency, peak) = peak_of_step(10.0);
	assert_eq!(latency, 480);
	assert!(peak < -19.0, "{peak}");
}

#[test]
fn transfer_curve_is_the_response_of_the_audio() {
	let parameters = [("threshold", -30.0), ("ratio", 3.0), ("knee", 10.0)];
	let compressor = effect_with(EffectKind::Compressor, &parameters);
	for input in [-50.0, -33.0, -30.0, -27.0, -10.0] {
		let curve = compressor.transfer_decibels(input).expect("it has a curve");

		let measured = steady_output_decibels(&parameters, f64::from(input));
		assert_decibels(f64::from(curve), measured, 0.02);
	}
}

#[test]
fn detector_high_pass_keeps_rumble_from_compressing() {
	let reduction_of_rumble = |high_pass| {
		let compressor = effect_with(
			EffectKind::Compressor,
			&[
				("threshold", -20.0),
				("ratio", 100.0),
				("knee", 0.0),
				("detector", 1.0),
				("rms_window", 300.0),
				("detector_high_pass", high_pass),
			],
		);
		process(&compressor, &crate::measurement::sine(50.0, 1.0, 3.0));
		f64::from(compressor.meters().take().gain_reduction_decibels)
	};

	// The RMS level of a full-scale sine is -3.01 dBFS, and a ratio of 100 removes
	// 99% of what exceeds the threshold.
	assert_decibels(reduction_of_rumble(20.0), (20.0 - 3.01) * 0.99, 0.1);
	// A Butterworth high pass at 100 Hz lowers 50 Hz by 12.30 dB.
	assert_decibels(reduction_of_rumble(100.0), (20.0 - 3.01 - 12.30) * 0.99, 0.1);
	assert_decibels(reduction_of_rumble(400.0), 0.0, 0.01);
}
