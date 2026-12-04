use std::f64::consts::TAU;
use std::sync::{Arc, LazyLock};

use super::smoothing::SmoothedValue;
use super::{Effect, Parameter, ParameterValues, SAMPLE_RATE, Unit, decibels_to_gain};

pub(super) static PARAMETERS: LazyLock<Vec<Parameter>> = LazyLock::new(|| {
	vec![
		Parameter::number("gain_db", "Gain", Unit::Decibels, (-60.0, 40.0), 0.0)
			.described("Multiplies the signal before the next effect. +6 dB doubles the amplitude, and -6 dB halves it. A change ramps over 20 ms, so that it never clicks."),
		Parameter::switch("invert_polarity", "Invert polarity", false)
			.described("Multiplies every sample by -1, which turns the waveform upside down. Alone it sounds the same. It matters only when the output is mixed with another recording of the same source."),
		Parameter::switch("remove_dc_offset", "Remove DC offset", false).described(
			"Removes a constant offset that some microphones add, with a high pass of the first order at 2 Hz. An offset wastes headroom and makes the gate and the compressor measure wrong levels. Sound at 20 Hz drops by 0.04 dB, and higher sound by less.",
		),
	]
});
const GAIN: usize = 0;
const INVERT_POLARITY: usize = 1;
const REMOVE_DC_OFFSET: usize = 2;

const DC_CUTOFF_HERTZ: f64 = 2.0;

pub(super) struct Preamp {
	values: Arc<ParameterValues>,
	gain: SmoothedValue,
	dc_filter: DcFilter,
	dc_filter_share: SmoothedValue,
}

impl Preamp {
	pub fn new(values: Arc<ParameterValues>) -> Self {
		Self {
			gain: SmoothedValue::new(signed_gain(&values)),
			dc_filter: DcFilter::default(),
			dc_filter_share: SmoothedValue::new(dc_filter_share(&values)),
			values,
		}
	}
}

fn dc_filter_share(values: &ParameterValues) -> f32 {
	f32::from(values.is_on(REMOVE_DC_OFFSET))
}

// The memory is in f64, because the pole is close to 1.
#[derive(Default)]
struct DcFilter {
	previous_input: f64,
	previous_output: f64,
}

impl DcFilter {
	fn pole() -> f64 {
		(-TAU * DC_CUTOFF_HERTZ / f64::from(SAMPLE_RATE)).exp()
	}

	fn next(&mut self, sample: f32, pole: f64) -> f32 {
		let input = f64::from(sample);
		let output = input - self.previous_input + pole * self.previous_output;
		self.previous_input = input;
		self.previous_output = output;
		#[expect(clippy::cast_possible_truncation, reason = "A sample fits in f32.")]
		let output = output as f32;
		output
	}
}

// The sign carries the polarity, so that a switch ramps through silence.
fn signed_gain(values: &ParameterValues) -> f32 {
	let gain = decibels_to_gain(values.get(GAIN));
	if values.is_on(INVERT_POLARITY) { -gain } else { gain }
}

impl Effect for Preamp {
	fn prepare(&mut self, _: usize) {}

	fn process(&mut self, block: &mut [f32]) {
		self.gain.set_target(signed_gain(&self.values));
		self.dc_filter_share.set_target(dc_filter_share(&self.values));
		if self.dc_filter_share.is_settled_at(0.0) {
			// A cleared filter turns on without a step.
			self.dc_filter = DcFilter::default();
			for sample in block {
				*sample *= self.gain.next();
			}
			return;
		}
		let pole = DcFilter::pole();
		for sample in block {
			let filtered = self.dc_filter.next(*sample, pole);
			let share = self.dc_filter_share.next();
			*sample = (*sample + (filtered - *sample) * share) * self.gain.next();
		}
	}

	fn reset(&mut self) {
		self.gain.finish();
		self.dc_filter_share.finish();
		self.dc_filter = DcFilter::default();
	}

	fn latency_samples(&self) -> usize {
		0
	}
}
