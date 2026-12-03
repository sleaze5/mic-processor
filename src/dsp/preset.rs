use super::ParameterValues;

/// A built-in starting point for one effect. It gives the values of some
/// parameters by their stable names, and every other parameter takes its default.
#[derive(Debug, PartialEq)]
pub struct Preset {
	pub name: &'static str,
	pub description: &'static str,
	pub values: &'static [(&'static str, f32)],
}

impl Preset {
	/// The value that the preset gives to a parameter, or `None` for a parameter
	/// outside presets.
	fn value_of(&self, values: &ParameterValues, index: usize) -> Option<f32> {
		let parameter = &values.parameters()[index];
		parameter.is_in_presets.then(|| {
			self.values
				.iter()
				.find(|(key, _)| *key == parameter.key)
				.map_or(parameter.default, |(_, value)| *value)
		})
	}

	pub(super) fn apply(&self, values: &ParameterValues) {
		for index in 0..values.parameters().len() {
			if let Some(value) = self.value_of(values, index) {
				values.set(index, value);
			}
		}
	}

	pub(super) fn is_applied(&self, values: &ParameterValues) -> bool {
		(0..values.parameters().len()).all(|index| {
			self.value_of(values, index)
				.is_none_or(|value| values.get(index).to_bits() == value.to_bits())
		})
	}
}
