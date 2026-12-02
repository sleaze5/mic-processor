use std::sync::{Arc, LazyLock};

use super::smoothing::SmoothedValue;
use super::{Effect, Parameter, ParameterValues, Unit, decibels_to_gain};

pub(super) static PARAMETERS: LazyLock<Vec<Parameter>> = LazyLock::new(|| {
	vec![
		Parameter::number("gain", "Gain", Unit::Decibels, (-60.0, 40.0), 0.0)
			.described("Raises or lowers the signal before the next effect."),
		Parameter::switch("invert_polarity", "Invert polarity", false)
			.described("Turns the waveform upside down."),
	]
});
const GAIN: usize = 0;
const INVERT_POLARITY: usize = 1;

pub(super) struct Preamp {
	values: Arc<ParameterValues>,
	gain: SmoothedValue,
}

impl Preamp {
	pub fn new(values: Arc<ParameterValues>) -> Self {
		let gain = SmoothedValue::new(signed_gain(&values));
		Self { values, gain }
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
		for sample in block {
			*sample *= self.gain.next();
		}
	}

	fn reset(&mut self) {
		self.gain.finish();
	}

	fn latency_samples(&self) -> usize {
		0
	}
}
