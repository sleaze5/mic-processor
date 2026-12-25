mod base64;
mod library;
mod plugin_effect;
mod transfer;

use std::collections::BTreeMap;

use serde::de::Error as _;
use serde::ser::SerializeStruct;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::dsp::parametric_eq::{
	IS_USED, MAX_BANDS, OUTPUT_GAIN, PARAMETERS_PER_BAND, band_key,
};
use crate::dsp::{
	EffectKind, EffectState, Parameter, ParameterKind, is_switched_on, option_index,
};
use crate::engine::ChannelMix;
use crate::storage::{Migration, MigrationError, deserialize_or_default, migrate};

pub use plugin_effect::PluginEffect;
pub use library::{
	DEFAULT_PROFILE_NAME, ImportReport, ProfileError, ProfileLibrary, is_default,
};
pub use transfer::{
	ImportError, NamedProfile, ParseEffectsError, export_effect, export_profiles,
	parse_effects, parse_profiles,
};

const PROFILE_VERSION: u32 = 8;
const MIGRATIONS: [Migration; PROFILE_VERSION as usize - 1] = [
	negate_gate_hysteresis,
	add_channel_mix,
	add_parameter_units,
	nest_equalizer_bands,
	move_channel_mix_to_settings,
	add_effect_versions,
	add_plugins,
];
const FIRST_EFFECT_VERSION: u32 = 1;
/// Before version 5, a band without its switch had the default, which used the
/// first 4 bands.
const DEFAULT_BAND_COUNT_BEFORE_VERSION_5: usize = 4;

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
	/// Only versions before 6 stored it here. The app moves it to the settings.
	#[serde(deserialize_with = "deserialize_or_default", skip_serializing)]
	pub channel_mix: Option<ChannelMix>,
	#[serde(rename = "effects_chain", deserialize_with = "deserialize_valid_effects")]
	pub effects: Vec<ProfileEffect>,
}

/// Each effect type has its own migrations, apart from the profile. Index 0 migrates
/// version 1 of the effect to version 2.
fn effect_migrations(kind: EffectKind) -> &'static [Migration] {
	match kind {
		EffectKind::Preamp
		| EffectKind::ParametricEq
		| EffectKind::DeEsser
		| EffectKind::Leveler
		| EffectKind::TruePeakLimiter
		| EffectKind::NoiseGate
		| EffectKind::Compressor
		| EffectKind::NoiseSuppression
		| EffectKind::DeepFilterNetSuppression => &[],
	}
}

fn effect_version(kind: EffectKind) -> u32 {
	let migration_count = u32::try_from(effect_migrations(kind).len())
		.expect("each effect type has far fewer migrations than u32::MAX");
	FIRST_EFFECT_VERSION + migration_count
}

/// One effect of the chain: a built-in effect or a plugin.
#[derive(Clone, Debug, PartialEq)]
pub enum ProfileEffect {
	BuiltIn(BuiltInEffect),
	Plugin(PluginEffect),
}

impl ProfileEffect {
	pub fn is_bypassed(&self) -> bool {
		match self {
			Self::BuiltIn(effect) => effect.is_bypassed,
			Self::Plugin(plugin) => plugin.is_bypassed,
		}
	}
}

impl Serialize for ProfileEffect {
	fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
		match self {
			Self::BuiltIn(effect) => effect.serialize(serializer),
			Self::Plugin(plugin) => plugin.serialize(serializer),
		}
	}
}

/// An EQ band is stored in the `bands` list, without the prefix of its key. A band
/// that is not in the list is not used.
#[derive(Clone, Debug, PartialEq)]
pub struct BuiltInEffect {
	pub kind: EffectKind,
	pub is_bypassed: bool,
	/// Each key of the effect with its value, also for every EQ band.
	pub parameters: BTreeMap<String, f32>,
}

impl BuiltInEffect {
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

	fn stored_parameters(
		&self,
		indices: std::ops::Range<usize>,
		prefix: &str,
	) -> StoredMap<'_> {
		let definitions = &self.kind.parameters()[indices];
		StoredMap(
			definitions
				.iter()
				.filter_map(|parameter| {
					let name = parameter.key.strip_prefix(prefix)?;
					let value = *self.parameters.get(&parameter.key)?;
					(name != IS_USED || prefix.is_empty())
						.then(|| (name, StoredValue::new(parameter, value)))
				})
				.collect(),
		)
	}
}

fn read_effect(effect: Map<String, Value>) -> Result<ProfileEffect, MigrationError> {
	if plugin_effect::is_plugin(&effect) {
		plugin_effect::read_plugin(effect).map(ProfileEffect::Plugin)
	} else {
		read_built_in_effect(effect).map(ProfileEffect::BuiltIn)
	}
}

/// An effect without a version has the current version of its type.
fn read_built_in_effect(
	mut effect: Map<String, Value>,
) -> Result<BuiltInEffect, MigrationError> {
	let kind = effect
		.get("kind")
		.and_then(|kind| EffectKind::deserialize(kind).ok())
		.ok_or(MigrationError::Invalid)?;
	let version = effect_version(kind);
	effect.entry("version").or_insert_with(|| Value::from(version));
	let stored: StoredEffect = migrate(effect, version, effect_migrations(kind))?;
	Ok(BuiltInEffect::from(stored))
}

fn has_newer_effect(profile: &Map<String, Value>) -> bool {
	let effects = profile.get("effects_chain").and_then(Value::as_array);
	effects
		.into_iter()
		.flatten()
		.filter_map(Value::as_object)
		.any(|effect| matches!(read_effect(effect.clone()), Err(MigrationError::Newer)))
}

#[derive(Deserialize)]
struct StoredEffect {
	kind: EffectKind,
	#[serde(default, deserialize_with = "deserialize_or_default")]
	is_bypassed: bool,
	#[serde(default, deserialize_with = "deserialize_or_default")]
	parameters: Map<String, Value>,
	/// Without the list, the EQ keeps its default bands.
	#[serde(default, deserialize_with = "deserialize_or_default")]
	bands: Option<Vec<Value>>,
}

/// Clamps each value into its range, and adds the missing parameters with their
/// defaults.
impl From<StoredEffect> for BuiltInEffect {
	fn from(stored: StoredEffect) -> Self {
		let mut values = stored.parameters;
		if stored.kind == EffectKind::ParametricEq
			&& let Some(bands) = stored.bands
		{
			for band in 0..MAX_BANDS {
				let fields = bands.get(band).and_then(Value::as_object);
				values.insert(band_key(band, IS_USED), Value::Bool(fields.is_some()));
				for (name, value) in fields.into_iter().flatten() {
					values.insert(band_key(band, name), value.clone());
				}
			}
		}
		let definitions = stored.kind.parameters();
		let parameters = values
			.into_iter()
			.filter_map(|(key, value)| {
				let parameter =
					definitions.iter().find(|parameter| parameter.key == key)?;
				Some((key, read_value(parameter, value)?))
			})
			.collect();
		let effect =
			Self { kind: stored.kind, is_bypassed: stored.is_bypassed, parameters };
		Self::new(&effect.to_state(), effect.is_bypassed)
	}
}

fn read_value(parameter: &Parameter, value: Value) -> Option<f32> {
	match value {
		Value::Bool(is_on) => Some(f32::from(is_on)),
		Value::String(option) => {
			let index = parameter.option_keys.iter().position(|key| *key == option)?;
			Some(index as f32)
		},
		value => f32::deserialize(value).ok(),
	}
}

/// A switch is stored as a boolean, a choice as the key of its option, and a
/// number with the decimals of its control.
#[derive(Serialize)]
#[serde(untagged)]
enum StoredValue {
	Switch(bool),
	Choice(&'static str),
	Number(f32),
}

impl StoredValue {
	fn new(parameter: &Parameter, value: f32) -> Self {
		match parameter.kind {
			ParameterKind::Switch => Self::Switch(is_switched_on(value)),
			ParameterKind::Choice(_) => parameter
				.option_keys
				.get(option_index(value))
				.map_or(Self::Number(value), |key| Self::Choice(key)),
			ParameterKind::Number { .. } => Self::Number(value),
		}
	}
}

/// Writes the parameters in the order of the effect.
impl Serialize for BuiltInEffect {
	fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
		let is_equalizer = self.kind == EffectKind::ParametricEq;
		let parameter_count = self.kind.parameters().len();
		let first_parameter = if is_equalizer { OUTPUT_GAIN } else { 0 };
		let mut effect = serializer.serialize_struct("BuiltInEffect", 5)?;
		effect.serialize_field("kind", &self.kind)?;
		effect.serialize_field("version", &effect_version(self.kind))?;
		effect.serialize_field("is_bypassed", &self.is_bypassed)?;
		effect.serialize_field(
			"parameters",
			&self.stored_parameters(first_parameter..parameter_count, ""),
		)?;
		if is_equalizer {
			let bands: Vec<StoredMap> = (0..MAX_BANDS)
				.filter(|band| {
					self.parameters
						.get(&band_key(*band, IS_USED))
						.is_some_and(|value| is_switched_on(*value))
				})
				.map(|band| {
					let first = band * PARAMETERS_PER_BAND;
					self.stored_parameters(
						first..first + PARAMETERS_PER_BAND,
						&band_key(band, ""),
					)
				})
				.collect();
			effect.serialize_field("bands", &bands)?;
		}
		effect.end()
	}
}

struct StoredMap<'a>(Vec<(&'a str, StoredValue)>);

impl Serialize for StoredMap<'_> {
	fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
		serializer.collect_map(self.0.iter().map(|(key, value)| (key, value)))
	}
}

/// Leaves out an effect that is not valid, but refuses the profile when an effect is
/// newer than the app, so that a save cannot lose it.
fn deserialize_valid_effects<'de, D: Deserializer<'de>>(
	deserializer: D,
) -> Result<Vec<ProfileEffect>, D::Error> {
	let effects: Vec<Value> = deserialize_or_default(deserializer)?;
	let mut valid_effects = Vec::new();
	for effect in effects {
		let Value::Object(effect) = effect else {
			continue;
		};
		match read_effect(effect) {
			Ok(effect) => valid_effects.push(effect),
			Err(MigrationError::Newer) => {
				return Err(D::Error::custom("an effect is newer than the app"));
			},
			Err(MigrationError::Invalid) => {},
		}
	}
	Ok(valid_effects)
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

/// Version 5 named the chain `effects_chain`, and moved each used EQ band from
/// `band_<number>_<name>` keys into the `bands` list.
fn nest_equalizer_bands(mut document: Map<String, Value>) -> Map<String, Value> {
	if let Some(effects) = document.remove("effects") {
		document.insert("effects_chain".to_owned(), effects);
	}
	let effects = document.get_mut("effects_chain").and_then(Value::as_array_mut);
	for effect in effects.into_iter().flatten() {
		if effect.get("kind").and_then(Value::as_str) != Some("parametric_eq") {
			continue;
		}
		let Some(parameters) =
			effect.get_mut("parameters").and_then(Value::as_object_mut)
		else {
			continue;
		};
		let mut bands = Vec::new();
		for band in 0..MAX_BANDS {
			let prefix = band_key(band, "");
			let fields: Map<String, Value> = parameters
				.keys()
				.filter(|key| key.starts_with(&prefix))
				.cloned()
				.collect::<Vec<_>>()
				.into_iter()
				.filter_map(|key| {
					let value = parameters.remove(&key)?;
					Some((key[prefix.len()..].to_owned(), value))
				})
				.collect();
			let is_used = match fields.get(IS_USED) {
				Some(Value::Bool(is_used)) => *is_used,
				Some(value) => value.as_f64().is_some_and(|value| value >= 0.5),
				None => band < DEFAULT_BAND_COUNT_BEFORE_VERSION_5,
			};
			if is_used {
				bands.push(Value::Object(
					fields.into_iter().filter(|(name, _)| name != IS_USED).collect(),
				));
			}
		}
		if let Some(effect) = effect.as_object_mut() {
			effect.insert("bands".to_owned(), Value::Array(bands));
		}
	}
	document
}

/// The settings hold the channel mix from version 6. The old mix stays in the file
/// until the app moves it, because the settings are a different file.
fn move_channel_mix_to_settings(document: Map<String, Value>) -> Map<String, Value> {
	document
}

/// Version 7 gave each effect the version of its type, apart from the profile.
fn add_effect_versions(mut document: Map<String, Value>) -> Map<String, Value> {
	let effects = document.get_mut("effects_chain").and_then(Value::as_array_mut);
	for effect in effects.into_iter().flatten().filter_map(Value::as_object_mut) {
		effect.insert("version".to_owned(), Value::from(FIRST_EFFECT_VERSION));
	}
	document
}

/// Version 8 added plugins. The file format stays, but an older app would drop them.
fn add_plugins(document: Map<String, Value>) -> Map<String, Value> {
	document
}
