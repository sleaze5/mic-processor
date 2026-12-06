mod shortcut;

use std::collections::BTreeMap;
use std::io;
use std::path::PathBuf;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

use crate::endpoints::{EndpointId, FrozenVolume};
use crate::engine::{BlockSize, CaptureMode, ChannelMix, MonitorVolume};
use crate::storage::{
	Migration, VersionedFile, deserialize_or_default, find_data_directory,
};

pub use shortcut::{Shortcut, ShortcutError, ShortcutModifiers};

const SETTINGS_VERSION: u32 = 16;
const MIGRATIONS: [Migration; SETTINGS_VERSION as usize - 1] = [
	add_monitor,
	add_profile,
	add_signal_view,
	add_monitor_volume,
	add_full_volume,
	add_default_while_running,
	add_output_mute,
	add_mute_shortcut,
	rename_keys,
	add_volumes_before_mute,
	add_input_full_volume,
	add_channel_mix_and_unmute,
	freeze_volumes,
	split_output_cable,
	add_plotted_signal_taps,
];

/// The key before version 10 and the key after it.
const RENAMED_KEYS: [(&str, &str); 8] = [
	("input", "input_device_id"),
	("cable", "output_cable"),
	("block_size", "block_size_samples"),
	("monitor", "monitor_device_id"),
	("profile", "profile_name"),
	("monitor_volume", "monitor_volume_db"),
	("keeps_full_volume", "keeps_virtual_microphone_at_full_volume"),
	("is_default_while_running", "is_virtual_microphone_default_while_running"),
];
const RENAMED_CABLE_KEYS: [(&str, &str); 2] =
	[("output", "output_device_id"), ("virtual_microphone", "virtual_microphone_id")];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
	#[serde(deserialize_with = "deserialize_or_default", rename = "input_device_id")]
	pub input: Option<EndpointId>,
	#[serde(deserialize_with = "deserialize_or_default")]
	pub capture_mode: CaptureMode,
	#[serde(deserialize_with = "deserialize_or_default", rename = "output_device_id")]
	pub output: Option<EndpointId>,
	#[serde(
		deserialize_with = "deserialize_or_default",
		rename = "virtual_microphone_id"
	)]
	pub virtual_microphone: Option<EndpointId>,
	#[serde(
		deserialize_with = "deserialize_or_default",
		rename = "block_size_samples"
	)]
	pub block_size: BlockSize,
	/// `None` mixes the channels of the input equally. Versions 3 to 12 stored it
	/// in the profiles.
	#[serde(deserialize_with = "deserialize_or_default")]
	pub channel_mix: Option<ChannelMix>,
	/// `None` follows the default playback device.
	#[serde(deserialize_with = "deserialize_or_default", rename = "monitor_device_id")]
	pub monitor: Option<EndpointId>,
	#[serde(deserialize_with = "deserialize_or_default", rename = "profile_name")]
	pub profile: Option<String>,
	#[serde(deserialize_with = "deserialize_or_default")]
	pub signal_view: SignalView,
	/// Hides the mixed input from the waveform and the spectrum.
	#[serde(deserialize_with = "deserialize_or_default")]
	pub is_mixed_input_hidden: bool,
	#[serde(
		deserialize_with = "deserialize_or_default",
		rename = "spectrogram_signal_tap"
	)]
	pub spectrogram_tap: SignalTap,
	#[serde(deserialize_with = "deserialize_or_default", rename = "monitor_volume_db")]
	pub monitor_volume: MonitorVolume,
	/// The volume and the mute in Windows that the app restores for the input
	/// device.
	#[serde(
		deserialize_with = "deserialize_frozen",
		rename = "input_microphone_frozen"
	)]
	pub input_frozen: FrozenVolume,
	#[serde(deserialize_with = "deserialize_frozen")]
	pub virtual_microphone_frozen: FrozenVolume,
	#[serde(deserialize_with = "deserialize_or_default")]
	pub is_output_muted: bool,
	#[serde(deserialize_with = "deserialize_or_default")]
	pub mute_shortcut: Option<Shortcut>,
	/// The volume of each device that the mute set to zero, so that unmuting
	/// restores it also after a restart.
	#[serde(
		deserialize_with = "deserialize_volumes",
		rename = "volumes_before_mute_percent"
	)]
	pub volumes_before_mute: BTreeMap<EndpointId, f32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignalView {
	#[default]
	Waveform,
	Spectrum,
	Spectrogram,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignalTap {
	MixedInput,
	#[default]
	ProcessedOutput,
}

pub struct SettingsFile(VersionedFile);

impl SettingsFile {
	pub fn in_directory(directory: impl Into<PathBuf>) -> Self {
		Self(VersionedFile {
			directory: directory.into(),
			file_stem: "settings".to_owned(),
			version: SETTINGS_VERSION,
			migrations: &MIGRATIONS,
		})
	}

	pub fn in_app_data() -> Option<Self> {
		Some(Self::in_directory(find_data_directory()?))
	}

	pub fn load(&self) -> Settings {
		self.0.load()
	}

	pub fn save(&self, settings: &Settings) -> io::Result<()> {
		self.0.save(settings)
	}
}

fn add_monitor(mut document: Map<String, Value>) -> Map<String, Value> {
	document.insert("monitor".to_owned(), Value::Null);
	document
}

fn add_profile(mut document: Map<String, Value>) -> Map<String, Value> {
	document.insert("profile".to_owned(), Value::Null);
	document
}

fn add_signal_view(mut document: Map<String, Value>) -> Map<String, Value> {
	document.insert("signal_view".to_owned(), Value::from("waveform"));
	document
}

fn add_monitor_volume(mut document: Map<String, Value>) -> Map<String, Value> {
	document.insert("monitor_volume".to_owned(), Value::from(0.0));
	document
}

fn add_full_volume(mut document: Map<String, Value>) -> Map<String, Value> {
	document.insert("keeps_full_volume".to_owned(), Value::from(false));
	document
}

fn add_default_while_running(mut document: Map<String, Value>) -> Map<String, Value> {
	document.insert("is_default_while_running".to_owned(), Value::from(false));
	document
}

fn add_output_mute(mut document: Map<String, Value>) -> Map<String, Value> {
	document.insert("is_output_muted".to_owned(), Value::from(false));
	document
}

fn add_mute_shortcut(mut document: Map<String, Value>) -> Map<String, Value> {
	document.insert("mute_shortcut".to_owned(), Value::Null);
	document
}

fn rename_keys(mut document: Map<String, Value>) -> Map<String, Value> {
	rename(&mut document, &RENAMED_KEYS);
	if let Some(Value::Object(cable)) = document.get_mut("output_cable") {
		rename(cable, &RENAMED_CABLE_KEYS);
	}
	document
}

fn rename(document: &mut Map<String, Value>, renamed_keys: &[(&str, &str)]) {
	for (old, new) in renamed_keys {
		if let Some(value) = document.remove(*old) {
			document.insert((*new).to_owned(), value);
		}
	}
}

fn add_volumes_before_mute(mut document: Map<String, Value>) -> Map<String, Value> {
	document
		.insert("volumes_before_mute_percent".to_owned(), Value::Object(Map::new()));
	document
}

fn add_input_full_volume(mut document: Map<String, Value>) -> Map<String, Value> {
	document
		.insert("keeps_input_microphone_at_full_volume".to_owned(), Value::from(false));
	document
}

fn add_channel_mix_and_unmute(mut document: Map<String, Value>) -> Map<String, Value> {
	document.entry("channel_mix").or_insert(Value::Null);
	document.insert("keeps_input_microphone_unmuted".to_owned(), Value::from(false));
	document.insert("keeps_virtual_microphone_unmuted".to_owned(), Value::from(false));
	document
}

/// Version 13 kept a microphone at 100% and unmuted, and could make the virtual
/// microphone the default while the app ran.
fn freeze_volumes(mut document: Map<String, Value>) -> Map<String, Value> {
	for (frozen, full_volume, unmuted) in [
		(
			"input_microphone_frozen",
			"keeps_input_microphone_at_full_volume",
			"keeps_input_microphone_unmuted",
		),
		(
			"virtual_microphone_frozen",
			"keeps_virtual_microphone_at_full_volume",
			"keeps_virtual_microphone_unmuted",
		),
	] {
		let mut is_on = |key| {
			document.remove(key).and_then(|value| value.as_bool()).unwrap_or(false)
		};
		let volume_percent = is_on(full_volume).then_some(100.0);
		let is_muted = is_on(unmuted).then_some(false);
		document.insert(
			frozen.to_owned(),
			serde_json::json!({ "volume_percent": volume_percent, "is_muted": is_muted }),
		);
	}
	document.remove("is_virtual_microphone_default_while_running");
	document
}

/// Version 14 held the output device and its virtual microphone in one object.
fn split_output_cable(mut document: Map<String, Value>) -> Map<String, Value> {
	let mut cable = match document.remove("output_cable") {
		Some(Value::Object(cable)) => cable,
		_ => Map::new(),
	};
	for key in ["output_device_id", "virtual_microphone_id"] {
		document.insert(key.to_owned(), cable.remove(key).unwrap_or(Value::Null));
	}
	document
}

fn add_plotted_signal_taps(mut document: Map<String, Value>) -> Map<String, Value> {
	document.insert("is_mixed_input_hidden".to_owned(), Value::from(false));
	document
		.insert("spectrogram_signal_tap".to_owned(), Value::from("processed_output"));
	document
}

fn deserialize_volumes<'de, D: Deserializer<'de>>(
	deserializer: D,
) -> Result<BTreeMap<EndpointId, f32>, D::Error> {
	let volumes: BTreeMap<EndpointId, Value> = deserialize_or_default(deserializer)?;
	Ok(volumes
		.into_iter()
		.filter_map(|(endpoint, volume)| {
			let percent = f32::deserialize(volume).ok()?;
			Some((endpoint, percent.clamp(0.0, 100.0)))
		})
		.collect())
}

fn deserialize_frozen<'de, D: Deserializer<'de>>(
	deserializer: D,
) -> Result<FrozenVolume, D::Error> {
	let fields: Map<String, Value> = deserialize_or_default(deserializer)?;
	let field = |key: &str| fields.get(key).cloned().unwrap_or(Value::Null);
	Ok(FrozenVolume {
		volume_percent: f32::deserialize(field("volume_percent"))
			.ok()
			.map(|percent| percent.clamp(0.0, 100.0)),
		is_muted: bool::deserialize(field("is_muted")).ok(),
	})
}
