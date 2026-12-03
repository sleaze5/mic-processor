use std::fmt;

use rtrb::{Consumer, Producer, RingBuffer};

use super::PROCESSING_SAMPLE_RATE;
use crate::dsp::Effect;

pub const MAX_EFFECTS: usize = 32;
/// The bypass path of the whole chain can delay up to 1 second.
pub const MAX_CHAIN_LATENCY_SAMPLES: usize = PROCESSING_SAMPLE_RATE as usize;
/// A bypass switch crossfades over 10 ms. The dry path and the effect output
/// are aligned, so the crossfade sums two copies of one signal.
const CROSSFADE_SAMPLES: usize = 480;
/// A change of the effects or their order fades the chain out and back in over
/// 5 ms each way, because the timing of the output changes.
const FADE_SAMPLES: usize = 240;
/// A switch of the profile removes every effect, and adds and bypasses as many.
const COMMAND_CAPACITY: usize = 4 * MAX_EFFECTS;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EffectId(u64);

/// One effect in the chain, as the UI thread sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChainEntry {
	pub id: EffectId,
	pub latency_samples: usize,
	pub is_bypassed: bool,
}

/// Creates the two halves of an effect chain for blocks of up to
/// `max_block_size` samples. The UI thread owns the controller, and the capture
/// thread owns the processor.
pub fn create_chain(max_block_size: usize) -> (ChainController, ChainProcessor) {
	let (command_producer, command_consumer) = RingBuffer::new(COMMAND_CAPACITY);
	let (retired_producer, retired_consumer) = RingBuffer::new(COMMAND_CAPACITY);
	let controller = ChainController {
		commands: command_producer,
		retired_slots: retired_consumer,
		entries: Vec::with_capacity(MAX_EFFECTS),
		next_id: 0,
		is_processing: true,
		max_block_size,
	};
	let processor = ChainProcessor {
		commands: command_consumer,
		retired_slots: retired_producer,
		slots: Vec::with_capacity(MAX_EFFECTS),
		scratch: vec![0.0; max_block_size],
		dry: vec![0.0; max_block_size],
		dry_delay: DelayLine::with_length(0, MAX_CHAIN_LATENCY_SAMPLES),
		processing: Crossfade::settled(true),
		fade: Fade::Open,
	};
	(controller, processor)
}

/// Changes the chain from the UI thread. Each change reaches the audio thread
/// through a bounded queue. Effects are prepared here, and removed effects come
/// back here to be released, so that the audio thread never allocates or frees.
pub struct ChainController {
	commands: Producer<ChainCommand>,
	retired_slots: Consumer<Slot>,
	entries: Vec<ChainEntry>,
	next_id: u64,
	is_processing: bool,
	max_block_size: usize,
}

impl ChainController {
	pub fn entries(&self) -> &[ChainEntry] {
		&self.entries
	}

	pub fn is_processing(&self) -> bool {
		self.is_processing
	}

	/// The delay of the chain. A bypassed effect keeps its delay, so that
	/// bypass switches never change the timing.
	pub fn latency_samples(&self) -> usize {
		self.entries.iter().map(|entry| entry.latency_samples).sum()
	}

	pub fn add(
		&mut self,
		index: usize,
		effect: Box<dyn Effect>,
	) -> Result<EffectId, ChainError> {
		if self.entries.len() == MAX_EFFECTS {
			return Err(ChainError::Full);
		}
		let id = EffectId(self.next_id);
		let slot = self.prepare_slot(id, effect, self.latency_samples(), false)?;
		let latency_samples = slot.latency_samples();
		let index = index.min(self.entries.len());
		self.send(ChainCommand::Add { index, slot })?;
		self.next_id += 1;
		self.entries
			.insert(index, ChainEntry { id, latency_samples, is_bypassed: false });
		Ok(id)
	}

	/// Puts a newly prepared effect in the place of a running one, such as after a
	/// change of its latency. Its bypass state stays.
	pub fn replace(
		&mut self,
		id: EffectId,
		effect: Box<dyn Effect>,
	) -> Result<(), ChainError> {
		let index = self.index_of(id)?;
		let entry = self.entries[index];
		let other_latency_samples = self.latency_samples() - entry.latency_samples;
		let slot =
			self.prepare_slot(id, effect, other_latency_samples, entry.is_bypassed)?;
		let latency_samples = slot.latency_samples();
		self.send(ChainCommand::Replace(slot))?;
		self.entries[index].latency_samples = latency_samples;
		Ok(())
	}

	pub fn remove(&mut self, id: EffectId) -> Result<(), ChainError> {
		let index = self.index_of(id)?;
		self.send(ChainCommand::Remove(id))?;
		self.entries.remove(index);
		Ok(())
	}

	/// Moves an effect to `index` in the chain. The moved effect forgets its
	/// state, because its input changes.
	pub fn move_to(&mut self, id: EffectId, index: usize) -> Result<(), ChainError> {
		let current_index = self.index_of(id)?;
		let index = index.min(self.entries.len() - 1);
		self.send(ChainCommand::Move { id, index })?;
		let entry = self.entries.remove(current_index);
		self.entries.insert(index, entry);
		Ok(())
	}

	/// A bypassed effect keeps processing, so that its state stays current and
	/// turning it back on is seamless. Remove an effect to free its CPU time.
	pub fn set_bypassed(
		&mut self,
		id: EffectId,
		is_bypassed: bool,
	) -> Result<(), ChainError> {
		let index = self.index_of(id)?;
		self.send(ChainCommand::SetBypassed { id, is_bypassed })?;
		self.entries[index].is_bypassed = is_bypassed;
		Ok(())
	}

	/// Turns processing off or on. Off passes the dry signal, delayed like the
	/// chain, while the effects keep processing.
	pub fn set_processing(&mut self, is_processing: bool) -> Result<(), ChainError> {
		self.send(ChainCommand::SetProcessing(is_processing))?;
		self.is_processing = is_processing;
		Ok(())
	}

	/// Releases the effects that the audio thread removed. Call it regularly on
	/// the UI thread.
	pub fn release_removed_effects(&mut self) {
		while self.retired_slots.pop().is_ok() {}
	}

	/// Prepares an effect for a chain whose other effects delay the signal by
	/// `other_latency_samples`.
	fn prepare_slot(
		&self,
		id: EffectId,
		mut effect: Box<dyn Effect>,
		other_latency_samples: usize,
		is_bypassed: bool,
	) -> Result<Slot, ChainError> {
		effect.prepare(self.max_block_size);
		let latency_samples = effect.latency_samples();
		if other_latency_samples + latency_samples > MAX_CHAIN_LATENCY_SAMPLES {
			return Err(ChainError::LatencyTooLong);
		}
		Ok(Slot {
			id,
			effect,
			dry_delay: DelayLine::with_length(latency_samples, latency_samples),
			wet: Crossfade::settled(!is_bypassed),
		})
	}

	fn index_of(&self, id: EffectId) -> Result<usize, ChainError> {
		self.entries
			.iter()
			.position(|entry| entry.id == id)
			.ok_or(ChainError::UnknownEffect)
	}

	fn send(&mut self, command: ChainCommand) -> Result<(), ChainError> {
		self.release_removed_effects();
		self.commands.push(command).map_err(|_| ChainError::Busy)
	}
}

/// Runs the effects on each block on the capture thread.
pub struct ChainProcessor {
	commands: Consumer<ChainCommand>,
	retired_slots: Producer<Slot>,
	slots: Vec<Slot>,
	scratch: Vec<f32>,
	dry: Vec<f32>,
	/// Delays the dry signal by the latency of the chain, for processing off.
	dry_delay: DelayLine,
	processing: Crossfade,
	fade: Fade,
}

impl ChainProcessor {
	/// Processes one block of at most the maximum block size in place.
	pub fn process(&mut self, block: &mut [f32]) {
		self.apply_switches();
		// While processing stays on and the chain adds no delay, the dry signal is
		// unused and holds no state.
		let needs_dry =
			!(self.processing.is_settled_wet() && self.dry_delay.length == 0);
		let dry = &mut self.dry[..block.len()];
		if needs_dry {
			dry.copy_from_slice(block);
			self.dry_delay.process(dry);
		}
		for slot in &mut self.slots {
			slot.process(block, &mut self.scratch[..block.len()]);
		}
		if needs_dry {
			self.processing.mix(block, dry);
		}
		self.apply_fade(block);
	}

	/// Applies switches at once. A change of the effects or their order waits
	/// for the chain to fade out.
	fn apply_switches(&mut self) {
		while let Ok(command) = self.commands.peek() {
			if command.changes_effects() {
				if self.fade == Fade::Open {
					self.fade = Fade::Closing(FADE_SAMPLES);
				}
				return;
			}
			if let Ok(command) = self.commands.pop() {
				self.apply(command);
			}
		}
	}

	fn apply_fade(&mut self, block: &mut [f32]) {
		match self.fade {
			Fade::Open => {},
			Fade::Closing(mut remaining) => {
				for sample in block.iter_mut() {
					*sample *= remaining as f32 / FADE_SAMPLES as f32;
					remaining = remaining.saturating_sub(1);
				}
				if remaining == 0 {
					self.apply_changes();
					self.fade = Fade::Opening(0);
				} else {
					self.fade = Fade::Closing(remaining);
				}
			},
			Fade::Opening(mut elapsed) => {
				for sample in block.iter_mut() {
					*sample *= elapsed as f32 / FADE_SAMPLES as f32;
					elapsed = (elapsed + 1).min(FADE_SAMPLES);
				}
				self.fade = if elapsed == FADE_SAMPLES {
					Fade::Open
				} else {
					Fade::Opening(elapsed)
				};
			},
		}
	}

	/// Applies every queued change of the effects or their order while the
	/// chain is silent.
	fn apply_changes(&mut self) {
		while let Ok(command) = self.commands.pop() {
			self.apply(command);
		}
		let latency_samples = self.slots.iter().map(Slot::latency_samples).sum();
		self.dry_delay.reset_with_length(latency_samples);
	}

	fn apply(&mut self, command: ChainCommand) {
		match command {
			ChainCommand::Add { index, slot } => {
				self.slots.insert(index.min(self.slots.len()), slot);
			},
			ChainCommand::Replace(slot) => {
				if let Some(current) =
					self.slots.iter_mut().find(|current| current.id == slot.id)
				{
					let replaced = std::mem::replace(current, slot);
					// The push succeeds for the same reason as below.
					let _ = self.retired_slots.push(replaced);
				}
			},
			ChainCommand::Remove(id) => {
				if let Some(index) = self.slots.iter().position(|slot| slot.id == id) {
					let slot = self.slots.remove(index);
					// The controller drains the queue before each command, and the queue
					// holds more entries than the chain, so the push always succeeds.
					let _ = self.retired_slots.push(slot);
				}
			},
			ChainCommand::Move { id, index } => {
				if let Some(current_index) =
					self.slots.iter().position(|slot| slot.id == id)
				{
					let mut slot = self.slots.remove(current_index);
					slot.effect.reset();
					self.slots.insert(index.min(self.slots.len()), slot);
				}
			},
			ChainCommand::SetBypassed { id, is_bypassed } => {
				if let Some(slot) = self.slots.iter_mut().find(|slot| slot.id == id) {
					slot.wet.set_target(!is_bypassed);
				}
			},
			ChainCommand::SetProcessing(is_processing) => {
				self.processing.set_target(is_processing);
			},
		}
	}
}

enum ChainCommand {
	Add { index: usize, slot: Slot },
	Replace(Slot),
	Remove(EffectId),
	Move { id: EffectId, index: usize },
	SetBypassed { id: EffectId, is_bypassed: bool },
	SetProcessing(bool),
}

impl ChainCommand {
	/// Whether the command changes the effects or their order, which changes the
	/// timing of the output.
	fn changes_effects(&self) -> bool {
		!matches!(self, Self::SetBypassed { .. } | Self::SetProcessing(_))
	}
}

struct Slot {
	id: EffectId,
	effect: Box<dyn Effect>,
	/// Delays the dry signal by the latency of the effect, for bypass.
	dry_delay: DelayLine,
	wet: Crossfade,
}

impl Slot {
	fn latency_samples(&self) -> usize {
		self.dry_delay.length
	}

	fn process(&mut self, block: &mut [f32], dry: &mut [f32]) {
		// An effect that is on and adds no delay needs no dry signal.
		if self.wet.is_settled_wet() && self.dry_delay.length == 0 {
			self.effect.process(block);
			return;
		}
		dry.copy_from_slice(block);
		self.dry_delay.process(dry);
		self.effect.process(block);
		self.wet.mix(block, dry);
	}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fade {
	Open,
	Closing(usize),
	Opening(usize),
}

/// A linear crossfade between a processed and a dry signal. The position
/// counts samples from all dry, at 0, to all processed.
struct Crossfade {
	position: usize,
	target_position: usize,
}

impl Crossfade {
	fn settled(is_wet: bool) -> Self {
		let position = Self::position_for(is_wet);
		Self { position, target_position: position }
	}

	fn position_for(is_wet: bool) -> usize {
		if is_wet { CROSSFADE_SAMPLES } else { 0 }
	}

	fn is_settled_wet(&self) -> bool {
		self.position == CROSSFADE_SAMPLES && self.target_position == CROSSFADE_SAMPLES
	}

	fn set_target(&mut self, is_wet: bool) {
		self.target_position = Self::position_for(is_wet);
	}

	fn mix(&mut self, wet: &mut [f32], dry: &[f32]) {
		if self.position == self.target_position {
			if self.position == 0 {
				wet.copy_from_slice(dry);
			}
			return;
		}
		for (wet_sample, dry_sample) in wet.iter_mut().zip(dry) {
			if self.position < self.target_position {
				self.position += 1;
			} else if self.position > self.target_position {
				self.position -= 1;
			}
			let wet_share = self.position as f32 / CROSSFADE_SAMPLES as f32;
			*wet_sample = *wet_sample * wet_share + *dry_sample * (1.0 - wet_share);
		}
	}
}

/// A fixed delay, allocated once with its largest length.
struct DelayLine {
	buffer: Vec<f32>,
	length: usize,
	position: usize,
}

impl DelayLine {
	fn with_length(length: usize, capacity: usize) -> Self {
		Self { buffer: vec![0.0; capacity], length, position: 0 }
	}

	fn reset_with_length(&mut self, length: usize) {
		self.length = length.min(self.buffer.len());
		self.position = 0;
		self.buffer.fill(0.0);
	}

	fn process(&mut self, samples: &mut [f32]) {
		if self.length == 0 {
			return;
		}
		for sample in samples {
			let delayed = std::mem::replace(&mut self.buffer[self.position], *sample);
			*sample = delayed;
			self.position += 1;
			if self.position == self.length {
				self.position = 0;
			}
		}
	}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChainError {
	Full,
	LatencyTooLong,
	UnknownEffect,
	/// The audio thread has not taken the earlier changes yet.
	Busy,
}

impl fmt::Display for ChainError {
	fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
		match self {
			Self::Full => {
				write!(formatter, "The chain holds at most {MAX_EFFECTS} effects.")
			},
			Self::LatencyTooLong => formatter
				.write_str("The chain can delay the signal by at most 1 second."),
			Self::UnknownEffect => {
				formatter.write_str("The effect is no longer in the chain.")
			},
			Self::Busy => formatter.write_str("The chain is busy. Try again."),
		}
	}
}

impl std::error::Error for ChainError {}
