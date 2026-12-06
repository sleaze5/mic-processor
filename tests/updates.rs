use mic_processor::metadata::GITHUB;
use mic_processor::updates::{Release, UpdateCheck, UpdateCheckError, find_update};

fn releases(entries: &[(&str, bool, bool)]) -> String {
	let entries: Vec<serde_json::Value> = entries
		.iter()
		.map(|(tag, is_draft, is_prerelease)| {
			serde_json::json!({
				"tag_name": tag,
				"draft": is_draft,
				"prerelease": is_prerelease,
			})
		})
		.collect();
	serde_json::Value::from(entries).to_string()
}

fn available(tag: &str) -> UpdateCheck {
	UpdateCheck::Available(Release {
		tag: tag.to_owned(),
		page_url: GITHUB.release_url(tag),
	})
}

#[test]
fn github_repository_matches_the_package_repository() {
	assert_eq!(GITHUB.repository_url(), env!("CARGO_PKG_REPOSITORY"));
}

#[test]
fn newer_release_is_available_and_the_same_release_is_up_to_date() {
	let list = releases(&[("v0.2.0", false, false), ("v0.1.0", false, false)]);

	assert_eq!(find_update(&list, "0.1.0").unwrap(), available("v0.2.0"));
	assert_eq!(find_update(&list, "0.2.0").unwrap(), UpdateCheck::UpToDate);
}

#[test]
fn versions_compare_by_number_and_not_by_text() {
	let list = releases(&[("v0.9.0", false, false), ("v0.10.0", false, false)]);

	assert_eq!(find_update(&list, "0.9.0").unwrap(), available("v0.10.0"));
}

#[test]
fn older_release_is_never_an_update() {
	let list = releases(&[("v0.1.0", false, false)]);

	assert_eq!(find_update(&list, "0.2.0").unwrap(), UpdateCheck::UpToDate);
}

#[test]
fn stable_version_ignores_pre_releases_and_drafts() {
	let list = releases(&[
		("v0.3.0", true, false),
		("v0.2.0-alpha.1", false, true),
		("v0.1.0", false, false),
	]);

	assert_eq!(find_update(&list, "0.1.0").unwrap(), UpdateCheck::UpToDate);
}

// Semantic Versioning 2.0.0, section 11: 1.0.0-alpha < 1.0.0-alpha.1 <
// 1.0.0-alpha.beta < 1.0.0-beta < 1.0.0-beta.2 < 1.0.0-beta.11 < 1.0.0-rc.1 < 1.0.0.
#[test]
fn pre_release_version_follows_the_precedence_of_semantic_versioning() {
	let ordered = [
		"1.0.0-alpha",
		"1.0.0-alpha.1",
		"1.0.0-alpha.beta",
		"1.0.0-beta",
		"1.0.0-beta.2",
		"1.0.0-beta.11",
		"1.0.0-rc.1",
		"1.0.0",
	];
	for pair in ordered.windows(2) {
		let (current, next) = (pair[0], pair[1]);
		let list = releases(&[(&format!("v{next}"), false, next.contains('-'))]);

		assert_eq!(
			find_update(&list, current).unwrap(),
			available(&format!("v{next}")),
			"{current} -> {next}"
		);
	}
}

#[test]
fn tags_that_are_no_versions_are_ignored() {
	let list = releases(&[("nightly", false, false), ("v0.1", false, false)]);

	assert_eq!(find_update(&list, "0.1.0").unwrap(), UpdateCheck::UpToDate);
}

#[test]
fn response_that_is_no_release_list_is_an_error() {
	let outcome = find_update(r#"{ "message": "API rate limit exceeded" }"#, "0.1.0");

	assert!(matches!(outcome, Err(UpdateCheckError::InvalidResponse)), "{outcome:?}");
}
