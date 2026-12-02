use std::fs;
use std::path::PathBuf;

use mic_processor::dsp::{EffectKind, EffectState};
use mic_processor::profiles::{Profile, ProfileEffect, ProfileFile};

/// A directory for one test that is deleted when the test ends.
struct TestDirectory(PathBuf);

impl TestDirectory {
	fn new(test_name: &str) -> Self {
		let path = std::env::temp_dir()
			.join(format!("mic-processor-profile-{}-{test_name}", std::process::id()));
		let _ = fs::remove_dir_all(&path);
		fs::create_dir_all(&path).expect("the temporary directory is writable");
		Self(path)
	}
}

impl Drop for TestDirectory {
	fn drop(&mut self) {
		let _ = fs::remove_dir_all(&self.0);
	}
}

#[test]
fn saved_effects_keep_their_order_parameters_and_bypass() {
	let directory = TestDirectory::new("round-trip");
	let file = ProfileFile::in_directory(&directory.0);
	let (loud, quiet) =
		(EffectState::new(EffectKind::Preamp), EffectState::new(EffectKind::Preamp));
	loud.values().set(0, 12.5);
	quiet.values().set(0, -6.1);
	let profile = Profile {
		effects: vec![
			ProfileEffect::new(&loud, false),
			ProfileEffect::new(&quiet, true),
		],
	};

	file.save(&profile).unwrap();
	let loaded = file.load();

	assert_eq!(loaded, profile);
	let gains: Vec<f32> =
		loaded.effects.iter().map(|effect| effect.to_state().values().get(0)).collect();
	assert_eq!(gains, [12.5, -6.1]);
}

#[test]
fn unknown_effects_and_invalid_values_never_lose_the_other_effects() {
	let directory = TestDirectory::new("invalid");
	fs::write(
		directory.0.join("Default.json"),
		r#"{ "version": 1, "effects": [
			{ "kind": "reverb", "parameters": {} },
			{ "kind": "preamp", "parameters": { "gain": "loud", "invert_polarity": 1 } },
			{ "kind": "preamp", "is_bypassed": true, "parameters": { "gain": 900 } }
		] }"#,
	)
	.unwrap();

	let profile = ProfileFile::in_directory(&directory.0).load();

	let states: Vec<EffectState> =
		profile.effects.iter().map(ProfileEffect::to_state).collect();
	assert_eq!(states.len(), 2);
	assert_eq!(states[0].values().get(0).to_bits(), 0.0_f32.to_bits());
	assert!(states[0].values().is_on(1));
	assert!(profile.effects[1].is_bypassed);
	// The preamp reaches 40 dB at most.
	assert_eq!(states[1].values().get(0).to_bits(), 40.0_f32.to_bits());
}

#[test]
fn version_1_gate_keeps_its_closing_level() {
	let directory = TestDirectory::new("version-1");
	fs::write(
		directory.0.join("Default.json"),
		r#"{ "version": 1, "effects": [
			{ "kind": "noise_gate", "parameters": { "threshold": -32, "hysteresis": 4 } }
		] }"#,
	)
	.unwrap();

	let profile = ProfileFile::in_directory(&directory.0).load();

	// Version 1 closed the gate 4 dB below the threshold.
	assert_eq!(
		profile.effects[0].parameters["hysteresis"].to_bits(),
		(-4.0_f32).to_bits()
	);
	assert_eq!(
		profile.effects[0].parameters["threshold"].to_bits(),
		(-32.0_f32).to_bits()
	);
}
