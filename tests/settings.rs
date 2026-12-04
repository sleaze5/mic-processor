mod common;

use std::fs;

use mic_processor::endpoints::{Cable, EndpointId};
use mic_processor::engine::{BlockSize, CaptureMode, ChannelMix, MonitorVolume};
use mic_processor::settings::{
	Settings, SettingsFile, Shortcut, ShortcutModifiers, SignalView,
};

use common::TestDirectory;

fn customized_settings() -> Settings {
	Settings {
		input: Some(EndpointId::new("{0.0.1.00000000}.{microphone}")),
		capture_mode: CaptureMode::Exclusive,
		cable: Some(Cable {
			output: EndpointId::new("{0.0.0.00000000}.{cable-input}"),
			virtual_microphone: Some(EndpointId::new(
				"{0.0.1.00000000}.{cable-output}",
			)),
		}),
		block_size: BlockSize::try_from(960).unwrap(),
		channel_mix: None,
		monitor: Some(EndpointId::new("{0.0.0.00000000}.{headphones}")),
		profile: Some("Stream".to_owned()),
		signal_view: SignalView::Spectrum,
		monitor_volume: MonitorVolume::nearest(-12.5),
		keeps_full_volume: true,
		is_default_while_running: true,
		is_output_muted: true,
		mute_shortcut: Some(
			Shortcut::new(
				ShortcutModifiers {
					control: true,
					shift: true,
					..ShortcutModifiers::default()
				},
				"m",
			)
			.unwrap(),
		),
	}
}

#[test]
fn missing_file_gives_defaults() {
	let directory = TestDirectory::new("missing");

	let settings = SettingsFile::in_directory(directory.path()).load();

	assert_eq!(settings, Settings::default());
}

#[test]
fn saved_settings_load_unchanged() {
	let directory = TestDirectory::new("round-trip");
	let file = SettingsFile::in_directory(directory.path());

	file.save(&customized_settings()).unwrap();

	assert_eq!(file.load(), customized_settings());
}

#[test]
fn saved_file_has_the_versioned_format() {
	let directory = TestDirectory::new("format");

	SettingsFile::in_directory(directory.path()).save(&customized_settings()).unwrap();

	let saved: serde_json::Value = serde_json::from_str(
		&fs::read_to_string(directory.file("settings.json")).unwrap(),
	)
	.unwrap();
	assert_eq!(
		saved,
		serde_json::json!({
			"version": 9,
			"input": "{0.0.1.00000000}.{microphone}",
			"capture_mode": "exclusive",
			"cable": {
				"output": "{0.0.0.00000000}.{cable-input}",
				"virtual_microphone": "{0.0.1.00000000}.{cable-output}",
			},
			"block_size": 960,
			"monitor": "{0.0.0.00000000}.{headphones}",
			"profile": "Stream",
			"signal_view": "spectrum",
			"monitor_volume": -12.5,
			"keeps_full_volume": true,
			"is_default_while_running": true,
			"is_output_muted": true,
			"mute_shortcut": "Ctrl+Shift+M",
		})
	);
}

#[test]
fn version_1_file_keeps_its_settings_and_its_channel_mix() {
	let directory = TestDirectory::new("version-1");
	fs::write(
		directory.file("settings.json"),
		r#"{ "version": 1, "input": "microphone", "capture_mode": "shared", "block_size": 256, "channel_mix": [70, 30] }"#,
	)
	.unwrap();

	let settings = SettingsFile::in_directory(directory.path()).load();

	assert_eq!(
		settings,
		Settings {
			input: Some(EndpointId::new("microphone")),
			capture_mode: CaptureMode::Shared,
			block_size: BlockSize::try_from(256).unwrap(),
			channel_mix: Some(ChannelMix::from_weights(vec![70.0, 30.0]).unwrap()),
			..Settings::default()
		}
	);
}

#[test]
fn invalid_field_gets_its_default_and_keeps_the_others() {
	let directory = TestDirectory::new("invalid-field");
	fs::write(
		directory.file("settings.json"),
		r#"{ "version": 1, "capture_mode": "exclusive", "block_size": 1000, "channel_mix": [50, 150] }"#,
	)
	.unwrap();

	let settings = SettingsFile::in_directory(directory.path()).load();

	assert_eq!(settings.block_size, BlockSize::default());
	assert_eq!(settings.channel_mix, None);
	assert_eq!(settings.capture_mode, CaptureMode::Exclusive);
}

#[test]
fn unreadable_files_move_to_the_backup() {
	for (case, contents) in [
		("newer-version", r#"{ "version": 99, "capture_mode": "shared" }"#),
		("invalid-json", "{ not json"),
		("missing-version", r#"{ "capture_mode": "shared" }"#),
	] {
		let directory = TestDirectory::new(case);
		fs::write(directory.file("settings.json"), contents).unwrap();

		let settings = SettingsFile::in_directory(directory.path()).load();

		assert_eq!(settings, Settings::default(), "{case}");
		assert_eq!(
			fs::read_to_string(directory.file("settings.json.bak")).unwrap(),
			contents
		);
		assert!(!directory.file("settings.json").exists(), "{case}");
	}
}

#[test]
fn version_3_file_shows_the_waveform() {
	let directory = TestDirectory::new("version-3");
	fs::write(
		directory.file("settings.json"),
		r#"{ "version": 3, "block_size": 960, "profile": "Stream" }"#,
	)
	.unwrap();

	let settings = SettingsFile::in_directory(directory.path()).load();

	assert_eq!(settings.signal_view, SignalView::Waveform);
	assert_eq!(settings.block_size, BlockSize::try_from(960).unwrap());
	assert_eq!(settings.profile.as_deref(), Some("Stream"));
	assert_eq!(settings.monitor_volume.decibels(), 0.0);
	assert!(!settings.keeps_full_volume);
	assert!(!settings.is_default_while_running);
	assert!(!settings.is_output_muted);
	assert_eq!(settings.mute_shortcut, None);
}

#[test]
fn monitor_volume_outside_its_range_gets_the_default() {
	let directory = TestDirectory::new("monitor-volume");
	fs::write(
		directory.file("settings.json"),
		r#"{ "version": 5, "monitor_volume": 6.0, "block_size": 960 }"#,
	)
	.unwrap();

	let settings = SettingsFile::in_directory(directory.path()).load();

	assert_eq!(settings.monitor_volume, MonitorVolume::default());
	assert_eq!(settings.block_size, BlockSize::try_from(960).unwrap());
}
