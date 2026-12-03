//! The processing of one route on simulated device clocks: drift, resampling,
//! channel mixing, and the output format.

mod monitor;
mod simulation;

use std::time::Duration;

use mic_processor::engine::{BlockSize, ChannelMix, PROCESSING_SAMPLE_RATE, SampleEncoding};
use simulation::{
	RouteScenario, SimulatedDevice, amplitude_at, decibels, run_route, sine,
	tone_frequency,
};

const TONE_HZ: f64 = 1000.0;
const TONE_AMPLITUDE: f64 = 0.5;

fn tone(_: usize, time: f64) -> f32 {
	sine(TONE_HZ, TONE_AMPLITUDE, time)
}

/// The analysis reads the last second of a run, after the drift correction settled.
fn last_second(samples: &[f32], sample_rate: u32) -> &[f32] {
	let analyzed_frames =
		usize::try_from(sample_rate).expect("sample rates fit in usize");
	&samples[samples.len() - analyzed_frames..]
}

#[test]
fn clock_drift_never_empties_or_overfills_the_queue() {
	// Without drift correction, 1000 ppm empties the queue within 25 seconds.
	for drift_ppm in [-1000.0, -100.0, 0.0, 100.0, 1000.0] {
		let input = SimulatedDevice::new(48_000, 1, SampleEncoding::Float32)
			.with_drift_ppm(drift_ppm);
		let output = SimulatedDevice::new(48_000, 2, SampleEncoding::Float32);
		let scenario = RouteScenario::new(input, output, 60.0);

		let run = run_route(&scenario, tone);

		assert_eq!(run.underrun_count, 0, "underruns at {drift_ppm} ppm");
		assert_eq!(run.overrun_count, 0, "overruns at {drift_ppm} ppm");
		let latency_limit = Duration::from_secs_f64(
			scenario.block_size.duration_milliseconds() / 1000.0,
		) + Duration::from_millis(25);
		assert!(
			run.max_settled_queue_latency < latency_limit,
			"queue latency {:?} at {drift_ppm} ppm",
			run.max_settled_queue_latency
		);
	}
}

#[test]
fn every_block_size_runs_without_underruns() {
	for block_size in BlockSize::OPTIONS {
		let input = SimulatedDevice::new(48_000, 1, SampleEncoding::Float32)
			.with_drift_ppm(200.0);
		let output = SimulatedDevice::new(48_000, 2, SampleEncoding::Float32);
		let scenario =
			RouteScenario { block_size, ..RouteScenario::new(input, output, 20.0) };

		let run = run_route(&scenario, tone);

		assert_eq!(
			run.underrun_count,
			0,
			"underruns with {} samples",
			block_size.sample_count()
		);
		assert_eq!(
			run.overrun_count,
			0,
			"overruns with {} samples",
			block_size.sample_count()
		);
	}
}

#[test]
fn input_at_44100_hz_keeps_pitch_and_level() {
	let input = SimulatedDevice::new(44_100, 1, SampleEncoding::Int16);
	let output = SimulatedDevice::new(48_000, 2, SampleEncoding::Float32);

	let run = run_route(&RouteScenario::new(input, output, 10.0), tone);

	let analyzed = last_second(&run.first_channel, PROCESSING_SAMPLE_RATE);
	let measured_hz = tone_frequency(analyzed, 48_000.0);
	// The drift correction may change the speed by up to 0.2%.
	assert!(
		(measured_hz - TONE_HZ).abs() < TONE_HZ * 0.002,
		"tone at {measured_hz} Hz"
	);
	let level_error =
		decibels(amplitude_at(analyzed, measured_hz, 48_000.0) / TONE_AMPLITUDE);
	assert!(level_error.abs() < 0.1, "level changed by {level_error} dB");
}

#[test]
fn output_at_44100_hz_keeps_pitch() {
	let input = SimulatedDevice::new(48_000, 1, SampleEncoding::Float32);
	let output = SimulatedDevice::new(44_100, 2, SampleEncoding::Float32);

	let run = run_route(&RouteScenario::new(input, output, 10.0), tone);

	let measured_hz = tone_frequency(last_second(&run.first_channel, 44_100), 44_100.0);
	assert!(
		(measured_hz - TONE_HZ).abs() < TONE_HZ * 0.002,
		"tone at {measured_hz} Hz"
	);
}

#[test]
fn single_channel_mix_removes_the_other_channel() {
	let other_channel_hz = 3000.0;
	let input = SimulatedDevice::new(48_000, 2, SampleEncoding::Float32);
	let output = SimulatedDevice::new(48_000, 2, SampleEncoding::Float32);
	let scenario = RouteScenario {
		channel_mix: ChannelMix::single_channel(0, 2),
		..RouteScenario::new(input, output, 5.0)
	};

	let run = run_route(&scenario, |channel, time| match channel {
		0 => sine(TONE_HZ, TONE_AMPLITUDE, time),
		_ => sine(other_channel_hz, TONE_AMPLITUDE, time),
	});

	let analyzed = last_second(&run.first_channel, PROCESSING_SAMPLE_RATE);
	let kept_level =
		amplitude_at(analyzed, tone_frequency(analyzed, 48_000.0), 48_000.0);
	let removed_level = amplitude_at(analyzed, other_channel_hz, 48_000.0);
	assert!(
		decibels(removed_level / kept_level) < -80.0,
		"the other channel is audible"
	);
}

#[test]
fn channel_mix_change_ramps_without_a_step() {
	let input = SimulatedDevice::new(48_000, 2, SampleEncoding::Float32);
	let output = SimulatedDevice::new(48_000, 1, SampleEncoding::Float32);
	let left_level = 0.5;
	let scenario = RouteScenario {
		channel_mix: ChannelMix::single_channel(0, 2),
		channel_mix_change: Some((2.0, ChannelMix::single_channel(1, 2))),
		..RouteScenario::new(input, output, 4.0)
	};

	let run =
		run_route(&scenario, |channel, _| if channel == 0 { left_level } else { 0.0 });

	// The first second holds the start of the route, which is not smoothed.
	let after_start = &run.first_channel[48_000..];
	let largest_step = after_start
		.windows(2)
		.map(|pair| (pair[1] - pair[0]).abs())
		.fold(0.0, f32::max);
	// A 20 ms ramp moves 0.5 over 960 samples. A step would move it within the
	// 128 taps of the output resampler.
	assert!(largest_step < 0.002, "the mix change stepped by {largest_step}");
	assert!(after_start[0] > 0.49, "the left channel was not mixed in");
	assert!(
		after_start.last().unwrap().abs() < 1e-4,
		"the left channel stayed in the mix"
	);
}

#[test]
fn equal_mix_averages_the_channels() {
	let input = SimulatedDevice::new(48_000, 2, SampleEncoding::Float32);
	let output = SimulatedDevice::new(48_000, 1, SampleEncoding::Float32);

	let run = run_route(&RouteScenario::new(input, output, 5.0), |channel, time| {
		let channel_amplitude =
			if channel == 0 { TONE_AMPLITUDE } else { -TONE_AMPLITUDE / 2.0 };
		sine(TONE_HZ, channel_amplitude, time)
	});

	let analyzed = last_second(&run.first_channel, PROCESSING_SAMPLE_RATE);
	let level = amplitude_at(analyzed, tone_frequency(analyzed, 48_000.0), 48_000.0);
	// The average of A and -A/2 is A/4. The resampler and the drift correction
	// keep the level of a tone within 0.1 dB.
	let level_error = decibels(level / (TONE_AMPLITUDE / 4.0));
	assert!(level_error.abs() < 0.1, "level changed by {level_error} dB");
}

#[test]
fn queue_recovers_after_the_input_stops_delivering() {
	let input = SimulatedDevice::new(48_000, 1, SampleEncoding::Float32);
	let output = SimulatedDevice::new(48_000, 2, SampleEncoding::Float32);
	let scenario = RouteScenario {
		capture_gap: Some(2.0..2.2),
		..RouteScenario::new(input, output, 5.0)
	};

	let run = run_route(&scenario, tone);

	assert_eq!(run.underrun_count, 1);
	let analyzed = last_second(&run.first_channel, PROCESSING_SAMPLE_RATE);
	let measured_hz = tone_frequency(analyzed, 48_000.0);
	assert!(
		(measured_hz - TONE_HZ).abs() < TONE_HZ * 0.002,
		"tone at {measured_hz} Hz"
	);
	let level_error =
		decibels(amplitude_at(analyzed, measured_hz, 48_000.0) / TONE_AMPLITUDE);
	assert!(level_error.abs() < 0.1, "level changed by {level_error} dB");
}

#[test]
fn mono_signal_reaches_every_output_channel() {
	let input = SimulatedDevice::new(48_000, 1, SampleEncoding::Float32);
	let output = SimulatedDevice::new(48_000, 6, SampleEncoding::Float32);

	let run = run_route(&RouteScenario::new(input, output, 2.0), tone);

	let first_channel = &run.last_buffer_channels[0];
	assert!(first_channel.iter().any(|sample| *sample != 0.0), "the output is silent");
	for channel in &run.last_buffer_channels[1..] {
		assert_eq!(channel, first_channel);
	}
}
