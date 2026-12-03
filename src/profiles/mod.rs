//! Saved sound: the channel mix, the effects, their order, parameters, and bypass
//! states. A device never goes into a profile.

mod library;
mod transfer;

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

use crate::dsp::{EffectKind, EffectState};
use crate::engine::ChannelMix;
use crate::storage::{Migration, deserialize_or_default};

pub use library::{
	DEFAULT_PROFILE_NAME, ImportReport, ProfileError, ProfileLibrary, is_default,
};
pub use transfer::{ImportError, NamedProfile, export_profiles, parse_profiles};

const PROFILE_VERSION: u32 = 3;
const MIGRATIONS: [Migration; PROFILE_VERSION as usize - 1] =
	[negate_gate_hysteresis, add_channel_mix];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
	#[serde(deserialize_with = "deserialize_valid_effects")]
	pub effects: Vec<ProfileEffect>,
	/// A mix for another channel count than that of the input device gives way to
	/// an equal mix.
	#[serde(deserialize_with = "deserialize_or_default")]
	pub channel_mix: Option<ChannelMix>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProfileEffect {
	pub kind: EffectKind,
	#[serde(default, deserialize_with = "deserialize_or_default")]
	pub is_bypassed: bool,
	/// The values by the stable names of the parameters.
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

	/// The effect with these parameters. A missing or invalid value gives way to
	/// its default or to the closest valid value.
	pub fn to_state(&self) -> EffectState {
		let state = EffectState::new(self.kind);
		for (index, parameter) in state.values().parameters().iter().enumerate() {
			if let Some(value) = self.parameters.get(&parameter.key) {
				state.values().set(index, *value);
			}
		}
		state
	}
}

fn deserialize_valid_effects<'de, D: Deserializer<'de>>(
	deserializer: D,
) -> Result<Vec<ProfileEffect>, D::Error> {
	let effects: Vec<Value> = deserialize_or_default(deserializer)?;
	Ok(effects
		.into_iter()
		.filter_map(|effect| ProfileEffect::deserialize(effect).ok())
		.collect())
}

fn deserialize_valid_numbers<'de, D: Deserializer<'de>>(
	deserializer: D,
) -> Result<BTreeMap<String, f32>, D::Error> {
	let values: BTreeMap<String, Value> = deserialize_or_default(deserializer)?;
	Ok(values
		.into_iter()
		.filter_map(|(key, value)| Some((key, f32::deserialize(value).ok()?)))
		.collect())
}

/// Version 1 stored the hysteresis of the gate as a distance. Now it is an offset
/// from the threshold, which is negative.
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

/// Before version 3, the settings held the channel mix.
fn add_channel_mix(mut document: Map<String, Value>) -> Map<String, Value> {
	document.insert("channel_mix".to_owned(), Value::Null);
	document
}
