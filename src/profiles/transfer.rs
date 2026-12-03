//! Export and import of profiles: one JSON format for one profile or for every
//! profile, as a file or as text on the clipboard. The format has its own
//! version, and each profile inside keeps the version of the profile format, so
//! that an export of an older app imports with the same migrations as a file.

use std::fmt;

use serde::Serialize;
use serde_json::{Map, Value};

use super::library::IMPORTED_NAME;
use super::{MIGRATIONS, PROFILE_VERSION, Profile};
use crate::metadata;
use crate::storage::{MigrationError, migrate};

/// Names the format, so that the app rejects other JSON with a clear error.
const EXPORT_FORMAT: &str = "mic-processor-profiles";
const EXPORT_VERSION: u32 = 1;

/// A profile with the name that it had in its library.
#[derive(Clone, Debug, PartialEq)]
pub struct NamedProfile {
	pub name: String,
	pub profile: Profile,
}

#[derive(Serialize)]
struct Export<'a> {
	format: &'static str,
	version: u32,
	/// For the reader of the file only. The import ignores it.
	app_version: &'static str,
	profiles: Vec<ExportedProfile<'a>>,
}

#[derive(Serialize)]
struct ExportedProfile<'a> {
	name: &'a str,
	version: u32,
	#[serde(flatten)]
	profile: &'a Profile,
}

/// The profiles as indented JSON.
pub fn export_profiles(profiles: &[NamedProfile]) -> String {
	let export = Export {
		format: EXPORT_FORMAT,
		version: EXPORT_VERSION,
		app_version: metadata::VERSION,
		profiles: profiles
			.iter()
			.map(|named| ExportedProfile {
				name: &named.name,
				version: PROFILE_VERSION,
				profile: &named.profile,
			})
			.collect(),
	};
	// A profile holds only strings, numbers, and booleans, which always serialize.
	serde_json::to_string_pretty(&export).unwrap_or_default()
}

/// Reads an export, or a single profile file of the profiles folder, which takes
/// `file_name` as its name. Each profile moves to the current version. A profile
/// that cannot be read is left out, and an effect that this version does not
/// know is left out of its profile.
pub fn parse_profiles(
	text: &str,
	file_name: Option<&str>,
) -> Result<Vec<NamedProfile>, ImportError> {
	let Ok(Value::Object(mut document)) = serde_json::from_str(text) else {
		return Err(ImportError::NotProfiles);
	};
	if document.get("format").and_then(Value::as_str) != Some(EXPORT_FORMAT) {
		// A file of the profiles folder holds one profile and its version.
		let profile = read_profile(document)?;
		let name = file_name.unwrap_or(IMPORTED_NAME).to_owned();
		return Ok(vec![NamedProfile { name, profile }]);
	}
	let version = document.get("version").and_then(Value::as_u64);
	if version.is_none_or(|version| version > u64::from(EXPORT_VERSION)) {
		return Err(ImportError::Newer);
	}
	let Some(Value::Array(entries)) = document.remove("profiles") else {
		return Err(ImportError::NotProfiles);
	};
	let mut profiles = Vec::new();
	for entry in entries {
		let Value::Object(mut entry) = entry else {
			continue;
		};
		let name = match entry.remove("name") {
			Some(Value::String(name)) => name,
			_ => IMPORTED_NAME.to_owned(),
		};
		match read_profile(entry) {
			Ok(profile) => profiles.push(NamedProfile { name, profile }),
			Err(ImportError::Newer) => return Err(ImportError::Newer),
			Err(_) => {},
		}
	}
	if profiles.is_empty() {
		return Err(ImportError::NotProfiles);
	}
	Ok(profiles)
}

fn read_profile(document: Map<String, Value>) -> Result<Profile, ImportError> {
	migrate(document, PROFILE_VERSION, &MIGRATIONS).map_err(|error| match error {
		MigrationError::Invalid => ImportError::NotProfiles,
		MigrationError::Newer => ImportError::Newer,
	})
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportError {
	NotProfiles,
	Newer,
}

impl fmt::Display for ImportError {
	fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
		formatter.write_str(match self {
			Self::NotProfiles => {
				"The text holds no profiles of this app. Use a file or text that the app exported."
			},
			Self::Newer => {
				"A newer version of the app exported these profiles. Update the app."
			},
		})
	}
}

impl std::error::Error for ImportError {}
