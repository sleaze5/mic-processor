mod common;

use std::fs;
use std::path::PathBuf;

use mic_processor::dsp::{EffectKind, EffectState};
use mic_processor::engine::ChannelMix;
use mic_processor::plugins::PluginState;
use mic_processor::profiles::{
	BuiltInEffect, DEFAULT_PROFILE_NAME, PluginEffect, Profile, ProfileEffect,
	ProfileError, ProfileLibrary,
};

use common::TestDirectory;

fn built_in(effect: &ProfileEffect) -> &BuiltInEffect {
	match effect {
		ProfileEffect::BuiltIn(effect) => effect,
		ProfileEffect::Plugin(_) => panic!("the effect is a plugin"),
	}
}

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
			ProfileEffect::BuiltIn(BuiltInEffect::new(&loud, false)),
			ProfileEffect::BuiltIn(BuiltInEffect::new(&quiet, true)),
		],
		channel_mix: None,
	};

	library.save("Voice", &profile).unwrap();
	let loaded = library.load("Voice");

	assert_eq!(loaded, profile);
	let gains: Vec<f32> = loaded
		.effects
		.iter()
		.map(|effect| built_in(effect).to_state().values().get(0))
		.collect();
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
		profile.effects.iter().map(|effect| built_in(effect).to_state()).collect();
	assert_eq!(states.len(), 2);
	assert_eq!(states[0].values().get(0).to_bits(), 0.0_f32.to_bits());
	assert!(states[0].values().is_on(1));
	assert!(profile.effects[1].is_bypassed());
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
		built_in(&profile.effects[0]).parameters["hysteresis_db"].to_bits(),
		(-4.0_f32).to_bits()
	);
	assert_eq!(
		built_in(&profile.effects[0]).parameters["threshold_dbfs"].to_bits(),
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
		BuiltInEffect::new(&EffectState::new(EffectKind::NoiseSuppression), false);
	let effect = built_in(&profile.effects[0]);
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
	let parameters = &saved["effects_chain"][0]["parameters"];
	let defaults = BuiltInEffect::new(&EffectState::new(EffectKind::NoiseGate), false);
	assert_eq!(parameters.as_object().unwrap().len(), defaults.parameters.len());
	assert_eq!(parameters["mode"], "gate");
	assert_eq!(parameters["detector"], "peak");
	assert!(parameters["threshold_dbfs"].is_f64());
	let text = fs::read_to_string(directory.file("Gate.json")).unwrap();
	let order = [
		"\"version\": 8",
		"\"effects_chain\"",
		"\"kind\"",
		"\"version\": 1",
		"\"is_bypassed\"",
		"\"parameters\"",
	]
	.map(|key| text.find(key).unwrap_or_else(|| panic!("{key} in {text}")));
	assert!(order.is_sorted(), "{text}");
	assert!(!text.contains("channel_mix"), "{text}");
}

#[test]
fn version_3_effect_keeps_its_values_under_the_keys_with_units() {
	let directory = TestDirectory::new("version-3");
	fs::write(
		directory.file("Default.json"),
		r#"{ "version": 3, "channel_mix": null, "effects": [
			{ "kind": "noise_suppression", "parameters": { "grace_period": 300, "low_latency": 1.0 } },
			{ "kind": "parametric_eq", "parameters": { "band_2_gain": 4.5, "band_2_octaves": 2, "output_gain": -2 } }
		] }"#,
	)
	.unwrap();

	let profile =
		ProfileLibrary::in_directory(directory.path()).load(DEFAULT_PROFILE_NAME);

	let (suppression, equalizer) =
		(built_in(&profile.effects[0]), built_in(&profile.effects[1]));
	assert_eq!(suppression.parameters["grace_period_ms"], 300.0);
	assert_eq!(suppression.parameters["low_latency"], 1.0);
	assert_eq!(equalizer.parameters["band_2_gain_db"], 4.5);
	assert_eq!(equalizer.parameters["band_2_bandwidth_octaves"], 2.0);
	assert_eq!(equalizer.parameters["output_gain_db"], -2.0);
}

#[test]
fn eq_stores_only_its_used_bands_in_a_list() {
	let directory = TestDirectory::new("bands");
	let library = ProfileLibrary::in_directory(directory.path());

	library.save("EQ", &profile_with(EffectKind::ParametricEq)).unwrap();

	let saved: serde_json::Value =
		serde_json::from_str(&fs::read_to_string(directory.file("EQ.json")).unwrap())
			.unwrap();
	let equalizer = &saved["effects_chain"][0];
	assert_eq!(equalizer["parameters"], serde_json::json!({ "output_gain_db": 0.0 }));
	let bands = equalizer["bands"].as_array().unwrap();
	assert_eq!(bands.len(), 4);
	assert_eq!(
		bands[0],
		serde_json::json!({
			"is_on": true,
			"type": "low_shelf",
			"frequency_hz": 100.0,
			"gain_db": 0.0,
			"bandwidth_unit": "q",
			"q": 0.707,
			"bandwidth_octaves": 1.9,
			"slope": "12_db_per_octave",
		})
	);
	assert_eq!(library.load("EQ"), profile_with(EffectKind::ParametricEq));
}

#[test]
fn version_4_eq_moves_its_used_bands_into_the_list() {
	let directory = TestDirectory::new("version-4-bands");
	fs::write(
		directory.file("Default.json"),
		r#"{ "version": 4, "channel_mix": null, "effects": [
			{ "kind": "parametric_eq", "parameters": {
				"output_gain_db": -1.5,
				"band_1_is_used": true, "band_1_type": 3, "band_1_frequency_hz": 60,
				"band_2_is_used": false, "band_2_gain_db": 9,
				"band_3_is_used": false, "band_4_is_used": 0,
				"band_10_is_used": true, "band_10_gain_db": 4.5, "band_10_slope": 2
			} }
		] }"#,
	)
	.unwrap();

	let profile =
		ProfileLibrary::in_directory(directory.path()).load(DEFAULT_PROFILE_NAME);

	let parameters = &built_in(&profile.effects[0]).parameters;
	assert_eq!(parameters["output_gain_db"], -1.5);
	assert_eq!(parameters["band_1_is_used"], 1.0);
	assert_eq!(parameters["band_1_type"], 3.0);
	assert_eq!(parameters["band_1_frequency_hz"], 60.0);
	assert_eq!(parameters["band_2_is_used"], 1.0);
	assert_eq!(parameters["band_2_gain_db"], 4.5);
	assert_eq!(parameters["band_2_slope"], 2.0);
	assert_eq!(parameters["band_3_is_used"], 0.0);
	assert_eq!(parameters["band_10_is_used"], 0.0);
}

#[test]
fn unknown_option_gets_the_default_and_a_number_still_selects_an_option() {
	let directory = TestDirectory::new("options");
	fs::write(
		directory.file("Default.json"),
		r#"{ "version": 5, "effects_chain": [
			{ "kind": "noise_gate", "parameters": { "mode": "expander", "detector": 1 } },
			{ "kind": "noise_gate", "parameters": { "mode": "shout" } }
		] }"#,
	)
	.unwrap();

	let profile =
		ProfileLibrary::in_directory(directory.path()).load(DEFAULT_PROFILE_NAME);

	assert_eq!(built_in(&profile.effects[0]).parameters["mode"], 1.0);
	assert_eq!(built_in(&profile.effects[0]).parameters["detector"], 1.0);
	assert_eq!(built_in(&profile.effects[1]).parameters["mode"], 0.0);
}

#[test]
fn loaded_number_has_the_decimals_of_its_control() {
	let directory = TestDirectory::new("decimals");
	fs::write(
		directory.file("Default.json"),
		r#"{ "version": 5, "effects_chain": [
			{ "kind": "noise_suppression", "parameters": { "grace_period_ms": 212.6 } }
		] }"#,
	)
	.unwrap();

	let profile =
		ProfileLibrary::in_directory(directory.path()).load(DEFAULT_PROFILE_NAME);

	assert_eq!(built_in(&profile.effects[0]).parameters["grace_period_ms"], 213.0);
}

fn profile_with(kind: EffectKind) -> Profile {
	Profile {
		effects: vec![ProfileEffect::BuiltIn(BuiltInEffect::new(
			&EffectState::new(kind),
			false,
		))],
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

#[test]
fn version_5_profile_keeps_its_channel_mix_for_the_settings() {
	let directory = TestDirectory::new("version-5-mix");
	fs::write(
		directory.file("Voice.json"),
		r#"{ "version": 5, "channel_mix": [70, 30], "effects_chain": [] }"#,
	)
	.unwrap();

	let profile = ProfileLibrary::in_directory(directory.path()).load("Voice");

	assert_eq!(
		profile.channel_mix,
		Some(ChannelMix::from_weights(vec![70.0, 30.0]).unwrap())
	);
}

#[test]
fn profile_with_a_newer_effect_moves_to_its_backup() {
	let directory = TestDirectory::new("newer-effect");
	let text = r#"{ "version": 7, "effects_chain": [
		{ "kind": "preamp", "version": 2, "is_bypassed": false, "parameters": {} }
	] }"#;
	fs::write(directory.file("Default.json"), text).unwrap();

	let profile =
		ProfileLibrary::in_directory(directory.path()).load(DEFAULT_PROFILE_NAME);

	assert_eq!(profile, Profile::default());
	assert_eq!(fs::read_to_string(directory.file("Default.json.bak")).unwrap(), text);
}

fn vst3_plugin(path: &str, processor: &[u8], controller: &[u8]) -> ProfileEffect {
	ProfileEffect::Plugin(PluginEffect {
		is_bypassed: false,
		path: PathBuf::from(path),
		state: Some(PluginState::Vst3 {
			processor: processor.to_vec(),
			controller: controller.to_vec(),
		}),
	})
}

#[test]
fn saved_plugins_keep_their_full_path_state_and_place_in_the_chain() {
	let directory = TestDirectory::new("plugins");
	let library = ProfileLibrary::in_directory(directory.path());
	let every_byte: Vec<u8> = (0..=u8::MAX).collect();
	let profile = Profile {
		effects: vec![
			vst3_plugin(
				r"C:\Program Files\Common Files\VST3\Voice EQ.vst3",
				&every_byte,
				b"controller",
			),
			ProfileEffect::BuiltIn(BuiltInEffect::new(
				&EffectState::new(EffectKind::Preamp),
				false,
			)),
			ProfileEffect::Plugin(PluginEffect {
				is_bypassed: true,
				path: PathBuf::from(r"D:\Plugins\Compressor.dll"),
				state: Some(PluginState::Vst2Chunk(vec![0, 1, 2, 3, 4])),
			}),
			ProfileEffect::Plugin(PluginEffect {
				is_bypassed: false,
				path: PathBuf::from(r"D:\Plugins\Gate.dll"),
				state: Some(PluginState::Vst2Parameters {
					program_index: 3,
					values: vec![0.25, 0.5, 1.0],
				}),
			}),
			ProfileEffect::Plugin(PluginEffect {
				is_bypassed: false,
				path: PathBuf::from(r"C:\Program Files\Common Files\CLAP\Limiter.clap"),
				state: Some(PluginState::Clap(every_byte.clone())),
			}),
		],
		channel_mix: None,
	};

	library.save("Plugins", &profile).unwrap();

	assert_eq!(library.load("Plugins"), profile);
}

#[test]
fn saved_plugin_stores_its_path_unchanged_and_its_state_as_base64() {
	let directory = TestDirectory::new("plugin-format");
	let library = ProfileLibrary::in_directory(directory.path());
	let path = r"C:\Program Files\Common Files\VST3\Voice EQ.vst3";
	let profile =
		Profile { effects: vec![vst3_plugin(path, b"Man", b"Ma")], channel_mix: None };

	library.save("Plugin", &profile).unwrap();

	let text = fs::read_to_string(directory.file("Plugin.json")).unwrap();
	let saved: serde_json::Value = serde_json::from_str(&text).unwrap();
	let plugin = &saved["effects_chain"][0];
	assert_eq!(plugin["kind"], "plugin");
	assert!(plugin.get("format").is_none(), "{text}");
	assert_eq!(plugin["path"], path);
	assert!(plugin.get("name").is_none(), "{text}");
	// RFC 4648 gives "Man" as "TWFu" and "Ma" as "TWE=".
	assert_eq!(plugin["state"]["processor"], "TWFu");
	assert_eq!(plugin["state"]["controller"], "TWE=");
	let order = [
		"\"version\": 8",
		"\"effects_chain\"",
		"\"kind\"",
		"\"version\": 1",
		"\"is_bypassed\"",
		"\"path\"",
		"\"state\"",
	]
	.map(|key| text.find(key).unwrap_or_else(|| panic!("{key} in {text}")));
	assert!(order.is_sorted(), "{text}");
}

#[test]
fn saved_clap_plugin_stores_its_state_as_base64_data() {
	let directory = TestDirectory::new("clap-format");
	let library = ProfileLibrary::in_directory(directory.path());
	let profile = Profile {
		effects: vec![ProfileEffect::Plugin(PluginEffect {
			is_bypassed: false,
			path: PathBuf::from(r"C:\Plugins\Limiter.clap"),
			state: Some(PluginState::Clap(b"Man".to_vec())),
		})],
		channel_mix: None,
	};

	library.save("Clap", &profile).unwrap();

	let text = fs::read_to_string(directory.file("Clap.json")).unwrap();
	let saved: serde_json::Value = serde_json::from_str(&text).unwrap();
	assert_eq!(
		saved["effects_chain"][0]["state"],
		serde_json::json!({ "data": "TWFu" })
	);
}

#[test]
fn plugin_without_a_full_path_or_a_plugin_extension_is_left_out() {
	let directory = TestDirectory::new("invalid-plugins");
	fs::write(
		directory.file("Default.json"),
		r#"{ "version": 8, "effects_chain": [
			{ "kind": "plugin", "path": "Voice EQ.vst3" },
			{ "kind": "plugin", "path": "C:\\Plugins\\Voice.lv2" },
			{ "kind": "plugin", "path": "C:\\Plugins\\Gate.dll" }
		] }"#,
	)
	.unwrap();

	let profile =
		ProfileLibrary::in_directory(directory.path()).load(DEFAULT_PROFILE_NAME);

	assert_eq!(profile.effects.len(), 1);
	let ProfileEffect::Plugin(plugin) = &profile.effects[0] else {
		panic!("the effect is not a plugin");
	};
	assert_eq!(plugin.path, PathBuf::from(r"C:\Plugins\Gate.dll"));
	assert_eq!(plugin.state, None);
}

#[test]
fn plugin_state_that_is_not_base64_or_not_of_its_format_starts_from_defaults() {
	let directory = TestDirectory::new("plugin-states");
	fs::write(
		directory.file("Default.json"),
		r#"{ "version": 8, "effects_chain": [
			{ "kind": "plugin", "path": "C:\\A.vst3",
				"state": { "processor": "not base64", "controller": "" } },
			{ "kind": "plugin", "path": "C:\\B.vst3",
				"state": { "chunk": "TWFu" } },
			{ "kind": "plugin", "path": "C:\\C.dll",
				"state": { "chunk": "TWE=" } }
		] }"#,
	)
	.unwrap();

	let profile =
		ProfileLibrary::in_directory(directory.path()).load(DEFAULT_PROFILE_NAME);

	let states: Vec<Option<PluginState>> = profile
		.effects
		.iter()
		.map(|effect| match effect {
			ProfileEffect::Plugin(plugin) => plugin.state.clone(),
			ProfileEffect::BuiltIn(_) => panic!("the effect is not a plugin"),
		})
		.collect();
	assert_eq!(states, [None, None, Some(PluginState::Vst2Chunk(b"Ma".to_vec()))]);
}
