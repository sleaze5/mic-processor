use std::sync::{Arc, LazyLock};
use std::thread::{self, Thread};
use std::time::Duration;

use df::tract::{DfParams, DfTract, RuntimeParams};
use ndarray::{ArrayView2, ArrayViewMut2};
use rtrb::{Consumer, Producer, RingBuffer};

use super::smoothing::SmoothedValue;
use super::{
	Effect, EffectMeters, ModelState, Parameter, ParameterValues, Preset,
	SAMPLE_RATE_HERTZ, Unit, decibels_to_gain,
};

// The model clamps its estimate of the SNR of each frame to this range.
pub const LOWEST_SIGNAL_TO_NOISE_DB: f32 = -15.0;
pub const HIGHEST_SIGNAL_TO_NOISE_DB: f32 = 35.0;

pub(super) static PARAMETERS: LazyLock<Vec<Parameter>> = LazyLock::new(|| {
	let signal_to_noise_range = (LOWEST_SIGNAL_TO_NOISE_DB, HIGHEST_SIGNAL_TO_NOISE_DB);
	vec![
		Parameter::number(
			"maximum_attenuation_db",
			"Maximum attenuation",
			Unit::Decibels,
			(0.0, 100.0),
			100.0,
		)
		.in_group("Level")
		.described("The most that DeepFilterNet lowers any sound."),
		Parameter::number(
			"post_filter_strength",
			"Post-filter",
			Unit::None,
			(0.0, 0.1),
			0.0,
		)
		.with_decimals(3)
		.in_group("Level")
		.described("Lowers each frequency that the model lowers by more, the more the model lowers it. At 0, the post-filter is off."),
		Parameter::number("headroom_ms", "Headroom", Unit::Milliseconds, (0.0, 100.0), 0.0)
			.with_decimals(0)
			.in_group("Timing")
			.described("Extra time that the model has for each 10 ms of sound, in steps of 10 ms. It adds the same latency. The sound stays the same.")
			.changing_latency()
			.outside_presets(),
		Parameter::number(
			"noise_threshold_db",
			"Noise threshold",
			Unit::Decibels,
			signal_to_noise_range,
			-10.0,
		)
		.with_decimals(0)
		.in_group("Detection")
		.described("The model estimates the SNR of each 10 ms from -15 to 35 dB. Sound below this SNR counts as noise and gets the maximum attenuation."),
		Parameter::number(
			"deep_filter_threshold_db",
			"Deep filter threshold",
			Unit::Decibels,
			signal_to_noise_range,
			20.0,
		)
		.with_decimals(0)
		.in_group("Detection")
		.described("Below this SNR, deep filtering also cleans the frequencies up to 4.8 kHz. Above it, only the gains of the 32 frequency bands apply."),
		Parameter::number(
			"clean_threshold_db",
			"Clean threshold",
			Unit::Decibels,
			signal_to_noise_range,
			30.0,
		)
		.with_decimals(0)
		.in_group("Detection")
		.described("Sound above this SNR counts as clean and passes without processing. At 35 dB, the model processes all sound."),
		Parameter::number("mix_percent", "Mix", Unit::Percent, (0.0, 100.0), 100.0)
			.with_decimals(0)
			.in_group("Output")
			.described("The share of the suppressed signal in the output. The rest is the unprocessed signal, aligned in time."),
	]
});
const MAXIMUM_ATTENUATION: usize = 0;
const POST_FILTER_STRENGTH: usize = 1;
const HEADROOM: usize = 2;
pub const NOISE_THRESHOLD: usize = 3;
const DEEP_FILTER_THRESHOLD: usize = 4;
const CLEAN_THRESHOLD: usize = 5;
const MIX: usize = 6;

pub(super) const PRESETS: &[Preset] = &[
	Preset {
		name: "Light",
		description: "Lowers noise by up to 10 dB.",
		values: &[("maximum_attenuation_db", 10.0)],
	},
	Preset {
		name: "Natural",
		description: "Lowers noise by up to 20 dB.",
		values: &[("maximum_attenuation_db", 20.0)],
	},
	Preset {
		name: "Strong",
		description: "Lowers noise by up to 100 dB.",
		values: &[],
	},
	Preset {
		name: "Maximum",
		description: "Lowers noise by up to 100 dB with a post-filter of 0.02. Sound below 0 dB SNR counts as noise, and no sound counts as clean.",
		values: &[
			("post_filter_strength", 0.02),
			("noise_threshold_db", 0.0),
			("clean_threshold_db", HIGHEST_SIGNAL_TO_NOISE_DB),
		],
	},
];

// DeepFilterNet3 steps by 10 ms.
pub const FRAME_MILLISECONDS: u32 = 10;
const FRAME_SAMPLES: usize = (SAMPLE_RATE_HERTZ * FRAME_MILLISECONDS / 1000) as usize;
// The windows of the model overlap by half, and it looks 2 frames ahead.
const MODEL_DELAY_FRAMES: usize = 1 + 2;
// One second outlasts the largest block and the most headroom.
const QUEUE_FRAMES: usize = SAMPLE_RATE_HERTZ as usize / FRAME_SAMPLES;
// `deep_filter` silences a frame below this mean square without updating its history.
const QUIET_MEAN_SQUARE: f32 = 1e-7;
// Bounds the wait of the worker, so that it notices a removed effect.
const WORKER_WAIT: Duration = Duration::from_millis(100);

struct Frame {
	index: u64,
	samples: [f32; FRAME_SAMPLES],
}

pub(super) struct DeepFilterNetSuppression {
	values: Arc<ParameterValues>,
	meters: Arc<EffectMeters>,
	frames: Producer<Frame>,
	processed_frames: Consumer<Frame>,
	worker: Option<Thread>,
	/// The output of a frame is due this many frames after the frame is collected.
	slack_frames: usize,
	has_received_a_frame: bool,
	input: [f32; FRAME_SAMPLES],
	output: [f32; FRAME_SAMPLES],
	position: usize,
	next_frame_index: u64,
	dry_frames: Vec<[f32; FRAME_SAMPLES]>,
	dry_floor: SmoothedValue,
	mix: SmoothedValue,
}

impl DeepFilterNetSuppression {
	pub fn new(values: Arc<ParameterValues>, meters: Arc<EffectMeters>) -> Self {
		meters.restart_model();
		let (frames, worker_frames) = RingBuffer::new(QUEUE_FRAMES);
		let (worker_processed_frames, processed_frames) = RingBuffer::new(QUEUE_FRAMES);
		let worker = {
			let values = Arc::clone(&values);
			let meters = Arc::clone(&meters);
			thread::Builder::new().name("DeepFilterNet".to_owned()).spawn(move || {
				run_worker(worker_frames, worker_processed_frames, &values, &meters);
			})
		};
		let worker = if let Ok(handle) = worker {
			Some(handle.thread().clone())
		} else {
			// Every frame passes dry, and the UI shows the failure.
			meters.record_model_state(ModelState::Failed);
			None
		};
		Self {
			frames,
			processed_frames,
			worker,
			slack_frames: 0,
			has_received_a_frame: false,
			input: [0.0; FRAME_SAMPLES],
			output: [0.0; FRAME_SAMPLES],
			position: 0,
			next_frame_index: 0,
			dry_frames: Vec::new(),
			dry_floor: SmoothedValue::new(dry_floor(&values)),
			mix: SmoothedValue::new(values.get(MIX) / 100.0),
			values,
			meters,
		}
	}

	fn exchange_frame(&mut self) {
		let index = self.next_frame_index;
		self.next_frame_index += 1;
		let dry_frame_count = self.dry_frames.len();
		self.dry_frames[ring_index(index, dry_frame_count)] = self.input;
		// A full queue means that the worker stopped, so the frame passes dry. Waking
		// the worker neither blocks nor allocates.
		if self.frames.push(Frame { index, samples: self.input }).is_ok()
			&& let Some(worker) = &self.worker
		{
			worker.unpark();
		}
		let Some(due_index) = index.checked_sub(self.slack_frames as u64) else {
			return;
		};
		let is_processed = self.take_processed_frame(due_index);
		if !is_processed && self.has_received_a_frame {
			self.meters.record_late_frame();
		}
		self.has_received_a_frame |= is_processed;
		let dry = due_index
			.checked_sub(MODEL_DELAY_FRAMES as u64)
			.map_or([0.0; FRAME_SAMPLES], |dry_index| {
				self.dry_frames[ring_index(dry_index, dry_frame_count)]
			});
		self.render_frame(is_processed, &dry);
	}

	/// Leaves the processed frame in `output`, and discards the frames that came too late.
	fn take_processed_frame(&mut self, due_index: u64) -> bool {
		for _ in 0..QUEUE_FRAMES {
			let Ok(frame) = self.processed_frames.peek() else {
				return false;
			};
			if frame.index > due_index {
				return false;
			}
			let is_due = frame.index == due_index;
			if is_due {
				self.output = frame.samples;
			}
			// The peek above found this frame.
			let _ = self.processed_frames.pop();
			if is_due {
				return true;
			}
		}
		false
	}

	fn render_frame(&mut self, is_processed: bool, dry: &[f32; FRAME_SAMPLES]) {
		self.dry_floor.set_target(dry_floor(&self.values));
		self.mix.set_target(self.values.get(MIX) / 100.0);
		for (output, dry) in self.output.iter_mut().zip(dry) {
			let floor = self.dry_floor.next();
			let mix = self.mix.next();
			let suppressed =
				if is_processed { *output * (1.0 - floor) + dry * floor } else { *dry };
			*output = suppressed * mix + dry * (1.0 - mix);
		}
	}
}

fn dry_floor(values: &ParameterValues) -> f32 {
	decibels_to_gain(-values.get(MAXIMUM_ATTENUATION))
}

#[expect(
	clippy::cast_possible_truncation,
	reason = "The remainder is smaller than the length of the ring."
)]
fn ring_index(frame_index: u64, frame_count: usize) -> usize {
	(frame_index % frame_count as u64) as usize
}

#[expect(
	clippy::cast_possible_truncation,
	clippy::cast_sign_loss,
	reason = "The range of the headroom keeps it short and positive."
)]
fn headroom_frames(values: &ParameterValues) -> usize {
	(values.get(HEADROOM) / FRAME_MILLISECONDS as f32).round() as usize
}

impl Effect for DeepFilterNetSuppression {
	fn prepare(&mut self, block_size: usize) {
		// The worker gets the frames of a block when the block ends, so their output
		// is due one block later.
		self.slack_frames =
			block_size.div_ceil(FRAME_SAMPLES) + headroom_frames(&self.values);
		let dry_frame_count = self.slack_frames + MODEL_DELAY_FRAMES + 1;
		self.dry_frames = vec![[0.0; FRAME_SAMPLES]; dry_frame_count];
	}

	fn process(&mut self, block: &mut [f32]) {
		for sample in block {
			self.input[self.position] = *sample;
			*sample = self.output[self.position];
			self.position += 1;
			if self.position == FRAME_SAMPLES {
				self.position = 0;
				self.exchange_frame();
			}
		}
	}

	fn reset(&mut self) {
		// The model forgets old audio in a few frames, and the chain warms up longer.
		self.input.fill(0.0);
		self.output.fill(0.0);
		for frame in &mut self.dry_frames {
			frame.fill(0.0);
		}
		self.dry_floor.finish();
		self.mix.finish();
	}

	fn latency_samples(&self) -> usize {
		let collection_frames = 1;
		(collection_frames + self.slack_frames + MODEL_DELAY_FRAMES) * FRAME_SAMPLES
	}
}

/// Marks the model as failed when the worker panics.
struct PanicGuard<'meters>(&'meters EffectMeters);

impl Drop for PanicGuard<'_> {
	fn drop(&mut self) {
		if thread::panicking() {
			self.0.record_model_state(ModelState::Failed);
		}
	}
}

/// Runs on the worker thread, which may allocate, until the effect is dropped.
fn run_worker(
	mut frames: Consumer<Frame>,
	mut processed_frames: Producer<Frame>,
	values: &ParameterValues,
	meters: &EffectMeters,
) {
	let _panic_guard = PanicGuard(meters);
	let Ok(mut model) =
		DfTract::new(DfParams::default(), &RuntimeParams::default_with_ch(1))
	else {
		meters.record_model_state(ModelState::Failed);
		return;
	};
	// The frames that waited while the model loaded are already late.
	if let Ok(waiting_frames) = frames.read_chunk(frames.slots()) {
		waiting_frames.commit_all();
	}
	if frames.is_abandoned() {
		return;
	}
	meters.record_model_state(ModelState::Ready);
	let mut enhanced = [0.0; FRAME_SAMPLES];
	loop {
		while let Ok(frame) = frames.pop() {
			apply_parameters(&mut model, values);
			let Some(signal_to_noise) =
				process_frame(&mut model, &frame, &mut enhanced)
			else {
				meters.record_model_state(ModelState::Failed);
				return;
			};
			// A full queue means that the effect stopped taking frames.
			let _ =
				processed_frames.push(Frame { index: frame.index, samples: enhanced });
			// After the push, so that a test can wait for the meter.
			meters.record_signal_to_noise(signal_to_noise);
		}
		if frames.is_abandoned() {
			return;
		}
		thread::park_timeout(WORKER_WAIT);
	}
}

fn apply_parameters(model: &mut DfTract, values: &ParameterValues) {
	let post_filter_strength = values.get(POST_FILTER_STRENGTH);
	model.post_filter = post_filter_strength > 0.0;
	model.post_filter_beta = post_filter_strength;
	model.min_db_thresh = values.get(NOISE_THRESHOLD);
	model.max_db_df_thresh = values.get(DEEP_FILTER_THRESHOLD);
	model.max_db_erb_thresh = values.get(CLEAN_THRESHOLD);
}

/// Returns the SNR that the model estimates, or `None` when the model fails.
fn process_frame(
	model: &mut DfTract,
	frame: &Frame,
	enhanced: &mut [f32; FRAME_SAMPLES],
) -> Option<f32> {
	let noisy = ArrayView2::from_shape((1, FRAME_SAMPLES), &frame.samples[..])
		.expect("a frame holds one channel of one step");
	let enhanced_view =
		ArrayViewMut2::from_shape((1, FRAME_SAMPLES), &mut enhanced[..])
			.expect("a frame holds one channel of one step");
	let signal_to_noise = model.process(noisy, enhanced_view).ok()?;
	// The skipped frame would leave old audio in the history, which would reach the
	// output when the sound returns.
	if is_quiet(&frame.samples) {
		model.init().ok()?;
		for state in &mut model.df_states {
			state.reset();
		}
	}
	Some(signal_to_noise)
}

/// Computes the mean square as `deep_filter` does, so that both find the same frames.
fn is_quiet(samples: &[f32; FRAME_SAMPLES]) -> bool {
	let square_sum = samples.iter().fold(0.0_f32, |sum, sample| sum + sample.powi(2));
	let mean_square = square_sum / FRAME_SAMPLES as f32;
	mean_square < QUIET_MEAN_SQUARE
}
