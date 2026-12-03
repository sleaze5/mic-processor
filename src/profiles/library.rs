use std::path::PathBuf;
use std::{fmt, fs, io};

use super::{MIGRATIONS, NamedProfile, PROFILE_VERSION, Profile};
use crate::storage::{VersionedFile, find_data_directory};

pub const DEFAULT_PROFILE_NAME: &str = "Default";
const DIRECTORY_NAME: &str = "profiles";
const EXTENSION: &str = "json";
const MAX_NAME_LENGTH: usize = 40;
/// The name of an imported profile whose own name has no valid character.
pub(super) const IMPORTED_NAME: &str = "Imported profile";
/// Windows gives these names to devices, also with an extension.
const RESERVED_NAMES: [&str; 22] = [
	"con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7",
	"com8", "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8",
	"lpt9",
];

/// The profiles of the user, with one file for each.
pub struct ProfileLibrary {
	directory: PathBuf,
}

impl ProfileLibrary {
	pub fn in_directory(directory: impl Into<PathBuf>) -> Self {
		Self { directory: directory.into() }
	}

	pub fn in_app_data() -> Option<Self> {
		Some(Self::in_directory(find_data_directory()?.join(DIRECTORY_NAME)))
	}

	/// The names in alphabetical order. The default profile always exists, also
	/// without a file.
	pub fn names(&self) -> Vec<String> {
		let mut names: Vec<String> = fs::read_dir(&self.directory)
			.into_iter()
			.flatten()
			.filter_map(|entry| {
				let path = entry.ok()?.path();
				let is_profile =
					path.extension().is_some_and(|extension| extension == EXTENSION);
				let name = path.file_stem()?.to_str()?.to_owned();
				(is_profile && validate_name(&name).is_ok()).then_some(name)
			})
			.collect();
		if !names.iter().any(|name| is_default(name)) {
			names.push(DEFAULT_PROFILE_NAME.to_owned());
		}
		names.sort_by_key(|name| name.to_lowercase());
		names
	}

	/// Reads a profile. An effect that this version does not know is left out, and a
	/// missing profile or an invalid name gives an empty profile.
	pub fn load(&self, name: &str) -> Profile {
		self.file(name).map(|file| file.load()).unwrap_or_default()
	}

	/// Writes a profile, in place of the one with this name.
	pub fn save(&self, name: &str, profile: &Profile) -> Result<(), ProfileError> {
		Ok(self.file(name)?.save(profile)?)
	}

	/// The existing profile with this name, in the spelling of its file.
	pub fn find(&self, name: &str) -> Option<String> {
		let name = name.to_lowercase();
		self.names().into_iter().find(|existing| existing.to_lowercase() == name)
	}

	/// The base, or the base with the first number that makes the name unused.
	pub fn find_unused_name(&self, base: &str) -> String {
		let mut name = shorten(base, "");
		let mut number = 2;
		while self.contains(&name) {
			name = shorten(base, &format!(" {number}"));
			number += 1;
		}
		name
	}

	/// Creates a profile and returns its name without outer spaces.
	pub fn create(
		&self,
		name: &str,
		profile: &Profile,
	) -> Result<String, ProfileError> {
		let name = validate_name(name)?;
		if self.contains(name) {
			return Err(ProfileError::NameTaken);
		}
		self.save(name, profile)?;
		Ok(name.to_owned())
	}

	/// Renames a profile and returns its new name without outer spaces.
	pub fn rename(&self, from: &str, to: &str) -> Result<String, ProfileError> {
		if is_default(from) {
			return Err(ProfileError::DefaultProfile);
		}
		let to = validate_name(to)?;
		let is_other_case = from.to_lowercase() == to.to_lowercase();
		if self.contains(to) && !is_other_case {
			return Err(ProfileError::NameTaken);
		}
		fs::rename(self.path(from)?, self.path(to)?)?;
		Ok(to.to_owned())
	}

	/// Deletes a profile other than the default profile.
	pub fn delete(&self, name: &str) -> Result<(), ProfileError> {
		if is_default(name) {
			return Err(ProfileError::DefaultProfile);
		}
		fs::remove_file(self.path(name)?)?;
		Ok(())
	}

	/// Every profile with its name, in the order of `names`.
	pub fn load_all(&self) -> Vec<NamedProfile> {
		self.names()
			.into_iter()
			.map(|name| NamedProfile { profile: self.load(&name), name })
			.collect()
	}

	/// Adds the profiles. A profile that equals the one of its name already is
	/// skipped, so that a second import of a backup changes nothing. Another
	/// profile with a taken name gets the first free number.
	pub fn import(
		&self,
		profiles: &[NamedProfile],
	) -> Result<ImportReport, ProfileError> {
		let mut report = ImportReport::default();
		for named in profiles {
			let base = sanitize_name(&named.name);
			if let Some(existing) = self.find(&base)
				&& self.load(&existing) == named.profile
			{
				report.unchanged.push(existing);
				continue;
			}
			let name = self.create(&self.find_unused_name(&base), &named.profile)?;
			report.imported.push(name);
		}
		Ok(report)
	}

	/// Windows compares file names without their case.
	fn contains(&self, name: &str) -> bool {
		self.find(name).is_some()
	}

	/// The validation keeps every path inside the directory.
	fn path(&self, name: &str) -> Result<PathBuf, ProfileError> {
		Ok(self.directory.join(format!("{}.{EXTENSION}", validate_name(name)?)))
	}

	fn file(&self, name: &str) -> Result<VersionedFile, ProfileError> {
		Ok(VersionedFile {
			directory: self.directory.clone(),
			name: validate_name(name)?.to_owned(),
			version: PROFILE_VERSION,
			migrations: &MIGRATIONS,
		})
	}
}

/// What an import did with each profile.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportReport {
	/// The names of the new profiles.
	pub imported: Vec<String>,
	/// The existing profiles that already held the same sound.
	pub unchanged: Vec<String>,
}

/// The name without the characters that a file name cannot hold, shortened to
/// the longest name.
fn sanitize_name(name: &str) -> String {
	let kept: String =
		name.chars().filter(|character| !is_forbidden_in_name(*character)).collect();
	let name = shorten(kept.trim(), "");
	if validate_name(&name).is_ok() { name } else { IMPORTED_NAME.to_owned() }
}

pub fn is_default(name: &str) -> bool {
	name.eq_ignore_ascii_case(DEFAULT_PROFILE_NAME)
}

/// The text with the suffix, and only as much of the text as a name can hold.
fn shorten(text: &str, suffix: &str) -> String {
	let length = MAX_NAME_LENGTH - suffix.chars().count();
	let start: String = text.chars().take(length).collect();
	format!("{}{suffix}", start.trim_end())
}

/// Windows forbids these characters in file names, and a period would start the
/// extension.
fn is_forbidden_in_name(character: char) -> bool {
	character.is_control()
		|| matches!(
			character,
			'<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' | '.'
		)
}

/// The name without outer spaces, if Windows accepts it as a file name.
fn validate_name(name: &str) -> Result<&str, ProfileError> {
	let name = name.trim();
	let has_invalid_character = name.chars().any(is_forbidden_in_name);
	let is_valid = !name.is_empty()
		&& name.chars().count() <= MAX_NAME_LENGTH
		&& !has_invalid_character
		&& !RESERVED_NAMES.contains(&name.to_lowercase().as_str());
	if is_valid { Ok(name) } else { Err(ProfileError::InvalidName) }
}

#[derive(Debug)]
pub enum ProfileError {
	InvalidName,
	NameTaken,
	DefaultProfile,
	File(io::Error),
}

impl From<io::Error> for ProfileError {
	fn from(error: io::Error) -> Self {
		Self::File(error)
	}
}

impl fmt::Display for ProfileError {
	fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
		match self {
			Self::InvalidName => write!(
				formatter,
				"Use 1 to {MAX_NAME_LENGTH} characters without < > : \" / \\ | ? * or a period. Windows reserves names such as CON and NUL."
			),
			Self::NameTaken => {
				formatter.write_str("Another profile has this name. Use another name.")
			},
			Self::DefaultProfile => formatter
				.write_str("The default profile keeps its name and cannot be deleted."),
			Self::File(error) => {
				write!(formatter, "Could not change the profile file: {error}")
			},
		}
	}
}

impl std::error::Error for ProfileError {}
