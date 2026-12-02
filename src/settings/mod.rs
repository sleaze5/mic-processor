//! App settings that are not part of a profile: the devices, the capture mode,
//! and the block size.

use std::io;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::endpoints::{Cable, EndpointId};
use crate::engine::{BlockSize, CaptureMode, ChannelMix};
use crate::storage::{Migration, VersionedFile, data_directory, default_on_error};

const SETTINGS_VERSION: u32 = 2;
/// The array length makes the compiler check that each older version has a
/// migration.
const MIGRATIONS: [Migration; SETTINGS_VERSION as usize - 1] = [add_monitor];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
	#[serde(deserialize_with = "default_on_error")]
	pub input: Option<EndpointId>,
	#[serde(deserialize_with = "default_on_error")]
	pub capture_mode: CaptureMode,
	#[serde(deserialize_with = "default_on_error")]
	pub cable: Option<Cable>,
	#[serde(deserialize_with = "default_on_error")]
	pub block_size: BlockSize,
	/// The mix of the input device. A mix for another channel count gives way
	/// to an equal mix.
	#[serde(deserialize_with = "default_on_error")]
	pub channel_mix: Option<ChannelMix>,
	/// The monitor device, or `None` for the default playback device of Windows.
	#[serde(deserialize_with = "default_on_error")]
	pub monitor: Option<EndpointId>,
}

/// The settings file in one directory.
pub struct SettingsFile(VersionedFile);

impl SettingsFile {
	pub fn in_directory(directory: impl Into<PathBuf>) -> Self {
		Self(VersionedFile {
			directory: directory.into(),
			name: "settings",
			version: SETTINGS_VERSION,
			migrations: &MIGRATIONS,
		})
	}

	pub fn in_app_data() -> Option<Self> {
		Some(Self::in_directory(data_directory()?))
	}

	/// Reads the settings. A field with an invalid value gets its default.
	pub fn load(&self) -> Settings {
		self.0.load()
	}

	pub fn save(&self, settings: &Settings) -> io::Result<()> {
		self.0.save(settings)
	}
}

/// Version 1 had no monitor device.
fn add_monitor(mut document: Map<String, Value>) -> Map<String, Value> {
	document.insert("monitor".to_owned(), Value::Null);
	document
}
