use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use rtrb::{Consumer, Producer, RingBuffer};

use super::PluginInstance;
use crate::dsp::Effect;

// An activation waits for the audio thread to leave a block, which takes far less
// than a second at every block size.
const ACTIVATION_WAIT_ATTEMPTS: u32 = 1000;
const ACTIVATION_WAIT_INTERVAL: Duration = Duration::from_millis(1);
// Bounds the parameter changes of one block. A change beyond them waits for the next
// block in the queue.
pub(super) const MAX_CHANGED_PARAMETERS: usize = 64;
// Holds the edits of many blocks, so that a fast drag on the UI thread never fills it.
const PARAMETER_QUEUE_CAPACITY: usize = 16 * MAX_CHANGED_PARAMETERS;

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
pub(super) struct InstanceEffect {
	shared: Arc<SharedInstance>,
}

impl InstanceEffect {
	pub fn new(shared: Arc<SharedInstance>) -> Self {
		Self { shared }
	}
}

impl Effect for InstanceEffect {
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

/// Creates the queue that passes the parameter changes of the UI thread to the audio
/// thread.
pub(super) fn parameter_changes<T>() -> (ChangeSender<T>, PendingChanges<T>) {
	let (producer, consumer) = RingBuffer::new(PARAMETER_QUEUE_CAPACITY);
	let sender = ChangeSender {
		changes: Mutex::new(producer),
		has_change: AtomicBool::new(false),
	};
	(sender, PendingChanges(consumer))
}

/// Passes parameter changes to the audio thread, and remembers that a value changed
/// until the UI thread takes the change.
pub(super) struct ChangeSender<T> {
	changes: Mutex<Producer<T>>,
	has_change: AtomicBool,
}

impl<T> ChangeSender<T> {
	/// Runs only on the UI thread, so the lock never waits for the audio thread.
	pub fn pass_to_processor(&self, change: T) {
		let mut changes = self.changes.lock().unwrap_or_else(PoisonError::into_inner);
		// A full queue drops the change. The plugin keeps the value, and the next edit
		// of the parameter passes it again.
		let _ = changes.push(change);
		self.mark_change();
	}

	pub fn mark_change(&self) {
		self.has_change.store(true, Ordering::Relaxed);
	}

	/// Whether a value changed since the last call.
	pub fn take_change(&self) -> bool {
		self.has_change.swap(false, Ordering::Relaxed)
	}
}

/// The parameter changes that wait for the audio thread.
pub(super) struct PendingChanges<T>(Consumer<T>);

impl<T: Copy> PendingChanges<T> {
	/// Passes the waiting changes to `accept` until it refuses one, which then waits for
	/// the next block.
	pub fn take_for_block(&mut self, mut accept: impl FnMut(T) -> bool) {
		for _ in 0..MAX_CHANGED_PARAMETERS {
			let Ok(change) = self.0.peek().copied() else {
				return;
			};
			if !accept(change) {
				return;
			}
			// The peek succeeded, so the pop does too.
			let _ = self.0.pop();
		}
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
		if others.is_empty() {
			return;
		}
		let share = 1.0 / self.outputs.len() as f32;
		for sample in block.iter_mut() {
			*sample *= share;
		}
	}
}
