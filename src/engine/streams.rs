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

/// A stream thread wakes at least this often to see a stop request, because a
/// device that stops sending events would otherwise block it.
const EVENT_TIMEOUT_MILLISECONDS: u32 = 100;
const HUNDRED_NANOSECONDS_PER_SECOND: i64 = 10_000_000;

/// The endpoints and options of the route that the engine runs.
#[derive(Clone, Debug, PartialEq)]
pub struct EngineRoute {
	pub input: EndpointId,
	pub capture_mode: CaptureMode,
	pub output: EndpointId,
	pub block_size: BlockSize,
	/// The engine mixes the channels equally when this mix is missing or has
	/// another channel count than the input device.
	pub channel_mix: Option<ChannelMix>,
}

/// Facts about the running route for the UI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RouteDetails {
	/// Differs from the requested mode when Shared Raw fell back to Shared.
	pub active_capture_mode: CaptureMode,
	pub input_format: StreamFormat,
	pub output_format: StreamFormat,
	/// The frames that the input device delivers per event.
	pub capture_period_frames: usize,
	/// The frames that the output device takes per event.
	pub render_period_frames: usize,
}

/// The parts of the delay from the input device to the output device that the
/// engine knows. The cable and the recording app add their own buffers.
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

/// A running route. Each WASAPI stream runs on its own thread with the Pro Audio
/// MMCSS task. Dropping the engine stops both streams.
pub struct Engine {
	meters: Arc<RouteMeters>,
	controls: RouteControls,
	details: RouteDetails,
	failure: Arc<Mutex<Option<EngineError>>>,
	monitor: Option<Monitor>,
	_stream_threads: StreamThreads,
}

/// The stream that plays the processed signal on a monitor device. Dropping it
/// stops only monitoring.
struct Monitor {
	device: EndpointId,
	failure: Arc<Mutex<Option<EngineError>>>,
	_stream_threads: StreamThreads,
}

impl Engine {
	pub fn start(route: &EngineRoute) -> Result<Self, EngineError> {
		let failure = Arc::new(Mutex::new(None));
		let mut stream_threads = StreamThreads::default();
		let (capture_opened_sender, capture_opened) = mpsc::channel();
		let (capture_processor_sender, capture_processor) = mpsc::channel();
		stream_threads.spawn("capture", {
			let input = route.input.clone();
			let capture_mode = route.capture_mode;
			let stop_requested = Arc::clone(&stream_threads.stop_requested);
			let failure = Arc::clone(&failure);
			move || {
				run_capture_thread(
					&input,
					capture_mode,
					&capture_opened_sender,
					&capture_processor,
					&stop_requested,
					&failure,
				);
			}
		})?;
		let (render_opened_sender, render_opened) = mpsc::channel();
		let (render_processor_sender, render_processor) = mpsc::channel();
		stream_threads.spawn("render", {
			let output = route.output.clone();
			let stop_requested = Arc::clone(&stream_threads.stop_requested);
			let failure = Arc::clone(&failure);
			move || {
				run_render_thread(
					&output,
					StreamRole::Output,
					&render_opened_sender,
					&render_processor,
					&stop_requested,
					&failure,
				);
			}
		})?;

		let capture =
			capture_opened.recv().map_err(|_| EngineError::ThreadsUnavailable)??;
		let render =
			render_opened.recv().map_err(|_| EngineError::ThreadsUnavailable)??;
		let processing = create_route(&RouteParameters {
			input_format: capture.format,
			output_format: render.format,
			capture_period_frames: capture.period_frames,
			render_period_frames: render.period_frames,
			block_size: route.block_size,
			channel_mix: route
				.channel_mix
				.clone()
				.filter(|mix| mix.channel_count() == capture.format.channel_count)
				.unwrap_or_else(|| ChannelMix::equal(capture.format.channel_count)),
		})?;
		capture_processor_sender
			.send(processing.capture)
			.map_err(|_| EngineError::ThreadsUnavailable)?;
		render_processor_sender
			.send(processing.render)
			.map_err(|_| EngineError::ThreadsUnavailable)?;

		Ok(Self {
			meters: processing.meters,
			controls: processing.controls,
			details: RouteDetails {
				active_capture_mode: capture.active_mode,
				input_format: capture.format,
				output_format: render.format,
				capture_period_frames: capture.period_frames,
				render_period_frames: render.period_frames,
			},
			failure,
			monitor: None,
			_stream_threads: stream_threads,
		})
	}

	/// Plays the processed signal on `device` too, in place of the previous monitor
	/// device. A failure never stops the route.
	pub fn start_monitor(&mut self, device: &EndpointId) -> Result<(), EngineError> {
		self.stop_monitor();
		let failure = Arc::new(Mutex::new(None));
		let mut stream_threads = StreamThreads::default();
		let (opened_sender, opened) = mpsc::channel();
		let (processor_sender, processor) = mpsc::channel();
		stream_threads.spawn("monitor", {
			let device = device.clone();
			let stop_requested = Arc::clone(&stream_threads.stop_requested);
			let failure = Arc::clone(&failure);
			move || {
				run_render_thread(
					&device,
					StreamRole::Monitor,
					&opened_sender,
					&processor,
					&stop_requested,
					&failure,
				);
			}
		})?;
		let stream = opened.recv().map_err(|_| EngineError::ThreadsUnavailable)??;
		let monitor =
			self.controls.create_monitor(stream.format, stream.period_frames)?;
		processor_sender.send(monitor).map_err(|_| EngineError::ThreadsUnavailable)?;
		self.monitor = Some(Monitor {
			device: device.clone(),
			failure,
			_stream_threads: stream_threads,
		});
		Ok(())
	}

	pub fn stop_monitor(&mut self) {
		self.monitor = None;
	}

	/// The device that plays the processed signal, if monitoring runs.
	pub fn monitor_device(&self) -> Option<&EndpointId> {
		self.monitor.as_ref().map(|monitor| &monitor.device)
	}

	/// The error that stopped the monitor stream.
	pub fn monitor_failure(&self) -> Option<EngineError> {
		read_failure(&self.monitor.as_ref()?.failure)
	}

	pub fn meters(&self) -> &RouteMeters {
		&self.meters
	}

	pub fn details(&self) -> RouteDetails {
		self.details
	}

	/// The current latency of the route, without the cable and the recording app.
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
			block: frames_to_duration(block_size.samples(), PROCESSING_SAMPLE_RATE),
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

	/// The error that stopped a stream. The route stays silent after a failure.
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

/// Stops and joins the stream threads when dropped.
#[derive(Default)]
struct StreamThreads {
	stop_requested: Arc<AtomicBool>,
	handles: Vec<JoinHandle<()>>,
}

impl StreamThreads {
	fn spawn(
		&mut self,
		name: &str,
		body: impl FnOnce() + Send + 'static,
	) -> Result<(), EngineError> {
		let handle = thread::Builder::new()
			.name(name.to_owned())
			.spawn(body)
			.map_err(|_| EngineError::ThreadsUnavailable)?;
		self.handles.push(handle);
		Ok(())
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

/// The facts that a stream thread reports after it opened its device.
struct OpenedStream {
	format: StreamFormat,
	period_frames: usize,
	active_mode: CaptureMode,
}

type OpenedSender = Sender<Result<OpenedStream, EngineError>>;

fn run_capture_thread(
	input: &EndpointId,
	capture_mode: CaptureMode,
	opened: &OpenedSender,
	processor: &Receiver<CaptureProcessor>,
	stop_requested: &AtomicBool,
	failure: &Mutex<Option<EngineError>>,
) {
	let _pro_audio = ProAudioTask::join();
	let to_engine_error = |error| EngineError::from_wasapi(StreamRole::Input, error);
	let stream = match DeviceStream::open(input, Direction::Capture, capture_mode) {
		Ok(stream) => stream,
		Err(error) => {
			// The engine stops when it receives the error, or when the channel closes.
			let _ = opened.send(Err(to_engine_error(error)));
			return;
		},
	};
	if opened.send(Ok(stream.describe())).is_err() {
		return;
	}
	warm_up_audio_thread();
	let Ok(processor) = processor.recv() else {
		return;
	};
	let outcome = panic::catch_unwind(AssertUnwindSafe(|| {
		stream.capture(processor, stop_requested)
	}));
	record_outcome(failure, StreamRole::Input, outcome);
}

fn run_render_thread(
	output: &EndpointId,
	role: StreamRole,
	opened: &OpenedSender,
	processor: &Receiver<RenderProcessor>,
	stop_requested: &AtomicBool,
	failure: &Mutex<Option<EngineError>>,
) {
	let _pro_audio = ProAudioTask::join();
	let to_engine_error = |error| EngineError::from_wasapi(role, error);
	let stream =
		match DeviceStream::open(output, Direction::Render, CaptureMode::Shared) {
			Ok(stream) => stream,
			Err(error) => {
				// The engine stops when it receives the error, or when the channel closes.
				let _ = opened.send(Err(to_engine_error(error)));
				return;
			},
		};
	if opened.send(Ok(stream.describe())).is_err() {
		return;
	}
	let Ok(processor) = processor.recv() else {
		return;
	};
	let outcome = panic::catch_unwind(AssertUnwindSafe(|| {
		stream.render(processor, stop_requested)
	}));
	record_outcome(failure, role, outcome);
}

/// Records why a stream stopped. A panic stops only its own stream: the other
/// stream keeps running, and the output renders silence.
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

/// An initialized, event-driven WASAPI stream. It belongs to the thread that
/// opened it.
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
		// The rendering guide of WASAPI fills the buffer before the start.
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

	/// Waits for the device event. Returns `false` after a timeout, once the
	/// device proved that it is still valid.
	fn wait_for_buffer(&self) -> Result<bool, WasapiError> {
		match self.event.wait_for_event(EVENT_TIMEOUT_MILLISECONDS) {
			Ok(()) => Ok(true),
			Err(WasapiError::EventTimeout) => {
				self.client.get_current_padding()?;
				Ok(false)
			},
			Err(error) => Err(error),
		}
	}
}

/// Uses the format of Windows Sound settings when the device accepts it in
/// exclusive mode, and otherwise a close variant of it. The variants hide why a
/// device refuses, so the refusal of the settings format comes first.
fn exclusive_format(
	client: &AudioClient,
	device_format: WaveFormat,
) -> Result<WaveFormat, WasapiError> {
	match client.is_supported(&device_format, ShareMode::Exclusive) {
		Ok(_) => Ok(device_format),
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

/// Windows lists raw processing support as a device property. A raw stream
/// skips the optional signal processing of the device driver.
fn supports_raw_processing(device: &Device) -> bool {
	// SAFETY: Both calls read a property of a valid device object.
	let value = unsafe {
		device.as_immdevice().OpenPropertyStore(STGM_READ).and_then(|store| {
			store.GetValue(&PKEY_Devices_AudioDevice_RawProcessingSupported)
		})
	};
	value.ok().and_then(|value| bool::try_from(&value).ok()).unwrap_or(false)
}

/// Registers the current thread with the Pro Audio task of the Multimedia Class
/// Scheduler Service, which gives it real-time priority, until dropped.
struct ProAudioTask(HANDLE);

impl ProAudioTask {
	fn join() -> Option<Self> {
		let mut task_index = 0;
		// SAFETY: The task name is a valid null-terminated string, and the index
		// outlives the call.
		unsafe { AvSetMmThreadCharacteristicsW(w!("Pro Audio"), &raw mut task_index) }
			.ok()
			.map(Self)
	}
}

impl Drop for ProAudioTask {
	fn drop(&mut self) {
		// SAFETY: The handle came from AvSetMmThreadCharacteristicsW on this thread.
		// A failed revert leaves the priority until the thread exits, which follows.
		let _ = unsafe { AvRevertMmThreadCharacteristics(self.0) };
	}
}

/// The device that a stream belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreamRole {
	Input,
	Output,
	Monitor,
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
