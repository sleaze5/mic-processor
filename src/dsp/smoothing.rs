/// A change of a parameter ramps over 20 ms at 48 kHz.
const RAMP_SAMPLES: u16 = 960;

/// A value that follows its target in a linear ramp, so that a change of a
/// parameter makes no click.
pub(crate) struct SmoothedValue {
	current: f32,
	target: f32,
	step: f32,
	remaining_samples: u16,
}

impl SmoothedValue {
	pub fn new(value: f32) -> Self {
		Self { current: value, target: value, step: 0.0, remaining_samples: 0 }
	}

	#[expect(
		clippy::float_cmp,
		reason = "Only an unchanged target, which is bitwise equal, keeps its ramp."
	)]
	pub fn set_target(&mut self, target: f32) {
		if target == self.target {
			return;
		}
		self.target = target;
		self.remaining_samples = RAMP_SAMPLES;
		self.step = (target - self.current) / f32::from(RAMP_SAMPLES);
	}

	pub fn next(&mut self) -> f32 {
		if self.remaining_samples > 0 {
			self.remaining_samples -= 1;
			self.current = if self.remaining_samples == 0 {
				self.target
			} else {
				self.current + self.step
			};
		}
		self.current
	}

	#[expect(clippy::float_cmp, reason = "A ramp ends exactly at its target.")]
	pub fn is_settled_at(&self, value: f32) -> bool {
		self.remaining_samples == 0 && self.current == value
	}

	/// Ends the ramp at its target.
	pub fn finish(&mut self) {
		self.current = self.target;
		self.remaining_samples = 0;
	}
}
