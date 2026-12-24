mod common;

use std::path::PathBuf;

use mic_processor::dsp::{EffectKind, EffectState};
use mic_processor::plugins::PluginState;
use mic_processor::profiles::{
	BuiltInEffect, ImportError, ImportReport, NamedProfile, ParseEffectsError,
	PluginEffect, Profile, ProfileEffect, ProfileLibrary, export_effect,
	export_profiles, parse_effects, parse_profiles,
};

use common::TestDirectory;

fn built_in(effect: &ProfileEffect) -> &BuiltInEffect {
	match effect {
		ProfileEffect::BuiltIn(effect) => effect,
		ProfileEffect::Plugin(_) => panic!("the effect is a plugin"),
	}
}

fn preamp_profile(gain: f32) -> Profile {
	let preamp = EffectState::new(EffectKind::Preamp);
	preamp.values().set(0, gain);
	Profile {
		effects: vec![ProfileEffect::BuiltIn(BuiltInEffect::new(&preamp, false))],
		channel_mix: None,
	}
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
	assert_eq!(exported["profiles"][0]["version"], 8);
	assert_eq!(exported["profiles"][0]["effects_chain"][0]["kind"], "preamp");
	assert_eq!(exported["profiles"][0]["effects_chain"][0]["version"], 1);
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

	assert_eq!(
		built_in(&parsed[0].profile.effects[0]).parameters["hysteresis_db"],
		-6.0
	);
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

#[test]
fn pasted_effect_keeps_its_values_and_bypass() {
	let text = r#"{
		"kind": "noise_suppression",
		"version": 1,
		"is_bypassed": true,
		"parameters": {
			"maximum_attenuation_db": 40.0,
			"low_latency": true,
			"voice_threshold_percent": 80.0
		}
	}"#;

	let effects = parse_effects(text).unwrap();

	assert_eq!(effects.len(), 1);
	assert_eq!(built_in(&effects[0]).kind, EffectKind::NoiseSuppression);
	assert!(effects[0].is_bypassed());
	assert_eq!(built_in(&effects[0]).parameters["maximum_attenuation_db"], 40.0);
	assert_eq!(built_in(&effects[0]).parameters["low_latency"], 1.0);
	assert_eq!(built_in(&effects[0]).parameters["voice_threshold_percent"], 80.0);
}

#[test]
fn pasted_effect_without_a_version_reads_as_the_current_version() {
	let with_version =
		r#"{ "kind": "preamp", "version": 1, "parameters": { "gain_db": 4.5 } }"#;
	let without_version = r#"{ "kind": "preamp", "parameters": { "gain_db": 4.5 } }"#;

	assert_eq!(parse_effects(without_version), parse_effects(with_version));
	assert_eq!(parse_effects(with_version).unwrap(), preamp_profile(4.5).effects);
}

#[test]
fn copied_effect_pastes_unchanged() {
	let compressor = EffectState::new(EffectKind::Compressor);
	compressor.values().set(0, -30.0);
	let built_in = ProfileEffect::BuiltIn(BuiltInEffect::new(&compressor, true));
	let plugin = ProfileEffect::Plugin(PluginEffect {
		is_bypassed: false,
		path: PathBuf::from(r"C:\Plugins\Reverb.dll"),
		state: Some(PluginState::Vst2Chunk(vec![1, 2, 3])),
	});

	for effect in [built_in, plugin] {
		assert_eq!(parse_effects(&export_effect(&effect)), Ok(vec![effect]));
	}
}

#[test]
fn pasted_profile_gives_its_effects_in_order() {
	let text = r#"{ "version": 7, "effects_chain": [
		{ "kind": "preamp", "version": 1, "is_bypassed": false, "parameters": {} },
		{ "kind": "compressor", "version": 1, "is_bypassed": true, "parameters": {} }
	] }"#;

	let effects = parse_effects(text).unwrap();

	let kinds: Vec<_> = effects
		.iter()
		.map(|effect| (built_in(effect).kind, effect.is_bypassed()))
		.collect();
	assert_eq!(kinds, [(EffectKind::Preamp, false), (EffectKind::Compressor, true)]);
}

#[test]
fn pasted_older_profile_is_migrated() {
	// Version 1 stored the hysteresis of the gate as a positive distance.
	let text = r#"{ "version": 1, "effects": [
		{ "kind": "noise_gate", "parameters": { "hysteresis": 6 } }
	] }"#;

	let effects = parse_effects(text).unwrap();

	assert_eq!(built_in(&effects[0]).parameters["hysteresis_db"], -6.0);
}

#[test]
fn other_text_empty_profiles_and_newer_effects_are_refused_for_paste() {
	for (text, expected) in [
		("", ParseEffectsError::NotEffects),
		("not json", ParseEffectsError::NotEffects),
		(r#"{ "kind": "reverb" }"#, ParseEffectsError::NotEffects),
		(r#"{ "effects_chain": [] }"#, ParseEffectsError::NotEffects),
		(r#"{ "version": 8, "effects_chain": [] }"#, ParseEffectsError::NotEffects),
		(r#"{ "kind": "preamp", "version": 2 }"#, ParseEffectsError::Newer),
		(r#"{ "version": 9, "effects_chain": [] }"#, ParseEffectsError::Newer),
		(
			r#"{ "version": 8, "effects_chain": [{ "kind": "preamp", "version": 2 }] }"#,
			ParseEffectsError::Newer,
		),
	] {
		assert_eq!(parse_effects(text), Err(expected), "{text}");
	}
}

#[test]
fn imported_profile_with_a_newer_effect_is_refused_as_newer() {
	let text =
		r#"{ "version": 7, "effects_chain": [{ "kind": "preamp", "version": 2 }] }"#;

	assert_eq!(parse_profiles(text, None), Err(ImportError::Newer));
}

#[test]
fn comments_and_trailing_commas_are_accepted() {
	let text = r#"{
		// The gain of the stream.
		"kind": "preamp", /* No version: the current one. */
		"parameters": { "gain_db": 4.5, },
	}"#;

	assert_eq!(parse_effects(text).unwrap(), preamp_profile(4.5).effects);
}

#[test]
fn comment_and_comma_characters_inside_names_stay() {
	let name = r#"Live, // "late" /* ,} */"#;
	let profiles = vec![named(name, 1.0)];

	let parsed = parse_profiles(&export_profiles(&profiles), None).unwrap();

	assert_eq!(parsed, profiles);
}

#[test]
fn a_double_comma_stays_invalid() {
	let text = r#"{ "kind": "preamp",, "parameters": {} }"#;

	assert_eq!(parse_effects(text), Err(ParseEffectsError::NotEffects));
}

#[test]
fn pasted_plugin_keeps_its_full_path_and_state() {
	let text = r#"{
		"kind": "plugin",
		"version": 1,
		"is_bypassed": true,
		"path": "C:\\Program Files\\VstPlugins\\De-esser.dll",
		"state": { "program_index": 2, "parameter_values": [0.5, 2.0] }
	}"#;

	let effects = parse_effects(text).unwrap();

	let expected = ProfileEffect::Plugin(PluginEffect {
		is_bypassed: true,
		path: PathBuf::from(r"C:\Program Files\VstPlugins\De-esser.dll"),
		state: Some(PluginState::Vst2Parameters {
			program_index: 2,
			values: vec![0.5, 1.0],
		}),
	});
	assert_eq!(effects, [expected]);
}

#[test]
fn pasted_plugin_of_a_newer_version_is_refused_as_newer() {
	let text = r#"{ "kind": "plugin", "version": 2, "path": "C:\\A.vst3" }"#;

	assert_eq!(parse_effects(text), Err(ParseEffectsError::Newer));
}
