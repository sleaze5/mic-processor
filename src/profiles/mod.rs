//! Saved sound: the effects, their order, parameters, and bypass states. A device
//! never goes into a profile.

use std::collections::BTreeMap;
use std::io;
use std::path::PathBuf;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

use crate::dsp::{EffectKind, EffectState};
use crate::storage::{Migration, VersionedFile, data_directory, default_on_error};

const PROFILE_VERSION: u32 = 2;
const MIGRATIONS: [Migration; PROFILE_VERSION as usize - 1] = [negate_gate_hysteresis];
const DIRECTORY_NAME: &str = "profiles";
const DEFAULT_NAME: &str = "Default";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
	#[serde(deserialize_with = "effects_without_errors")]
	pub effects: Vec<ProfileEffect>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProfileEffect {
	pub kind: EffectKind,
	#[serde(default, deserialize_with = "default_on_error")]
	pub is_bypassed: bool,
	/// The values by the stable names of the parameters.
	#[serde(default, deserialize_with = "numbers_without_errors")]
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

/// The file of one profile.
pub struct ProfileFile(VersionedFile);

impl ProfileFile {
	pub fn in_directory(directory: impl Into<PathBuf>) -> Self {
		Self(VersionedFile {
			directory: directory.into(),
			name: DEFAULT_NAME,
			version: PROFILE_VERSION,
			migrations: &MIGRATIONS,
		})
	}

	pub fn in_app_data() -> Option<Self> {
		Some(Self::in_directory(data_directory()?.join(DIRECTORY_NAME)))
	}

	/// Reads the profile. An effect that this version does not know is left out.
	pub fn load(&self) -> Profile {
		self.0.load()
	}

	pub fn save(&self, profile: &Profile) -> io::Result<()> {
		self.0.save(profile)
	}
}

fn effects_without_errors<'de, D: Deserializer<'de>>(
	deserializer: D,
) -> Result<Vec<ProfileEffect>, D::Error> {
	let effects: Vec<Value> = default_on_error(deserializer)?;
	Ok(effects
		.into_iter()
		.filter_map(|effect| ProfileEffect::deserialize(effect).ok())
		.collect())
}

fn numbers_without_errors<'de, D: Deserializer<'de>>(
	deserializer: D,
) -> Result<BTreeMap<String, f32>, D::Error> {
	let values: BTreeMap<String, Value> = default_on_error(deserializer)?;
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
