mod https;
mod version;

use std::fmt;

use serde::Deserialize;

use crate::metadata;
use version::Version;

pub use https::RequestError;

const API_HOST: &str = "api.github.com";
// GitHub lists the newest releases first.
const RELEASES_PER_PAGE: usize = 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateCheck {
	UpToDate,
	Available(Release),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
	pub tag: String,
	pub page_url: String,
}

#[derive(Deserialize)]
struct ReleaseEntry {
	tag_name: String,
	#[serde(default)]
	draft: bool,
	#[serde(default)]
	prerelease: bool,
}

/// Asks GitHub for the releases of the repository. Blocks for up to the timeouts of
/// the request, so call it off the UI thread.
pub fn check_for_update() -> Result<UpdateCheck, UpdateCheckError> {
	let path = format!(
		"{}?per_page={RELEASES_PER_PAGE}",
		metadata::GITHUB.releases_api_path()
	);
	let user_agent = format!("{}/{}", metadata::NAME, metadata::VERSION);
	let releases = https::get_text(API_HOST, &path, &user_agent)
		.map_err(UpdateCheckError::Request)?;
	find_update(&releases, metadata::VERSION)
}

/// Finds the newest release in the JSON list of GitHub releases that is newer than
/// the current version. A pre-release counts only while the current version is one.
pub fn find_update(
	releases_json: &str,
	current_version: &str,
) -> Result<UpdateCheck, UpdateCheckError> {
	let current =
		Version::parse(current_version).ok_or(UpdateCheckError::InvalidResponse)?;
	let entries: Vec<ReleaseEntry> = serde_json::from_str(releases_json)
		.map_err(|_| UpdateCheckError::InvalidResponse)?;
	let newest = entries
		.into_iter()
		.filter(|entry| !entry.draft)
		.filter(|entry| current.is_prerelease() || !entry.prerelease)
		.filter_map(|entry| Some((Version::parse(&entry.tag_name)?, entry)))
		.max_by(|(version, _), (other, _)| version.cmp(other));
	Ok(match newest {
		Some((version, entry)) if version > current => {
			UpdateCheck::Available(Release {
				page_url: metadata::GITHUB.release_url(&entry.tag_name),
				tag: entry.tag_name,
			})
		},
		_ => UpdateCheck::UpToDate,
	})
}

#[derive(Debug)]
pub enum UpdateCheckError {
	Request(RequestError),
	InvalidResponse,
}

impl fmt::Display for UpdateCheckError {
	fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
		formatter.write_str("Could not check for updates. Try again later.")
	}
}

impl std::error::Error for UpdateCheckError {
	fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
		match self {
			Self::Request(error) => Some(error),
			Self::InvalidResponse => None,
		}
	}
}
