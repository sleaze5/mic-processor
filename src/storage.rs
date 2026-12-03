use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

use crate::metadata;

pub(crate) type Migration = fn(Map<String, Value>) -> Map<String, Value>;

pub(crate) struct VersionedFile {
	pub directory: PathBuf,
	pub file_stem: String,
	pub version: u32,
	/// Index 0 migrates version 1 to version 2.
	pub migrations: &'static [Migration],
}

#[derive(Serialize)]
struct Document<'a, T> {
	version: u32,
	#[serde(flatten)]
	contents: &'a T,
}

/// Endpoint IDs belong to one computer, so the data does not roam.
pub(crate) fn find_data_directory() -> Option<PathBuf> {
	let local_app_data = std::env::var_os("LOCALAPPDATA")?;
	Some(Path::new(&local_app_data).join(metadata::DATA_DIRECTORY))
}

impl VersionedFile {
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
		self.directory.join(format!("{}.{extension}", self.file_stem))
	}

	fn recover_from_unreadable_file<T: Default>(&self) -> T {
		// Without a backup, the next save replaces the unreadable file.
		let _ = fs::rename(self.path("json"), self.path("json.bak"));
		T::default()
	}

	fn parse_and_migrate<T: DeserializeOwned>(&self, text: &str) -> Option<T> {
		let Value::Object(document) = serde_json::from_str(text).ok()? else {
			return None;
		};
		migrate(document, self.version, self.migrations).ok()
	}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MigrationError {
	Invalid,
	Newer,
}

pub(crate) fn migrate<T: DeserializeOwned>(
	mut document: Map<String, Value>,
	current_version: u32,
	migrations: &[Migration],
) -> Result<T, MigrationError> {
	let version = document
		.remove("version")
		.and_then(|version| version.as_u64())
		.and_then(|version| usize::try_from(version).ok())
		.filter(|version| *version > 0)
		.ok_or(MigrationError::Invalid)?;
	if version > current_version as usize {
		return Err(MigrationError::Newer);
	}
	for migrate in &migrations[version - 1..] {
		document = migrate(document);
	}
	serde_json::from_value(Value::Object(document)).map_err(|_| MigrationError::Invalid)
}

pub(crate) fn deserialize_or_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
	D: Deserializer<'de>,
	T: DeserializeOwned + Default,
{
	let value = Value::deserialize(deserializer)?;
	Ok(T::deserialize(value).unwrap_or_default())
}
