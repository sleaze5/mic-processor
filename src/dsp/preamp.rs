use std::f64::consts::TAU;
use std::sync::{Arc, LazyLock};

use super::smoothing::SmoothedValue;
use super::{Effect, Parameter, ParameterValues, SAMPLE_RATE, Unit, decibels_to_gain};

pub(super) static PARAMETERS: LazyLock<Vec<Parameter>> = LazyLock::new(|| {
	vec![
		Parameter::number("gain", "Gain", Unit::Decibels, (-60.0, 40.0), 0.0)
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

/// The corner of the DC filter. It lowers 20 Hz by 0.04 dB.
const DC_CUTOFF_HERTZ: f64 = 2.0;

pub(super) struct Preamp {
	values: Arc<ParameterValues>,
	gain: SmoothedValue,
	dc_filter: DcFilter,
	/// The share of the signal without its DC offset.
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

/// A high pass of the first order, with its zero at 0 Hz. Its memory is in f64,
/// because its pole is close to 1.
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

/// Polarity is the sign of the gain, so that a switch ramps through silence.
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
			// A filter that starts from a clear memory passes its first sample
			// unchanged, so turning it on later makes no step.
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
