use rtrb::{Consumer, Producer, RingBuffer};

/// One span of the waveforms lasts 2 ms, finer than a column of a wide dock, so
/// that the picture keeps the same detail at every block size.
pub const WAVEFORM_SPAN_SAMPLES: usize = 96;
/// The audio threads can be 1 second ahead of the UI before spans are lost.
const QUEUE_CAPACITY_SPANS: usize = 500;

/// The lowest and the highest sample of a signal in one span.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SampleRange {
	pub minimum: f32,
	pub maximum: f32,
}

/// The same 2 ms of both signal taps.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WaveformSpan {
	pub mixed_input: SampleRange,
	pub processed_output: SampleRange,
}

/// Measures one signal tap on the capture thread.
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
				// When the UI is behind, the span is lost. Only the picture misses it.
				let _ = self.queue.push(self.range);
				self.sample_count = 0;
			}
		}
	}
}

/// The waveforms of both signal taps, on the UI thread.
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
