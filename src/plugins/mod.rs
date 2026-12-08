mod binary;
mod clap;
mod editor_window;
mod processing;
mod vst2;
mod vst3;

use std::ffi::c_char;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use windows::Win32::Foundation::HWND;

use crate::dsp::Effect;
use editor_window::EditorWindow;
use processing::{InstanceEffect, SharedInstance};

// The app has no transport, so a plugin that asks for tempo and meter gets these.
const STEADY_TEMPO_BEATS_PER_MINUTE: f64 = 120.0;
const BEATS_PER_BAR: i32 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PluginFormat {
	Vst2,
	Vst3,
	Clap,
}

impl PluginFormat {
	/// A VST2 plugin is a `.dll` file, a VST3 plugin is a `.vst3` file or bundle, and a
	/// CLAP plugin is a `.clap` file.
	pub fn of_path(path: &Path) -> Option<Self> {
		let extension = path.extension()?.to_str()?.to_ascii_lowercase();
		match extension.as_str() {
			"dll" => Some(Self::Vst2),
			"vst3" => Some(Self::Vst3),
			"clap" => Some(Self::Clap),
			_ => None,
		}
	}

	pub fn name(self) -> &'static str {
		match self {
			Self::Vst2 => "VST2",
			Self::Vst3 => "VST3",
			Self::Clap => "CLAP",
		}
	}
}

/// Everything that a plugin needs to sound and look the same after a load.
#[derive(Clone, Debug, PartialEq)]
pub enum PluginState {
	/// The bank chunk of a VST2 plugin that saves its state as a chunk.
	Vst2Chunk(Vec<u8>),
	/// The program and every parameter of a VST2 plugin without chunks.
	Vst2Parameters {
		program_index: i32,
		values: Vec<f32>,
	},
	Vst3 {
		processor: Vec<u8>,
		controller: Vec<u8>,
	},
	/// What the state extension of a CLAP plugin saved.
	Clap(Vec<u8>),
}

impl PluginState {
	pub fn format(&self) -> PluginFormat {
		match self {
			Self::Vst2Chunk(_) | Self::Vst2Parameters { .. } => PluginFormat::Vst2,
			Self::Vst3 { .. } => PluginFormat::Vst3,
			Self::Clap(_) => PluginFormat::Clap,
		}
	}
}

/// Values are normalized from 0 to 1, as VST2 and VST3 give them. The CLAP host
/// normalizes the range of each parameter.
#[derive(Clone, Debug, PartialEq)]
pub struct PluginParameter {
	pub name: String,
	pub default: f32,
	/// 0 for a continuous value. Otherwise the value has this many steps plus one.
	pub step_count: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct EditorSize {
	width: i32,
	height: i32,
}

/// The interface that the VST2, VST3, and CLAP hosts share.
///
/// Every method runs on the UI thread, except `process`, which runs on the audio
/// thread. `activate` and `process` never run at the same time, because
/// [`SharedInstance`] guards them.
trait PluginInstance: Send + Sync {
	fn name(&self) -> &str;

	fn parameters(&self) -> &[PluginParameter];

	fn parameter_value(&self, index: usize) -> f32;

	fn set_parameter_value(&self, index: usize, value: f32);

	/// The value as the plugin shows it, with its unit.
	fn parameter_text(&self, index: usize) -> String;

	fn save_state(&self) -> PluginState;

	fn has_editor(&self) -> bool;

	fn can_resize_editor(&self) -> bool;

	/// Places the editor of the plugin into `window` and returns its size in pixels.
	/// `scale` is the scale of the monitor of `window`, 1.0 at 96 DPI.
	fn attach_editor(
		&self,
		window: HWND,
		scale: f32,
	) -> Result<EditorSize, PluginError>;

	/// Passes the scale of a new monitor to the editor, and returns the size of the
	/// editor after the change.
	fn rescale_editor(&self, scale: f32) -> Option<EditorSize>;

	fn idle_editor(&self);

	fn resize_editor(&self, size: EditorSize);

	fn detach_editor(&self);

	/// Whether the plugin or its editor changed a value since the last call.
	fn take_change(&self) -> bool;

	/// Whether the plugin asked to be prepared again since the last call, such as for
	/// a new latency.
	fn take_restart_request(&self) -> bool {
		false
	}

	fn latency_samples(&self) -> usize;

	/// Prepares processing for blocks of `block_size` samples. Returns whether the
	/// plugin accepted it.
	///
	/// # Safety
	///
	/// No call to `process` may run at the same time.
	unsafe fn activate(&self, block_size: usize) -> bool;

	/// # Safety
	///
	/// No call to `activate` or `process` may run at the same time, and `activate`
	/// returned true for the length of `block`.
	unsafe fn process(&self, block: &mut [f32]);
}

/// A loaded VST2, VST3, or CLAP plugin. It lives on the UI thread, and the chain processes
/// it through the effects that [`Plugin::create_effect`] creates.
pub struct Plugin {
	path: PathBuf,
	format: PluginFormat,
	shared: Arc<SharedInstance>,
	editor: Option<EditorWindow>,
}

impl Plugin {
	/// Loads the plugin at `path` and restores `state` when it is given. Must run on
	/// the UI thread, because plugins create their windows and timers there.
	pub fn load(path: &Path, state: Option<&PluginState>) -> Result<Self, PluginError> {
		let format = PluginFormat::of_path(path).ok_or(PluginError::UnknownFormat)?;
		if !path.exists() {
			return Err(PluginError::Missing);
		}
		let state = state.filter(|state| state.format() == format);
		let instance: Box<dyn PluginInstance> = match format {
			PluginFormat::Vst2 => Box::new(vst2::Vst2Instance::load(path, state)?),
			PluginFormat::Vst3 => Box::new(vst3::Vst3Instance::load(path, state)?),
			PluginFormat::Clap => Box::new(clap::ClapInstance::load(path, state)?),
		};
		Ok(Self {
			path: path.to_path_buf(),
			format,
			shared: Arc::new(SharedInstance::new(instance)),
			editor: None,
		})
	}

	pub fn path(&self) -> &Path {
		&self.path
	}

	pub fn name(&self) -> &str {
		self.shared.instance().name()
	}

	pub fn parameters(&self) -> &[PluginParameter] {
		self.shared.instance().parameters()
	}

	pub fn parameter_value(&self, index: usize) -> f32 {
		self.shared.instance().parameter_value(index)
	}

	pub fn set_parameter_value(&self, index: usize, value: f32) {
		self.shared.instance().set_parameter_value(index, value.clamp(0.0, 1.0));
	}

	pub fn parameter_text(&self, index: usize) -> String {
		self.shared.instance().parameter_text(index)
	}

	pub fn save_state(&self) -> PluginState {
		self.shared.instance().save_state()
	}

	/// Whether the plugin or its editor changed a value since the last call.
	pub fn take_change(&self) -> bool {
		self.shared.instance().take_change()
	}

	/// Whether the plugin asked to be prepared again. The chain then replaces its
	/// effect, which activates it again and takes its new latency.
	pub fn take_restart_request(&self) -> bool {
		self.shared.instance().take_restart_request()
	}

	/// Whether the last block size that the chain prepared the plugin for failed.
	pub fn has_failed_activation(&self) -> bool {
		self.shared.has_failed_activation()
	}

	pub fn create_effect(&self) -> Box<dyn Effect> {
		Box::new(InstanceEffect::new(Arc::clone(&self.shared)))
	}

	/// Whether no effect of the chain uses the plugin anymore. The plugin must drop
	/// only then, so that it unloads on the UI thread.
	pub fn is_released_by_chain(&self) -> bool {
		Arc::strong_count(&self.shared) == 1
	}

	pub fn has_editor(&self) -> bool {
		self.shared.instance().has_editor()
	}

	/// Opens the editor of the plugin in its own window, owned by the window `owner`,
	/// or brings an open editor to the front.
	pub fn open_editor(&mut self, owner: isize) -> Result<(), PluginError> {
		if let Some(editor) = self.editor.as_ref().filter(|editor| editor.is_open()) {
			editor.bring_to_front();
			return Ok(());
		}
		let title = format!("{} · {}", self.name(), self.format.name());
		self.editor =
			Some(EditorWindow::open(Arc::clone(&self.shared), owner, &title)?);
		Ok(())
	}

	pub fn close_editor(&mut self) {
		self.editor = None;
	}
}

impl Drop for Plugin {
	fn drop(&mut self) {
		self.close_editor();
	}
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PluginError {
	UnknownFormat,
	Missing,
	NotLoadable(String),
	NotPlugin,
	Instrument,
	Refused,
	NoEditor,
}

impl fmt::Display for PluginError {
	fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
		formatter.write_str(match self {
			Self::UnknownFormat => {
				"The file is not a plugin. Select a .dll file for VST2, a .vst3 file for VST3, or a .clap file for CLAP."
			},
			Self::Missing => {
				"The plugin file does not exist. Install the plugin again, or remove it."
			},
			Self::NotLoadable(_) => {
				"Could not load the plugin file. Check that it is a 64-bit plugin."
			},
			Self::NotPlugin => "The file holds no effect plugin. Select another file.",
			Self::Instrument => {
				"The plugin is an instrument without an audio input. Select an effect plugin."
			},
			Self::Refused => "The plugin refused to start. Remove it and add it again.",
			Self::NoEditor => "Could not open the editor of the plugin. Try again.",
		})
	}
}

impl std::error::Error for PluginError {}

/// The name of the file without its extension, for a plugin that gives no name.
fn file_stem(path: &Path) -> String {
	path.file_stem().map_or_default(|stem| stem.to_string_lossy().into_owned())
}

/// The text of a fixed buffer of a plugin, up to its first null.
fn text_until_null(text: &[c_char]) -> String {
	let bytes: Vec<u8> = text
		.iter()
		.map(|character| character.cast_unsigned())
		.take_while(|byte| *byte != 0)
		.collect();
	String::from_utf8_lossy(&bytes).trim().to_owned()
}
