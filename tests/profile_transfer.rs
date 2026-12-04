mod common;

use mic_processor::dsp::{EffectKind, EffectState};
use mic_processor::profiles::{
	ImportError, ImportReport, NamedProfile, Profile, ProfileEffect, ProfileLibrary,
	export_profiles, parse_profiles,
};

use common::TestDirectory;

fn preamp_profile(gain: f32) -> Profile {
	let preamp = EffectState::new(EffectKind::Preamp);
	preamp.values().set(0, gain);
	Profile { effects: vec![ProfileEffect::new(&preamp, false)], channel_mix: None }
}

fn named(name: &str, gain: f32) -> NamedProfile {
	NamedProfile { name: name.to_owned(), profile: preamp_profile(gain) }
}

#[test]
fn exported_profiles_import_unchanged_with_their_names() {
	let profiles = vec![named("Stream", 6.5), named("Podcast", -3.0)];

	let parsed = parse_profiles(&export_profiles(&profiles), None).unwrap();

	assert_eq!(parsed, profiles);
}

#[test]
fn export_names_its_format_and_versions() {
	let exported: serde_json::Value =
		serde_json::from_str(&export_profiles(&[named("Stream", 1.0)])).unwrap();

	assert_eq!(exported["format"], "mic-processor-profiles");
	assert_eq!(exported["version"], 1);
	assert_eq!(exported["profiles"][0]["name"], "Stream");
	assert_eq!(exported["profiles"][0]["version"], 6);
	assert_eq!(exported["profiles"][0]["effects_chain"][0]["kind"], "preamp");
}

#[test]
fn older_profiles_inside_an_export_are_migrated() {
	// Version 1 stored the hysteresis of the gate as a positive distance.
	let text = r#"{
		"format": "mic-processor-profiles",
		"version": 1,
		"profiles": [{ "name": "Old", "version": 1, "effects": [
			{ "kind": "noise_gate", "parameters": { "hysteresis": 6 } }
		] }]
	}"#;

	let parsed = parse_profiles(text, None).unwrap();

	assert_eq!(parsed[0].profile.effects[0].parameters["hysteresis_db"], -6.0);
	assert_eq!(parsed[0].profile.channel_mix, None);
}

#[test]
fn a_file_of_the_profiles_folder_imports_under_its_file_name() {
	let text = r#"{ "version": 3, "effects": [], "channel_mix": null }"#;

	let parsed = parse_profiles(text, Some("Desk")).unwrap();

	assert_eq!(
		parsed,
		[NamedProfile { name: "Desk".to_owned(), profile: Profile::default() }]
	);
}

#[test]
fn other_text_and_newer_exports_are_refused() {
	for (text, expected) in [
		("not json", ImportError::NotProfiles),
		(r#"{ "effects": [] }"#, ImportError::NotProfiles),
		(
			r#"{ "format": "mic-processor-profiles", "version": 1, "profiles": [] }"#,
			ImportError::NotProfiles,
		),
		(
			r#"{ "format": "mic-processor-profiles", "version": 2, "profiles": [] }"#,
			ImportError::Newer,
		),
		(
			r#"{ "format": "mic-processor-profiles", "version": 1, "profiles": [{ "name": "A", "version": 9 }] }"#,
			ImportError::Newer,
		),
	] {
		assert_eq!(parse_profiles(text, None), Err(expected), "{text}");
	}
}

#[test]
fn import_keeps_existing_profiles_and_skips_identical_ones() {
	let directory = TestDirectory::new("import");
	let library = ProfileLibrary::in_directory(directory.path());
	library.save("Stream", &preamp_profile(6.5)).unwrap();

	let report = library
		.import(&[named("Stream", 6.5), named("stream", 1.0), named("Podcast", -3.0)])
		.unwrap();

	assert_eq!(
		report,
		ImportReport {
			imported: vec!["stream 2".to_owned(), "Podcast".to_owned()],
			unchanged: vec!["Stream".to_owned()],
		}
	);
	assert_eq!(library.load("stream 2"), preamp_profile(1.0));
	assert_eq!(library.load("Stream"), preamp_profile(6.5));
	let again = library.import(&library.load_all()).unwrap();
	assert!(again.imported.is_empty(), "{again:?}");
}

#[test]
fn imported_names_become_valid_file_names() {
	let directory = TestDirectory::new("import-names");
	let library = ProfileLibrary::in_directory(directory.path());

	let report = library
		.import(&[named("../Live: v2.0", 1.0), named("CON", 2.0), named("***", 3.0)])
		.unwrap();

	assert_eq!(report.imported, ["Live v20", "Imported profile", "Imported profile 2"]);
	let file_inside_profiles_folder = directory.file("Live v20.json");
	assert!(file_inside_profiles_folder.exists());
}
