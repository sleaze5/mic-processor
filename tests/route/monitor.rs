//! Monitoring and the waveforms of a route.

use mic_processor::engine::{
	BlockSize, ChannelMix, Route, RouteParameters, SampleEncoding, SampleRange,
	StreamFormat, create_route,
};

use crate::simulation::{amplitude_at, sine, tone_frequency};

const PERIOD_FRAMES: usize = 480;
const PERIOD_BYTES: usize = PERIOD_FRAMES * 4;
const FORMAT: StreamFormat = StreamFormat {
	sample_rate: 48_000,
	channel_count: 1,
	encoding: SampleEncoding::Float32,
};

fn mono_route() -> Route {
	create_route(&RouteParameters {
		input_format: FORMAT,
		output_format: FORMAT,
		capture_period_frames: PERIOD_FRAMES,
		render_period_frames: PERIOD_FRAMES,
		block_size: BlockSize::default(),
		channel_mix: ChannelMix::equal(1),
	})
	.expect("the route parameters are valid")
}

fn tone_packet(period: usize) -> Vec<u8> {
	(0..PERIOD_FRAMES)
		.flat_map(|frame| {
			let time = (period * PERIOD_FRAMES + frame) as f64 / 48_000.0;
			sine(1000.0, 0.5, time).to_le_bytes()
		})
		.collect()
}

fn samples(buffer: &[u8]) -> Vec<f32> {
	buffer.as_chunks::<4>().0.iter().map(|sample| f32::from_le_bytes(*sample)).collect()
}

/// Runs a route for 3 seconds, with a monitor from 1 second to 2 seconds.
fn run_with_monitor(has_monitor: bool) -> (Vec<f32>, Vec<f32>) {
	let mut route = mono_route();
	let mut monitor = None;
	let (mut output, mut monitored) = (Vec::new(), Vec::new());
	let mut buffer = vec![0; PERIOD_BYTES];
	for period in 0..300 {
		if period == 100 && has_monitor {
			monitor = Some(
				route
					.controls
					.create_monitor(FORMAT, PERIOD_FRAMES)
					.expect("the monitor format is valid"),
			);
		}
		if period == 200 {
			monitor = None;
		}
		route.capture.process(&tone_packet(period));
		route.render.render(&mut buffer);
		output.extend(samples(&buffer));
		if let Some(monitor) = &mut monitor {
			monitor.render(&mut buffer);
			monitored.extend(samples(&buffer));
		}
	}
	(output, monitored)
}

#[test]
fn monitor_plays_the_processed_signal() {
	let (_, monitored) = run_with_monitor(true);

	let last_half = &monitored[24_000..];
	let measured_hz = tone_frequency(last_half, 48_000.0);
	assert!((measured_hz - 1000.0).abs() < 2.0, "tone at {measured_hz} Hz");
	let amplitude = amplitude_at(last_half, measured_hz, 48_000.0);
	assert!((amplitude - 0.5).abs() < 0.01, "amplitude {amplitude}");
}

#[test]
fn starting_and_stopping_the_monitor_never_changes_the_output() {
	let (with_monitor, _) = run_with_monitor(true);
	let (without_monitor, _) = run_with_monitor(false);

	assert_eq!(with_monitor, without_monitor);
}

#[test]
fn monitor_follows_the_drift_of_its_own_clock() {
	let mut route = mono_route();
	let mut monitor = route
		.controls
		.create_monitor(FORMAT, PERIOD_FRAMES)
		.expect("the monitor format is valid");
	let mut buffer = vec![0; PERIOD_BYTES];
	// The monitor clock runs 1000 ppm fast, so it takes 1 more period per 1000.
	let mut monitor_periods = 0_usize;
	for period in 0..6000 {
		route.capture.process(&tone_packet(period));
		while monitor_periods < (period + 1) * 1001 / 1000 {
			monitor.render(&mut buffer);
			monitor_periods += 1;
		}
	}

	assert_eq!(monitor.meters().underrun_count(), 0);
}

#[test]
fn route_restarts_its_monitor_any_number_of_times() {
	let mut route = mono_route();
	for period in 0..50 {
		let monitor = route.controls.create_monitor(FORMAT, PERIOD_FRAMES);
		assert!(monitor.is_ok(), "start {period} failed");
		route.capture.process(&tone_packet(period));
	}
}

#[test]
fn waveform_span_holds_the_extremes_of_10_ms() {
	let mut route = mono_route();
	// A single sample stands out in each half of a 10 ms packet.
	let mut packet = vec![0; PERIOD_BYTES];
	packet[400..404].copy_from_slice(&0.75_f32.to_le_bytes());
	packet[1600..1604].copy_from_slice(&(-0.25_f32).to_le_bytes());

	route.capture.process(&packet);
	route.capture.process(&vec![0; PERIOD_BYTES]);

	let expected = SampleRange { minimum: -0.25, maximum: 0.75 };
	let span = route.controls.take_waveform_span().expect("10 ms passed");
	assert_eq!(span.mixed_input, expected);
	assert_eq!(span.processed_output, expected);
	let silent_span = route.controls.take_waveform_span().expect("20 ms passed");
	assert_eq!(silent_span.mixed_input, SampleRange::default());
	assert!(route.controls.take_waveform_span().is_none());
}
