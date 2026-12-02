use std::sync::Arc;

use super::{Effect, EffectMeters, Parameter, ParameterValues, preamp};

/// The built-in effects, in the order of the Add effect menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EffectKind {
	Preamp,
}

impl EffectKind {
	pub const ALL: [Self; 1] = [Self::Preamp];

	pub fn name(self) -> &'static str {
		match self {
			Self::Preamp => "Preamp",
		}
	}

	/// The stable name in profiles.
	pub fn key(self) -> &'static str {
		match self {
			Self::Preamp => "preamp",
		}
	}

	pub fn from_key(key: &str) -> Option<Self> {
		Self::ALL.into_iter().find(|kind| kind.key() == key)
	}

	fn parameters(self) -> &'static [Parameter] {
		match self {
			Self::Preamp => &preamp::PARAMETERS,
		}
	}
}

/// The parameters and meters of one effect. They outlive the effect that runs in
/// the chain, so that a restart of the route keeps them.
#[derive(Clone)]
pub struct EffectState {
	kind: EffectKind,
	values: Arc<ParameterValues>,
	meters: Arc<EffectMeters>,
}

impl EffectState {
	pub fn new(kind: EffectKind) -> Self {
		Self {
			kind,
			values: Arc::new(ParameterValues::new(kind.parameters())),
			meters: Arc::default(),
		}
	}

	pub fn kind(&self) -> EffectKind {
		self.kind
	}

	pub fn values(&self) -> &ParameterValues {
		&self.values
	}

	pub fn meters(&self) -> &EffectMeters {
		&self.meters
	}

	/// Creates the effect that the chain runs. It follows these parameters and
	/// publishes to these meters.
	pub fn create_effect(&self) -> Box<dyn Effect> {
		let values = Arc::clone(&self.values);
		let effect: Box<dyn Effect> = match self.kind {
			EffectKind::Preamp => Box::new(preamp::Preamp::new(values)),
		};
		Box::new(MeteredEffect { effect, meters: Arc::clone(&self.meters) })
	}
}

/// Measures the input and the output of an effect.
struct MeteredEffect {
	effect: Box<dyn Effect>,
	meters: Arc<EffectMeters>,
}

impl Effect for MeteredEffect {
	fn prepare(&mut self, max_block_size: usize) {
		self.effect.prepare(max_block_size);
	}

	fn process(&mut self, block: &mut [f32]) {
		self.meters.record_input(block);
		self.effect.process(block);
		self.meters.record_output(block);
	}

	fn reset(&mut self) {
		self.effect.reset();
	}

	fn latency_samples(&self) -> usize {
		self.effect.latency_samples()
	}
}
