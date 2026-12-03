//! Runs the route on simulated device clocks, and measures its output.

use std::f64::consts::TAU;
use std::ops::Range;
use std::time::Duration;

use mic_processor::engine::{
	BlockSize, ChannelMix, RouteParameters, SampleEncoding, StreamFormat, create_route,
};

/// One simulated device: its format, the frames that it moves per event, and how
/// far its clock runs from the nominal sample rate.
#[derive(Clone, Copy)]
pub struct SimulatedDevice {
	pub format: StreamFormat,
	pub period_frames: usize,
	pub drift_ppm: f64,
}

impl SimulatedDevice {
	pub fn new(
		sample_rate: u32,
		channel_count: usize,
		encoding: SampleEncoding,
	) -> Self {
		Self {
			format: StreamFormat { sample_rate, channel_count, encoding },
			period_frames: sample_rate as usize / 100,
			drift_ppm: 0.0,
		}
	}

	pub fn with_drift_ppm(self, drift_ppm: f64) -> Self {
		Self { drift_ppm, ..self }
	}

	fn event_interval_seconds(&self) -> f64 {
		self.period_frames as f64
			/ (f64::from(self.format.sample_rate) * (1.0 + self.drift_ppm * 1e-6))
	}
}

/// What a simulated run of a route does.
pub struct RouteScenario {
	pub input: SimulatedDevice,
	pub output: SimulatedDevice,
	pub block_size: BlockSize,
	pub channel_mix: ChannelMix,
	pub seconds: f64,
	/// Each capture and render event arrives up to this late.
	pub max_jitter_seconds: f64,
	/// A channel mix that replaces the first one at the given second.
	pub channel_mix_change: Option<(f64, ChannelMix)>,
	/// The seconds in which the input device delivers no packets.
	pub capture_gap: Option<Range<f64>>,
}

impl RouteScenario {
	/// A scenario with the default block size, an equal mix, and the scheduling
	/// jitter of 2 ms that audio threads see under normal system load.
	pub fn new(input: SimulatedDevice, output: SimulatedDevice, seconds: f64) -> Self {
		Self {
			input,
			output,
			block_size: BlockSize::default(),
			channel_mix: ChannelMix::equal(input.format.channel_count),
			seconds,
			max_jitter_seconds: 0.002,
			channel_mix_change: None,
			capture_gap: None,
		}
	}
}

pub struct RouteRun {
	/// The first output channel of every rendered frame.
	pub first_channel: Vec<f32>,
	/// Every output channel of the last rendered device buffer.
	pub last_buffer_channels: Vec<Vec<f32>>,
	pub underrun_count: u64,
	pub overrun_count: u64,
	/// The highest queue latency in the second half of the run.
	pub max_settled_queue_latency: Duration,
}

/// Runs a route on simulated time. The capture and render events arrive at the
/// rates of their device clocks, late by a fixed pseudo-random pattern.
pub fn run_route(
	scenario: &RouteScenario,
	signal: impl Fn(usize, f64) -> f32,
) -> RouteRun {
	let (input, output) = (scenario.input, scenario.output);
	let settle_seconds = scenario.seconds / 2.0;
	let mut route = create_route(&RouteParameters {
		input_format: input.format,
		output_format: output.format,
		capture_period_frames: input.period_frames,
		render_period_frames: output.period_frames,
		block_size: scenario.block_size,
		channel_mix: scenario.channel_mix.clone(),
	})
	.expect("the route parameters are valid");

	let mut jitter = Jitter::default();
	let mut packet = vec![0; input.period_frames * input.format.bytes_per_frame()];
	let mut device_buffer =
		vec![0; output.period_frames * output.format.bytes_per_frame()];
	let (mut capture_events, mut render_events) = (0u32, 0u32);
	let mut next_capture = jitter.next_delay(scenario.max_jitter_seconds);
	let mut next_render = jitter.next_delay(scenario.max_jitter_seconds);
	let mut pending_mix_change = scenario.channel_mix_change.as_ref();
	let mut first_channel = Vec::new();
	let mut last_buffer_channels = Vec::new();
	let mut max_settled_queue_latency = Duration::ZERO;

	while next_capture.min(next_render) < scenario.seconds {
		if let Some((change_seconds, mix)) = pending_mix_change
			&& next_capture.min(next_render) >= *change_seconds
		{
			route.controls.set_channel_mix(mix).expect("the mix fits the input");
			pending_mix_change = None;
		}
		if next_capture <= next_render {
			if !scenario
				.capture_gap
				.as_ref()
				.is_some_and(|gap| gap.contains(&next_capture))
			{
				let first_frame = capture_events as usize * input.period_frames;
				fill_packet(&mut packet, input.format, first_frame, &signal);
				route.capture.process(&packet);
			}
			capture_events += 1;
			next_capture = f64::from(capture_events) * input.event_interval_seconds()
				+ jitter.next_delay(scenario.max_jitter_seconds);
		} else {
			route.render.render(&mut device_buffer);
			last_buffer_channels =
				read_float_channels(&device_buffer, output.format.channel_count);
			first_channel.extend_from_slice(&last_buffer_channels[0]);
			if next_render > settle_seconds {
				max_settled_queue_latency = max_settled_queue_latency
					.max(route.meters.output().queue_latency());
			}
			render_events += 1;
			next_render = f64::from(render_events) * output.event_interval_seconds()
				+ jitter.next_delay(scenario.max_jitter_seconds);
		}
	}

	RouteRun {
		first_channel,
		last_buffer_channels,
		underrun_count: route.meters.output().underrun_count(),
		overrun_count: route.meters.overrun_count(),
		max_settled_queue_latency,
	}
}

/// Writes frames with the byte layout of each encoding, without the encoder of
/// the app, so that the test does not check the encoder against itself.
#[expect(
	clippy::cast_possible_truncation,
	reason = "Test signals stay within full scale, so the rounded value fits in i16."
)]
fn fill_packet(
	packet: &mut [u8],
	format: StreamFormat,
	first_frame: usize,
	signal: &impl Fn(usize, f64) -> f32,
) {
	let sample_bytes = format.encoding.bytes_per_sample();
	for (frame_offset, frame) in
		packet.chunks_exact_mut(format.bytes_per_frame()).enumerate()
	{
		let time = (first_frame + frame_offset) as f64 / f64::from(format.sample_rate);
		for (channel, destination) in frame.chunks_exact_mut(sample_bytes).enumerate() {
			let sample = signal(channel, time);
			match format.encoding {
				SampleEncoding::Float32 => {
					destination.copy_from_slice(&sample.to_le_bytes());
				},
				SampleEncoding::Int16 => {
					let integer = (f64::from(sample) * 32_767.0).round() as i16;
					destination.copy_from_slice(&integer.to_le_bytes());
				},
				SampleEncoding::Int24 | SampleEncoding::Int32 => {
					unimplemented!("the route tests use Float32 and Int16 input")
				},
			}
		}
	}
}

fn read_float_channels(device_buffer: &[u8], channel_count: usize) -> Vec<Vec<f32>> {
	let mut channels = vec![Vec::new(); channel_count];
	for frame in device_buffer.chunks_exact(4 * channel_count) {
		for (channel, sample) in frame.as_chunks::<4>().0.iter().enumerate() {
			channels[channel]
				.push(f32::from_le_bytes([sample[0], sample[1], sample[2], sample[3]]));
		}
	}
	channels
}

/// A fixed sequence of delays. A seeded generator keeps every run identical.
struct Jitter(u64);

impl Default for Jitter {
	fn default() -> Self {
		Self(0x5EED)
	}
}

impl Jitter {
	fn next_delay(&mut self, max_seconds: f64) -> f64 {
		self.0 = self
			.0
			.wrapping_mul(6_364_136_223_846_793_005)
			.wrapping_add(1_442_695_040_888_963_407);
		(self.0 >> 11) as f64 / (1u64 << 53) as f64 * max_seconds
	}
}

#[expect(
	clippy::cast_possible_truncation,
	reason = "The phase needs f64 precision over a long run, and the sample fits in f32."
)]
pub fn sine(frequency: f64, amplitude: f64, time: f64) -> f32 {
	(amplitude * (TAU * frequency * time).sin()) as f32
}

/// The amplitude of one frequency in `samples`, from the Goertzel algorithm over
/// a Hann window. The window keeps other tones from leaking into the result.
pub fn amplitude_at(samples: &[f32], frequency: f64, sample_rate: f64) -> f64 {
	let coefficient = 2.0 * (TAU * frequency / sample_rate).cos();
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
	4.0 * power.sqrt() / window_length
}

/// The frequency of a tone, from the rising zero crossings in `samples`.
pub fn tone_frequency(samples: &[f32], sample_rate: f64) -> f64 {
	let crossings: Vec<usize> = samples
		.windows(2)
		.enumerate()
		.filter(|(_, pair)| pair[0] < 0.0 && pair[1] >= 0.0)
		.map(|(index, _)| index)
		.collect();
	let cycles = crossings.len() - 1;
	cycles as f64 * sample_rate / (crossings[cycles] - crossings[0]) as f64
}

pub fn decibels(ratio: f64) -> f64 {
	20.0 * ratio.log10()
}
