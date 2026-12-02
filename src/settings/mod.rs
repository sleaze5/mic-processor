//! App settings that are not part of a profile: the devices, the capture mode,
//! and the block size.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

use crate::endpoints::{Cable, EndpointId};
use crate::engine::{BlockSize, CaptureMode, ChannelMix};
use crate::metadata;

const SETTINGS_VERSION: u32 = 2;
const FILE_NAME: &str = "settings.json";
const BACKUP_FILE_NAME: &str = "settings.json.bak";
const TEMPORARY_FILE_NAME: &str = "settings.json.tmp";

/// A migration turns the JSON object of one settings version into the next
/// version. The entry at index 0 migrates version 1 to version 2. The array
/// length makes the compiler check that each older version has a migration.
type Migration = fn(Map<String, Value>) -> Map<String, Value>;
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

#[derive(Serialize)]
struct SettingsDocument<'a> {
	version: u32,
	#[serde(flatten)]
	settings: &'a Settings,
}

/// The settings file in one directory.
pub struct SettingsFile {
	directory: PathBuf,
}

impl SettingsFile {
	pub fn in_directory(directory: impl Into<PathBuf>) -> Self {
		Self { directory: directory.into() }
	}

	/// The settings file in the per-user local app data folder. Endpoint IDs
	/// belong to one computer, so the settings do not roam.
	pub fn in_app_data() -> Option<Self> {
		let local_app_data = std::env::var_os("LOCALAPPDATA")?;
		Some(Self::in_directory(
			Path::new(&local_app_data).join(metadata::DATA_DIRECTORY),
		))
	}

	/// Reads the settings. A missing file gives the defaults. A file that cannot
	/// be read, has a newer version, or is not valid JSON moves to
	/// `settings.json.bak`, and the defaults replace it. A field with an invalid
	/// value gets its default.
	pub fn load(&self) -> Settings {
		let path = self.directory.join(FILE_NAME);
		let text = match fs::read_to_string(&path) {
			Ok(text) => text,
			Err(error) if error.kind() == io::ErrorKind::NotFound => {
				return Settings::default();
			},
			Err(_) => return self.recover_from_unreadable_file(),
		};
		parse_settings(&text).unwrap_or_else(|| self.recover_from_unreadable_file())
	}

	/// Writes the settings atomically: a crash leaves either the old or the new
	/// file, never a partial one.
	pub fn save(&self, settings: &Settings) -> io::Result<()> {
		fs::create_dir_all(&self.directory)?;
		let document = SettingsDocument { version: SETTINGS_VERSION, settings };
		let text = serde_json::to_string_pretty(&document)?;
		let temporary_path = self.directory.join(TEMPORARY_FILE_NAME);
		let mut file = File::create(&temporary_path)?;
		file.write_all(text.as_bytes())?;
		file.sync_all()?;
		drop(file);
		// On Windows, a rename replaces the old file in one step.
		fs::rename(temporary_path, self.directory.join(FILE_NAME))
	}

	fn recover_from_unreadable_file(&self) -> Settings {
		// If the backup fails, the next save replaces the unreadable file, which
		// the defaults already replaced in memory.
		let _ = fs::rename(
			self.directory.join(FILE_NAME),
			self.directory.join(BACKUP_FILE_NAME),
		);
		Settings::default()
	}
}

/// Version 1 had no monitor device.
fn add_monitor(mut document: Map<String, Value>) -> Map<String, Value> {
	document.insert("monitor".to_owned(), Value::Null);
	document
}

fn parse_settings(text: &str) -> Option<Settings> {
	let Value::Object(mut document) = serde_json::from_str(text).ok()? else {
		return None;
	};
	let version = usize::try_from(document.remove("version")?.as_u64()?).ok()?;
	if version == 0 || version > SETTINGS_VERSION as usize {
		return None;
	}
	for migrate in &MIGRATIONS[version - 1..] {
		document = migrate(document);
	}
	serde_json::from_value(Value::Object(document)).ok()
}

/// Gives a field its default when its value has the wrong type or fails
/// validation, so that one bad field does not reset every setting.
fn default_on_error<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
	D: Deserializer<'de>,
	T: DeserializeOwned + Default,
{
	let value = Value::deserialize(deserializer)?;
	Ok(T::deserialize(value).unwrap_or_default())
}
