use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

use super::PluginInstance;
use crate::dsp::Effect;

// An activation waits for the audio thread to leave a block, which takes far less
// than a second at every block size.
const ACTIVATION_WAIT_ATTEMPTS: u32 = 1000;
const ACTIVATION_WAIT_INTERVAL: Duration = Duration::from_millis(1);

pub(super) struct SharedInstance {
	instance: Box<dyn PluginInstance>,
	is_in_use: AtomicBool,
	has_failed_activation: AtomicBool,
	activated_block_size: AtomicUsize,
}

impl SharedInstance {
	pub fn new(instance: Box<dyn PluginInstance>) -> Self {
		Self {
			instance,
			is_in_use: AtomicBool::new(false),
			has_failed_activation: AtomicBool::new(false),
			activated_block_size: AtomicUsize::new(0),
		}
	}

	pub fn instance(&self) -> &dyn PluginInstance {
		self.instance.as_ref()
	}

	pub fn has_failed_activation(&self) -> bool {
		self.has_failed_activation.load(Ordering::Relaxed)
	}

	fn try_enter(&self) -> bool {
		// Acquire pairs with the Release of `leave`, so that this thread sees every
		// write of the thread that held the instance before.
		self.is_in_use
			.compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
			.is_ok()
	}

	fn leave(&self) {
		self.is_in_use.store(false, Ordering::Release);
	}

	fn activate(&self, block_size: usize) {
		let has_entered = (0..ACTIVATION_WAIT_ATTEMPTS).any(|_| {
			self.try_enter() || {
				thread::sleep(ACTIVATION_WAIT_INTERVAL);
				false
			}
		});
		if !has_entered {
			self.has_failed_activation.store(true, Ordering::Relaxed);
			return;
		}
		// SAFETY: The flag keeps `process` out until `leave`.
		let is_active = unsafe { self.instance.activate(block_size) };
		self.activated_block_size
			.store(if is_active { block_size } else { 0 }, Ordering::Relaxed);
		self.has_failed_activation.store(!is_active, Ordering::Relaxed);
		self.leave();
	}

	/// Leaves the block unprocessed while the UI thread activates the plugin.
	fn process(&self, block: &mut [f32]) {
		if !self.try_enter() {
			return;
		}
		if self.activated_block_size.load(Ordering::Relaxed) == block.len() {
			// SAFETY: The flag keeps `activate` and other calls out until `leave`,
			// and the plugin accepted this block size.
			unsafe { self.instance.process(block) };
		}
		self.leave();
	}
}

/// The effect that the chain runs for a plugin. Several effects can share one
/// plugin, because the chain replaces an effect with a new one.
pub(super) struct PluginEffect {
	shared: Arc<SharedInstance>,
}

impl PluginEffect {
	pub fn new(shared: Arc<SharedInstance>) -> Self {
		Self { shared }
	}
}

impl Effect for PluginEffect {
	fn prepare(&mut self, block_size: usize) {
		self.shared.activate(block_size);
	}

	fn process(&mut self, block: &mut [f32]) {
		self.shared.process(block);
	}

	// Suspending a plugin allocates, so a reset keeps its state.
	fn reset(&mut self) {}

	fn latency_samples(&self) -> usize {
		self.shared.instance().latency_samples()
	}
}

/// The channels that a plugin processes, for a chain that is mono.
pub(super) struct ChannelBuffers {
	inputs: Vec<Vec<f32>>,
	outputs: Vec<Vec<f32>>,
	input_pointers: Vec<*mut f32>,
	output_pointers: Vec<*mut f32>,
}

// SAFETY: The pointers point into the vectors of the same value, which move with it.
unsafe impl Send for ChannelBuffers {}

impl ChannelBuffers {
	pub fn new(input_count: usize, output_count: usize, block_size: usize) -> Self {
		let mut inputs = vec![vec![0.0; block_size]; input_count];
		let mut outputs = vec![vec![0.0; block_size]; output_count];
		let input_pointers = inputs.iter_mut().map(Vec::as_mut_ptr).collect();
		let output_pointers = outputs.iter_mut().map(Vec::as_mut_ptr).collect();
		Self { inputs, outputs, input_pointers, output_pointers }
	}

	pub fn empty() -> Self {
		Self::new(0, 0, 0)
	}

	pub fn input_count(&self) -> usize {
		self.inputs.len()
	}

	pub fn output_count(&self) -> usize {
		self.outputs.len()
	}

	pub fn input_pointers(&mut self) -> *mut *mut f32 {
		self.input_pointers.as_mut_ptr()
	}

	pub fn output_pointers(&mut self) -> *mut *mut f32 {
		self.output_pointers.as_mut_ptr()
	}

	/// Copies the mono block into every input channel and clears the outputs, because
	/// some plugins add to their outputs.
	pub fn spread(&mut self, block: &[f32]) {
		for channel in &mut self.inputs {
			channel[..block.len()].copy_from_slice(block);
		}
		for channel in &mut self.outputs {
			channel[..block.len()].fill(0.0);
		}
	}

	/// Writes the mean of the output channels, which keeps a mono signal at its level
	/// and cancels only what a plugin adds as stereo width.
	pub fn mix_into(&self, block: &mut [f32]) {
		let Some((first, others)) = self.outputs.split_first() else {
			return;
		};
		block.copy_from_slice(&first[..block.len()]);
		for channel in others {
			for (sample, channel_sample) in block.iter_mut().zip(channel) {
				*sample += channel_sample;
			}
		}
		let share = 1.0 / self.outputs.len() as f32;
		if self.outputs.len() > 1 {
			for sample in block.iter_mut() {
				*sample *= share;
			}
		}
	}
}
