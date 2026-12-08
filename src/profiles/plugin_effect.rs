use std::path::PathBuf;

use serde::ser::SerializeStruct;
use serde::{Deserialize, Serialize, Serializer};
use serde_json::{Map, Value};

use super::base64;
use crate::plugins::{PluginFormat, PluginState};
use crate::storage::{Migration, MigrationError, deserialize_or_default, migrate};

pub(super) const PLUGIN_KIND: &str = "plugin";
const FIRST_PLUGIN_VERSION: u32 = 1;
/// Index 0 migrates version 1 of a plugin entry to version 2.
const PLUGIN_MIGRATIONS: [Migration; 0] = [];

fn plugin_version() -> u32 {
	let migration_count = u32::try_from(PLUGIN_MIGRATIONS.len())
		.expect("plugin entries have far fewer migrations than u32::MAX");
	FIRST_PLUGIN_VERSION + migration_count
}

/// A VST2, VST3, or CLAP plugin of a profile, with the full path to its file and everything
/// that it needs to sound the same after a load.
#[derive(Clone, Debug, PartialEq)]
pub struct PluginEffect {
	pub is_bypassed: bool,
	/// The extension of the file gives the format.
	pub path: PathBuf,
	/// `None` when the plugin starts from its own defaults.
	pub state: Option<PluginState>,
}

impl PluginEffect {
	/// `None` when the extension of the path is not of a plugin format.
	pub fn format(&self) -> Option<PluginFormat> {
		PluginFormat::of_path(&self.path)
	}
}

#[derive(Deserialize)]
struct StoredPlugin {
	#[serde(default, deserialize_with = "deserialize_or_default")]
	is_bypassed: bool,
	path: PathBuf,
	#[serde(default, deserialize_with = "deserialize_or_default")]
	state: Option<StoredState>,
}

/// The binary parts of a state are stored as base64. Which fields a state has depends
/// on the format.
#[derive(Default, Deserialize, Serialize)]
struct StoredState {
	#[serde(default, skip_serializing_if = "Option::is_none")]
	chunk: Option<String>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	program_index: Option<i32>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	parameter_values: Option<Vec<f32>>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	processor: Option<String>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	controller: Option<String>,
	#[serde(default, skip_serializing_if = "Option::is_none")]
	data: Option<String>,
}

impl StoredState {
	fn new(state: &PluginState) -> Self {
		match state {
			PluginState::Vst2Chunk(chunk) => {
				Self { chunk: Some(base64::encode(chunk)), ..Self::default() }
			},
			PluginState::Vst2Parameters { program_index, values } => Self {
				program_index: Some(*program_index),
				parameter_values: Some(values.clone()),
				..Self::default()
			},
			PluginState::Vst3 { processor, controller } => Self {
				processor: Some(base64::encode(processor)),
				controller: Some(base64::encode(controller)),
				..Self::default()
			},
			PluginState::Clap(data) => {
				Self { data: Some(base64::encode(data)), ..Self::default() }
			},
		}
	}

	/// Gives `None` when the fields do not match the format or the base64 is not valid.
	fn read(self, format: PluginFormat) -> Option<PluginState> {
		match format {
			PluginFormat::Vst2 => match (self.chunk, self.parameter_values) {
				(Some(chunk), _) => {
					Some(PluginState::Vst2Chunk(base64::decode(&chunk)?))
				},
				(None, Some(values)) => Some(PluginState::Vst2Parameters {
					program_index: self.program_index.unwrap_or(0),
					values: values
						.into_iter()
						.map(|value| value.clamp(0.0, 1.0))
						.collect(),
				}),
				(None, None) => None,
			},
			PluginFormat::Vst3 => Some(PluginState::Vst3 {
				processor: base64::decode(&self.processor?)?,
				controller: base64::decode(self.controller.as_deref().unwrap_or(""))?,
			}),
			PluginFormat::Clap => Some(PluginState::Clap(base64::decode(&self.data?)?)),
		}
	}
}

pub(super) fn is_plugin(effect: &Map<String, Value>) -> bool {
	effect.get("kind").and_then(Value::as_str) == Some(PLUGIN_KIND)
}

/// A plugin without a version has the current version.
pub(super) fn read_plugin(
	mut effect: Map<String, Value>,
) -> Result<PluginEffect, MigrationError> {
	let version = plugin_version();
	effect.entry("version").or_insert_with(|| Value::from(version));
	let stored: StoredPlugin = migrate(effect, version, &PLUGIN_MIGRATIONS)?;
	if !stored.path.is_absolute() {
		return Err(MigrationError::Invalid);
	}
	let format = PluginFormat::of_path(&stored.path).ok_or(MigrationError::Invalid)?;
	Ok(PluginEffect {
		is_bypassed: stored.is_bypassed,
		path: stored.path,
		state: stored.state.and_then(|state| state.read(format)),
	})
}

impl Serialize for PluginEffect {
	fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
		let mut effect = serializer.serialize_struct("PluginEffect", 5)?;
		effect.serialize_field("kind", PLUGIN_KIND)?;
		effect.serialize_field("version", &plugin_version())?;
		effect.serialize_field("is_bypassed", &self.is_bypassed)?;
		effect.serialize_field("path", &self.path)?;
		effect.serialize_field("state", &self.state.as_ref().map(StoredState::new))?;
		effect.end()
	}
}
