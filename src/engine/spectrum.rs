//! The spectra of both signal taps. The capture thread only copies the audio of
//! each block while the UI asks for spectra. The UI thread runs the transforms.

use std::f32::consts::PI;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use realfft::num_complex::Complex;
use realfft::{RealFftPlanner, RealToComplex};
use rtrb::{Consumer, Producer, RingBuffer};

use super::PROCESSING_SAMPLE_RATE;

/// 4096 samples last 85 ms and give bins of 11.7 Hz, fine enough for the
/// lowest notes of a voice.
const TRANSFORM_SAMPLES: usize = 4096;
/// A new spectrum every 1024 samples, about 47 per second. The windows overlap
/// by 75%, so that no part of the signal is missed.
const HOP_SAMPLES: usize = 1024;
pub const SPECTRUM_BINS: usize = TRANSFORM_SAMPLES / 2 + 1;
/// The capture thread can be 1 second ahead of the UI before audio is lost.
const QUEUE_CAPACITY_SAMPLES: usize = PROCESSING_SAMPLE_RATE as usize;
/// The level of a bin without energy, so that its logarithm stays finite.
pub const SPECTRUM_FLOOR_DECIBELS: f32 = -150.0;

/// The frequency at the middle of a bin.
#[expect(clippy::cast_precision_loss, reason = "Bin indices are small integers.")]
pub fn bin_frequency(bin: f32) -> f32 {
	bin * PROCESSING_SAMPLE_RATE as f32 / TRANSFORM_SAMPLES as f32
}

/// The level of each bin in dB, where a full-scale sine at the frequency of
/// the bin reads 0 dB.
#[derive(Clone, Debug, PartialEq)]
pub struct Spectrum {
	pub mixed_input: Vec<f32>,
	pub processed_output: Vec<f32>,
}

/// Copies the audio of both signal taps on the capture thread.
pub(crate) struct SpectrumFeed {
	mixed_input: Producer<f32>,
	processed_output: Producer<f32>,
	is_enabled: Arc<AtomicBool>,
	/// The mixed input of this block went into its queue, so the processed output
	/// must follow.
	is_recording: bool,
}

impl SpectrumFeed {
	/// Copies a block before the chain. It copies nothing while no spectrum is
	/// shown, or when either queue lacks room for the whole block, so that both
	/// queues stay aligned.
	pub fn record_mixed_input(&mut self, block: &[f32]) {
		self.is_recording = self.is_enabled.load(Relaxed)
			&& self.mixed_input.slots() >= block.len()
			&& self.processed_output.slots() >= block.len();
		if self.is_recording {
			push(&mut self.mixed_input, block);
		}
	}

	/// Copies the same block after the chain.
	pub fn record_processed_output(&mut self, block: &[f32]) {
		if self.is_recording {
			push(&mut self.processed_output, block);
		}
	}
}

fn push(queue: &mut Producer<f32>, block: &[f32]) {
	if let Ok(chunk) = queue.write_chunk_uninit(block.len()) {
		chunk.fill_from_iter(block.iter().copied());
	}
}

/// Turns the audio of both signal taps into spectra on the UI thread.
pub struct Spectra {
	mixed_input: Analyzer,
	processed_output: Analyzer,
	is_enabled: Arc<AtomicBool>,
	/// The samples of each tap since the last spectrum.
	new_samples: usize,
	/// The samples of each tap since the start, up to a whole transform. A
	/// window that still holds the silence before the start would show the step
	/// into the signal as noise at every frequency.
	filled_samples: usize,
	transform: Arc<dyn RealToComplex<f32>>,
	window: Vec<f32>,
	windowed: Vec<f32>,
	bins: Vec<Complex<f32>>,
	scratch: Vec<Complex<f32>>,
}

impl Spectra {
	/// Starts or stops the copies on the capture thread. A new start forgets the
	/// old audio, so that the first spectrum is current.
	pub fn set_enabled(&mut self, is_enabled: bool) {
		if is_enabled && !self.is_enabled.load(Relaxed) {
			self.mixed_input.restart();
			self.processed_output.restart();
			self.new_samples = 0;
			self.filled_samples = 0;
		}
		self.is_enabled.store(is_enabled, Relaxed);
	}

	/// Analyzes the audio that arrived. Returns the loudest level of each bin over
	/// the new spectra, or `None` when no new spectrum exists.
	pub fn take_spectrum(&mut self) -> Option<Spectrum> {
		let mut spectrum = Spectrum {
			mixed_input: vec![SPECTRUM_FLOOR_DECIBELS; SPECTRUM_BINS],
			processed_output: vec![SPECTRUM_FLOOR_DECIBELS; SPECTRUM_BINS],
		};
		let mut has_spectrum = false;
		while self.collect_hop() {
			if self.filled_samples < TRANSFORM_SAMPLES {
				continue;
			}
			has_spectrum = true;
			self.transform_into(Tap::MixedInput, &mut spectrum.mixed_input);
			self.transform_into(Tap::ProcessedOutput, &mut spectrum.processed_output);
		}
		has_spectrum.then_some(spectrum)
	}

	/// Takes the same number of samples from both queues until one hop is
	/// complete, so that both taps stay aligned. Returns whether it is.
	fn collect_hop(&mut self) -> bool {
		let taken = (HOP_SAMPLES - self.new_samples)
			.min(self.mixed_input.queue.slots())
			.min(self.processed_output.queue.slots());
		self.mixed_input.take(taken);
		self.processed_output.take(taken);
		self.new_samples += taken;
		self.filled_samples = (self.filled_samples + taken).min(TRANSFORM_SAMPLES);
		if self.new_samples == HOP_SAMPLES {
			self.new_samples = 0;
			true
		} else {
			false
		}
	}

	fn transform_into(&mut self, tap: Tap, levels: &mut [f32]) {
		let analyzer = match tap {
			Tap::MixedInput => &self.mixed_input,
			Tap::ProcessedOutput => &self.processed_output,
		};
		for ((windowed, sample), weight) in
			self.windowed.iter_mut().zip(analyzer.history()).zip(&self.window)
		{
			*windowed = sample * weight;
		}
		// The buffers have the lengths that the plan asks for.
		let _ = self.transform.process_with_scratch(
			&mut self.windowed,
			&mut self.bins,
			&mut self.scratch,
		);
		// A sine of amplitude 1 gives a bin of the window sum over 2.
		let window_sum: f32 = self.window.iter().sum();
		let scale = 2.0 / window_sum;
		for (level, bin) in levels.iter_mut().zip(&self.bins) {
			let decibels = 20.0 * (bin.norm() * scale).max(1e-8).log10();
			*level = level.max(decibels);
		}
	}
}

#[derive(Clone, Copy)]
enum Tap {
	MixedInput,
	ProcessedOutput,
}

/// The newest samples of one signal tap, in a ring.
struct Analyzer {
	queue: Consumer<f32>,
	history: Vec<f32>,
	/// Where the next sample goes, which is also the oldest sample.
	position: usize,
}

impl Analyzer {
	fn new(queue: Consumer<f32>) -> Self {
		Self { queue, history: vec![0.0; TRANSFORM_SAMPLES], position: 0 }
	}

	fn restart(&mut self) {
		let queued = self.queue.slots();
		if let Ok(chunk) = self.queue.read_chunk(queued) {
			chunk.commit_all();
		}
		self.history.fill(0.0);
	}

	fn take(&mut self, count: usize) {
		if let Ok(chunk) = self.queue.read_chunk(count) {
			for sample in chunk {
				self.history[self.position] = sample;
				self.position = (self.position + 1) % TRANSFORM_SAMPLES;
			}
		}
	}

	/// The samples from the oldest to the newest.
	fn history(&self) -> impl Iterator<Item = &f32> {
		self.history[self.position..].iter().chain(&self.history[..self.position])
	}
}

pub(crate) fn create_spectra() -> (SpectrumFeed, Spectra) {
	let (mixed_producer, mixed_consumer) = RingBuffer::new(QUEUE_CAPACITY_SAMPLES);
	let (processed_producer, processed_consumer) =
		RingBuffer::new(QUEUE_CAPACITY_SAMPLES);
	let is_enabled = Arc::new(AtomicBool::new(false));
	let transform = RealFftPlanner::<f32>::new().plan_fft_forward(TRANSFORM_SAMPLES);
	let feed = SpectrumFeed {
		mixed_input: mixed_producer,
		processed_output: processed_producer,
		is_enabled: Arc::clone(&is_enabled),
		is_recording: false,
	};
	let spectra = Spectra {
		mixed_input: Analyzer::new(mixed_consumer),
		processed_output: Analyzer::new(processed_consumer),
		is_enabled,
		new_samples: 0,
		filled_samples: 0,
		window: hann_window(),
		windowed: transform.make_input_vec(),
		bins: transform.make_output_vec(),
		scratch: transform.make_scratch_vec(),
		transform,
	};
	(feed, spectra)
}

/// The side lobes of the Hann window stay 31 dB below a tone and fall by 18 dB
/// per octave, so that quiet sound beside a loud tone stays visible.
#[expect(clippy::cast_precision_loss, reason = "Sample indices are small integers.")]
fn hann_window() -> Vec<f32> {
	(0..TRANSFORM_SAMPLES)
		.map(|index| {
			let phase = 2.0 * PI * index as f32 / TRANSFORM_SAMPLES as f32;
			0.5 - 0.5 * phase.cos()
		})
		.collect()
}
