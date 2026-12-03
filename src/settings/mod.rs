//! App settings that are not part of a profile: the devices, the capture mode,
//! the block size, the view of the signal dock, the monitoring volume, and the
//! management of the virtual microphone in Windows.

use std::io;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::endpoints::{Cable, EndpointId};
use crate::engine::{BlockSize, CaptureMode, ChannelMix, MonitorVolume};
use crate::storage::{
	Migration, VersionedFile, find_data_directory, deserialize_or_default,
};

const SETTINGS_VERSION: u32 = 7;
/// The array length makes the compiler check that each older version has a
/// migration.
const MIGRATIONS: [Migration; SETTINGS_VERSION as usize - 1] = [
	add_monitor,
	add_profile,
	add_signal_view,
	add_monitor_volume,
	add_full_volume,
	add_default_while_running,
];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
	#[serde(deserialize_with = "deserialize_or_default")]
	pub input: Option<EndpointId>,
	#[serde(deserialize_with = "deserialize_or_default")]
	pub capture_mode: CaptureMode,
	#[serde(deserialize_with = "deserialize_or_default")]
	pub cable: Option<Cable>,
	#[serde(deserialize_with = "deserialize_or_default")]
	pub block_size: BlockSize,
	/// The mix that versions before 3 kept here. The app moves it into the profile.
	#[serde(deserialize_with = "deserialize_or_default", skip_serializing)]
	pub channel_mix: Option<ChannelMix>,
	/// The monitor device, or `None` for the default playback device of Windows.
	#[serde(deserialize_with = "deserialize_or_default")]
	pub monitor: Option<EndpointId>,
	/// The name of the profile in use, or `None` for the default one.
	#[serde(deserialize_with = "deserialize_or_default")]
	pub profile: Option<String>,
	#[serde(deserialize_with = "deserialize_or_default")]
	pub signal_view: SignalView,
	#[serde(deserialize_with = "deserialize_or_default")]
	pub monitor_volume: MonitorVolume,
	/// The app raises the recording volume of the virtual microphone to 100%
	/// each time it falls.
	#[serde(deserialize_with = "deserialize_or_default")]
	pub keeps_full_volume: bool,
	/// The app makes the virtual microphone the default microphone of Windows
	/// once at each start, and restores the previous default at its exit.
	#[serde(deserialize_with = "deserialize_or_default")]
	pub is_default_while_running: bool,
}

/// What the signal dock shows over time or frequency.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignalView {
	#[default]
	Waveform,
	Spectrum,
}

/// The settings file in one directory.
pub struct SettingsFile(VersionedFile);

impl SettingsFile {
	pub fn in_directory(directory: impl Into<PathBuf>) -> Self {
		Self(VersionedFile {
			directory: directory.into(),
			name: "settings".to_owned(),
			version: SETTINGS_VERSION,
			migrations: &MIGRATIONS,
		})
	}

	pub fn in_app_data() -> Option<Self> {
		Some(Self::in_directory(find_data_directory()?))
	}

	/// Reads the settings. A field with an invalid value gets its default.
	pub fn load(&self) -> Settings {
		self.0.load()
	}

	pub fn save(&self, settings: &Settings) -> io::Result<()> {
		self.0.save(settings)
	}
}

/// Version 1 had no monitor device.
fn add_monitor(mut document: Map<String, Value>) -> Map<String, Value> {
	document.insert("monitor".to_owned(), Value::Null);
	document
}

/// Version 2 had one profile.
fn add_profile(mut document: Map<String, Value>) -> Map<String, Value> {
	document.insert("profile".to_owned(), Value::Null);
	document
}

/// Version 3 always showed the waveform.
fn add_signal_view(mut document: Map<String, Value>) -> Map<String, Value> {
	document.insert("signal_view".to_owned(), Value::from("waveform"));
	document
}

/// Version 6 never changed the default microphone on its own.
fn add_default_while_running(mut document: Map<String, Value>) -> Map<String, Value> {
	document.insert("is_default_while_running".to_owned(), Value::from(false));
	document
}

/// Version 5 never changed the volume of the virtual microphone.
fn add_full_volume(mut document: Map<String, Value>) -> Map<String, Value> {
	document.insert("keeps_full_volume".to_owned(), Value::from(false));
	document
}

/// Version 4 monitored at 0 dB.
fn add_monitor_volume(mut document: Map<String, Value>) -> Map<String, Value> {
	document.insert("monitor_volume".to_owned(), Value::from(0.0));
	document
}
