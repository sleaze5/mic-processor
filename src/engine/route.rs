use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use rtrb::{Consumer, Producer, PushError, RingBuffer};
use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{
	Adjustable, Async, FixedAsync, Resampler, ResamplerConstructionError,
	SincInterpolationParameters, WindowFunction,
};

use super::chain::{ChainController, ChainProcessor, create_chain};
use super::channel_mix::{ChannelMixer, SharedChannelMix};
use super::drift::DriftController;
use super::load::ProcessingLoad;
use super::loudness::{Loudness, LoudnessMeter, PublishedLoudness};
use super::spectrum::{Spectra, SpectrumFeed, create_spectra};
use super::waveform::{WaveformProducer, WaveformSpan, Waveforms, create_waveforms};
use super::{BlockSize, ChannelMix, MonitorVolume, PROCESSING_SAMPLE_RATE, StreamFormat};

/// One second of processed audio, plus room for the largest block.
const QUEUE_CAPACITY_FRAMES: usize =
	PROCESSING_SAMPLE_RATE as usize + BlockSize::LARGEST.sample_count();
/// `rubato` calls the samples that it resamples at once a chunk. The resamplers
/// work in chunks of 64 frames, about 1.3 ms, to add little latency.
const RESAMPLER_CHUNK_FRAMES: usize = 64;
/// A sinc of 128 taps delays the signal by 64 input frames.
const RESAMPLER_SINC_LENGTH: usize = 128;
pub(crate) const RESAMPLER_DELAY_FRAMES: usize = RESAMPLER_SINC_LENGTH / 2;
/// The output resampler can follow clocks that drift apart by up to 1%.
const MAX_RELATIVE_RATIO: f64 = 1.01;
/// Captured packets are mixed in pieces of this many frames, so that buffers
/// stay small and allocated once.
const MIX_PIECE_FRAMES: usize = 256;
/// The queue holds this much audio beyond the block and device periods, to
/// absorb scheduling jitter of the audio threads.
const QUEUE_MARGIN_FRAMES: usize = 96;
/// How many monitor queues can be on their way to or from the capture thread.
const MONITOR_HANDOVER_CAPACITY: usize = 4;

/// Everything that the processing of one route depends on.
#[derive(Clone, Debug)]
pub struct RouteParameters {
	pub input_format: StreamFormat,
	pub output_format: StreamFormat,
	/// The typical number of frames in one captured packet.
	pub capture_period_frames: usize,
	/// The typical number of frames that the output device takes at once.
	pub render_period_frames: usize,
	pub block_size: BlockSize,
	pub channel_mix: ChannelMix,
}

/// The two halves of one route, the meters that they share, and the controls
/// that change the route while it runs. The capture thread owns `capture`, the
/// render thread owns `render`, and the UI thread owns `controls`.
pub struct Route {
	pub capture: CaptureProcessor,
	pub render: RenderProcessor,
	pub meters: Arc<RouteMeters>,
	pub controls: RouteControls,
}

/// Changes the running route from the UI thread without a restart.
pub struct RouteControls {
	channel_mix: Arc<SharedChannelMix>,
	chain: ChainController,
	waveforms: Waveforms,
	spectra: Spectra,
	buffered_frames: usize,
	monitor_queues: Producer<Producer<f32>>,
	retired_monitor_queues: Consumer<Producer<f32>>,
	/// The bits of the `f32` gain of monitoring, which every monitor output reads.
	monitor_gain_bits: Arc<AtomicU32>,
	processing_load: Arc<ProcessingLoad>,
}

impl RouteControls {
	/// Changes the volume of the current and every later monitor output. The
	/// change ramps over one device period.
	pub fn set_monitor_volume(&self, volume: MonitorVolume) {
		self.monitor_gain_bits.store(volume.gain().to_bits(), Relaxed);
	}

	pub fn set_channel_mix(&self, mix: &ChannelMix) -> Result<(), RouteError> {
		if mix.channel_count() != self.channel_mix.channel_count() {
			return Err(RouteError::ChannelMixMismatch);
		}
		self.channel_mix.store(mix);
		Ok(())
	}

	/// Takes the next span of the waveforms, or `None` when no new span exists.
	pub fn take_waveform_span(&mut self) -> Option<WaveformSpan> {
		self.waveforms.take_span()
	}

	/// The spectra of both signal taps. They cost the capture thread nothing
	/// while they are off.
	pub fn spectra_mut(&mut self) -> &mut Spectra {
		&mut self.spectra
	}

	/// Adds an output that renders the processed signal to a monitor device until
	/// the returned processor is dropped. It never changes the primary output.
	pub fn create_monitor(
		&mut self,
		format: StreamFormat,
		render_period_frames: usize,
	) -> Result<RenderProcessor, RouteError> {
		// The capture thread returned these queues, so that their memory is released
		// here.
		while self.retired_monitor_queues.pop().is_ok() {}
		let (producer, consumer) = RingBuffer::new(QUEUE_CAPACITY_FRAMES);
		let processor = RenderProcessor::new(
			format,
			render_period_frames,
			self.buffered_frames,
			consumer,
			Arc::default(),
			Arc::clone(&self.processing_load),
			Some(Arc::clone(&self.monitor_gain_bits)),
		)?;
		self.monitor_queues
			.push(producer)
			.map_err(|_| RouteError::MonitorUnavailable)?;
		Ok(processor)
	}

	pub fn chain(&self) -> &ChainController {
		&self.chain
	}

	pub fn chain_mut(&mut self) -> &mut ChainController {
		&mut self.chain
	}
}

/// Creates the processing of one route: captured device frames go in, and
/// device frames for the output come out.
pub fn create_route(parameters: &RouteParameters) -> Result<Route, RouteError> {
	let input_rate = parameters.input_format.sample_rate;
	if input_rate == 0 {
		return Err(RouteError::UnsupportedSampleRate);
	}
	if parameters.channel_mix.channel_count() != parameters.input_format.channel_count {
		return Err(RouteError::ChannelMixMismatch);
	}

	let meters = Arc::new(RouteMeters::default());
	let (producer, consumer) = RingBuffer::new(QUEUE_CAPACITY_FRAMES);
	let (monitor_queues, arriving_monitor_queues) =
		RingBuffer::new(MONITOR_HANDOVER_CAPACITY);
	let (retired_queues, retired_monitor_queues) =
		RingBuffer::new(MONITOR_HANDOVER_CAPACITY);
	let (mixed_waveform, processed_waveform, waveforms) = create_waveforms();
	let (spectrum_feed, spectra) = create_spectra();
	let channel_mix = Arc::new(SharedChannelMix::new(&parameters.channel_mix));
	let (chain_controller, chain_processor) =
		create_chain(parameters.block_size.sample_count());
	let input_resampler = if input_rate == PROCESSING_SAMPLE_RATE {
		None
	} else {
		let ratio = f64::from(PROCESSING_SAMPLE_RATE) / f64::from(input_rate);
		Some(InputResampler::new(create_resampler(ratio, FixedAsync::Input)?))
	};
	let capture = CaptureProcessor {
		format: parameters.input_format,
		mixer: ChannelMixer::new(Arc::clone(&channel_mix), input_rate),
		mixed: Vec::with_capacity(MIX_PIECE_FRAMES),
		input_resampler,
		blocks: BlockQueue {
			block: Vec::with_capacity(parameters.block_size.sample_count()),
			block_size: parameters.block_size.sample_count(),
			chain: chain_processor,
			queue: producer,
			monitor: MonitorFeed {
				arriving_queues: arriving_monitor_queues,
				queue: None,
				retired_queues,
			},
			mixed_waveform,
			processed_waveform,
			spectrum_feed,
			loudness: LoudnessMeter::new(),
			meters: Arc::clone(&meters),
		},
	};

	let buffered_frames = parameters.block_size.sample_count()
		+ to_processing_frames(parameters.capture_period_frames, input_rate) / 2;
	let render = RenderProcessor::new(
		parameters.output_format,
		parameters.render_period_frames,
		buffered_frames,
		consumer,
		Arc::clone(&meters.output),
		Arc::clone(&meters.processing_load),
		None,
	)?;
	let controls = RouteControls {
		channel_mix,
		chain: chain_controller,
		waveforms,
		spectra,
		buffered_frames,
		monitor_queues,
		retired_monitor_queues,
		monitor_gain_bits: Arc::new(AtomicU32::new(1.0_f32.to_bits())),
		processing_load: Arc::clone(&meters.processing_load),
	};
	Ok(Route { capture, render, meters, controls })
}

/// Mixes, resamples, and processes captured audio, and queues it for the render
/// thread.
pub struct CaptureProcessor {
	format: StreamFormat,
	mixer: ChannelMixer,
	mixed: Vec<f32>,
	input_resampler: Option<InputResampler>,
	blocks: BlockQueue,
}

impl CaptureProcessor {
	/// Processes one captured packet of whole frames in the input format.
	pub fn process(&mut self, packet: &[u8]) {
		let start = Instant::now();
		self.mix_and_process(packet);
		let frame_count = packet.len() / self.format.bytes_per_frame();
		self.blocks.meters.processing_load.record(
			start.elapsed(),
			frames_duration(frame_count, self.format.sample_rate),
		);
	}

	fn mix_and_process(&mut self, packet: &[u8]) {
		let frame_bytes = self.format.bytes_per_frame();
		let sample_bytes = self.format.encoding.bytes_per_sample();
		self.mixer.follow_changes();
		for piece in packet.chunks(MIX_PIECE_FRAMES * frame_bytes) {
			self.mixed.clear();
			for frame in piece.chunks_exact(frame_bytes) {
				let mut mixed_sample = 0.0;
				let gains = self.mixer.next_gains();
				for (sample_source, gain) in frame.chunks_exact(sample_bytes).zip(gains)
				{
					mixed_sample += self.format.encoding.decode(sample_source) * gain;
				}
				self.mixed.push(mixed_sample);
			}
			match &mut self.input_resampler {
				Some(resampler) => resampler.process(&self.mixed, &mut self.blocks),
				None => self.blocks.push(&self.mixed),
			}
		}
	}
}

/// Converts mixed audio at the input sample rate to the processing sample rate.
struct InputResampler {
	resampler: Async<f32>,
	chunk: Vec<f32>,
	resampled: Vec<f32>,
}

impl InputResampler {
	fn new(resampler: Async<f32>) -> Self {
		Self {
			chunk: Vec::with_capacity(RESAMPLER_CHUNK_FRAMES),
			resampled: vec![0.0; resampler.output_frames_max()],
			resampler,
		}
	}

	fn process(&mut self, mut mixed: &[f32], blocks: &mut BlockQueue) {
		while !mixed.is_empty() {
			let taken = mixed.len().min(RESAMPLER_CHUNK_FRAMES - self.chunk.len());
			self.chunk.extend_from_slice(&mixed[..taken]);
			mixed = &mixed[taken..];
			if self.chunk.len() < RESAMPLER_CHUNK_FRAMES {
				return;
			}
			let resampled_length =
				resample(&mut self.resampler, &self.chunk, &mut self.resampled);
			blocks.push(&self.resampled[..resampled_length]);
			self.chunk.clear();
		}
	}
}

/// Collects audio at the processing sample rate into blocks, and queues each
/// complete block.
struct BlockQueue {
	block: Vec<f32>,
	block_size: usize,
	chain: ChainProcessor,
	queue: Producer<f32>,
	monitor: MonitorFeed,
	mixed_waveform: WaveformProducer,
	processed_waveform: WaveformProducer,
	spectrum_feed: SpectrumFeed,
	loudness: LoudnessMeter,
	meters: Arc<RouteMeters>,
}

impl BlockQueue {
	fn push(&mut self, mut samples: &[f32]) {
		while !samples.is_empty() {
			let taken = samples.len().min(self.block_size - self.block.len());
			self.block.extend_from_slice(&samples[..taken]);
			samples = &samples[taken..];
			if self.block.len() == self.block_size {
				self.finish_block();
			}
		}
	}

	fn finish_block(&mut self) {
		self.meters.mixed_input.record(Measurement::of(&self.block));
		self.mixed_waveform.record(&self.block);
		self.spectrum_feed.record_mixed_input(&self.block);
		self.chain.process(&mut self.block);
		self.meters.processed_output.record(Measurement::of(&self.block));
		self.processed_waveform.record(&self.block);
		self.spectrum_feed.record_processed_output(&self.block);
		self.loudness.record(&self.block, &self.meters.loudness);
		self.monitor.push(&self.block);
		match self.queue.write_chunk_uninit(self.block.len()) {
			Ok(chunk) => {
				chunk.fill_from_iter(self.block.iter().copied());
			},
			Err(_) => {
				self.meters.overrun_count.fetch_add(1, Relaxed);
			},
		}
		self.block.clear();
	}
}

/// Queues processed audio for the monitor device while one exists.
struct MonitorFeed {
	arriving_queues: Consumer<Producer<f32>>,
	queue: Option<Producer<f32>>,
	retired_queues: Producer<Producer<f32>>,
}

impl MonitorFeed {
	fn push(&mut self, block: &[f32]) {
		if let Some(queue) = self.queue.take_if(|queue| queue.is_abandoned())
			// The UI thread releases the memory of the queue.
			&& let Err(PushError::Full(queue)) = self.retired_queues.push(queue)
		{
			self.queue = Some(queue);
			return;
		}
		if self.queue.is_none() {
			self.queue = self.arriving_queues.pop().ok();
		}
		// A monitor device that fell behind loses this block. The primary output
		// keeps its own queue.
		if let Some(queue) = &mut self.queue
			&& let Ok(chunk) = queue.write_chunk_uninit(block.len())
		{
			chunk.fill_from_iter(block.iter().copied());
		}
	}
}

/// Takes queued audio at the speed of the output clock, and converts it to the
/// output format.
pub struct RenderProcessor {
	format: StreamFormat,
	queue: Consumer<f32>,
	resampler: Async<f32>,
	resampler_input: Vec<f32>,
	resampled: Vec<f32>,
	resampled_position: usize,
	resampled_length: usize,
	nominal_ratio: f64,
	drift: DriftController,
	/// The queue fill at which rendering starts, after the start of the route
	/// and after each underrun.
	prime_frames: usize,
	is_primed: bool,
	meters: Arc<OutputMeters>,
	processing_load: Arc<ProcessingLoad>,
	/// The bits of the target gain of a monitor output. The output device has no
	/// gain.
	target_gain_bits: Option<Arc<AtomicU32>>,
	gain: f32,
}

impl RenderProcessor {
	/// `buffered_frames` is the audio that the capture side delivers at once, on
	/// average.
	fn new(
		format: StreamFormat,
		render_period_frames: usize,
		buffered_frames: usize,
		queue: Consumer<f32>,
		meters: Arc<OutputMeters>,
		processing_load: Arc<ProcessingLoad>,
		target_gain_bits: Option<Arc<AtomicU32>>,
	) -> Result<Self, RouteError> {
		if format.sample_rate == 0 {
			return Err(RouteError::UnsupportedSampleRate);
		}
		let period_frames =
			to_processing_frames(render_period_frames, format.sample_rate);
		let target_frames = buffered_frames + period_frames / 2 + QUEUE_MARGIN_FRAMES;
		let nominal_ratio =
			f64::from(format.sample_rate) / f64::from(PROCESSING_SAMPLE_RATE);
		let resampler = create_resampler(nominal_ratio, FixedAsync::Output)?;
		Ok(Self {
			format,
			queue,
			resampler_input: vec![0.0; resampler.input_frames_max()],
			resampled: vec![0.0; resampler.output_frames_max()],
			resampled_position: 0,
			resampled_length: 0,
			resampler,
			nominal_ratio,
			drift: DriftController::new(target_frames),
			prime_frames: target_frames + period_frames,
			is_primed: false,
			gain: target_gain_bits
				.as_ref()
				.map_or(1.0, |bits| f32::from_bits(bits.load(Relaxed))),
			meters,
			processing_load,
			target_gain_bits,
		})
	}

	pub fn meters(&self) -> Arc<OutputMeters> {
		Arc::clone(&self.meters)
	}

	/// Fills `device_buffer` with whole frames in the output format. Writes
	/// silence until the queue holds enough audio.
	pub fn render(&mut self, device_buffer: &mut [u8]) {
		let start = Instant::now();
		self.fill(device_buffer);
		let frame_count = device_buffer.len() / self.format.bytes_per_frame();
		self.processing_load.record(
			start.elapsed(),
			frames_duration(frame_count, self.format.sample_rate),
		);
	}

	fn fill(&mut self, device_buffer: &mut [u8]) {
		if !self.is_primed && self.queue.slots() >= self.prime_frames {
			self.is_primed = true;
			self.drift.restart_average();
		}
		let frame_bytes = self.format.bytes_per_frame();
		let sample_bytes = self.format.encoding.bytes_per_sample();
		let frame_count = device_buffer.len() / frame_bytes;
		let target_gain = self
			.target_gain_bits
			.as_ref()
			.map_or(1.0, |bits| f32::from_bits(bits.load(Relaxed)));
		#[expect(clippy::cast_precision_loss, reason = "A period is a small integer.")]
		let gain_step = (target_gain - self.gain) / frame_count.max(1) as f32;
		for frame in device_buffer.chunks_exact_mut(frame_bytes) {
			let sample = if self.is_primed { self.next_sample() } else { 0.0 };
			self.gain += gain_step;
			let sample = sample * self.gain;
			for channel in frame.chunks_exact_mut(sample_bytes) {
				self.format.encoding.encode(sample, channel);
			}
		}

		// The ramp ends exactly at the target.
		self.gain = target_gain;
		let queued_frames = self.queue.slots();
		self.meters.queued_frames.store(saturating_u32(queued_frames), Relaxed);
		if self.is_primed {
			let elapsed_seconds =
				frame_count as f64 / f64::from(self.format.sample_rate);
			let speed = self.drift.update(queued_frames, elapsed_seconds);
			self.meters
				.drift_correction_ppm
				.store(((speed - 1.0) * 1e6).to_bits(), Relaxed);
			// The ratio stays within the range that the resampler was built for.
			let _ = self.resampler.set_resample_ratio(self.nominal_ratio / speed, true);
		}
	}

	fn next_sample(&mut self) -> f32 {
		if self.resampled_position == self.resampled_length
			&& !self.resample_next_chunk()
		{
			self.meters.underrun_count.fetch_add(1, Relaxed);
			self.is_primed = false;
			self.resampler.reset();
			return 0.0;
		}
		let sample = self.resampled[self.resampled_position];
		self.resampled_position += 1;
		sample
	}

	fn resample_next_chunk(&mut self) -> bool {
		let needed = self.resampler.input_frames_next();
		let Ok(chunk) = self.queue.read_chunk(needed) else {
			return false;
		};
		let (first, second) = chunk.as_slices();
		self.resampler_input[..first.len()].copy_from_slice(first);
		self.resampler_input[first.len()..needed].copy_from_slice(second);
		chunk.commit_all();
		self.resampled_length = resample(
			&mut self.resampler,
			&self.resampler_input[..needed],
			&mut self.resampled,
		);
		self.resampled_position = 0;
		self.resampled_length > 0
	}
}

/// Values that the audio threads publish for the UI.
#[derive(Default)]
pub struct RouteMeters {
	mixed_input: LevelMeter,
	processed_output: LevelMeter,
	output: Arc<OutputMeters>,
	overrun_count: AtomicU64,
	processing_load: Arc<ProcessingLoad>,
	loudness: PublishedLoudness,
}

/// Values that the render thread of one output publishes for the UI.
#[derive(Default)]
pub struct OutputMeters {
	queued_frames: AtomicU32,
	/// The bits of the `f64` speed correction of the output, in parts per million.
	drift_correction_ppm: AtomicU64,
	underrun_count: AtomicU64,
}

/// The level of one signal tap since the UI took it last, as linear values
/// where 1 is full scale.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SignalLevel {
	pub peak: f32,
	pub rms: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SignalLevels {
	pub mixed_input: SignalLevel,
	pub processed_output: SignalLevel,
}

impl RouteMeters {
	/// Returns the levels since the last call, and starts new measurements.
	pub fn take_levels(&self) -> SignalLevels {
		SignalLevels {
			mixed_input: self.mixed_input.take(),
			processed_output: self.processed_output.take(),
		}
	}

	/// The newest loudness of the processed output, or `None` before the first
	/// 100 ms of audio.
	pub fn loudness(&self) -> Option<Loudness> {
		self.loudness.read()
	}

	/// The time that the capture thread and every output take to process.
	pub fn processing_load(&self) -> &ProcessingLoad {
		&self.processing_load
	}

	/// The meters of the primary output.
	pub fn output(&self) -> &OutputMeters {
		&self.output
	}

	/// The number of blocks that the capture thread dropped because the queue
	/// was full.
	pub fn overrun_count(&self) -> u64 {
		self.overrun_count.load(Relaxed)
	}
}

impl OutputMeters {
	/// The duration of the processed audio that waits in the queue between the
	/// capture and render threads.
	pub fn queue_latency(&self) -> Duration {
		let queued_frames = self.queued_frames.load(Relaxed);
		Duration::from_secs_f64(
			f64::from(queued_frames) / f64::from(PROCESSING_SAMPLE_RATE),
		)
	}

	/// How much faster than nominal the output takes queued audio, in parts per
	/// million, to follow the clock drift between the devices.
	pub fn drift_correction_ppm(&self) -> f64 {
		f64::from_bits(self.drift_correction_ppm.load(Relaxed))
	}

	/// The number of times that the output needed audio and the queue was empty.
	pub fn underrun_count(&self) -> u64 {
		self.underrun_count.load(Relaxed)
	}
}

/// The peak and the energy of samples that one audio thread measured.
#[derive(Clone, Copy, Default)]
struct Measurement {
	peak: f32,
	square_sum: f32,
	sample_count: u64,
}

impl Measurement {
	fn of(samples: &[f32]) -> Self {
		let mut measurement = Self::default();
		for &sample in samples {
			measurement.add(sample);
		}
		measurement
	}

	fn add(&mut self, sample: f32) {
		self.peak = self.peak.max(sample.abs());
		self.square_sum += sample * sample;
		self.sample_count += 1;
	}
}

/// Collects measurements until the UI takes them. Each `f32` is stored as its
/// bits. The bits of a positive `f32` order like the values, so the peak can
/// use `fetch_max`.
#[derive(Default)]
struct LevelMeter {
	peak: AtomicU32,
	square_sum: AtomicU32,
	sample_count: AtomicU64,
}

impl LevelMeter {
	fn record(&self, measurement: Measurement) {
		if !measurement.peak.is_finite() || !measurement.square_sum.is_finite() {
			return;
		}
		self.peak.fetch_max(measurement.peak.to_bits(), Relaxed);
		self.square_sum.update(Relaxed, Relaxed, |bits| {
			(f32::from_bits(bits) + measurement.square_sum).to_bits()
		});
		self.sample_count.fetch_add(measurement.sample_count, Relaxed);
	}

	fn take(&self) -> SignalLevel {
		let peak = f32::from_bits(self.peak.swap(0, Relaxed));
		let square_sum = f32::from_bits(self.square_sum.swap(0, Relaxed));
		let sample_count = self.sample_count.swap(0, Relaxed);
		let rms = if sample_count == 0 {
			0.0
		} else {
			(square_sum / sample_count as f32).sqrt()
		};
		SignalLevel { peak, rms }
	}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RouteError {
	UnsupportedSampleRate,
	ChannelMixMismatch,
	ResamplerUnavailable,
	MonitorUnavailable,
}

impl fmt::Display for RouteError {
	fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
		formatter.write_str(match self {
			Self::UnsupportedSampleRate => "a device reported a sample rate of 0 Hz",
			Self::ChannelMixMismatch => {
				"the channel mix does not match the channels of the input device"
			},
			Self::ResamplerUnavailable => "could not create a resampler",
			Self::MonitorUnavailable => {
				"the input device delivers no audio for monitoring"
			},
		})
	}
}

impl std::error::Error for RouteError {}

impl From<ResamplerConstructionError> for RouteError {
	fn from(_: ResamplerConstructionError) -> Self {
		Self::ResamplerUnavailable
	}
}

fn create_resampler(ratio: f64, fixed: FixedAsync) -> Result<Async<f32>, RouteError> {
	let parameters = SincInterpolationParameters::new(
		RESAMPLER_SINC_LENGTH,
		WindowFunction::BlackmanHarris2,
	)
	.oversampling_factor(256);
	Ok(Async::new_sinc(
		ratio,
		MAX_RELATIVE_RATIO,
		&parameters,
		RESAMPLER_CHUNK_FRAMES,
		1,
		fixed,
	)?)
}

/// Resamples one mono chunk and returns the number of frames written.
fn resample(resampler: &mut Async<f32>, input: &[f32], output: &mut [f32]) -> usize {
	let output_capacity = output.len();
	let (Ok(input), Ok(mut output)) = (
		InterleavedSlice::new(input, 1, input.len()),
		InterleavedSlice::new_mut(output, 1, output_capacity),
	) else {
		return 0;
	};
	resampler
		.process_into_buffer(&input, &mut output, None)
		.map_or(0, |(_, written_frames)| written_frames)
}

fn to_processing_frames(device_frames: usize, device_rate: u32) -> usize {
	device_frames * PROCESSING_SAMPLE_RATE as usize / device_rate as usize
}

fn saturating_u32(value: usize) -> u32 {
	u32::try_from(value).unwrap_or(u32::MAX)
}

fn frames_duration(frame_count: usize, sample_rate: u32) -> Duration {
	#[expect(
		clippy::cast_precision_loss,
		reason = "A packet has far fewer than 2^52 frames."
	)]
	Duration::from_secs_f64(frame_count as f64 / f64::from(sample_rate))
}
