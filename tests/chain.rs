use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use mic_processor::dsp::Effect;
use mic_processor::engine::{
	ChainError, ChainProcessor, MAX_CHAIN_LATENCY_SAMPLES, MAX_EFFECTS, create_chain,
};

const BLOCK_SIZE: usize = 480;
const CROSSFADE_SAMPLES: usize = 480;
const FADE_SAMPLES: usize = 240;
const SETTLE_BLOCKS: usize = 4;

struct Gain(f32);

impl Effect for Gain {
	fn prepare(&mut self, _: usize) {}

	fn process(&mut self, block: &mut [f32]) {
		for sample in block {
			*sample *= self.0;
		}
	}

	fn reset(&mut self) {}

	fn latency_samples(&self) -> usize {
		0
	}
}

struct HardClip(f32);

impl Effect for HardClip {
	fn prepare(&mut self, _: usize) {}

	fn process(&mut self, block: &mut [f32]) {
		for sample in block {
			*sample = sample.clamp(-self.0, self.0);
		}
	}

	fn reset(&mut self) {}

	fn latency_samples(&self) -> usize {
		0
	}
}

struct ScaledDelay {
	length: usize,
	gain: f32,
	buffer: Vec<f32>,
	position: usize,
}

impl ScaledDelay {
	fn new(length: usize, gain: f32) -> Self {
		Self { length, gain, buffer: Vec::new(), position: 0 }
	}
}

impl Effect for ScaledDelay {
	fn prepare(&mut self, _: usize) {
		self.buffer = vec![0.0; self.length];
	}

	fn process(&mut self, block: &mut [f32]) {
		for sample in block {
			let delayed = std::mem::replace(&mut self.buffer[self.position], *sample);
			*sample = delayed * self.gain;
			self.position = (self.position + 1) % self.length;
		}
	}

	fn reset(&mut self) {
		self.buffer.fill(0.0);
	}

	fn latency_samples(&self) -> usize {
		self.length
	}
}

struct DropTracker(Arc<AtomicBool>);

impl Effect for DropTracker {
	fn prepare(&mut self, _: usize) {}

	fn process(&mut self, _: &mut [f32]) {}

	fn reset(&mut self) {}

	fn latency_samples(&self) -> usize {
		0
	}
}

impl Drop for DropTracker {
	fn drop(&mut self) {
		self.0.store(true, Ordering::SeqCst);
	}
}

struct ProcessCounter(Arc<AtomicUsize>);

impl Effect for ProcessCounter {
	fn prepare(&mut self, _: usize) {}

	fn process(&mut self, _: &mut [f32]) {
		self.0.fetch_add(1, Ordering::SeqCst);
	}

	fn reset(&mut self) {}

	fn latency_samples(&self) -> usize {
		0
	}
}

fn process_constant(
	processor: &mut ChainProcessor,
	value: f32,
	block_count: usize,
) -> Vec<f32> {
	let mut output = Vec::with_capacity(block_count * BLOCK_SIZE);
	for _ in 0..block_count {
		let mut block = vec![value; BLOCK_SIZE];
		processor.process(&mut block);
		output.extend_from_slice(&block);
	}
	output
}

fn process_impulse(processor: &mut ChainProcessor) -> Vec<f32> {
	let mut block = vec![0.0; BLOCK_SIZE];
	block[0] = 1.0;
	processor.process(&mut block);
	block
}

fn largest_step(samples: &[f32]) -> f32 {
	samples.windows(2).map(|pair| (pair[1] - pair[0]).abs()).fold(0.0, f32::max)
}

fn assert_close(actual: f32, expected: f32) {
	assert!((actual - expected).abs() < 1e-6, "{actual} is not {expected}");
}

#[test]
fn effects_run_in_chain_order() {
	let (mut controller, mut processor) = create_chain(BLOCK_SIZE);
	let gain = controller.add(0, Box::new(Gain(2.0))).unwrap();
	controller.add(1, Box::new(HardClip(0.5))).unwrap();

	let gain_then_clip = process_constant(&mut processor, 0.4, SETTLE_BLOCKS);
	controller.move_to(gain, 1).unwrap();
	let clip_then_gain = process_constant(&mut processor, 0.4, SETTLE_BLOCKS);

	assert_close(*gain_then_clip.last().unwrap(), 0.5);
	assert_close(*clip_then_gain.last().unwrap(), 0.8);
}

#[test]
fn processing_off_passes_the_dry_signal_with_the_chain_latency() {
	let delay_samples = 10;
	let (mut controller, mut processor) = create_chain(BLOCK_SIZE);
	controller.add(0, Box::new(ScaledDelay::new(delay_samples, 0.5))).unwrap();
	process_constant(&mut processor, 0.0, SETTLE_BLOCKS);

	controller.set_processing(false).unwrap();
	process_constant(&mut processor, 0.0, SETTLE_BLOCKS);
	let output = process_impulse(&mut processor);

	let mut expected = vec![0.0; BLOCK_SIZE];
	expected[delay_samples] = 1.0;
	assert_eq!(output, expected);
}

#[test]
fn bypassed_effect_keeps_the_timing_of_the_chain() {
	let delay_samples = 10;
	let (mut controller, mut processor) = create_chain(BLOCK_SIZE);
	let delay =
		controller.add(0, Box::new(ScaledDelay::new(delay_samples, 0.5))).unwrap();
	process_constant(&mut processor, 0.0, SETTLE_BLOCKS);

	controller.set_bypassed(delay, true).unwrap();
	process_constant(&mut processor, 0.0, SETTLE_BLOCKS);
	let output = process_impulse(&mut processor);

	let mut expected = vec![0.0; BLOCK_SIZE];
	expected[delay_samples] = 1.0;
	assert_eq!(output, expected);
	assert_eq!(controller.latency_samples(), delay_samples);
}

#[test]
fn bypassed_effect_and_processing_off_skip_the_effect() {
	let process_count = Arc::new(AtomicUsize::new(0));
	let (mut controller, mut processor) = create_chain(BLOCK_SIZE);
	let counter = controller
		.add(0, Box::new(ProcessCounter(Arc::clone(&process_count))))
		.unwrap();
	process_constant(&mut processor, 0.5, SETTLE_BLOCKS);

	controller.set_bypassed(counter, true).unwrap();
	process_constant(&mut processor, 0.5, SETTLE_BLOCKS);
	let count_after_bypass = process_count.load(Ordering::SeqCst);
	process_constant(&mut processor, 0.5, SETTLE_BLOCKS);
	let count_while_bypassed = process_count.load(Ordering::SeqCst);
	controller.set_bypassed(counter, false).unwrap();
	controller.set_processing(false).unwrap();
	process_constant(&mut processor, 0.5, SETTLE_BLOCKS);
	let count_after_processing_off = process_count.load(Ordering::SeqCst);
	process_constant(&mut processor, 0.5, SETTLE_BLOCKS);

	assert_eq!(count_while_bypassed, count_after_bypass);
	assert_eq!(process_count.load(Ordering::SeqCst), count_after_processing_off);
}

#[test]
fn unbypassed_effect_fades_in_without_its_stale_audio() {
	let (mut controller, mut processor) = create_chain(BLOCK_SIZE);
	let delay = controller.add(0, Box::new(ScaledDelay::new(10, 2.0))).unwrap();
	controller.set_bypassed(delay, true).unwrap();
	process_constant(&mut processor, 1.0, SETTLE_BLOCKS);
	process_constant(&mut processor, 0.0, SETTLE_BLOCKS);

	controller.set_bypassed(delay, false).unwrap();
	let resumed_in_silence = process_constant(&mut processor, 0.0, SETTLE_BLOCKS);
	let resumed = process_constant(&mut processor, 0.5, SETTLE_BLOCKS);

	assert!(resumed_in_silence.iter().all(|sample| *sample == 0.0));
	assert_close(*resumed.last().unwrap(), 1.0);
}

#[test]
fn processing_on_fades_in_without_the_stale_audio_of_the_effects() {
	let (mut controller, mut processor) = create_chain(BLOCK_SIZE);
	controller.add(0, Box::new(ScaledDelay::new(10, 2.0))).unwrap();
	process_constant(&mut processor, 1.0, SETTLE_BLOCKS);
	controller.set_processing(false).unwrap();
	process_constant(&mut processor, 1.0, 1);
	process_constant(&mut processor, 0.0, SETTLE_BLOCKS);

	controller.set_processing(true).unwrap();
	let resumed_in_silence = process_constant(&mut processor, 0.0, SETTLE_BLOCKS);
	let resumed = process_constant(&mut processor, 0.5, SETTLE_BLOCKS);

	assert!(resumed_in_silence.iter().all(|sample| *sample == 0.0));
	assert_close(*resumed.last().unwrap(), 1.0);
}

#[test]
fn bypass_switch_ramps_without_a_step() {
	let (mut controller, mut processor) = create_chain(BLOCK_SIZE);
	let gain = controller.add(0, Box::new(Gain(2.0))).unwrap();
	process_constant(&mut processor, 0.5, SETTLE_BLOCKS);

	controller.set_bypassed(gain, true).unwrap();
	let output = process_constant(&mut processor, 0.5, SETTLE_BLOCKS);

	assert_close(output[0], 1.0 - 0.5 / CROSSFADE_SAMPLES as f32);
	assert!(largest_step(&output) <= 0.5 / CROSSFADE_SAMPLES as f32 + 1e-6);
	assert_close(*output.last().unwrap(), 0.5);
}

#[test]
fn changing_the_effects_fades_out_and_back_in() {
	let (mut controller, mut processor) = create_chain(BLOCK_SIZE);
	process_constant(&mut processor, 0.5, 1);

	controller.add(0, Box::new(Gain(2.0))).unwrap();
	let output = process_constant(&mut processor, 0.5, SETTLE_BLOCKS);

	assert!(output.contains(&0.0), "the chain never faded out");
	assert!(largest_step(&output) <= 1.0 / FADE_SAMPLES as f32 + 1e-6);
	assert_close(*output.last().unwrap(), 1.0);
}

#[test]
fn replaced_effect_takes_its_place_with_its_new_latency() {
	let (mut controller, mut processor) = create_chain(BLOCK_SIZE);
	let delay = controller.add(0, Box::new(ScaledDelay::new(10, 0.5))).unwrap();
	controller.add(1, Box::new(Gain(2.0))).unwrap();
	process_constant(&mut processor, 0.0, SETTLE_BLOCKS);

	controller.replace(delay, Box::new(ScaledDelay::new(25, 0.5))).unwrap();
	process_constant(&mut processor, 0.0, SETTLE_BLOCKS);
	let replaced = process_impulse(&mut processor);
	controller.set_bypassed(delay, true).unwrap();
	process_constant(&mut processor, 0.0, SETTLE_BLOCKS);
	let bypassed = process_impulse(&mut processor);

	let mut expected = vec![0.0; BLOCK_SIZE];
	expected[25] = 1.0;
	assert_eq!(replaced, expected);
	expected[25] = 2.0;
	assert_eq!(bypassed, expected);
	assert_eq!(controller.latency_samples(), 25);
}

#[test]
fn removed_effect_is_released_on_the_ui_thread() {
	let is_dropped = Arc::new(AtomicBool::new(false));
	let (mut controller, mut processor) = create_chain(BLOCK_SIZE);
	let tracker =
		controller.add(0, Box::new(DropTracker(Arc::clone(&is_dropped)))).unwrap();
	process_constant(&mut processor, 0.0, SETTLE_BLOCKS);

	controller.remove(tracker).unwrap();
	process_constant(&mut processor, 0.0, SETTLE_BLOCKS);
	let is_dropped_by_audio_thread = is_dropped.load(Ordering::SeqCst);
	controller.release_removed_effects();

	assert!(!is_dropped_by_audio_thread, "the audio thread released the effect");
	assert!(is_dropped.load(Ordering::SeqCst));
}

#[test]
fn full_chain_rejects_another_effect() {
	let (mut controller, _processor) = create_chain(BLOCK_SIZE);
	for index in 0..MAX_EFFECTS {
		controller.add(index, Box::new(Gain(1.0))).unwrap();
	}

	assert_eq!(controller.add(0, Box::new(Gain(1.0))).err(), Some(ChainError::Full));
}

#[test]
fn effect_beyond_the_latency_limit_leaves_the_chain_unchanged() {
	let (mut controller, _processor) = create_chain(BLOCK_SIZE);
	let delay = controller.add(0, Box::new(ScaledDelay::new(10, 1.0))).unwrap();
	controller.add(1, Box::new(ScaledDelay::new(20, 1.0))).unwrap();
	let entries = controller.entries().to_vec();
	// With the other delays, each makes the chain one sample too long.
	let added = ScaledDelay::new(MAX_CHAIN_LATENCY_SAMPLES - 29, 1.0);
	let replacement = ScaledDelay::new(MAX_CHAIN_LATENCY_SAMPLES - 19, 1.0);

	let add_error = controller.add(0, Box::new(added)).err();
	let replace_error = controller.replace(delay, Box::new(replacement)).err();

	assert_eq!(add_error, Some(ChainError::LatencyTooLong));
	assert_eq!(replace_error, Some(ChainError::LatencyTooLong));
	assert_eq!(controller.entries(), entries);
	assert_eq!(controller.latency_samples(), 30);
}
