use std::sync::{Arc, LazyLock};

use nnnoiseless::DenoiseState;

use super::smoothing::SmoothedValue;
use super::{
	Effect, EffectMeters, Parameter, ParameterValues, Preset, Unit, decibels_to_gain,
};

pub(super) static PARAMETERS: LazyLock<Vec<Parameter>> = LazyLock::new(|| {
	vec![
		Parameter::number(
			"maximum_attenuation",
			"Maximum attenuation",
			Unit::Decibels,
			(0.0, 100.0),
			100.0,
		)
		.in_group("Level")
		.described("The most that RNNoise lowers any sound. At 100 dB, it removes noise fully. A lower value, such as 20 to 30 dB, keeps a little room sound and makes fewer artifacts."),
		Parameter::switch("low_latency", "Low latency", false)
			.in_group("Timing")
			.described("Removes 10 ms of latency when the block size is a multiple of 480 samples, such as 480 or 960, because then RNNoise never waits for the next block to fill its 480 samples. The sound stays the same.")
			.changing_latency()
			.outside_presets(),
		Parameter::number(
			"grace_period",
			"Grace period",
			Unit::Milliseconds,
			(0.0, 1000.0),
			200.0,
		)
		.with_decimals(0)
		.in_group("Timing")
		.described("With a voice threshold only. How long sound still passes after the last 10 ms that count as voice, so that the ends of words are not cut."),
		Parameter::number(
			"retroactive_grace",
			"Retroactive grace",
			Unit::Milliseconds,
			(0.0, 100.0),
			0.0,
		)
		.with_decimals(0)
		.in_group("Timing")
		.described("With a voice threshold only. How long sound passes before the first 10 ms that count as voice, so that the starts of words are not cut. It adds the same latency, in steps of 10 ms.")
		.changing_latency(),
		Parameter::number(
			"voice_threshold",
			"Voice threshold",
			Unit::Percent,
			(0.0, 99.0),
			0.0,
		)
		.with_decimals(0)
		.in_group("Detection")
		.described("RNNoise rates each 10 ms from 0 to 100% as voice. Sound rated below this value is silenced after the grace periods. At 0, nothing is silenced, and only the noise removal applies."),
		Parameter::number("mix", "Mix", Unit::Percent, (0.0, 100.0), 100.0)
			.with_decimals(0)
			.in_group("Output")
			.described("The share of the suppressed signal in the output. The rest is the unprocessed signal, aligned in time."),
	]
});
const MAXIMUM_ATTENUATION: usize = 0;
pub const LOW_LATENCY: usize = 1;
const GRACE_PERIOD: usize = 2;
const RETROACTIVE_GRACE: usize = 3;
const VOICE_THRESHOLD: usize = 4;
const MIX: usize = 5;

pub(super) const PRESETS: &[Preset] = &[
	Preset {
		name: "Natural",
		description: "Lowers the noise by up to 20 dB, so that the voice keeps its character.",
		values: &[("maximum_attenuation", 20.0)],
	},
	Preset {
		name: "Strong",
		description: "Removes as much noise as the model can.",
		values: &[],
	},
	Preset {
		name: "Voice only",
		description: "Also silences sound that is probably no voice, such as typing. It adds 20 ms of latency.",
		values: &[
			("voice_threshold", 60.0),
			("grace_period", 250.0),
			("retroactive_grace", 20.0),
		],
	},
];

/// RNNoise calls the 480 samples that it processes at once a frame.
const FRAME_SAMPLES: usize = DenoiseState::FRAME_SIZE;
const FRAME_MILLISECONDS: f32 = 10.0;
/// The model expects samples in the range of 16-bit integers.
const MODEL_SCALE: f32 = 32_768.0;
/// Enough frames to touch every lazily created table of the model.
const WARM_UP_FRAMES: usize = 4;

/// Whether blocks of this size hold whole frames, so that Low latency can process
/// each frame in the block that brings it.
pub fn allows_low_latency(block_size: usize) -> bool {
	block_size > 0 && block_size.is_multiple_of(FRAME_SAMPLES)
}

/// RNNoise runs its transforms with tables that belong to the thread. Call this on
/// the audio thread before its stream starts, so that they exist before the first
/// block.
pub fn warm_up_audio_thread() {
	let mut model = DenoiseState::new();
	let mut output = [0.0; FRAME_SAMPLES];
	for frame in 0..WARM_UP_FRAMES {
		let mut input = [0.0; FRAME_SAMPLES];
		for (index, sample) in input.iter_mut().enumerate() {
			// A buzz at 200 Hz reaches every part of the model, which skips silence.
			let phase = ((frame * FRAME_SAMPLES + index) % 240) as f32 / 240.0;
			*sample = (phase - 0.5) * MODEL_SCALE / 4.0;
		}
		model.process_frame(&mut output, &input);
	}
}

/// One processed frame that waits for the retroactive grace period.
struct WaitingFrame {
	suppressed: [f32; FRAME_SAMPLES],
	dry: [f32; FRAME_SAMPLES],
}

impl WaitingFrame {
	const SILENT: Self =
		Self { suppressed: [0.0; FRAME_SAMPLES], dry: [0.0; FRAME_SAMPLES] };
}

pub(super) struct NoiseSuppression {
	values: Arc<ParameterValues>,
	meters: Arc<EffectMeters>,
	model: Box<DenoiseState<'static>>,
	retroactive_frames: usize,
	/// Each block holds whole frames, so no frame waits for the next block.
	is_low_latency: bool,
	/// The frame that the input fills while the output empties.
	input: [f32; FRAME_SAMPLES],
	previous_input: [f32; FRAME_SAMPLES],
	output: [f32; FRAME_SAMPLES],
	position: usize,
	waiting_frames: Vec<WaitingFrame>,
	waiting_position: usize,
	/// The frames that still pass after the last voice.
	open_frames_left: usize,
	voice_gain: f32,
	dry_floor: SmoothedValue,
	mix: SmoothedValue,
}

impl NoiseSuppression {
	pub fn new(values: Arc<ParameterValues>, meters: Arc<EffectMeters>) -> Self {
		Self {
			model: DenoiseState::new(),
			retroactive_frames: to_frames(values.get(RETROACTIVE_GRACE)),
			is_low_latency: false,
			input: [0.0; FRAME_SAMPLES],
			previous_input: [0.0; FRAME_SAMPLES],
			output: [0.0; FRAME_SAMPLES],
			position: 0,
			waiting_frames: Vec::new(),
			waiting_position: 0,
			open_frames_left: 0,
			voice_gain: 0.0,
			dry_floor: SmoothedValue::new(dry_floor(&values)),
			mix: SmoothedValue::new(values.get(MIX) / 100.0),
			values,
			meters,
		}
	}

	fn process_frame(&mut self) {
		let mut scaled = [0.0; FRAME_SAMPLES];
		for (scaled_sample, sample) in scaled.iter_mut().zip(&self.input) {
			*scaled_sample = sample * MODEL_SCALE;
		}
		let frame = &mut self.waiting_frames[self.waiting_position];
		let voice_probability =
			self.model.process_frame(&mut frame.suppressed, &scaled);
		for sample in &mut frame.suppressed {
			*sample /= MODEL_SCALE;
		}
		// The model returns the previous frame, because its windows overlap by half.
		frame.dry = self.previous_input;
		self.previous_input = self.input;
		self.meters.record_voice_probability(voice_probability);
		self.follow_voice(voice_probability);
		self.waiting_position = (self.waiting_position + 1) % self.waiting_frames.len();
		self.render_oldest_frame();
	}

	fn follow_voice(&mut self, voice_probability: f32) {
		let threshold = self.values.get(VOICE_THRESHOLD) / 100.0;
		if voice_probability >= threshold {
			self.open_frames_left =
				1 + self.retroactive_frames + to_frames(self.values.get(GRACE_PERIOD));
		}
	}

	fn render_oldest_frame(&mut self) {
		let target_gain = if self.open_frames_left > 0 { 1.0 } else { 0.0 };
		self.open_frames_left = self.open_frames_left.saturating_sub(1);
		let gain_step = (target_gain - self.voice_gain) / FRAME_SAMPLES as f32;
		self.dry_floor.set_target(dry_floor(&self.values));
		self.mix.set_target(self.values.get(MIX) / 100.0);
		let frame = &self.waiting_frames[self.waiting_position];
		for ((output, suppressed), dry) in
			self.output.iter_mut().zip(&frame.suppressed).zip(&frame.dry)
		{
			self.voice_gain += gain_step;
			let floor = self.dry_floor.next();
			let limited = suppressed * self.voice_gain * (1.0 - floor) + dry * floor;
			let mix = self.mix.next();
			*output = limited * mix + dry * (1.0 - mix);
		}
		self.voice_gain = target_gain;
	}
}

/// The share of the dry signal that limits the attenuation.
fn dry_floor(values: &ParameterValues) -> f32 {
	decibels_to_gain(-values.get(MAXIMUM_ATTENUATION))
}

#[expect(
	clippy::cast_possible_truncation,
	clippy::cast_sign_loss,
	reason = "The ranges of the parameters keep durations short and positive."
)]
fn to_frames(milliseconds: f32) -> usize {
	(milliseconds / FRAME_MILLISECONDS).round() as usize
}

impl Effect for NoiseSuppression {
	fn prepare(&mut self, block_size: usize) {
		self.is_low_latency =
			self.values.is_on(LOW_LATENCY) && allows_low_latency(block_size);
		self.waiting_frames =
			(0..=self.retroactive_frames).map(|_| WaitingFrame::SILENT).collect();
		self.waiting_position = 0;
	}

	fn process(&mut self, block: &mut [f32]) {
		if self.is_low_latency {
			// Each block holds whole frames, so every frame starts and ends in it.
			for frame in block.chunks_mut(FRAME_SAMPLES) {
				self.input[..frame.len()].copy_from_slice(frame);
				self.process_frame();
				frame.copy_from_slice(&self.output[..frame.len()]);
			}
			return;
		}
		for sample in block {
			self.input[self.position] = *sample;
			*sample = self.output[self.position];
			self.position += 1;
			if self.position == FRAME_SAMPLES {
				self.position = 0;
				self.process_frame();
			}
		}
	}

	fn reset(&mut self) {
		// The model forgets earlier audio within a few frames, and its reset would
		// allocate.
		self.input.fill(0.0);
		self.previous_input.fill(0.0);
		self.output.fill(0.0);
		for frame in &mut self.waiting_frames {
			*frame = WaitingFrame::SILENT;
		}
		self.open_frames_left = 0;
		self.voice_gain = 0.0;
		self.dry_floor.finish();
		self.mix.finish();
	}

	/// One frame to collect, unless the blocks hold whole frames, one frame of
	/// window overlap, and the frames that wait.
	fn latency_samples(&self) -> usize {
		let collection_frames = usize::from(!self.is_low_latency);
		(collection_frames + 1 + self.retroactive_frames) * FRAME_SAMPLES
	}
}
