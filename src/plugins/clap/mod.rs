mod host;

use std::cell::UnsafeCell;
use std::ffi::{CStr, CString, c_char};
use std::path::Path;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use clap_sys::audio_buffer::clap_audio_buffer;
use clap_sys::entry::clap_plugin_entry;
use clap_sys::ext::audio_ports::{
	CLAP_AUDIO_PORT_IS_MAIN, CLAP_EXT_AUDIO_PORTS, clap_audio_port_info,
	clap_plugin_audio_ports,
};
use clap_sys::ext::gui::{
	CLAP_EXT_GUI, CLAP_WINDOW_API_WIN32, clap_plugin_gui, clap_window,
};
use clap_sys::ext::latency::{CLAP_EXT_LATENCY, clap_plugin_latency};
use clap_sys::ext::params::{
	CLAP_EXT_PARAMS, CLAP_PARAM_IS_BYPASS, CLAP_PARAM_IS_HIDDEN,
	CLAP_PARAM_IS_READONLY, CLAP_PARAM_IS_STEPPED, clap_param_info, clap_plugin_params,
};
use clap_sys::ext::state::{CLAP_EXT_STATE, clap_plugin_state};
use clap_sys::factory::plugin_factory::{CLAP_PLUGIN_FACTORY_ID, clap_plugin_factory};
use clap_sys::id::clap_id;
use clap_sys::plugin::{clap_plugin, clap_plugin_descriptor};
use clap_sys::plugin_features::CLAP_PLUGIN_FEATURE_AUDIO_EFFECT;
use clap_sys::process::{CLAP_PROCESS_ERROR, clap_process};
use clap_sys::version::clap_version_is_compatible;
use rtrb::{Consumer, RingBuffer};
use windows::Win32::Foundation::HWND;

use self::host::{
	HostContext, InputEvents, ParameterChange, ReadPosition, in_audio_role,
	read_stream, write_stream,
};
use super::binary::PluginBinary;
use super::processing::ChannelBuffers;
use super::{EditorSize, PluginError, PluginInstance, PluginParameter, PluginState};
use crate::dsp::SAMPLE_RATE_HERTZ;

const MAX_CHANGED_PARAMETERS: usize = 64;
const PARAMETER_QUEUE_CAPACITY: usize = 16 * MAX_CHANGED_PARAMETERS;
const TEXT_CAPACITY: usize = 256;

/// A parameter that the app shows, with what CLAP needs to change it.
struct VisibleParameter {
	id: clap_id,
	cookie: usize,
	minimum: f64,
	maximum: f64,
	is_stepped: bool,
}

impl VisibleParameter {
	fn normalized(&self, value: f64) -> f32 {
		let range = self.maximum - self.minimum;
		let normalized = if range > 0.0 { (value - self.minimum) / range } else { 0.0 };
		narrow(normalized.clamp(0.0, 1.0))
	}

	fn plain(&self, normalized: f32) -> f64 {
		let value =
			self.minimum + f64::from(normalized) * (self.maximum - self.minimum);
		if self.is_stepped { value.round() } else { value }
	}
}

/// Calls `deinit` once the plugin is gone, for the `init` that loading made.
struct EntryInitialization(*const clap_plugin_entry);

impl Drop for EntryInitialization {
	fn drop(&mut self) {
		// SAFETY: `init` succeeded, and every plugin of this load is destroyed.
		if let Some(deinit) = unsafe { (*self.0).deinit } {
			// SAFETY: As above.
			unsafe { deinit() };
		}
	}
}

/// What only the audio thread, or the UI thread inside `activate`, touches.
struct ProcessState {
	pending_changes: Consumer<ParameterChange>,
	input_events: InputEvents,
	input_ports: Vec<ChannelBuffers>,
	output_ports: Vec<ChannelBuffers>,
	input_buffers: Vec<clap_audio_buffer>,
	output_buffers: Vec<clap_audio_buffer>,
	steady_time: i64,
}

pub(in crate::plugins) struct ClapInstance {
	plugin: *const clap_plugin,
	name: String,
	parameters: Vec<PluginParameter>,
	visible_parameters: Vec<VisibleParameter>,
	params: Option<clap_plugin_params>,
	state: Option<clap_plugin_state>,
	gui: Option<clap_plugin_gui>,
	latency: Option<clap_plugin_latency>,
	input_channel_counts: Vec<usize>,
	output_channel_counts: Vec<usize>,
	main_input: usize,
	main_output: Option<usize>,
	has_editor: bool,
	is_editor_created: AtomicBool,
	is_active: AtomicBool,
	is_processing: AtomicBool,
	process_state: UnsafeCell<ProcessState>,
	host: Box<HostContext>,
	_entry: EntryInitialization,
	_binary: PluginBinary,
}

// SAFETY: CLAP names the thread of every call. The app makes the main-thread calls on
// the UI thread and the processing calls inside `process`, and `SharedInstance` keeps
// `activate` and `process` apart, so the process state has one user at a time.
unsafe impl Send for ClapInstance {}
// SAFETY: As for `Send`.
unsafe impl Sync for ClapInstance {}

impl ClapInstance {
	pub fn load(path: &Path, state: Option<&PluginState>) -> Result<Self, PluginError> {
		let binary = PluginBinary::load(path)?;
		let entry = binary
			.symbol(b"clap_entry\0")
			.ok_or(PluginError::NotPlugin)?
			.cast::<clap_plugin_entry>();
		// SAFETY: `clap_entry` is the entry of a CLAP plugin, which lives as long as
		// its binary.
		let entry_ref = unsafe { &*entry };
		if !clap_version_is_compatible(entry_ref.clap_version) {
			return Err(PluginError::NotPlugin);
		}
		let init = entry_ref.init.ok_or(PluginError::NotPlugin)?;
		let plugin_path = CString::new(path.to_string_lossy().into_owned())
			.map_err(|_| PluginError::NotPlugin)?;
		// SAFETY: The path ends with a null.
		if !unsafe { init(plugin_path.as_ptr()) } {
			return Err(PluginError::Refused);
		}
		let initialization = EntryInitialization(entry);
		let factory = entry_ref
			.get_factory
			// SAFETY: The ID ends with a null, and `init` succeeded.
			.map(|get_factory| unsafe { get_factory(CLAP_PLUGIN_FACTORY_ID.as_ptr()) })
			.and_then(|factory| {
				// SAFETY: The plugin factory has the layout of `clap_plugin_factory`.
				unsafe { factory.cast::<clap_plugin_factory>().as_ref() }
			})
			.ok_or(PluginError::NotPlugin)?;
		let descriptor = effect_descriptor(factory)?;
		let (changes, pending_changes) = RingBuffer::new(PARAMETER_QUEUE_CAPACITY);
		let host = HostContext::new(changes);
		let create_plugin = factory.create_plugin.ok_or(PluginError::NotPlugin)?;
		// SAFETY: The host outlives the plugin, and the ID belongs to the factory.
		let plugin = unsafe { create_plugin(factory, host.host(), descriptor.id) };
		if plugin.is_null() {
			return Err(PluginError::Refused);
		}
		let mut instance = Self {
			plugin,
			name: c_text(descriptor.name).unwrap_or_else(|| file_stem(path)),
			parameters: Vec::new(),
			visible_parameters: Vec::new(),
			params: None,
			state: None,
			gui: None,
			latency: None,
			input_channel_counts: Vec::new(),
			output_channel_counts: Vec::new(),
			main_input: 0,
			main_output: None,
			has_editor: false,
			is_editor_created: AtomicBool::new(false),
			is_active: AtomicBool::new(false),
			is_processing: AtomicBool::new(false),
			process_state: UnsafeCell::new(ProcessState {
				pending_changes,
				input_events: InputEvents::with_capacity(MAX_CHANGED_PARAMETERS),
				input_ports: Vec::new(),
				output_ports: Vec::new(),
				input_buffers: Vec::new(),
				output_buffers: Vec::new(),
				steady_time: 0,
			}),
			host,
			_entry: initialization,
			_binary: binary,
		};
		// SAFETY: The plugin was just created. A failed init leaves it for `drop`.
		if !instance.plugin().init.is_some_and(|init| unsafe { init(plugin) }) {
			return Err(PluginError::Refused);
		}
		instance.params = instance.extension(CLAP_EXT_PARAMS);
		instance.state = instance.extension(CLAP_EXT_STATE);
		instance.gui = instance.extension(CLAP_EXT_GUI);
		instance.latency = instance.extension(CLAP_EXT_LATENCY);
		instance.read_ports()?;
		instance.has_editor = instance.gui.is_some_and(|gui| {
			// SAFETY: The plugin is initialized, and the API ends with a null.
			gui.is_api_supported.is_some_and(|is_api_supported| unsafe {
				is_api_supported(plugin, CLAP_WINDOW_API_WIN32.as_ptr(), false)
			})
		});
		instance.read_parameters();
		if let Some(PluginState::Clap(bytes)) = state {
			instance.restore_state(bytes);
		}
		instance.host.take_change();
		Ok(instance)
	}

	fn plugin(&self) -> &clap_plugin {
		// SAFETY: The plugin stays valid until `destroy` in `drop`.
		unsafe { &*self.plugin }
	}

	/// A copy of the table of the extension `id`, which stays valid while the plugin
	/// lives.
	fn extension<T: Copy>(&self, id: &CStr) -> Option<T> {
		let get_extension = self.plugin().get_extension?;
		// SAFETY: The plugin is initialized, and the ID ends with a null.
		let extension = unsafe { get_extension(self.plugin, id.as_ptr()) };
		// SAFETY: The table of an extension has the layout of `T` for its ID.
		unsafe { extension.cast::<T>().as_ref() }.copied()
	}

	fn read_ports(&mut self) -> Result<(), PluginError> {
		let ports: clap_plugin_audio_ports =
			self.extension(CLAP_EXT_AUDIO_PORTS).ok_or(PluginError::Instrument)?;
		let read = |is_input| -> Vec<(usize, bool)> {
			// SAFETY: The plugin is initialized.
			let count =
				ports.count.map_or(0, |count| unsafe { count(self.plugin, is_input) });
			(0..count)
				.filter_map(|index| {
					let mut info = empty_port_info();
					// SAFETY: The index is below the count, and the info outlives the call.
					let has_info = ports.get.is_some_and(|get| unsafe {
						get(self.plugin, index, is_input, &raw mut info)
					});
					let channel_count = usize::try_from(info.channel_count).ok()?;
					has_info.then_some((
						channel_count,
						info.flags & CLAP_AUDIO_PORT_IS_MAIN != 0,
					))
				})
				.collect()
		};
		let inputs = read(true);
		let outputs = read(false);
		if inputs.iter().all(|(channel_count, _)| *channel_count == 0) {
			return Err(PluginError::Instrument);
		}
		self.main_input = inputs.iter().position(|(_, is_main)| *is_main).unwrap_or(0);
		self.main_output = outputs
			.iter()
			.position(|(_, is_main)| *is_main)
			.or((!outputs.is_empty()).then_some(0));
		self.input_channel_counts =
			inputs.into_iter().map(|(count, _)| count).collect();
		self.output_channel_counts =
			outputs.into_iter().map(|(count, _)| count).collect();
		Ok(())
	}

	fn read_parameters(&mut self) {
		let Some(params) = self.params else {
			return;
		};
		// SAFETY: The plugin is initialized.
		let count = params.count.map_or(0, |count| unsafe { count(self.plugin) });
		for index in 0..count {
			let mut info = empty_parameter_info();
			// SAFETY: The index is below the count, and the info outlives the call.
			let has_info = params.get_info.is_some_and(|get_info| unsafe {
				get_info(self.plugin, index, &raw mut info)
			});
			let hidden =
				CLAP_PARAM_IS_HIDDEN | CLAP_PARAM_IS_READONLY | CLAP_PARAM_IS_BYPASS;
			if !has_info || info.flags & hidden != 0 {
				continue;
			}
			let is_stepped = info.flags & CLAP_PARAM_IS_STEPPED != 0;
			let parameter = VisibleParameter {
				id: info.id,
				cookie: info.cookie as usize,
				minimum: info.min_value,
				maximum: info.max_value,
				is_stepped,
			};
			self.parameters.push(PluginParameter {
				name: text_of(&info.name),
				default: parameter.normalized(info.default_value),
				step_count: if is_stepped { step_count(&parameter) } else { 0 },
			});
			self.visible_parameters.push(parameter);
		}
	}

	fn restore_state(&self, bytes: &[u8]) {
		let Some(load) = self.state.and_then(|state| state.load) else {
			return;
		};
		if bytes.is_empty() {
			return;
		}
		let mut position = ReadPosition::new(bytes);
		let stream = read_stream(&mut position);
		// SAFETY: The stream and its bytes outlive the call.
		unsafe { load(self.plugin, &raw const stream) };
	}

	fn deactivate(&self) {
		if self.is_processing.swap(false, Relaxed)
			&& let Some(stop_processing) = self.plugin().stop_processing
		{
			// SAFETY: The plugin processes, and nothing else runs a processing call.
			in_audio_role(|| unsafe { stop_processing(self.plugin) });
		}
		if self.is_active.swap(false, Relaxed)
			&& let Some(deactivate) = self.plugin().deactivate
		{
			// SAFETY: The plugin is active and no longer processes.
			unsafe { deactivate(self.plugin) };
		}
	}

	fn create_process_buffers(&self, state: &mut ProcessState, block_size: usize) {
		state.input_ports = self
			.input_channel_counts
			.iter()
			.map(|count| ChannelBuffers::new(*count, 0, block_size))
			.collect();
		state.output_ports = self
			.output_channel_counts
			.iter()
			.map(|count| ChannelBuffers::new(0, *count, block_size))
			.collect();
		state.input_buffers = state
			.input_ports
			.iter_mut()
			.map(|port| audio_buffer(port.input_count(), port.input_pointers()))
			.collect();
		state.output_buffers = state
			.output_ports
			.iter_mut()
			.map(|port| audio_buffer(port.output_count(), port.output_pointers()))
			.collect();
	}

	/// Passes one change to a plugin that does not process, on the main thread.
	fn flush(&self, change: ParameterChange) {
		let Some(flush) = self.params.and_then(|params| params.flush) else {
			return;
		};
		let mut events = InputEvents::with_capacity(1);
		events.push(change);
		let input = events.list();
		let output = self.host.output_events();
		// SAFETY: The plugin is inactive, so the main thread flushes, and the lists
		// outlive the call.
		unsafe { flush(self.plugin, &raw const input, &raw const output) };
	}

	fn editor_size(&self, gui: &clap_plugin_gui) -> Option<EditorSize> {
		let (mut width, mut height) = (0, 0);
		// SAFETY: The editor exists, and the sizes outlive the call.
		let has_size = gui.get_size.is_some_and(|get_size| unsafe {
			get_size(self.plugin, &raw mut width, &raw mut height)
		});
		has_size.then_some(())?;
		Some(EditorSize {
			width: i32::try_from(width).ok()?,
			height: i32::try_from(height).ok()?,
		})
	}

	fn set_editor_scale(&self, gui: &clap_plugin_gui, scale: f32) {
		if let Some(set_scale) = gui.set_scale {
			// SAFETY: The editor exists. An editor that reads the scale of its window
			// itself refuses, which needs nothing.
			unsafe { set_scale(self.plugin, f64::from(scale)) };
		}
	}
}

impl PluginInstance for ClapInstance {
	fn name(&self) -> &str {
		&self.name
	}

	fn parameters(&self) -> &[PluginParameter] {
		&self.parameters
	}

	fn parameter_value(&self, index: usize) -> f32 {
		let (Some(parameter), Some(get_value)) = (
			self.visible_parameters.get(index),
			self.params.and_then(|params| params.get_value),
		) else {
			return 0.0;
		};
		let mut value = 0.0;
		// SAFETY: The ID belongs to the plugin, and the value outlives the call.
		if unsafe { get_value(self.plugin, parameter.id, &raw mut value) } {
			parameter.normalized(value)
		} else {
			0.0
		}
	}

	fn set_parameter_value(&self, index: usize, value: f32) {
		let Some(parameter) = self.visible_parameters.get(index) else {
			return;
		};
		let change = ParameterChange {
			id: parameter.id,
			cookie: parameter.cookie,
			value: parameter.plain(value),
		};
		if self.is_active.load(Relaxed) {
			self.host.pass_to_processor(change);
		} else {
			self.flush(change);
			self.host.mark_change();
		}
	}

	fn parameter_text(&self, index: usize) -> String {
		let (Some(parameter), Some(params)) =
			(self.visible_parameters.get(index), self.params)
		else {
			return String::new();
		};
		let (Some(get_value), Some(value_to_text)) =
			(params.get_value, params.value_to_text)
		else {
			return String::new();
		};
		let mut value = 0.0;
		let mut text = [0 as c_char; TEXT_CAPACITY];
		// SAFETY: The ID belongs to the plugin, and the outputs outlive the calls.
		let has_text = unsafe {
			get_value(self.plugin, parameter.id, &raw mut value)
				&& value_to_text(
					self.plugin,
					parameter.id,
					value,
					text.as_mut_ptr(),
					u32::try_from(TEXT_CAPACITY).unwrap_or(0),
				)
		};
		if has_text { text_of(&text) } else { String::new() }
	}

	fn save_state(&self) -> PluginState {
		let mut bytes = Vec::new();
		if let Some(save) = self.state.and_then(|state| state.save) {
			let stream = write_stream(&mut bytes);
			// SAFETY: The stream and its bytes outlive the call.
			if !unsafe { save(self.plugin, &raw const stream) } {
				bytes.clear();
			}
		}
		PluginState::Clap(bytes)
	}

	fn has_editor(&self) -> bool {
		self.has_editor
	}

	fn can_resize_editor(&self) -> bool {
		self.is_editor_created.load(Relaxed)
			&& self.gui.and_then(|gui| gui.can_resize).is_some_and(|can_resize| {
				// SAFETY: The editor exists.
				unsafe { can_resize(self.plugin) }
			})
	}

	fn attach_editor(
		&self,
		window: HWND,
		scale: f32,
	) -> Result<EditorSize, PluginError> {
		let gui = self.gui.filter(|_| self.has_editor).ok_or(PluginError::NoEditor)?;
		let (Some(create), Some(set_parent)) = (gui.create, gui.set_parent) else {
			return Err(PluginError::NoEditor);
		};
		// SAFETY: The API ends with a null, and the plugin supports it embedded.
		if !unsafe { create(self.plugin, CLAP_WINDOW_API_WIN32.as_ptr(), false) } {
			return Err(PluginError::NoEditor);
		}
		self.is_editor_created.store(true, Relaxed);
		self.host.set_editor_window(window.0 as isize);
		// The editor opens at its size for the scale, so the window never jumps.
		self.set_editor_scale(&gui, scale);
		let parent = clap_window {
			api: CLAP_WINDOW_API_WIN32.as_ptr(),
			specific: clap_sys::ext::gui::clap_window_handle { win32: window.0 },
		};
		// SAFETY: The window exists and belongs to the UI thread.
		let is_attached = unsafe { set_parent(self.plugin, &raw const parent) };
		let size = self.editor_size(&gui).filter(|_| is_attached).ok_or_else(|| {
			self.detach_editor();
			PluginError::NoEditor
		})?;
		if let Some(show) = gui.show {
			// SAFETY: The editor is attached. A refusal leaves it as it is.
			unsafe { show(self.plugin) };
		}
		Ok(size)
	}

	fn rescale_editor(&self, scale: f32) -> Option<EditorSize> {
		let gui = self.gui.filter(|_| self.is_editor_created.load(Relaxed))?;
		self.set_editor_scale(&gui, scale);
		self.editor_size(&gui)
	}

	/// The editor runs on its own timers, so idle only serves the callbacks that the
	/// plugin asked for.
	fn idle_editor(&self) {
		self.serve_callback_request();
	}

	fn resize_editor(&self, size: EditorSize) {
		let Some(gui) = self.gui.filter(|_| self.is_editor_created.load(Relaxed))
		else {
			return;
		};
		let (Ok(mut width), Ok(mut height)) =
			(u32::try_from(size.width), u32::try_from(size.height))
		else {
			return;
		};
		// SAFETY: The editor exists, and the sizes outlive the calls.
		unsafe {
			if let Some(adjust_size) = gui.adjust_size {
				adjust_size(self.plugin, &raw mut width, &raw mut height);
			}
			if let Some(set_size) = gui.set_size {
				set_size(self.plugin, width, height);
			}
		}
	}

	fn detach_editor(&self) {
		if self.is_editor_created.swap(false, Relaxed)
			&& let Some(destroy) = self.gui.and_then(|gui| gui.destroy)
		{
			// SAFETY: The editor exists.
			unsafe { destroy(self.plugin) };
		}
		self.host.set_editor_window(0);
	}

	fn take_change(&self) -> bool {
		self.serve_callback_request();
		self.host.take_change()
	}

	fn take_restart_request(&self) -> bool {
		self.host.take_restart_request()
	}

	fn latency_samples(&self) -> usize {
		if !self.is_active.load(Relaxed) {
			return 0;
		}
		self.latency.and_then(|latency| latency.get).map_or(0, |get| {
			// SAFETY: The plugin is active, and the chain asks on the UI thread.
			usize::try_from(unsafe { get(self.plugin) }).unwrap_or(0)
		})
	}

	unsafe fn activate(&self, block_size: usize) -> bool {
		self.deactivate();
		let (Ok(max_frames), Some(activate)) =
			(u32::try_from(block_size), self.plugin().activate)
		else {
			return false;
		};
		// SAFETY: The plugin is inactive, and activation runs on the UI thread.
		if !unsafe {
			activate(self.plugin, f64::from(SAMPLE_RATE_HERTZ), 1, max_frames)
		} {
			return false;
		}
		self.is_active.store(true, Relaxed);
		// SAFETY: The caller keeps `process` out, so nothing else uses the state.
		let state = unsafe { &mut *self.process_state.get() };
		self.create_process_buffers(state, block_size);
		true
	}

	unsafe fn process(&self, block: &mut [f32]) {
		// SAFETY: The caller keeps every other use of the state out.
		let state = unsafe { &mut *self.process_state.get() };
		let Ok(frame_count) = u32::try_from(block.len()) else {
			return;
		};
		if !self.is_processing.load(Relaxed) {
			let Some(start_processing) = self.plugin().start_processing else {
				return;
			};
			// SAFETY: The plugin is active.
			if !in_audio_role(|| unsafe { start_processing(self.plugin) }) {
				return;
			}
			self.is_processing.store(true, Relaxed);
		}
		let Some(process) = self.plugin().process else {
			return;
		};
		for _ in 0..MAX_CHANGED_PARAMETERS {
			let Ok(change) = state.pending_changes.peek().copied() else {
				break;
			};
			if !state.input_events.push(change) {
				break;
			}
			// The peek succeeded, so the pop does too.
			let _ = state.pending_changes.pop();
		}
		if let Some(port) = state.input_ports.get_mut(self.main_input) {
			port.spread(block);
		}
		// A port without inputs only clears its outputs, because some plugins add.
		for port in &mut state.output_ports {
			port.spread(block);
		}
		let input_events = state.input_events.list();
		let output_events = self.host.output_events();
		let data = clap_process {
			steady_time: state.steady_time,
			frames_count: frame_count,
			transport: ptr::null(),
			audio_inputs: state.input_buffers.as_ptr(),
			audio_outputs: state.output_buffers.as_mut_ptr(),
			audio_inputs_count: u32::try_from(state.input_buffers.len()).unwrap_or(0),
			audio_outputs_count: u32::try_from(state.output_buffers.len()).unwrap_or(0),
			in_events: &raw const input_events,
			out_events: &raw const output_events,
		};
		// SAFETY: Each port holds its channels with the block size that `activate` gave
		// the plugin, and every object of the data outlives the call.
		let status = in_audio_role(|| unsafe { process(self.plugin, &raw const data) });
		if status != CLAP_PROCESS_ERROR
			&& let Some(port) =
				self.main_output.and_then(|index| state.output_ports.get(index))
		{
			port.mix_into(block);
		}
		state.steady_time += i64::from(frame_count);
		state.input_events.clear();
	}
}

impl ClapInstance {
	/// Calls `on_main_thread` when the plugin asked for it.
	fn serve_callback_request(&self) {
		if self.host.take_callback_request()
			&& let Some(on_main_thread) = self.plugin().on_main_thread
		{
			// SAFETY: The UI thread is the main thread.
			unsafe { on_main_thread(self.plugin) };
		}
	}
}

impl Drop for ClapInstance {
	fn drop(&mut self) {
		self.detach_editor();
		self.deactivate();
		if let Some(destroy) = self.plugin().destroy {
			// SAFETY: The plugin is inactive and has no editor. The entry and the binary
			// drop after it.
			unsafe { destroy(self.plugin) };
		}
	}
}

/// The first plugin of the factory that is an audio effect.
fn effect_descriptor(
	factory: &clap_plugin_factory,
) -> Result<&clap_plugin_descriptor, PluginError> {
	let (Some(get_plugin_count), Some(get_plugin_descriptor)) =
		(factory.get_plugin_count, factory.get_plugin_descriptor)
	else {
		return Err(PluginError::NotPlugin);
	};
	// SAFETY: The factory is valid while the entry is initialized.
	let count = unsafe { get_plugin_count(factory) };
	let descriptors: Vec<&clap_plugin_descriptor> = (0..count)
		// SAFETY: The index is below the count. A descriptor lives as long as the
		// factory.
		.filter_map(|index| unsafe { get_plugin_descriptor(factory, index).as_ref() })
		.collect();
	if descriptors.is_empty() {
		return Err(PluginError::NotPlugin);
	}
	descriptors
		.into_iter()
		.find(|descriptor| is_audio_effect(descriptor))
		.ok_or(PluginError::Instrument)
}

fn is_audio_effect(descriptor: &clap_plugin_descriptor) -> bool {
	let mut feature = descriptor.features;
	if feature.is_null() {
		return false;
	}
	// The list of features ends with a null. A plugin with more than this many
	// features lists them wrongly.
	for _ in 0..256 {
		// SAFETY: The list ends with a null, and the loop stops there.
		let current = unsafe { *feature };
		if current.is_null() {
			return false;
		}
		// SAFETY: Each feature ends with a null.
		if unsafe { CStr::from_ptr(current) } == CLAP_PLUGIN_FEATURE_AUDIO_EFFECT {
			return true;
		}
		// SAFETY: The current feature is not the null at the end.
		feature = unsafe { feature.add(1) };
	}
	false
}

fn audio_buffer(channel_count: usize, channels: *mut *mut f32) -> clap_audio_buffer {
	clap_audio_buffer {
		data32: channels,
		data64: ptr::null_mut(),
		channel_count: u32::try_from(channel_count).unwrap_or(0),
		latency: 0,
		constant_mask: 0,
	}
}

fn empty_port_info() -> clap_audio_port_info {
	clap_audio_port_info {
		id: 0,
		name: [0; clap_sys::string_sizes::CLAP_NAME_SIZE],
		flags: 0,
		channel_count: 0,
		port_type: ptr::null(),
		in_place_pair: clap_sys::id::CLAP_INVALID_ID,
	}
}

fn empty_parameter_info() -> clap_param_info {
	clap_param_info {
		id: 0,
		flags: 0,
		cookie: ptr::null_mut(),
		name: [0; clap_sys::string_sizes::CLAP_NAME_SIZE],
		module: [0; clap_sys::string_sizes::CLAP_PATH_SIZE],
		min_value: 0.0,
		max_value: 0.0,
		default_value: 0.0,
	}
}

fn step_count(parameter: &VisibleParameter) -> u32 {
	let steps = (parameter.maximum - parameter.minimum).round();
	if steps.is_finite() && steps >= 0.0 && steps <= f64::from(u32::MAX) {
		narrow_steps(steps)
	} else {
		0
	}
}

#[expect(
	clippy::cast_possible_truncation,
	clippy::cast_sign_loss,
	reason = "The caller checked that the steps are a whole number within u32."
)]
fn narrow_steps(steps: f64) -> u32 {
	steps as u32
}

#[expect(
	clippy::cast_possible_truncation,
	reason = "A normalized value from 0 to 1 needs only the precision of f32."
)]
fn narrow(value: f64) -> f32 {
	value as f32
}

/// The text of a fixed buffer, up to its first null.
fn text_of(text: &[c_char]) -> String {
	let bytes: Vec<u8> = text
		.iter()
		.take_while(|byte| **byte != 0)
		.map(|byte| byte.to_ne_bytes()[0])
		.collect();
	String::from_utf8_lossy(&bytes).into_owned()
}

/// `None` for a null or empty text.
fn c_text(text: *const c_char) -> Option<String> {
	if text.is_null() {
		return None;
	}
	// SAFETY: The plugin gives a null-terminated text.
	let text = unsafe { CStr::from_ptr(text) }.to_string_lossy().into_owned();
	(!text.is_empty()).then_some(text)
}

fn file_stem(path: &Path) -> String {
	path.file_stem().map_or_default(|stem| stem.to_string_lossy().into_owned())
}
