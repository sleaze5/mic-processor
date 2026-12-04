mod common;

use std::fs;

use mic_processor::dsp::{EffectKind, EffectState};
use mic_processor::engine::ChannelMix;
use mic_processor::profiles::{
	DEFAULT_PROFILE_NAME, Profile, ProfileEffect, ProfileError, ProfileLibrary,
};

use common::TestDirectory;

#[test]
fn saved_effects_keep_their_order_parameters_and_bypass() {
	let directory = TestDirectory::new("round-trip");
	let library = ProfileLibrary::in_directory(directory.path());
	let (loud, quiet) =
		(EffectState::new(EffectKind::Preamp), EffectState::new(EffectKind::Preamp));
	loud.values().set(0, 12.5);
	quiet.values().set(0, -6.1);
	let profile = Profile {
		effects: vec![
			ProfileEffect::new(&loud, false),
			ProfileEffect::new(&quiet, true),
		],
		channel_mix: Some(ChannelMix::from_weights(vec![70.0, 30.0]).unwrap()),
	};

	library.save("Voice", &profile).unwrap();
	let loaded = library.load("Voice");

	assert_eq!(loaded, profile);
	let gains: Vec<f32> =
		loaded.effects.iter().map(|effect| effect.to_state().values().get(0)).collect();
	assert_eq!(gains, [12.5, -6.1]);
}

#[test]
fn unknown_effects_and_invalid_values_never_lose_the_other_effects() {
	let directory = TestDirectory::new("invalid");
	fs::write(
		directory.file("Default.json"),
		r#"{ "version": 1, "effects": [
			{ "kind": "reverb", "parameters": {} },
			{ "kind": "preamp", "parameters": { "gain": "loud", "invert_polarity": 1 } },
			{ "kind": "preamp", "is_bypassed": true, "parameters": { "gain": 900 } }
		] }"#,
	)
	.unwrap();

	let profile =
		ProfileLibrary::in_directory(directory.path()).load(DEFAULT_PROFILE_NAME);

	let states: Vec<EffectState> =
		profile.effects.iter().map(ProfileEffect::to_state).collect();
	assert_eq!(states.len(), 2);
	assert_eq!(states[0].values().get(0).to_bits(), 0.0_f32.to_bits());
	assert!(states[0].values().is_on(1));
	assert!(profile.effects[1].is_bypassed);
	let preamp_maximum_gain = 40.0_f32;
	assert_eq!(states[1].values().get(0).to_bits(), preamp_maximum_gain.to_bits());
}

#[test]
fn version_1_gate_keeps_its_closing_level() {
	let directory = TestDirectory::new("version-1");
	fs::write(
		directory.file("Default.json"),
		r#"{ "version": 1, "effects": [
			{ "kind": "noise_gate", "parameters": { "threshold": -32, "hysteresis": 4 } }
		] }"#,
	)
	.unwrap();

	let profile =
		ProfileLibrary::in_directory(directory.path()).load(DEFAULT_PROFILE_NAME);

	// Version 1 closed the gate 4 dB below the threshold.
	assert_eq!(
		profile.effects[0].parameters["hysteresis_db"].to_bits(),
		(-4.0_f32).to_bits()
	);
	assert_eq!(
		profile.effects[0].parameters["threshold_dbfs"].to_bits(),
		(-32.0_f32).to_bits()
	);
}

#[test]
fn loaded_effect_has_every_parameter_in_its_range() {
	let directory = TestDirectory::new("normalized");
	fs::write(
		directory.file("Default.json"),
		r#"{ "version": 4, "effects": [
			{ "kind": "noise_suppression", "parameters": { "grace_period_ms": 99999, "low_latency": true } }
		] }"#,
	)
	.unwrap();

	let profile =
		ProfileLibrary::in_directory(directory.path()).load(DEFAULT_PROFILE_NAME);

	let defaults =
		ProfileEffect::new(&EffectState::new(EffectKind::NoiseSuppression), false);
	let effect = &profile.effects[0];
	assert_eq!(effect.parameters.len(), defaults.parameters.len());
	assert!(effect.parameters["grace_period_ms"] < 99999.0);
	assert_eq!(effect.parameters["low_latency"], 1.0);
	assert_eq!(effect.parameters["mix_percent"], defaults.parameters["mix_percent"]);
}

#[test]
fn saved_profile_stores_every_parameter_with_its_type() {
	let directory = TestDirectory::new("stored-types");
	let library = ProfileLibrary::in_directory(directory.path());

	library.save("Gate", &profile_with(EffectKind::NoiseGate)).unwrap();

	let saved: serde_json::Value =
		serde_json::from_str(&fs::read_to_string(directory.file("Gate.json")).unwrap())
			.unwrap();
	let parameters = &saved["effects"][0]["parameters"];
	let defaults = ProfileEffect::new(&EffectState::new(EffectKind::NoiseGate), false);
	assert_eq!(saved["version"], 4);
	assert_eq!(parameters.as_object().unwrap().len(), defaults.parameters.len());
	assert_eq!(parameters["mode"], 0);
	assert!(parameters["threshold_dbfs"].is_f64());
	assert_eq!(saved["channel_mix"], serde_json::Value::Null);
}

#[test]
fn version_3_effect_keeps_its_values_under_the_keys_with_units() {
	let directory = TestDirectory::new("version-3");
	fs::write(
		directory.file("Default.json"),
		r#"{ "version": 3, "channel_mix": null, "effects": [
			{ "kind": "noise_suppression", "parameters": { "grace_period": 300, "low_latency": 1.0 } },
			{ "kind": "parametric_eq", "parameters": { "band_7_gain": 4.5, "band_7_octaves": 2, "output_gain": -2 } }
		] }"#,
	)
	.unwrap();

	let profile =
		ProfileLibrary::in_directory(directory.path()).load(DEFAULT_PROFILE_NAME);

	let (suppression, equalizer) = (&profile.effects[0], &profile.effects[1]);
	assert_eq!(suppression.parameters["grace_period_ms"], 300.0);
	assert_eq!(suppression.parameters["low_latency"], 1.0);
	assert_eq!(equalizer.parameters["band_7_gain_db"], 4.5);
	assert_eq!(equalizer.parameters["band_7_bandwidth_octaves"], 2.0);
	assert_eq!(equalizer.parameters["output_gain_db"], -2.0);
}

#[test]
fn unused_eq_band_keeps_only_its_switch() {
	let directory = TestDirectory::new("unused-band");
	let library = ProfileLibrary::in_directory(directory.path());

	library.save("EQ", &profile_with(EffectKind::ParametricEq)).unwrap();

	let saved: serde_json::Value =
		serde_json::from_str(&fs::read_to_string(directory.file("EQ.json")).unwrap())
			.unwrap();
	let parameters = saved["effects"][0]["parameters"].as_object().unwrap();
	assert_eq!(parameters["band_10_is_used"], false);
	assert!(!parameters.contains_key("band_10_frequency_hz"));
	assert_eq!(parameters["band_1_is_used"], true);
	assert!(parameters.contains_key("band_1_frequency_hz"));
	assert!(parameters.contains_key("output_gain_db"));
	assert_eq!(library.load("EQ"), profile_with(EffectKind::ParametricEq));
}

fn profile_with(kind: EffectKind) -> Profile {
	Profile {
		effects: vec![ProfileEffect::new(&EffectState::new(kind), false)],
		channel_mix: None,
	}
}

#[test]
fn profiles_are_created_renamed_and_deleted_by_name() {
	let directory = TestDirectory::new("library");
	let library = ProfileLibrary::in_directory(directory.path());
	assert_eq!(library.names(), ["Default"]);

	library.create("  Voice chat ", &profile_with(EffectKind::Preamp)).unwrap();
	library.create("Stream", &profile_with(EffectKind::Compressor)).unwrap();
	assert_eq!(library.names(), ["Default", "Stream", "Voice chat"]);

	library.rename("Voice chat", "Discord").unwrap();
	assert_eq!(library.names(), ["Default", "Discord", "Stream"]);
	assert_eq!(library.load("Discord"), profile_with(EffectKind::Preamp));

	library.delete("Discord").unwrap();
	assert_eq!(library.names(), ["Default", "Stream"]);
	assert_eq!(library.load("Stream"), profile_with(EffectKind::Compressor));
}

#[test]
fn default_profile_stays() {
	let directory = TestDirectory::new("default");
	let library = ProfileLibrary::in_directory(directory.path());
	library.save("Default", &profile_with(EffectKind::Preamp)).unwrap();

	assert!(matches!(library.delete("Default"), Err(ProfileError::DefaultProfile)));
	let renamed = library.rename("Default", "Stream");
	assert!(matches!(renamed, Err(ProfileError::DefaultProfile)));

	assert_eq!(library.load("Default"), profile_with(EffectKind::Preamp));
}

#[test]
fn unused_names_are_valid_and_free() {
	let directory = TestDirectory::new("unused");
	let library = ProfileLibrary::in_directory(directory.path());
	for base in ["Profile", &"x".repeat(45)] {
		for _ in 0..12 {
			let name = library.find_unused_name(base);
			library.create(&name, &Profile::default()).unwrap();
		}
	}
	assert_eq!(library.names().len(), 25);
}

#[test]
fn names_never_overwrite_a_profile_or_leave_the_directory() {
	let directory = TestDirectory::new("names");
	let library = ProfileLibrary::in_directory(directory.path());
	library.create("Stream", &profile_with(EffectKind::Preamp)).unwrap();
	library.create("Voice", &profile_with(EffectKind::Compressor)).unwrap();

	for taken in ["stream", "STREAM "] {
		let created = library.create(taken, &Profile::default());
		assert!(matches!(created, Err(ProfileError::NameTaken)), "{taken}");
		let renamed = library.rename("Voice", taken);
		assert!(matches!(renamed, Err(ProfileError::NameTaken)), "{taken}");
	}
	for invalid in ["", "   ", "..", "a/b", "a\\b", "c:x", "what?", "NUL", "x.json"] {
		let created = library.create(invalid, &Profile::default());
		assert!(matches!(created, Err(ProfileError::InvalidName)), "{invalid}");
	}
	assert!(matches!(
		library.create(&"x".repeat(41), &Profile::default()),
		Err(ProfileError::InvalidName)
	));
	library.rename("Stream", "STREAM").expect("a change of case keeps the profile");

	assert_eq!(library.names(), ["Default", "STREAM", "Voice"]);
	assert_eq!(library.load("STREAM"), profile_with(EffectKind::Preamp));
	assert_eq!(library.load("Voice"), profile_with(EffectKind::Compressor));
}

#[test]
fn saved_or_loaded_names_never_touch_files_outside_the_directory() {
	let directory = TestDirectory::new("outside");
	let library = ProfileLibrary::in_directory(directory.file("profiles"));
	let settings_path = directory.file("settings.json");
	fs::write(&settings_path, r#"{ "version": 3 }"#).unwrap();

	let saved = library.save(r"..\settings", &profile_with(EffectKind::Preamp));

	assert!(matches!(saved, Err(ProfileError::InvalidName)));
	assert_eq!(library.load(r"..\settings"), Profile::default());
	assert_eq!(fs::read_to_string(&settings_path).unwrap(), r#"{ "version": 3 }"#);
}
