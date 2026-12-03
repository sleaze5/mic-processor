use std::f64::consts::PI;

use mic_processor::dsp::parametric_eq::{MAX_BANDS, Response};
use mic_processor::dsp::{EffectKind, EffectState, octaves_to_q, q_to_octaves};

use crate::measurement::{
	BLOCK_SIZE, SAMPLE_RATE, amplitude_at, assert_decibels, decibels, effect_with,
	largest_step, process, sample_count, set, sine,
};

const PEAKING: f32 = 0.0;
const LOW_SHELF: f32 = 1.0;
const HIGH_SHELF: f32 = 2.0;
const HIGH_PASS: f32 = 3.0;
const LOW_PASS: f32 = 4.0;
const NOTCH: f32 = 5.0;
const BAND_PASS: f32 = 6.0;

fn one_band(parameters: &[(&str, f32)]) -> EffectState {
	let equalizer = effect_with(EffectKind::ParametricEq, &[]);
	for band in 2..=MAX_BANDS {
		set(&equalizer, &format!("band_{band}_is_used"), 0.0);
	}
	for (name, value) in parameters {
		set(&equalizer, &format!("band_1_{name}"), *value);
	}
	equalizer
}

/// The gain that a tone measures, after the filters settled.
fn measured_decibels(equalizer: &EffectState, frequency: f64) -> f64 {
	let output = process(equalizer, &sine(frequency, 0.1, 1.0));
	decibels(amplitude_at(&output[24_000..], frequency) / 0.1)
}

#[test]
fn peaking_band_reaches_its_gain_at_its_frequency() {
	for (frequency, gain) in [(50.0, 12.0), (1000.0, -18.0), (15_000.0, 30.0)] {
		let equalizer = one_band(&[
			("type", PEAKING),
			("frequency", frequency),
			("gain", gain),
			("q", 2.0),
		]);

		assert_decibels(
			measured_decibels(&equalizer, f64::from(frequency)),
			f64::from(gain),
			0.02,
		);
	}
}

#[test]
fn shelves_reach_their_gain_on_their_side_and_half_of_it_at_their_frequency() {
	for (shelf, inside, outside) in
		[(LOW_SHELF, 30.0, 18_000.0), (HIGH_SHELF, 20_000.0, 60.0)]
	{
		let equalizer =
			one_band(&[("type", shelf), ("frequency", 1000.0), ("gain", 12.0)]);

		assert_decibels(measured_decibels(&equalizer, inside), 12.0, 0.05);
		assert_decibels(measured_decibels(&equalizer, 1000.0), 6.0, 0.02);
		assert_decibels(measured_decibels(&equalizer, outside), 0.0, 0.05);
	}
}

#[test]
fn pass_filters_follow_the_butterworth_response_of_their_slope() {
	// The bilinear transform maps a frequency to the tangent of its half angle.
	let warped = |frequency: f64| (PI * frequency / SAMPLE_RATE).tan();
	for (filter, slope) in [HIGH_PASS, LOW_PASS]
		.into_iter()
		.flat_map(|filter| (0..4_u8).map(move |slope| (filter, slope)))
	{
		let equalizer = one_band(&[
			("type", filter),
			("frequency", 1000.0),
			("slope", f32::from(slope)),
		]);
		let order = 2 * (i32::from(slope) + 1);
		for frequency in [700.0, 1000.0, 1400.0] {
			let ratio = if filter == HIGH_PASS {
				warped(1000.0) / warped(frequency)
			} else {
				warped(frequency) / warped(1000.0)
			};
			let expected = -10.0 * (1.0 + ratio.powi(2 * order)).log10();

			assert_decibels(measured_decibels(&equalizer, frequency), expected, 0.05);
		}
	}
}

#[test]
fn notch_removes_its_frequency_and_passes_the_rest() {
	let equalizer = one_band(&[("type", NOTCH), ("frequency", 1000.0), ("q", 4.0)]);

	assert!(measured_decibels(&equalizer, 1000.0) < -80.0);
	assert_decibels(measured_decibels(&equalizer, 100.0), 0.0, 0.05);
	assert_decibels(measured_decibels(&equalizer, 10_000.0), 0.0, 0.05);
}

#[test]
fn bandwidth_in_octaves_spans_the_half_power_points() {
	// A band-pass of 1 octave around 1 kHz has its edges at 707 Hz and 1414 Hz. The
	// warping of the frequency moves both edges by under 1%.
	let equalizer = one_band(&[
		("type", BAND_PASS),
		("frequency", 1000.0),
		("bandwidth_unit", 1.0),
		("octaves", 1.0),
	]);

	assert_decibels(measured_decibels(&equalizer, 1000.0), 0.0, 0.02);
	assert_decibels(measured_decibels(&equalizer, 707.107), -3.01, 0.05);
	assert_decibels(measured_decibels(&equalizer, 1414.214), -3.01, 0.05);
}

#[test]
fn changing_the_bandwidth_unit_keeps_the_response() {
	for (frequency, q) in [(60.0, 0.5), (1000.0, 1.414), (12_000.0, 6.0)] {
		let shape = [("type", PEAKING), ("frequency", frequency), ("gain", 12.0)];
		let in_q = one_band(&[&shape[..], &[("q", q)]].concat());
		let octaves = q_to_octaves(q, frequency);
		let in_octaves = one_band(
			&[&shape[..], &[("bandwidth_unit", 1.0), ("octaves", octaves)]].concat(),
		);

		assert!((octaves_to_q(octaves, frequency) - q).abs() < q * 1e-5);
		for probe in [frequency * 0.7, frequency, frequency * 1.3] {
			assert_decibels(
				f64::from(Response::of_effect(in_octaves.values()).decibels_at(probe)),
				f64::from(Response::of_effect(in_q.values()).decibels_at(probe)),
				0.001,
			);
		}
	}
}

#[test]
fn response_of_the_editor_is_the_response_of_the_audio() {
	let equalizer = effect_with(
		EffectKind::ParametricEq,
		&[
			("band_1_gain", 6.0),
			("band_2_gain", -9.0),
			("band_3_gain", 4.0),
			("band_4_gain", -6.0),
			("band_5_is_used", 1.0),
			("band_5_type", HIGH_PASS),
			("band_5_frequency", 80.0),
			("band_5_slope", 2.0),
			("band_6_is_used", 1.0),
			("band_6_is_on", 0.0),
			("band_6_gain", 30.0),
			("output_gain", -3.0),
		],
	);

	for frequency in [60.0, 120.0, 300.0, 1000.0, 2500.0, 8000.0, 16_000.0] {
		assert_decibels(
			f64::from(Response::of_effect(equalizer.values()).decibels_at(frequency)),
			measured_decibels(&equalizer, f64::from(frequency)),
			0.05,
		);
	}
}

#[test]
fn changes_while_audio_runs_never_click() {
	type Change = (&'static str, f32);
	let changes: [&[Change]; 5] = [
		&[("gain", 24.0)],
		&[("frequency", 8000.0)],
		&[("type", HIGH_PASS), ("slope", 3.0)],
		&[("is_on", 0.0)],
		&[("is_used", 0.0)],
	];
	for change in changes {
		let equalizer =
			one_band(&[("type", PEAKING), ("frequency", 200.0), ("gain", -12.0)]);
		let mut effect = equalizer.create_effect();
		effect.prepare(BLOCK_SIZE);
		let mut output = sine(200.0, 0.1, 0.5);
		for (index, block) in output.chunks_mut(BLOCK_SIZE).enumerate() {
			if index == 20 {
				for (name, value) in change {
					set(&equalizer, &format!("band_1_{name}"), *value);
				}
			}
			effect.process(block);
		}

		// The steepest slope of a 200 Hz sine at 24 dB above 0.1 is
		// 0.1 * 15.85 * 2 pi 200 / 48000 = 0.0415 per sample. A hard switch of 12 dB
		// would step by 0.075 at the peaks.
		assert!(largest_step(&output) < 0.045, "{change:?}: {}", largest_step(&output));
	}
}

#[test]
fn bands_at_0_db_pass_every_sample_unchanged() {
	let equalizer = effect_with(EffectKind::ParametricEq, &[]);
	let signal = sine(200.0, 0.5, 0.5);

	assert_eq!(process(&equalizer, &signal), signal);
}

#[test]
fn band_that_leaves_and_returns_to_0_db_never_clicks() {
	let equalizer = one_band(&[("type", PEAKING), ("frequency", 200.0)]);
	let mut effect = equalizer.create_effect();
	effect.prepare(BLOCK_SIZE);
	let mut output = sine(200.0, 0.1, 1.0);
	for (index, block) in output.chunks_mut(BLOCK_SIZE).enumerate() {
		match index {
			20 => set(&equalizer, "band_1_gain", 24.0),
			50 => set(&equalizer, "band_1_gain", 0.0),
			_ => {},
		}
		effect.process(block);
	}

	// The steepest slope of the sine at 24 dB above 0.1 is 0.0415 per sample.
	assert!(largest_step(&output) < 0.045, "{}", largest_step(&output));
	let settled = &output[sample_count(0.9)..];
	assert_decibels(decibels(amplitude_at(settled, 200.0) / 0.1), 0.0, 0.01);
}
