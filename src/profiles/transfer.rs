use std::fmt;

use serde::Serialize;
use serde_json::{Map, Value};

use super::library::IMPORTED_NAME;
use super::{
	MIGRATIONS, PROFILE_VERSION, Profile, ProfileEffect, has_newer_effect, read_effect,
};
use crate::metadata;
use crate::storage::{MigrationError, migrate};

const EXPORT_FORMAT: &str = "mic-processor-profiles";
const EXPORT_VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq)]
pub struct NamedProfile {
	pub name: String,
	pub profile: Profile,
}

#[derive(Serialize)]
struct Export<'a> {
	format: &'static str,
	version: u32,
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

/// The JSON that [`parse_effects`] takes.
pub fn export_effect(effect: &ProfileEffect) -> String {
	// An effect holds only strings, numbers, and booleans, which always serialize.
	serde_json::to_string_pretty(effect).unwrap_or_default()
}

pub fn parse_profiles(
	text: &str,
	file_name: Option<&str>,
) -> Result<Vec<NamedProfile>, ImportError> {
	let Ok(Value::Object(mut document)) = parse_hand_written_json(text) else {
		return Err(ImportError::NotProfiles);
	};
	if document.get("format").and_then(Value::as_str) != Some(EXPORT_FORMAT) {
		// Not an export, so a single profile file.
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
			Err(MigrationError::Newer) => return Err(ImportError::Newer),
			// An unreadable profile is left out.
			Err(MigrationError::Invalid) => {},
		}
	}
	if profiles.is_empty() {
		return Err(ImportError::NotProfiles);
	}
	Ok(profiles)
}

/// Takes one effect, or the effects of one profile.
pub fn parse_effects(text: &str) -> Result<Vec<ProfileEffect>, ParseEffectsError> {
	let Ok(Value::Object(document)) = parse_hand_written_json(text) else {
		return Err(ParseEffectsError::NotEffects);
	};
	let effects = if document.contains_key("kind") {
		vec![read_effect(document)?]
	} else {
		read_profile(document)?.effects
	};
	if effects.is_empty() {
		return Err(ParseEffectsError::NotEffects);
	}
	Ok(effects)
}

/// A profile with an effect that is newer than the app counts as newer.
fn read_profile(document: Map<String, Value>) -> Result<Profile, MigrationError> {
	if has_newer_effect(&document) {
		return Err(MigrationError::Newer);
	}
	migrate(document, PROFILE_VERSION, &MIGRATIONS)
}

/// Accepts the comments and trailing commas that people add to JSON by hand.
fn parse_hand_written_json(text: &str) -> serde_json::Result<Value> {
	serde_json::from_str(&remove_comments_and_trailing_commas(text))
}

fn remove_comments_and_trailing_commas(text: &str) -> String {
	let mut cleaned = String::with_capacity(text.len());
	let mut characters = text.chars().peekable();
	// A comma is written only once the next token shows that it does not end a list.
	let mut has_pending_comma = false;
	while let Some(character) = characters.next() {
		match character {
			'/' if characters.peek() == Some(&'/') => {
				characters.by_ref().find(|next| *next == '\n');
				cleaned.push('\n');
			},
			'/' if characters.peek() == Some(&'*') => {
				characters.next();
				let mut previous = '/';
				characters.by_ref().find(|next| {
					let is_end = previous == '*' && *next == '/';
					previous = *next;
					is_end
				});
				cleaned.push(' ');
			},
			',' => {
				if std::mem::replace(&mut has_pending_comma, true) {
					cleaned.push(',');
				}
			},
			character if character.is_whitespace() => cleaned.push(character),
			character => {
				if std::mem::take(&mut has_pending_comma)
					&& !matches!(character, '}' | ']')
				{
					cleaned.push(',');
				}
				cleaned.push(character);
				if character == '"' {
					copy_rest_of_string(&mut characters, &mut cleaned);
				}
			},
		}
	}
	if has_pending_comma {
		cleaned.push(',');
	}
	cleaned
}

fn copy_rest_of_string(
	characters: &mut impl Iterator<Item = char>,
	cleaned: &mut String,
) {
	while let Some(character) = characters.next() {
		cleaned.push(character);
		match character {
			'\\' => cleaned.extend(characters.next()),
			'"' => return,
			_ => {},
		}
	}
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

impl From<MigrationError> for ImportError {
	fn from(error: MigrationError) -> Self {
		match error {
			MigrationError::Invalid => Self::NotProfiles,
			MigrationError::Newer => Self::Newer,
		}
	}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParseEffectsError {
	NotEffects,
	Newer,
}

impl fmt::Display for ParseEffectsError {
	fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
		formatter.write_str(match self {
			Self::NotEffects => {
				"The clipboard holds no effects of this app. Copy the JSON of an effect or a profile."
			},
			Self::Newer => {
				"A newer version of the app saved these effects. Update the app."
			},
		})
	}
}

impl std::error::Error for ParseEffectsError {}

impl From<MigrationError> for ParseEffectsError {
	fn from(error: MigrationError) -> Self {
		match error {
			MigrationError::Invalid => Self::NotEffects,
			MigrationError::Newer => Self::Newer,
		}
	}
}
