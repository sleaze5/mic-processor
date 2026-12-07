use mic_processor::dsp::{EffectKind, EffectState, ParameterKind};

use crate::measurement::set;

#[test]
fn every_preset_sets_existing_parameters_to_valid_values() {
	for kind in EffectKind::ALL {
		for preset in kind.presets() {
			let state = EffectState::new(kind);
			set(&state, state.values().parameters()[0].key.as_str(), 0.5);

			state.apply_preset(preset);

			for (key, value) in preset.values {
				let index = state
					.values()
					.parameters()
					.iter()
					.position(|parameter| parameter.key == *key)
					.unwrap_or_else(|| {
						panic!("{}: {key} is no parameter", preset.name)
					});
				assert_eq!(state.values().get(index), *value, "{}: {key}", preset.name);
			}
			assert_eq!(state.applied_preset(), Some(preset), "{}", preset.name);
		}
	}
}

#[test]
fn a_changed_value_is_no_longer_the_preset() {
	let state = EffectState::new(EffectKind::Compressor);
	let voice = &EffectKind::Compressor.presets()[1];
	state.apply_preset(voice);

	set(&state, "threshold_dbfs", -21.0);

	assert_eq!(state.applied_preset(), None);
}

#[test]
fn presets_keep_a_setting_that_keeps_the_sound() {
	let settings = [
		(EffectKind::NoiseSuppression, "low_latency", 1.0),
		(EffectKind::DeepFilterNetSuppression, "headroom_ms", 20.0),
	];
	for (kind, key, value) in settings {
		let state = EffectState::new(kind);
		set(&state, key, value);
		let index = state
			.values()
			.parameters()
			.iter()
			.position(|parameter| parameter.key == key)
			.unwrap();

		for preset in kind.presets() {
			state.apply_preset(preset);

			assert_eq!(state.values().get(index), value, "{}", preset.name);
			assert_eq!(state.applied_preset(), Some(preset), "{}", preset.name);
		}
	}
}

#[test]
fn every_parameter_and_option_is_described() {
	for kind in EffectKind::ALL {
		for parameter in EffectState::new(kind).values().parameters() {
			assert!(
				!parameter.description.is_empty(),
				"{}: {}",
				kind.name(),
				parameter.key
			);
			if let ParameterKind::Choice(options) = parameter.kind
				&& !parameter.option_descriptions.is_empty()
			{
				assert_eq!(
					parameter.option_descriptions.len(),
					options.len(),
					"{}: {}",
					kind.name(),
					parameter.key
				);
			}
		}
	}
}

#[test]
fn defaults_have_the_decimals_of_their_controls_and_choices_name_each_option() {
	for kind in EffectKind::ALL {
		let state = EffectState::new(kind);
		for (index, parameter) in state.values().parameters().iter().enumerate() {
			state.values().set(index, parameter.default);
			assert_eq!(
				state.values().get(index).to_bits(),
				parameter.default.to_bits(),
				"{}: {}",
				kind.name(),
				parameter.key
			);
			if let ParameterKind::Choice(options) = parameter.kind {
				assert_eq!(
					parameter.option_keys.len(),
					options.len(),
					"{}: {}",
					kind.name(),
					parameter.key
				);
			}
		}
	}
}
