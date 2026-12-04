use std::arch::asm;
use std::fmt;
use std::panic::{self, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use wasapi::{
	AudioClient, AudioClientProperties, Device, DeviceEnumerator, Direction, Handle,
	SampleType, ShareMode, StreamMode, StreamOption, WasapiError, WaveFormat,
};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Media::Audio::{
	AUDCLNT_E_DEVICE_IN_USE, AUDCLNT_E_DEVICE_INVALIDATED,
	AUDCLNT_E_EXCLUSIVE_MODE_NOT_ALLOWED,
};
use windows::Win32::Storage::EnhancedStorage::PKEY_Devices_AudioDevice_RawProcessingSupported;
use windows::Win32::System::Com::STGM_READ;
use windows::Win32::System::Threading::{
	AvRevertMmThreadCharacteristics, AvSetMmThreadCharacteristicsW,
};
use windows::core::w;

use super::{
	BlockSize, CaptureMode, CaptureProcessor, ChannelMix, RenderProcessor,
	RouteControls, RouteError, RouteMeters, RouteParameters, SampleEncoding,
	StreamFormat, create_route,
};
use super::PROCESSING_SAMPLE_RATE;
use super::route::RESAMPLER_DELAY_FRAMES;
use crate::dsp::warm_up_audio_thread;
use crate::endpoints::EndpointId;

// A device can stop sending events, so the thread wakes to check for a stop.
const EVENT_TIMEOUT_MILLISECONDS: u32 = 100;
const HUNDRED_NANOSECONDS_PER_SECOND: i64 = 10_000_000;

#[derive(Clone, Debug, PartialEq)]
pub struct EngineRoute {
	pub input: EndpointId,
	pub capture_mode: CaptureMode,
	pub output: EndpointId,
	pub block_size: BlockSize,
	pub channel_mix: Option<ChannelMix>,
	pub is_output_muted: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RouteDetails {
	pub active_capture_mode: CaptureMode,
	pub input_format: StreamFormat,
	pub output_format: StreamFormat,
	pub capture_period_frames: usize,
	pub render_period_frames: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LatencyParts {
	pub block: Duration,
	pub effects: Duration,
	pub queue: Duration,
	pub resampling: Duration,
	pub device_periods: Duration,
}

impl LatencyParts {
	pub fn total(self) -> Duration {
		self.block + self.effects + self.queue + self.resampling + self.device_periods
	}
}

pub struct Engine {
	meters: Arc<RouteMeters>,
	controls: RouteControls,
	details: RouteDetails,
	failure: Arc<Mutex<Option<EngineError>>>,
	monitor: Option<Monitor>,
	_stream_threads: StreamThreads,
}

struct Monitor {
	endpoint: EndpointId,
	failure: Arc<Mutex<Option<EngineError>>>,
	_stream_threads: StreamThreads,
}

impl Engine {
	pub fn start(route: &EngineRoute) -> Result<Self, EngineError> {
		let failure = Arc::new(Mutex::new(None));
		let mut stream_threads = StreamThreads::default();
		let capture = stream_threads.spawn(
			StreamRole::Input,
			&route.input,
			route.capture_mode,
			&failure,
			DeviceStream::capture,
		)?;
		let render = stream_threads.spawn(
			StreamRole::Output,
			&route.output,
			CaptureMode::Shared,
			&failure,
			DeviceStream::render,
		)?;
		let capture_stream = capture.wait_until_opened()?;
		let render_stream = render.wait_until_opened()?;
		let channel_count = capture_stream.format.channel_count;
		let processing = create_route(&RouteParameters {
			input_format: capture_stream.format,
			output_format: render_stream.format,
			capture_period_frames: capture_stream.period_frames,
			render_period_frames: render_stream.period_frames,
			block_size: route.block_size,
			channel_mix: route
				.channel_mix
				.clone()
				.filter(|mix| mix.channel_count() == channel_count)
				.unwrap_or_else(|| ChannelMix::equal(channel_count)),
			is_output_muted: route.is_output_muted,
		})?;
		capture.run(processing.capture)?;
		render.run(processing.render)?;

		Ok(Self {
			meters: processing.meters,
			controls: processing.controls,
			details: RouteDetails {
				active_capture_mode: capture_stream.active_mode,
				input_format: capture_stream.format,
				output_format: render_stream.format,
				capture_period_frames: capture_stream.period_frames,
				render_period_frames: render_stream.period_frames,
			},
			failure,
			monitor: None,
			_stream_threads: stream_threads,
		})
	}

	pub fn start_monitor(&mut self, endpoint: &EndpointId) -> Result<(), EngineError> {
		self.stop_monitor();
		let failure = Arc::new(Mutex::new(None));
		let mut stream_threads = StreamThreads::default();
		let render = stream_threads.spawn(
			StreamRole::Monitor,
			endpoint,
			CaptureMode::Shared,
			&failure,
			DeviceStream::render,
		)?;
		let stream = render.wait_until_opened()?;
		render
			.run(self.controls.create_monitor(stream.format, stream.period_frames)?)?;
		self.monitor = Some(Monitor {
			endpoint: endpoint.clone(),
			failure,
			_stream_threads: stream_threads,
		});
		Ok(())
	}

	pub fn stop_monitor(&mut self) {
		self.monitor = None;
	}

	pub fn monitor_endpoint(&self) -> Option<&EndpointId> {
		self.monitor.as_ref().map(|monitor| &monitor.endpoint)
	}

	pub fn monitor_failure(&self) -> Option<EngineError> {
		read_failure(&self.monitor.as_ref()?.failure)
	}

	pub fn meters(&self) -> &RouteMeters {
		&self.meters
	}

	pub fn details(&self) -> RouteDetails {
		self.details
	}

	pub fn latency_parts(&self, block_size: BlockSize) -> LatencyParts {
		let details = self.details;
		let input_rate = details.input_format.sample_rate;
		let output_rate = details.output_format.sample_rate;
		let input_resampling = if input_rate == PROCESSING_SAMPLE_RATE {
			Duration::ZERO
		} else {
			frames_to_duration(RESAMPLER_DELAY_FRAMES, input_rate)
		};
		LatencyParts {
			block: frames_to_duration(
				block_size.sample_count(),
				PROCESSING_SAMPLE_RATE,
			),
			effects: frames_to_duration(
				self.controls.chain().latency_samples(),
				PROCESSING_SAMPLE_RATE,
			),
			queue: self.meters.output().queue_latency(),
			resampling: input_resampling
				+ frames_to_duration(RESAMPLER_DELAY_FRAMES, PROCESSING_SAMPLE_RATE),
			device_periods: frames_to_duration(
				details.capture_period_frames,
				input_rate,
			) + frames_to_duration(
				details.render_period_frames,
				output_rate,
			),
		}
	}

	pub fn controls(&self) -> &RouteControls {
		&self.controls
	}

	pub fn controls_mut(&mut self) -> &mut RouteControls {
		&mut self.controls
	}

	pub fn failure(&self) -> Option<EngineError> {
		read_failure(&self.failure)
	}
}

fn read_failure(failure: &Mutex<Option<EngineError>>) -> Option<EngineError> {
	failure.lock().ok().and_then(|failure| failure.clone())
}

fn frames_to_duration(frames: usize, sample_rate: u32) -> Duration {
	Duration::from_secs_f64(frames as f64 / f64::from(sample_rate))
}

#[derive(Default)]
struct StreamThreads {
	stop_requested: Arc<AtomicBool>,
	handles: Vec<JoinHandle<()>>,
}

impl StreamThreads {
	fn spawn<P: Send + 'static>(
		&mut self,
		role: StreamRole,
		endpoint: &EndpointId,
		capture_mode: CaptureMode,
		failure: &Arc<Mutex<Option<EngineError>>>,
		run: fn(&DeviceStream, P, &AtomicBool) -> Result<(), WasapiError>,
	) -> Result<StreamStart<P>, EngineError> {
		let (opened_sender, opened) = mpsc::channel();
		let (processor_sender, processor) = mpsc::channel();
		let endpoint = endpoint.clone();
		let stop_requested = Arc::clone(&self.stop_requested);
		let failure = Arc::clone(failure);
		let handle = thread::Builder::new()
			.name(role.thread_name().to_owned())
			.spawn(move || {
				let _pro_audio = ProAudioTask::join();
				flush_subnormal_numbers_to_zero();
				let stream =
					match DeviceStream::open(&endpoint, role.direction(), capture_mode)
					{
						Ok(stream) => stream,
						Err(error) => {
							// If the send fails, the closed channel still stops the engine.
							let error = EngineError::from_wasapi(role, error);
							let _ = opened_sender.send(Err(error));
							return;
						},
					};
				if opened_sender.send(Ok(stream.describe())).is_err() {
					return;
				}
				let Ok(processor) = processor.recv() else {
					return;
				};
				let outcome = panic::catch_unwind(AssertUnwindSafe(|| {
					run(&stream, processor, &stop_requested)
				}));
				record_outcome(&failure, role, outcome);
			})
			.map_err(|_| EngineError::ThreadsUnavailable)?;
		self.handles.push(handle);
		Ok(StreamStart { opened, processor: processor_sender })
	}
}

impl Drop for StreamThreads {
	fn drop(&mut self) {
		self.stop_requested.store(true, Relaxed);
		for handle in self.handles.drain(..) {
			// A thread that panicked already stopped its stream.
			let _ = handle.join();
		}
	}
}

struct StreamStart<P> {
	opened: Receiver<Result<OpenedStream, EngineError>>,
	processor: Sender<P>,
}

impl<P> StreamStart<P> {
	fn wait_until_opened(&self) -> Result<OpenedStream, EngineError> {
		self.opened.recv().map_err(|_| EngineError::ThreadsUnavailable)?
	}

	fn run(self, processor: P) -> Result<(), EngineError> {
		self.processor.send(processor).map_err(|_| EngineError::ThreadsUnavailable)
	}
}

struct OpenedStream {
	format: StreamFormat,
	period_frames: usize,
	active_mode: CaptureMode,
}

fn record_outcome(
	failure: &Mutex<Option<EngineError>>,
	role: StreamRole,
	outcome: thread::Result<Result<(), WasapiError>>,
) {
	match outcome {
		Ok(Ok(())) => {},
		Ok(Err(error)) => {
			record_failure(failure, EngineError::from_wasapi(role, error));
		},
		Err(_) => record_failure(failure, EngineError::StreamPanicked(role)),
	}
}

fn record_failure(failure: &Mutex<Option<EngineError>>, error: EngineError) {
	if let Ok(mut failure) = failure.lock() {
		failure.get_or_insert(error);
	}
}

struct DeviceStream {
	client: AudioClient,
	event: Handle,
	format: StreamFormat,
	buffer_frames: usize,
	period_frames: usize,
	active_mode: CaptureMode,
}

impl DeviceStream {
	fn open(
		endpoint: &EndpointId,
		direction: Direction,
		requested_mode: CaptureMode,
	) -> Result<Self, WasapiError> {
		wasapi::initialize_mta().ok()?;
		let device = DeviceEnumerator::new()?.get_device(endpoint.as_str())?;
		let mut client = device.get_iaudioclient()?;
		let active_mode = match requested_mode {
			CaptureMode::SharedRaw if supports_raw_processing(&device) => {
				client.set_properties(
					AudioClientProperties::new().set_option(StreamOption::Raw),
				)?;
				CaptureMode::SharedRaw
			},
			CaptureMode::SharedRaw | CaptureMode::Shared => CaptureMode::Shared,
			CaptureMode::Exclusive => CaptureMode::Exclusive,
		};
		let (default_period, _) = client.get_device_period()?;
		let wave_format = if active_mode == CaptureMode::Exclusive {
			let wave_format = exclusive_format(&client, device.get_device_format()?)?;
			let period = client.calculate_aligned_period_near(
				default_period,
				None,
				&wave_format,
			)?;
			let mode = StreamMode::EventsExclusive { period_hns: period };
			client.initialize_client(&wave_format, direction, mode, None)?;
			wave_format
		} else {
			let wave_format = client.get_mixformat()?;
			let mode =
				StreamMode::EventsShared { autoconvert: false, buffer_duration_hns: 0 };
			client.initialize_client(&wave_format, direction, mode, None)?;
			wave_format
		};
		let format = stream_format(&wave_format)?;
		let period_frames = usize::try_from(
			default_period * i64::from(format.sample_rate)
				/ HUNDRED_NANOSECONDS_PER_SECOND,
		)
		.unwrap_or(0);
		Ok(Self {
			event: client.set_get_eventhandle()?,
			buffer_frames: client.get_buffer_size()? as usize,
			client,
			format,
			period_frames,
			active_mode,
		})
	}

	fn describe(&self) -> OpenedStream {
		OpenedStream {
			format: self.format,
			period_frames: self.period_frames,
			active_mode: self.active_mode,
		}
	}

	fn capture(
		&self,
		mut processor: CaptureProcessor,
		stop_requested: &AtomicBool,
	) -> Result<(), WasapiError> {
		warm_up_audio_thread();
		let capture_client = self.client.get_audiocaptureclient()?;
		let frame_bytes = self.format.bytes_per_frame();
		let mut packet = vec![0; self.buffer_frames * frame_bytes];
		self.client.start_stream()?;
		while !stop_requested.load(Relaxed) {
			if !self.wait_for_buffer()? {
				continue;
			}
			loop {
				let (frame_count, _) = capture_client.read_from_device(&mut packet)?;
				if frame_count == 0 {
					break;
				}
				processor.process(&packet[..frame_count as usize * frame_bytes]);
			}
		}
		self.client.stop_stream()
	}

	fn render(
		&self,
		mut processor: RenderProcessor,
		stop_requested: &AtomicBool,
	) -> Result<(), WasapiError> {
		let render_client = self.client.get_audiorenderclient()?;
		let frame_bytes = self.format.bytes_per_frame();
		let mut buffer = vec![0; self.buffer_frames * frame_bytes];
		// The WASAPI rendering guide fills the buffer before the start.
		let mut is_started = false;
		while !stop_requested.load(Relaxed) {
			if is_started && !self.wait_for_buffer()? {
				continue;
			}
			let available_bytes =
				self.client.get_available_space_in_frames()? as usize * frame_bytes;
			if available_bytes > 0 {
				processor.render(&mut buffer[..available_bytes]);
				render_client.write_to_device(&buffer[..available_bytes], None)?;
			}
			if !is_started {
				self.client.start_stream()?;
				is_started = true;
			}
		}
		self.client.stop_stream()
	}

	fn wait_for_buffer(&self) -> Result<bool, WasapiError> {
		match self.event.wait_for_event(EVENT_TIMEOUT_MILLISECONDS) {
			Ok(()) => Ok(true),
			Err(WasapiError::EventTimeout) => {
				// Fails when the device is gone.
				self.client.get_current_padding()?;
				Ok(false)
			},
			Err(error) => Err(error),
		}
	}
}

fn exclusive_format(
	client: &AudioClient,
	device_format: WaveFormat,
) -> Result<WaveFormat, WasapiError> {
	match client.is_supported(&device_format, ShareMode::Exclusive) {
		Ok(_) => Ok(device_format),
		// The quirk variants hide why a device refuses, so this refusal comes first.
		Err(WasapiError::Windows(error))
			if error.code() == AUDCLNT_E_EXCLUSIVE_MODE_NOT_ALLOWED =>
		{
			Err(WasapiError::Windows(error))
		},
		Err(_) => client.is_supported_exclusive_with_quirks(&device_format),
	}
}

fn stream_format(wave_format: &WaveFormat) -> Result<StreamFormat, WasapiError> {
	let encoding = match (wave_format.get_subformat()?, wave_format.get_bitspersample())
	{
		(SampleType::Float, 32) => SampleEncoding::Float32,
		(SampleType::Int, 16) => SampleEncoding::Int16,
		(SampleType::Int, 24) => SampleEncoding::Int24,
		(SampleType::Int, 32) => SampleEncoding::Int32,
		_ => return Err(WasapiError::UnsupportedFormat),
	};
	Ok(StreamFormat {
		sample_rate: wave_format.get_samplespersec(),
		channel_count: usize::from(wave_format.get_nchannels()),
		encoding,
	})
}

fn supports_raw_processing(device: &Device) -> bool {
	// SAFETY: Both calls read a property of a valid device object.
	let value = unsafe {
		device.as_immdevice().OpenPropertyStore(STGM_READ).and_then(|store| {
			store.GetValue(&PKEY_Devices_AudioDevice_RawProcessingSupported)
		})
	};
	value.ok().and_then(|value| bool::try_from(&value).ok()).unwrap_or(false)
}

// Decaying filters reach subnormal numbers in silence, which x64 computes up to
// 100 times slower. They are far below audibility.
fn flush_subnormal_numbers_to_zero() {
	// The flush-to-zero and denormals-are-zero bits of MXCSR.
	const FLUSH_SUBNORMAL_NUMBERS: u32 = 0x8040;
	let mut control = 0_u32;
	// SAFETY: STMXCSR writes 4 bytes to a valid u32 that this function owns.
	unsafe {
		asm!("stmxcsr [{}]", in(reg) &raw mut control, options(nostack, preserves_flags));
	}
	control |= FLUSH_SUBNORMAL_NUMBERS;
	// SAFETY: LDMXCSR reads 4 bytes from a valid u32 and only adds the two bits.
	unsafe {
		asm!(
			"ldmxcsr [{}]",
			in(reg) &raw const control,
			options(nostack, preserves_flags, readonly),
		);
	}
}

struct ProAudioTask(HANDLE);

impl ProAudioTask {
	fn join() -> Option<Self> {
		let mut task_index = 0;
		// SAFETY: The task name is null-terminated, and the index outlives the call.
		unsafe { AvSetMmThreadCharacteristicsW(w!("Pro Audio"), &raw mut task_index) }
			.ok()
			.map(Self)
	}
}

impl Drop for ProAudioTask {
	fn drop(&mut self) {
		// SAFETY: The handle came from AvSetMmThreadCharacteristicsW on this thread.
		// A failed revert lasts only until the thread exits, which follows.
		let _ = unsafe { AvRevertMmThreadCharacteristics(self.0) };
	}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreamRole {
	Input,
	Output,
	Monitor,
}

impl StreamRole {
	fn direction(self) -> Direction {
		match self {
			Self::Input => Direction::Capture,
			Self::Output | Self::Monitor => Direction::Render,
		}
	}

	fn thread_name(self) -> &'static str {
		match self {
			Self::Input => "capture",
			Self::Output => "render",
			Self::Monitor => "monitor",
		}
	}
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EngineError {
	DeviceUnavailable(StreamRole),
	DeviceInUse(StreamRole),
	ExclusiveModeNotAllowed(StreamRole),
	UnsupportedFormat(StreamRole),
	Device { role: StreamRole, cause: String },
	Route(RouteError),
	StreamPanicked(StreamRole),
	ThreadsUnavailable,
}

impl EngineError {
	fn from_wasapi(role: StreamRole, error: WasapiError) -> Self {
		match error {
			WasapiError::Windows(windows_error) => match windows_error.code() {
				AUDCLNT_E_DEVICE_INVALIDATED => Self::DeviceUnavailable(role),
				AUDCLNT_E_DEVICE_IN_USE => Self::DeviceInUse(role),
				AUDCLNT_E_EXCLUSIVE_MODE_NOT_ALLOWED => {
					Self::ExclusiveModeNotAllowed(role)
				},
				_ => Self::Device { role, cause: windows_error.message() },
			},
			WasapiError::UnsupportedFormat | WasapiError::UnsupportedSubformat(_) => {
				Self::UnsupportedFormat(role)
			},
			other => Self::Device { role, cause: other.to_string() },
		}
	}
}

impl From<RouteError> for EngineError {
	fn from(error: RouteError) -> Self {
		Self::Route(error)
	}
}

impl fmt::Display for EngineError {
	fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
		let device = |role: &StreamRole| match role {
			StreamRole::Input => "input device",
			StreamRole::Output => "output device",
			StreamRole::Monitor => "monitor device",
		};
		match self {
			Self::DeviceUnavailable(role) => {
				write!(formatter, "The {} is not connected.", device(role))
			},
			Self::DeviceInUse(role) => write!(
				formatter,
				"Another app uses the {} in exclusive mode. Close the app, or select Shared mode.",
				device(role)
			),
			Self::ExclusiveModeNotAllowed(role) => write!(
				formatter,
				"Windows does not allow exclusive mode for the {}. In Sound settings, turn on \"Allow applications to take exclusive control of this device\", or select Shared mode.",
				device(role)
			),
			Self::UnsupportedFormat(role) => {
				write!(
					formatter,
					"The format of the {} is not supported.",
					device(role)
				)
			},
			Self::Device { role, cause } => {
				write!(formatter, "Could not open the {}: {cause}", device(role))
			},
			Self::Route(error) => {
				write!(formatter, "Could not create the route: {error}.")
			},
			Self::StreamPanicked(role) => write!(
				formatter,
				"An internal error stopped the stream of the {}. Refresh the devices to restart it.",
				device(role)
			),
			Self::ThreadsUnavailable => {
				formatter.write_str("Could not start the audio threads.")
			},
		}
	}
}

impl std::error::Error for EngineError {}
