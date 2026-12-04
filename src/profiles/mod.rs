mod library;
mod transfer;

use std::collections::BTreeMap;

use serde::ser::SerializeStruct;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::dsp::parametric_eq::is_in_unused_band;
use crate::dsp::{EffectKind, EffectState, ParameterKind, option_index};
use crate::engine::ChannelMix;
use crate::storage::{Migration, deserialize_or_default};

pub use library::{
	DEFAULT_PROFILE_NAME, ImportReport, ProfileError, ProfileLibrary, is_default,
};
pub use transfer::{ImportError, NamedProfile, export_profiles, parse_profiles};

const PROFILE_VERSION: u32 = 4;
const MIGRATIONS: [Migration; PROFILE_VERSION as usize - 1] =
	[negate_gate_hysteresis, add_channel_mix, add_parameter_units];

/// The effect, the key before version 4, and the key with its unit. An EQ band
/// key starts with `band_<number>_` before the name in this table.
const KEYS_WITH_UNITS: [(&str, &str, &str); 47] = [
	("preamp", "gain", "gain_db"),
	("compressor", "threshold", "threshold_dbfs"),
	("compressor", "knee", "knee_db"),
	("compressor", "attack", "attack_ms"),
	("compressor", "release", "release_ms"),
	("compressor", "makeup", "makeup_gain_db"),
	("compressor", "lookahead", "lookahead_ms"),
	("compressor", "rms_window", "rms_window_ms"),
	("compressor", "detector_high_pass", "detector_high_pass_hz"),
	("compressor", "detector_low_pass", "detector_low_pass_hz"),
	("compressor", "wet", "wet_db"),
	("compressor", "dry", "dry_db"),
	("noise_gate", "threshold", "threshold_dbfs"),
	("noise_gate", "hysteresis", "hysteresis_db"),
	("noise_gate", "range", "range_db"),
	("noise_gate", "attack", "attack_ms"),
	("noise_gate", "hold", "hold_ms"),
	("noise_gate", "release", "release_ms"),
	("noise_gate", "lookahead", "lookahead_ms"),
	("noise_gate", "rms_window", "rms_window_ms"),
	("noise_gate", "detector_high_pass", "detector_high_pass_hz"),
	("noise_gate", "detector_low_pass", "detector_low_pass_hz"),
	("noise_gate", "wet", "wet_db"),
	("noise_gate", "dry", "dry_db"),
	("true_peak_limiter", "input_gain", "input_gain_db"),
	("true_peak_limiter", "ceiling", "ceiling_dbtp"),
	("true_peak_limiter", "release", "release_ms"),
	("true_peak_limiter", "lookahead", "lookahead_ms"),
	("noise_suppression", "maximum_attenuation", "maximum_attenuation_db"),
	("noise_suppression", "grace_period", "grace_period_ms"),
	("noise_suppression", "retroactive_grace", "retroactive_grace_ms"),
	("noise_suppression", "voice_threshold", "voice_threshold_percent"),
	("noise_suppression", "mix", "mix_percent"),
	("parametric_eq", "output_gain", "output_gain_db"),
	("parametric_eq", "frequency", "frequency_hz"),
	("parametric_eq", "gain", "gain_db"),
	("parametric_eq", "octaves", "bandwidth_octaves"),
	("leveler", "target", "target_lufs"),
	("leveler", "maximum_boost", "maximum_boost_db"),
	("leveler", "maximum_cut", "maximum_cut_db"),
	("leveler", "boost_time", "boost_time_s"),
	("leveler", "cut_time", "cut_time_s"),
	("leveler", "freeze_below", "freeze_below_lufs"),
	("de_esser", "threshold", "threshold_db"),
	("de_esser", "range", "range_db"),
	("de_esser", "release", "release_ms"),
	("de_esser", "frequency", "frequency_hz"),
];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
	#[serde(deserialize_with = "deserialize_valid_effects")]
	pub effects: Vec<ProfileEffect>,
	#[serde(deserialize_with = "deserialize_or_default")]
	pub channel_mix: Option<ChannelMix>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ProfileEffect {
	pub kind: EffectKind,
	#[serde(default, deserialize_with = "deserialize_or_default")]
	pub is_bypassed: bool,
	#[serde(default, deserialize_with = "deserialize_valid_numbers")]
	pub parameters: BTreeMap<String, f32>,
}

impl ProfileEffect {
	pub fn new(state: &EffectState, is_bypassed: bool) -> Self {
		let values = state.values();
		let parameters = values
			.parameters()
			.iter()
			.enumerate()
			.map(|(index, parameter)| (parameter.key.clone(), values.get(index)))
			.collect();
		Self { kind: state.kind(), is_bypassed, parameters }
	}

	pub fn to_state(&self) -> EffectState {
		let state = EffectState::new(self.kind);
		for (index, parameter) in state.values().parameters().iter().enumerate() {
			if let Some(value) = self.parameters.get(&parameter.key) {
				state.values().set(index, *value);
			}
		}
		state
	}

	/// Clamps each value into its range, and adds the missing parameters with their
	/// defaults.
	fn normalized(&self) -> Self {
		Self::new(&self.to_state(), self.is_bypassed)
	}
}

/// A switch is stored as a boolean, and a choice as the index of its option.
#[derive(Serialize)]
#[serde(untagged)]
enum StoredValue {
	Switch(bool),
	Choice(usize),
	Number(f32),
}

/// Writes the parameters in the order of the effect. An EQ band that is not in the
/// list keeps only its switch.
impl Serialize for ProfileEffect {
	fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
		let definitions = self.kind.parameters();
		let is_on = |index: usize| {
			self.parameters
				.get(&definitions[index].key)
				.is_some_and(|value| *value >= 0.5)
		};
		let parameters: Vec<(&str, StoredValue)> = definitions
			.iter()
			.enumerate()
			.filter(|(index, _)| {
				self.kind != EffectKind::ParametricEq
					|| !is_in_unused_band(*index, is_on)
			})
			.filter_map(|(_, parameter)| {
				let value = *self.parameters.get(&parameter.key)?;
				let stored = match parameter.kind {
					ParameterKind::Switch => StoredValue::Switch(value >= 0.5),
					ParameterKind::Choice(_) => {
						StoredValue::Choice(option_index(value))
					},
					ParameterKind::Number { .. } => StoredValue::Number(value),
				};
				Some((parameter.key.as_str(), stored))
			})
			.collect();
		let mut effect = serializer.serialize_struct("ProfileEffect", 3)?;
		effect.serialize_field("kind", &self.kind)?;
		effect.serialize_field("is_bypassed", &self.is_bypassed)?;
		effect.serialize_field("parameters", &OrderedMap(parameters))?;
		effect.end()
	}
}

struct OrderedMap<'a>(Vec<(&'a str, StoredValue)>);

impl Serialize for OrderedMap<'_> {
	fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
		serializer.collect_map(self.0.iter().map(|(key, value)| (key, value)))
	}
}

fn deserialize_valid_effects<'de, D: Deserializer<'de>>(
	deserializer: D,
) -> Result<Vec<ProfileEffect>, D::Error> {
	let effects: Vec<Value> = deserialize_or_default(deserializer)?;
	Ok(effects
		.into_iter()
		.filter_map(|effect| ProfileEffect::deserialize(effect).ok())
		.map(|effect| effect.normalized())
		.collect())
}

fn deserialize_valid_numbers<'de, D: Deserializer<'de>>(
	deserializer: D,
) -> Result<BTreeMap<String, f32>, D::Error> {
	let values: BTreeMap<String, Value> = deserialize_or_default(deserializer)?;
	Ok(values
		.into_iter()
		.filter_map(|(key, value)| {
			let number = match value {
				Value::Bool(is_on) => f32::from(is_on),
				value => f32::deserialize(value).ok()?,
			};
			Some((key, number))
		})
		.collect())
}

/// Version 1 stored the gate hysteresis as a positive distance.
fn negate_gate_hysteresis(mut document: Map<String, Value>) -> Map<String, Value> {
	let effects = document.get_mut("effects").and_then(Value::as_array_mut);
	for effect in effects.into_iter().flatten() {
		let is_gate = effect.get("kind").and_then(Value::as_str) == Some("noise_gate");
		let hysteresis = effect.pointer_mut("/parameters/hysteresis");
		if let Some(hysteresis) = hysteresis.filter(|_| is_gate)
			&& let Some(distance) = hysteresis.as_f64()
		{
			*hysteresis = Value::from(-distance);
		}
	}
	document
}

fn add_channel_mix(mut document: Map<String, Value>) -> Map<String, Value> {
	document.insert("channel_mix".to_owned(), Value::Null);
	document
}

fn add_parameter_units(mut document: Map<String, Value>) -> Map<String, Value> {
	let effects = document.get_mut("effects").and_then(Value::as_array_mut);
	for effect in effects.into_iter().flatten() {
		let kind =
			effect.get("kind").and_then(Value::as_str).unwrap_or_default().to_owned();
		let Some(parameters) =
			effect.get_mut("parameters").and_then(Value::as_object_mut)
		else {
			continue;
		};
		*parameters = std::mem::take(parameters)
			.into_iter()
			.map(|(key, value)| (key_with_unit(&kind, &key), value))
			.collect();
	}
	document
}

fn key_with_unit(kind: &str, key: &str) -> String {
	let (band_prefix, name) = key
		.strip_prefix("band_")
		.and_then(|rest| rest.split_once('_'))
		.filter(|(number, _)| {
			number.chars().all(|character| character.is_ascii_digit())
		})
		.map_or(("", key), |(_, name)| (&key[..key.len() - name.len()], name));
	KEYS_WITH_UNITS
		.iter()
		.find(|(effect, old, _)| *effect == kind && *old == name)
		.map_or_else(|| key.to_owned(), |(_, _, new)| format!("{band_prefix}{new}"))
}
