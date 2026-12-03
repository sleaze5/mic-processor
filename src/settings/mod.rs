//! App settings that are not part of a profile: the devices, the capture mode,
//! and the block size.

use std::io;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::endpoints::{Cable, EndpointId};
use crate::engine::{BlockSize, CaptureMode, ChannelMix};
use crate::storage::{
	Migration, VersionedFile, find_data_directory, deserialize_or_default,
};

const SETTINGS_VERSION: u32 = 3;
/// The array length makes the compiler check that each older version has a
/// migration.
const MIGRATIONS: [Migration; SETTINGS_VERSION as usize - 1] =
	[add_monitor, add_profile];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
	#[serde(deserialize_with = "deserialize_or_default")]
	pub input: Option<EndpointId>,
	#[serde(deserialize_with = "deserialize_or_default")]
	pub capture_mode: CaptureMode,
	#[serde(deserialize_with = "deserialize_or_default")]
	pub cable: Option<Cable>,
	#[serde(deserialize_with = "deserialize_or_default")]
	pub block_size: BlockSize,
	/// The mix that versions before 3 kept here. The app moves it into the profile.
	#[serde(deserialize_with = "deserialize_or_default", skip_serializing)]
	pub channel_mix: Option<ChannelMix>,
	/// The monitor device, or `None` for the default playback device of Windows.
	#[serde(deserialize_with = "deserialize_or_default")]
	pub monitor: Option<EndpointId>,
	/// The name of the profile in use, or `None` for the default one.
	#[serde(deserialize_with = "deserialize_or_default")]
	pub profile: Option<String>,
}

/// The settings file in one directory.
pub struct SettingsFile(VersionedFile);

impl SettingsFile {
	pub fn in_directory(directory: impl Into<PathBuf>) -> Self {
		Self(VersionedFile {
			directory: directory.into(),
			name: "settings".to_owned(),
			version: SETTINGS_VERSION,
			migrations: &MIGRATIONS,
		})
	}

	pub fn in_app_data() -> Option<Self> {
		Some(Self::in_directory(find_data_directory()?))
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

/// Version 2 had one profile.
fn add_profile(mut document: Map<String, Value>) -> Map<String, Value> {
	document.insert("profile".to_owned(), Value::Null);
	document
}
