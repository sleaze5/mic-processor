//! Versioned JSON files with migrations, backups, and atomic writes.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

use crate::metadata;

/// Turns the JSON object of one version into that of the next version.
pub(crate) type Migration = fn(Map<String, Value>) -> Map<String, Value>;

/// One JSON file that stores its format version.
pub(crate) struct VersionedFile {
	pub directory: PathBuf,
	/// The file name without its extension.
	pub name: String,
	pub version: u32,
	/// The entry at index 0 migrates version 1 to version 2.
	pub migrations: &'static [Migration],
}

#[derive(Serialize)]
struct Document<'a, T> {
	version: u32,
	#[serde(flatten)]
	contents: &'a T,
}

/// The per-user local app data folder of the app. Endpoint IDs belong to one
/// computer, so the data does not roam.
pub(crate) fn find_data_directory() -> Option<PathBuf> {
	let local_app_data = std::env::var_os("LOCALAPPDATA")?;
	Some(Path::new(&local_app_data).join(metadata::DATA_DIRECTORY))
}

impl VersionedFile {
	/// Reads the file. A missing file gives the defaults. A file that cannot be
	/// read, has a newer version, or is not valid JSON moves to a backup, and the
	/// defaults replace it.
	pub fn load<T: DeserializeOwned + Default>(&self) -> T {
		let text = match fs::read_to_string(self.path("json")) {
			Ok(text) => text,
			Err(error) if error.kind() == io::ErrorKind::NotFound => {
				return T::default();
			},
			Err(_) => return self.recover_from_unreadable_file(),
		};
		self.parse_and_migrate(&text)
			.unwrap_or_else(|| self.recover_from_unreadable_file())
	}

	/// Writes the file atomically: a crash leaves either the old or the new file,
	/// never a partial one.
	pub fn save<T: Serialize>(&self, contents: &T) -> io::Result<()> {
		fs::create_dir_all(&self.directory)?;
		let document = Document { version: self.version, contents };
		let text = serde_json::to_string_pretty(&document)?;
		let temporary_path = self.path("json.tmp");
		let mut file = File::create(&temporary_path)?;
		file.write_all(text.as_bytes())?;
		file.sync_all()?;
		drop(file);
		// On Windows, a rename replaces the old file in one step.
		fs::rename(temporary_path, self.path("json"))
	}

	fn path(&self, extension: &str) -> PathBuf {
		self.directory.join(format!("{}.{extension}", self.name))
	}

	fn recover_from_unreadable_file<T: Default>(&self) -> T {
		// If the backup fails, the next save replaces the unreadable file, which
		// the defaults already replaced in memory.
		let _ = fs::rename(self.path("json"), self.path("json.bak"));
		T::default()
	}

	fn parse_and_migrate<T: DeserializeOwned>(&self, text: &str) -> Option<T> {
		let Value::Object(mut document) = serde_json::from_str(text).ok()? else {
			return None;
		};
		let version = usize::try_from(document.remove("version")?.as_u64()?).ok()?;
		if version == 0 || version > self.version as usize {
			return None;
		}
		for migrate in &self.migrations[version - 1..] {
			document = migrate(document);
		}
		serde_json::from_value(Value::Object(document)).ok()
	}
}

/// Gives a field its default when its value has the wrong type or fails
/// validation, so that one bad field does not reset every other one.
pub(crate) fn deserialize_or_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
	D: Deserializer<'de>,
	T: DeserializeOwned + Default,
{
	let value = Value::deserialize(deserializer)?;
	Ok(T::deserialize(value).unwrap_or_default())
}
