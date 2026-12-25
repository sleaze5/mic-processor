use rtrb::{Consumer, Producer, RingBuffer};

use super::PROCESSING_SAMPLE_RATE;

// Finer than one column of a wide window.
const SPAN_MILLISECONDS: usize = 2;
pub const WAVEFORM_SPAN_SAMPLES: usize =
	PROCESSING_SAMPLE_RATE as usize * SPAN_MILLISECONDS / 1000;
const QUEUE_CAPACITY_SPANS: usize =
	PROCESSING_SAMPLE_RATE as usize / WAVEFORM_SPAN_SAMPLES;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SampleRange {
	pub minimum: f32,
	pub maximum: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WaveformSpan {
	pub mixed_input: SampleRange,
	pub processed_output: SampleRange,
}

pub(crate) struct WaveformProducer {
	range: SampleRange,
	sample_count: usize,
	queue: Producer<SampleRange>,
}

impl WaveformProducer {
	pub fn record(&mut self, samples: &[f32]) {
		for &sample in samples {
			if self.sample_count == 0 {
				self.range = SampleRange { minimum: sample, maximum: sample };
			} else {
				self.range.minimum = self.range.minimum.min(sample);
				self.range.maximum = self.range.maximum.max(sample);
			}
			self.sample_count += 1;
			if self.sample_count == WAVEFORM_SPAN_SAMPLES {
				// A full queue loses the span, which only the picture misses.
				let _ = self.queue.push(self.range);
				self.sample_count = 0;
			}
		}
	}
}

pub(crate) struct Waveforms {
	mixed_input: Consumer<SampleRange>,
	processed_output: Consumer<SampleRange>,
}

impl Waveforms {
	pub fn take_span(&mut self) -> Option<WaveformSpan> {
		if self.mixed_input.is_empty() || self.processed_output.is_empty() {
			return None;
		}
		Some(WaveformSpan {
			mixed_input: self.mixed_input.pop().ok()?,
			processed_output: self.processed_output.pop().ok()?,
		})
	}
}

pub(crate) fn create_waveforms() -> (WaveformProducer, WaveformProducer, Waveforms) {
	let (mixed_queue, mixed_input) = RingBuffer::new(QUEUE_CAPACITY_SPANS);
	let (processed_queue, processed_output) = RingBuffer::new(QUEUE_CAPACITY_SPANS);
	let producer = |queue| WaveformProducer {
		range: SampleRange::default(),
		sample_count: 0,
		queue,
	};
	(
		producer(mixed_queue),
		producer(processed_queue),
		Waveforms { mixed_input, processed_output },
	)
}
