//! Monitoring, the waveforms, and the spectra of a route.

use mic_processor::engine::{
	BlockSize, ChannelMix, MonitorVolume, Route, RouteParameters, SampleEncoding,
	SampleRange, StreamFormat, bin_frequency, create_route,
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

/// Runs a route for 3 seconds, with a monitor at `volume` from 1 second to 2
/// seconds.
fn run_with_monitor(volume: Option<MonitorVolume>) -> (Vec<f32>, Vec<f32>) {
	let mut route = mono_route();
	let mut monitor = None;
	let (mut output, mut monitored) = (Vec::new(), Vec::new());
	let mut buffer = vec![0; PERIOD_BYTES];
	for period in 0..300 {
		if period == 100
			&& let Some(volume) = volume
		{
			route.controls.set_monitor_volume(volume);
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
	let (_, monitored) = run_with_monitor(Some(MonitorVolume::default()));

	let last_half = &monitored[24_000..];
	let measured_hz = tone_frequency(last_half, 48_000.0);
	assert!((measured_hz - 1000.0).abs() < 2.0, "tone at {measured_hz} Hz");
	let amplitude = amplitude_at(last_half, measured_hz, 48_000.0);
	assert!((amplitude - 0.5).abs() < 0.01, "amplitude {amplitude}");
}

#[test]
fn starting_and_stopping_the_monitor_never_changes_the_output() {
	let (with_monitor, _) = run_with_monitor(Some(MonitorVolume::nearest(-20.0)));
	let (without_monitor, _) = run_with_monitor(None);

	assert_eq!(with_monitor, without_monitor);
}

#[test]
fn monitor_volume_changes_only_the_monitor() {
	let (_, monitored) = run_with_monitor(Some(MonitorVolume::nearest(-20.0)));

	// -20 dB is a tenth of the amplitude of 0.5.
	let last_half = &monitored[24_000..];
	let amplitude =
		amplitude_at(last_half, tone_frequency(last_half, 48_000.0), 48_000.0);
	assert!((amplitude - 0.05).abs() < 0.001, "amplitude {amplitude}");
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
fn waveform_span_holds_the_extremes_of_2_ms() {
	let mut route = mono_route();
	// A single sample stands out in each half of the first 2 ms of a 10 ms packet.
	let mut packet = vec![0; PERIOD_BYTES];
	packet[40..44].copy_from_slice(&0.75_f32.to_le_bytes());
	packet[300..304].copy_from_slice(&(-0.25_f32).to_le_bytes());

	route.capture.process(&packet);

	let expected = SampleRange { minimum: -0.25, maximum: 0.75 };
	let span = route.controls.take_waveform_span().expect("2 ms passed");
	assert_eq!(span.mixed_input, expected);
	assert_eq!(span.processed_output, expected);
	for _ in 1..5 {
		let silent_span = route.controls.take_waveform_span().expect("10 ms passed");
		assert_eq!(silent_span.mixed_input, SampleRange::default());
	}
	assert!(route.controls.take_waveform_span().is_none());
}

/// A sine at the middle of a bin of 11.72 Hz.
fn bin_tone_packet(period: usize) -> Vec<u8> {
	(0..PERIOD_FRAMES)
		.flat_map(|frame| {
			let time = (period * PERIOD_FRAMES + frame) as f64 / 48_000.0;
			sine(SPECTRUM_TONE_HZ, 0.5, time).to_le_bytes()
		})
		.collect()
}

const SPECTRUM_TONE_HZ: f64 = 86.0 * 48_000.0 / 4096.0;

#[test]
fn spectrum_reads_a_tone_at_its_level_and_frequency() {
	let mut route = mono_route();
	route.controls.spectra_mut().set_enabled(true);
	for period in 0..10 {
		route.capture.process(&bin_tone_packet(period));
	}

	let spectrum = route.controls.spectra_mut().take_spectrum().expect("85 ms passed");

	// A sine of amplitude 0.5 is 6.02 dB below full scale.
	assert!(
		(spectrum.mixed_input[86] + 6.02).abs() < 0.05,
		"{}",
		spectrum.mixed_input[86]
	);
	assert!(spectrum.mixed_input[300] < -80.0, "{}", spectrum.mixed_input[300]);
	assert!((f64::from(bin_frequency(86.0)) - SPECTRUM_TONE_HZ).abs() < 1e-3);
	// The chain has no effects, so the output is the input.
	assert_eq!(spectrum.processed_output, spectrum.mixed_input);
}

#[test]
fn spectrum_copies_nothing_while_it_is_off() {
	let mut route = mono_route();
	for period in 0..10 {
		route.capture.process(&bin_tone_packet(period));
	}

	route.controls.spectra_mut().set_enabled(true);

	assert!(route.controls.spectra_mut().take_spectrum().is_none());
}

/// One period of a 997 Hz sine of amplitude 0.1, where K-weighting has a gain
/// of 0 dB, so that its loudness is its mean square: -20 dB - 3.01 dB.
fn calibration_tone_packet(period: usize) -> Vec<u8> {
	(0..PERIOD_FRAMES)
		.flat_map(|frame| {
			let time = (period * PERIOD_FRAMES + frame) as f64 / 48_000.0;
			sine(997.0, 0.1, time).to_le_bytes()
		})
		.collect()
}

#[test]
fn loudness_reads_a_calibration_tone_over_its_windows() {
	let mut route = mono_route();
	assert_eq!(route.meters.loudness(), None);

	// 1 second of tone fills the momentary window of 400 ms and a third of the
	// short-term window of 3 seconds.
	for period in 0..100 {
		route.capture.process(&calibration_tone_packet(period));
	}

	let loudness = route.meters.loudness().expect("100 ms passed");
	let tone_loudness = -23.01;
	assert!((loudness.momentary - tone_loudness).abs() < 0.05, "{loudness:?}");
	let third = 10.0 * (1.0_f32 / 3.0).log10();
	assert!(
		(loudness.short_term - (tone_loudness + third)).abs() < 0.05,
		"{loudness:?}"
	);
}
