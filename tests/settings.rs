mod common;

use std::fs;

use mic_processor::endpoints::{EndpointId, FrozenVolume};
use mic_processor::engine::{BlockSize, CaptureMode, ChannelMix, MonitorVolume};
use mic_processor::settings::{
	Settings, SettingsFile, Shortcut, ShortcutModifiers, SignalTap, SignalView,
};

use common::TestDirectory;

fn customized_settings() -> Settings {
	Settings {
		input: Some(EndpointId::new("{0.0.1.00000000}.{microphone}")),
		capture_mode: CaptureMode::Exclusive,
		output: Some(EndpointId::new("{0.0.0.00000000}.{cable-input}")),
		virtual_microphone: Some(EndpointId::new("{0.0.1.00000000}.{cable-output}")),
		block_size: BlockSize::try_from(960).unwrap(),
		channel_mix: Some(ChannelMix::from_weights(vec![70.0, 30.0]).unwrap()),
		monitor: Some(EndpointId::new("{0.0.0.00000000}.{headphones}")),
		profile: Some("Stream".to_owned()),
		signal_view: SignalView::Spectrogram,
		is_mixed_input_hidden: true,
		spectrogram_tap: SignalTap::MixedInput,
		monitor_volume: MonitorVolume::nearest(-12.5),
		input_frozen: FrozenVolume { volume_percent: Some(85.0), is_muted: None },
		virtual_microphone_frozen: FrozenVolume {
			volume_percent: Some(100.0),
			is_muted: Some(false),
		},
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
		volumes_before_mute: [(EndpointId::new("{0.0.1.00000000}.{microphone}"), 80.0)]
			.into(),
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
			"version": 16,
			"input_device_id": "{0.0.1.00000000}.{microphone}",
			"capture_mode": "exclusive",
			"output_device_id": "{0.0.0.00000000}.{cable-input}",
			"virtual_microphone_id": "{0.0.1.00000000}.{cable-output}",
			"block_size_samples": 960,
			"channel_mix": [70.0, 30.0],
			"monitor_device_id": "{0.0.0.00000000}.{headphones}",
			"profile_name": "Stream",
			"signal_view": "spectrogram",
			"is_mixed_input_hidden": true,
			"spectrogram_signal_tap": "mixed_input",
			"monitor_volume_db": -12.5,
			"input_microphone_frozen": { "volume_percent": 85.0, "is_muted": null },
			"virtual_microphone_frozen": { "volume_percent": 100.0, "is_muted": false },
			"is_output_muted": true,
			"mute_shortcut": "Ctrl+Shift+M",
			"volumes_before_mute_percent": { "{0.0.1.00000000}.{microphone}": 80.0 },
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
fn value_outside_its_range_gets_the_nearest_valid_value() {
	let directory = TestDirectory::new("out-of-range");
	fs::write(
		directory.file("settings.json"),
		r#"{ "version": 1, "capture_mode": "exclusive", "block_size": 1000, "channel_mix": [50, 150, -5] }"#,
	)
	.unwrap();

	let settings = SettingsFile::in_directory(directory.path()).load();

	assert_eq!(settings.block_size, BlockSize::try_from(1024).unwrap());
	assert_eq!(
		settings.channel_mix,
		Some(ChannelMix::from_weights(vec![50.0, 100.0, 0.0]).unwrap())
	);
	assert_eq!(settings.capture_mode, CaptureMode::Exclusive);
}

#[test]
fn field_of_the_wrong_type_gets_its_default_and_keeps_the_others() {
	let directory = TestDirectory::new("wrong-type");
	fs::write(
		directory.file("settings.json"),
		r#"{ "version": 10, "capture_mode": "exclusive", "block_size_samples": "large", "is_output_muted": 1 }"#,
	)
	.unwrap();

	let settings = SettingsFile::in_directory(directory.path()).load();

	assert_eq!(settings.block_size, BlockSize::default());
	assert!(!settings.is_output_muted);
	assert_eq!(settings.capture_mode, CaptureMode::Exclusive);
}

#[test]
fn saved_file_has_every_field_also_at_its_default() {
	let directory = TestDirectory::new("defaults");

	SettingsFile::in_directory(directory.path()).save(&Settings::default()).unwrap();

	let saved: serde_json::Value = serde_json::from_str(
		&fs::read_to_string(directory.file("settings.json")).unwrap(),
	)
	.unwrap();
	assert_eq!(saved.as_object().unwrap().len(), 18, "{saved}");
	assert_eq!(saved["channel_mix"], serde_json::Value::Null);
	assert_eq!(saved["input_device_id"], serde_json::Value::Null);
	assert_eq!(saved["block_size_samples"], 480);
	assert_eq!(saved["is_output_muted"], false);
}

#[test]
fn version_9_file_keeps_its_settings_under_the_new_keys() {
	let directory = TestDirectory::new("version-9");
	fs::write(
		directory.file("settings.json"),
		r#"{ "version": 9, "input": "microphone", "cable": { "output": "cable-input", "virtual_microphone": "cable-output" }, "block_size": 960, "monitor": "headphones", "profile": "Stream", "monitor_volume": -6.0, "keeps_full_volume": true, "is_default_while_running": true }"#,
	)
	.unwrap();

	let settings = SettingsFile::in_directory(directory.path()).load();

	assert_eq!(
		settings,
		Settings {
			input: Some(EndpointId::new("microphone")),
			output: Some(EndpointId::new("cable-input")),
			virtual_microphone: Some(EndpointId::new("cable-output")),
			block_size: BlockSize::try_from(960).unwrap(),
			monitor: Some(EndpointId::new("headphones")),
			profile: Some("Stream".to_owned()),
			monitor_volume: MonitorVolume::nearest(-6.0),
			virtual_microphone_frozen: FrozenVolume {
				volume_percent: Some(100.0),
				is_muted: None,
			},
			..Settings::default()
		}
	);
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
	assert_eq!(settings.virtual_microphone_frozen, FrozenVolume::default());
	assert!(!settings.is_output_muted);
	assert_eq!(settings.mute_shortcut, None);
}

#[test]
fn monitor_volume_outside_its_range_gets_the_nearest_volume() {
	let directory = TestDirectory::new("monitor-volume");
	fs::write(
		directory.file("settings.json"),
		r#"{ "version": 5, "monitor_volume": 6.0, "block_size": 960 }"#,
	)
	.unwrap();

	let settings = SettingsFile::in_directory(directory.path()).load();

	assert_eq!(settings.monitor_volume, MonitorVolume::nearest(0.0));
	assert_eq!(settings.block_size, BlockSize::try_from(960).unwrap());
}

#[test]
fn volume_before_mute_outside_its_range_gets_the_nearest_volume() {
	let directory = TestDirectory::new("volumes-before-mute");
	fs::write(
		directory.file("settings.json"),
		r#"{ "version": 11, "volumes_before_mute_percent": { "microphone": 150, "cable": -3, "monitor": "loud" } }"#,
	)
	.unwrap();

	let settings = SettingsFile::in_directory(directory.path()).load();

	assert_eq!(
		settings.volumes_before_mute,
		[(EndpointId::new("cable"), 0.0), (EndpointId::new("microphone"), 100.0)]
			.into()
	);
}

#[test]
fn version_12_file_freezes_only_the_volume_it_kept() {
	let directory = TestDirectory::new("version-12");
	fs::write(
		directory.file("settings.json"),
		r#"{ "version": 12, "keeps_input_microphone_at_full_volume": true }"#,
	)
	.unwrap();

	let settings = SettingsFile::in_directory(directory.path()).load();

	assert_eq!(
		settings.input_frozen,
		FrozenVolume { volume_percent: Some(100.0), is_muted: None }
	);
	assert_eq!(settings.virtual_microphone_frozen, FrozenVolume::default());
	assert_eq!(settings.channel_mix, None);
}

#[test]
fn version_13_file_freezes_what_it_kept() {
	let directory = TestDirectory::new("version-13");
	fs::write(
		directory.file("settings.json"),
		r#"{ "version": 13, "keeps_input_microphone_unmuted": true, "keeps_virtual_microphone_at_full_volume": true, "is_virtual_microphone_default_while_running": true }"#,
	)
	.unwrap();

	let file = SettingsFile::in_directory(directory.path());
	let settings = file.load();
	file.save(&settings).unwrap();

	assert_eq!(
		settings.input_frozen,
		FrozenVolume { volume_percent: None, is_muted: Some(false) }
	);
	assert_eq!(
		settings.virtual_microphone_frozen,
		FrozenVolume { volume_percent: Some(100.0), is_muted: None }
	);
	let saved = fs::read_to_string(directory.file("settings.json")).unwrap();
	assert!(!saved.contains("default_while_running"), "{saved}");
}

#[test]
fn frozen_volume_outside_its_range_gets_the_nearest_volume() {
	let directory = TestDirectory::new("frozen-volume");
	fs::write(
		directory.file("settings.json"),
		r#"{ "version": 14, "input_microphone_frozen": { "volume_percent": 140, "is_muted": "yes" }, "virtual_microphone_frozen": { "volume_percent": -2, "is_muted": true } }"#,
	)
	.unwrap();

	let settings = SettingsFile::in_directory(directory.path()).load();

	assert_eq!(
		settings.input_frozen,
		FrozenVolume { volume_percent: Some(100.0), is_muted: None }
	);
	assert_eq!(
		settings.virtual_microphone_frozen,
		FrozenVolume { volume_percent: Some(0.0), is_muted: Some(true) }
	);
}

#[test]
fn version_14_file_keeps_its_output_device_and_virtual_microphone() {
	let directory = TestDirectory::new("version-14");
	fs::write(
		directory.file("settings.json"),
		r#"{ "version": 14, "output_cable": { "output_device_id": "cable-input", "virtual_microphone_id": "cable-output" } }"#,
	)
	.unwrap();

	let settings = SettingsFile::in_directory(directory.path()).load();

	assert_eq!(settings.output, Some(EndpointId::new("cable-input")));
	assert_eq!(settings.virtual_microphone, Some(EndpointId::new("cable-output")));
}

#[test]
fn version_14_file_without_a_virtual_microphone_keeps_its_output_device() {
	let directory = TestDirectory::new("version-14-no-virtual-microphone");
	fs::write(
		directory.file("settings.json"),
		r#"{ "version": 14, "output_cable": { "output_device_id": "speakers", "virtual_microphone_id": null } }"#,
	)
	.unwrap();

	let settings = SettingsFile::in_directory(directory.path()).load();

	assert_eq!(settings.output, Some(EndpointId::new("speakers")));
	assert_eq!(settings.virtual_microphone, None);
}
