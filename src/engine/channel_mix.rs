use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use serde::{Deserialize, Serialize};

/// The percentage weights that mix the channels of the input device into mono.
///
/// The weights need not add up to 100. Mixing scales the nonzero weights so that
/// they add up to 100%, and a mix with only zero weights is silent.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "Vec<f32>", into = "Vec<f32>")]
pub struct ChannelMix {
	weights: Vec<f32>,
}

impl ChannelMix {
	pub const MAX_WEIGHT: f32 = 100.0;

	pub fn equal(channel_count: usize) -> Self {
		Self { weights: vec![Self::MAX_WEIGHT / channel_count as f32; channel_count] }
	}

	pub fn single_channel(channel_index: usize, channel_count: usize) -> Self {
		let mut weights = vec![0.0; channel_count];
		weights[channel_index] = Self::MAX_WEIGHT;
		Self { weights }
	}

	pub fn from_weights(weights: Vec<f32>) -> Result<Self, InvalidChannelWeight> {
		match weights
			.iter()
			.position(|weight| !(0.0..=Self::MAX_WEIGHT).contains(weight))
		{
			Some(channel_index) => Err(InvalidChannelWeight { channel_index }),
			None => Ok(Self { weights }),
		}
	}

	pub fn weights(&self) -> &[f32] {
		&self.weights
	}

	pub fn channel_count(&self) -> usize {
		self.weights.len()
	}

	/// The share of each channel in the mono signal, in percent.
	pub fn effective_percentages(&self) -> Vec<f32> {
		self.gains().into_iter().map(|gain| gain * 100.0).collect()
	}

	/// The factor that mixing applies to each channel. The factors add up to 1,
	/// or are all 0.
	pub(crate) fn gains(&self) -> Vec<f32> {
		let weight_sum: f32 = self.weights.iter().sum();
		if weight_sum == 0.0 {
			return vec![0.0; self.weights.len()];
		}
		self.weights.iter().map(|weight| weight / weight_sum).collect()
	}
}

/// The gains of the channel mix that the UI thread changes while the route
/// runs. The capture thread reads them at the start of each packet.
pub(crate) struct SharedChannelMix {
	gains: Box<[AtomicU32]>,
	generation: AtomicU32,
}

impl SharedChannelMix {
	pub fn new(mix: &ChannelMix) -> Self {
		let gains = mix
			.gains()
			.into_iter()
			.map(|gain| AtomicU32::new(gain.to_bits()))
			.collect();
		Self { gains, generation: AtomicU32::new(0) }
	}

	pub fn channel_count(&self) -> usize {
		self.gains.len()
	}

	/// Stores the gains of `mix`, which must have the same channel count.
	pub fn store(&self, mix: &ChannelMix) {
		for (slot, gain) in self.gains.iter().zip(mix.gains()) {
			slot.store(gain.to_bits(), Ordering::Relaxed);
		}
		// The release pairs with the acquire in `ChannelMixer::follow_changes`, so
		// the capture thread sees the gains of the generation that it reads.
		self.generation.fetch_add(1, Ordering::Release);
	}
}

/// Mixes frames into mono. When the channel mix changes, each gain ramps to its
/// new value over 20 ms, so that the change does not click.
pub(crate) struct ChannelMixer {
	shared: Arc<SharedChannelMix>,
	seen_generation: u32,
	gains: Vec<f32>,
	steps: Vec<f32>,
	targets: Vec<f32>,
	ramp_frames: usize,
	remaining_ramp_frames: usize,
}

impl ChannelMixer {
	pub fn new(shared: Arc<SharedChannelMix>, sample_rate: u32) -> Self {
		let gains: Vec<f32> = shared
			.gains
			.iter()
			.map(|gain| f32::from_bits(gain.load(Ordering::Relaxed)))
			.collect();
		Self {
			seen_generation: shared.generation.load(Ordering::Acquire),
			steps: vec![0.0; gains.len()],
			targets: gains.clone(),
			gains,
			ramp_frames: (sample_rate / 50) as usize,
			remaining_ramp_frames: 0,
			shared,
		}
	}

	/// Starts a ramp to the gains that the UI thread stored last.
	pub fn follow_changes(&mut self) {
		let generation = self.shared.generation.load(Ordering::Acquire);
		if generation == self.seen_generation {
			return;
		}
		self.seen_generation = generation;
		for (index, shared_gain) in self.shared.gains.iter().enumerate() {
			self.targets[index] = f32::from_bits(shared_gain.load(Ordering::Relaxed));
			self.steps[index] =
				(self.targets[index] - self.gains[index]) / self.ramp_frames as f32;
		}
		self.remaining_ramp_frames = self.ramp_frames;
	}

	/// The gains for the next frame.
	pub fn next_gains(&mut self) -> &[f32] {
		if self.remaining_ramp_frames > 0 {
			self.remaining_ramp_frames -= 1;
			if self.remaining_ramp_frames == 0 {
				self.gains.copy_from_slice(&self.targets);
			} else {
				for (gain, step) in self.gains.iter_mut().zip(&self.steps) {
					*gain += step;
				}
			}
		}
		&self.gains
	}
}

impl TryFrom<Vec<f32>> for ChannelMix {
	type Error = InvalidChannelWeight;

	fn try_from(weights: Vec<f32>) -> Result<Self, Self::Error> {
		Self::from_weights(weights)
	}
}

impl From<ChannelMix> for Vec<f32> {
	fn from(mix: ChannelMix) -> Self {
		mix.weights
	}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidChannelWeight {
	pub channel_index: usize,
}

impl fmt::Display for InvalidChannelWeight {
	fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
		write!(
			formatter,
			"the weight of channel {} is not between 0 and 100",
			self.channel_index + 1
		)
	}
}

impl std::error::Error for InvalidChannelWeight {}
