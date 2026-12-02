use mic_processor::dsp::EffectKind;

use crate::measurement::{
	amplitude_at, amplitude_of, assert_decibels, decibels, effect_with, process,
	sample_count, sine,
};

/// Constant levels, as pairs of dBFS and seconds.
#[expect(clippy::cast_possible_truncation, reason = "The levels fit in f32.")]
fn steps(levels: &[(f64, f64)]) -> Vec<f32> {
	levels
		.iter()
		.flat_map(|(level, seconds)| {
			vec![amplitude_of(*level) as f32; sample_count(*seconds)]
		})
		.collect()
}

fn gated(parameters: &[(&str, f32)], levels: &[(f64, f64)]) -> Vec<f32> {
	process(&effect_with(EffectKind::NoiseGate, parameters), &steps(levels))
}

fn level_at(output: &[f32], seconds: f64) -> f64 {
	decibels(f64::from(output[sample_count(seconds)]))
}

#[test]
fn gate_lowers_quiet_sound_by_its_range_and_passes_loud_sound() {
	let parameters = [("threshold", -40.0), ("range", 30.0), ("hysteresis", 0.0)];

	let quiet = gated(&parameters, &[(-41.0, 3.0)]);
	let loud = gated(&parameters, &[(-39.0, 3.0)]);

	assert_decibels(level_at(&quiet, 2.9), -71.0, 0.02);
	assert_decibels(level_at(&loud, 2.9), -39.0, 0.02);
}

#[test]
fn expander_lowers_quiet_sound_in_proportion_up_to_its_range() {
	let parameters = [
		("mode", 1.0),
		("threshold", -40.0),
		("ratio", 3.0),
		("range", 30.0),
		("hysteresis", 0.0),
	];
	for (input, expected) in
		[(-40.0, -40.0), (-45.0, -55.0), (-50.0, -70.0), (-70.0, -100.0)]
	{
		let output = gated(&parameters, &[(input, 3.0)]);

		assert_decibels(level_at(&output, 2.9), expected, 0.05);
	}
}

#[test]
fn hysteresis_keeps_an_open_gate_open_below_the_threshold() {
	let parameters =
		[("threshold", -40.0), ("hysteresis", -6.0), ("hold", 0.0), ("range", 30.0)];

	// -44 dBFS lies between the closing level of -46 dBFS and the threshold.
	let opened_before = gated(&parameters, &[(-30.0, 1.0), (-44.0, 3.0)]);
	let never_opened = gated(&parameters, &[(-44.0, 4.0)]);

	assert_decibels(level_at(&opened_before, 3.9), -44.0, 0.02);
	assert_decibels(level_at(&never_opened, 3.9), -74.0, 0.02);
}

#[test]
fn hold_keeps_the_gate_open_for_its_time() {
	let parameters = [
		("threshold", -40.0),
		("hysteresis", 0.0),
		("hold", 500.0),
		("release", 5.0),
		("range", 60.0),
	];

	let output = gated(&parameters, &[(0.0, 0.5), (-60.0, 2.0)]);

	// The peak detector needs 46 ms to fall the 40 dB to the threshold.
	assert_decibels(level_at(&output, 1.0), -60.0, 0.02);
	assert_decibels(level_at(&output, 1.2), -120.0, 0.1);
}

#[test]
fn lookahead_passes_the_first_peak() {
	let first_peak = |lookahead| {
		let output = gated(
			&[
				("threshold", -40.0),
				("range", 60.0),
				("attack", 1.0),
				("lookahead", lookahead),
			],
			&[(-80.0, 1.0), (0.0, 0.1)],
		);
		let delay = f64::from(lookahead) / 1000.0;
		level_at(&output, 1.0 + delay)
	};

	assert!(first_peak(0.0) < -40.0);
	assert!(first_peak(10.0) > -0.1);
}

#[test]
fn transfer_curve_is_the_response_of_the_audio() {
	for mode in [0.0, 1.0] {
		let parameters =
			[("mode", mode), ("threshold", -40.0), ("ratio", 2.5), ("range", 30.0)];
		let gate = effect_with(EffectKind::NoiseGate, &parameters);
		for input in [-70.0, -50.0, -41.0, -39.0, -10.0] {
			let curve = gate.transfer_decibels(input).expect("it has a curve");

			let output = gated(&parameters, &[(f64::from(input), 3.0)]);
			assert_decibels(f64::from(curve), level_at(&output, 2.9), 0.05);
		}
	}
}

#[test]
fn detector_filters_decide_what_opens_the_gate_and_never_color_the_output() {
	// 100 Hz and 10 kHz lie 3 octaves outside of the filters, which is 36 dB.
	let parameters = [
		("threshold", -30.0),
		("range", 60.0),
		("hysteresis", 0.0),
		("detector_high_pass", 800.0),
		("detector_low_pass", 1250.0),
	];
	for (frequency, expected) in [(100.0, -70.0), (1000.0, -10.0), (10_000.0, -70.0)] {
		let gate = effect_with(EffectKind::NoiseGate, &parameters);

		let output = process(&gate, &sine(frequency, amplitude_of(-10.0), 3.0));

		let level = decibels(amplitude_at(&output[sample_count(2.0)..], frequency));
		assert_decibels(level, expected, 0.1);
	}
}
