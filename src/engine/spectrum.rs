use std::f32::consts::PI;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use realfft::num_complex::Complex;
use realfft::{RealFftPlanner, RealToComplex};
use rtrb::{Consumer, Producer, RingBuffer};

use super::PROCESSING_SAMPLE_RATE;

// 85 ms with 11.7 Hz bins, fine enough for the lowest notes of a voice.
const TRANSFORM_SAMPLES: usize = 4096;
const HOP_SAMPLES: usize = TRANSFORM_SAMPLES / 4;
pub const SPECTRUM_BINS: usize = TRANSFORM_SAMPLES / 2 + 1;
const QUEUE_CAPACITY_SAMPLES: usize = PROCESSING_SAMPLE_RATE as usize;
pub const SPECTRUM_FLOOR_DECIBELS: f32 = -150.0;

#[expect(clippy::cast_precision_loss, reason = "Bin indices are small integers.")]
pub fn bin_frequency(bin: f32) -> f32 {
	bin * PROCESSING_SAMPLE_RATE as f32 / TRANSFORM_SAMPLES as f32
}

#[derive(Clone, Debug, PartialEq)]
pub struct Spectrum {
	pub mixed_input: Vec<f32>,
	pub processed_output: Vec<f32>,
}

pub(crate) struct SpectrumFeed {
	mixed_input: Producer<f32>,
	processed_output: Producer<f32>,
	is_enabled: Arc<AtomicBool>,
	is_recording: bool,
}

impl SpectrumFeed {
	pub fn record_mixed_input(&mut self, block: &[f32]) {
		self.is_recording = self.is_enabled.load(Relaxed)
			&& self.mixed_input.slots() >= block.len()
			&& self.processed_output.slots() >= block.len();
		if self.is_recording {
			push(&mut self.mixed_input, block);
		}
	}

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

pub struct Spectra {
	mixed_input: Analyzer,
	processed_output: Analyzer,
	is_enabled: Arc<AtomicBool>,
	new_samples: usize,
	// A window with the silence before the start shows the onset as broadband noise.
	filled_samples: usize,
	transform: Arc<dyn RealToComplex<f32>>,
	window: Vec<f32>,
	windowed: Vec<f32>,
	bins: Vec<Complex<f32>>,
	scratch: Vec<Complex<f32>>,
}

impl Spectra {
	pub fn set_enabled(&mut self, is_enabled: bool) {
		if is_enabled && !self.is_enabled.load(Relaxed) {
			self.mixed_input.restart();
			self.processed_output.restart();
			self.new_samples = 0;
			self.filled_samples = 0;
		}
		self.is_enabled.store(is_enabled, Relaxed);
	}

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

struct Analyzer {
	queue: Consumer<f32>,
	history: Vec<f32>,
	oldest_index: usize,
}

impl Analyzer {
	fn new(queue: Consumer<f32>) -> Self {
		Self { queue, history: vec![0.0; TRANSFORM_SAMPLES], oldest_index: 0 }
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
				self.history[self.oldest_index] = sample;
				self.oldest_index = (self.oldest_index + 1) % TRANSFORM_SAMPLES;
			}
		}
	}

	fn history(&self) -> impl Iterator<Item = &f32> {
		self.history[self.oldest_index..]
			.iter()
			.chain(&self.history[..self.oldest_index])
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

#[expect(clippy::cast_precision_loss, reason = "Sample indices are small integers.")]
fn hann_window() -> Vec<f32> {
	(0..TRANSFORM_SAMPLES)
		.map(|index| {
			let phase = 2.0 * PI * index as f32 / TRANSFORM_SAMPLES as f32;
			0.5 - 0.5 * phase.cos()
		})
		.collect()
}
