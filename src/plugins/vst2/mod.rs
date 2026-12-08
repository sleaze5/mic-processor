mod abi;

use std::cell::UnsafeCell;
use std::ffi::{CStr, c_void};
use std::path::Path;
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::Relaxed};

use windows::Win32::Foundation::HWND;

use self::abi::{
	AEffect, AUTOMATION_OFF, EFFECT_MAGIC, EditorRectangle, EntryPoint,
	HOST_VST_VERSION, LANGUAGE_ENGLISH, PROCESS_PRECISION_32, STRING_CAPACITY,
	TIME_INFO_TEMPO_VALID, TIME_INFO_TIME_SIGNATURE_VALID, TimeInfo, effect_flags,
	effect_opcodes, host_opcodes,
};
use super::binary::PluginBinary;
use super::editor_window::resize_editor_window;
use super::processing::ChannelBuffers;
use super::{EditorSize, PluginError, PluginInstance, PluginParameter, PluginState};
use crate::dsp::SAMPLE_RATE_HERTZ;
use crate::metadata;

// Some plugins ask for the block size before the chain prepares them.
const BLOCK_SIZE_BEFORE_ACTIVATION: usize = SAMPLE_RATE_HERTZ as usize / 100;
const STEADY_TEMPO_BEATS_PER_MINUTE: f64 = 120.0;
const BEATS_PER_BAR: i32 = 4;
// The SDK limits the vendor and product strings to 64 bytes with the null.
const HOST_STRING_CAPACITY: usize = 64;
const HOST_CAPABILITIES: [&[u8]; 4] =
	[b"sendVstTimeInfo", b"sizeWindow", b"startStopProcess", b"supplyIdle"];

/// The state of the host for one plugin. `AEffect::user` points to it.
struct HostContext {
	time_info: TimeInfo,
	block_size: AtomicIsize,
	has_change: AtomicBool,
	/// The window of the open editor, or 0.
	editor_window: AtomicIsize,
}

pub(in crate::plugins) struct Vst2Instance {
	effect: *mut AEffect,
	name: String,
	parameters: Vec<PluginParameter>,
	is_resumed: AtomicBool,
	buffers: UnsafeCell<ChannelBuffers>,
	host: Box<HostContext>,
	_binary: PluginBinary,
}

// SAFETY: VST2 plugins take their dispatcher calls on the UI thread and their
// processing calls on the audio thread, as every VST2 host makes them. The buffers are
// used only inside `activate` and `process`, which `SharedInstance` keeps apart.
unsafe impl Send for Vst2Instance {}
// SAFETY: As for `Send`.
unsafe impl Sync for Vst2Instance {}

impl Vst2Instance {
	pub fn load(path: &Path, state: Option<&PluginState>) -> Result<Self, PluginError> {
		let binary = PluginBinary::load(path)?;
		let entry_point = binary
			.symbol(b"VSTPluginMain\0")
			.or_else(|| binary.symbol(b"main\0"))
			.ok_or(PluginError::NotPlugin)?;
		// SAFETY: Both exports of a VST2 plugin have the signature of `EntryPoint`.
		let entry_point: EntryPoint = unsafe { std::mem::transmute(entry_point) };
		// SAFETY: The plugin creates its effect and may call the host meanwhile.
		let effect = unsafe { entry_point(host_callback) };
		// SAFETY: A plugin returns null or its effect.
		if effect.is_null() || unsafe { (*effect).magic } != EFFECT_MAGIC {
			return Err(PluginError::NotPlugin);
		}
		let host = Box::new(HostContext {
			time_info: steady_time_info(),
			block_size: AtomicIsize::new(block_size_value(
				BLOCK_SIZE_BEFORE_ACTIVATION,
			)),
			has_change: AtomicBool::new(false),
			editor_window: AtomicIsize::new(0),
		});
		// SAFETY: The context outlives the effect, because the instance closes the
		// effect before its fields drop.
		unsafe { (*effect).user = ptr::from_ref(host.as_ref()).cast_mut().cast() };
		let mut instance = Self {
			effect,
			name: String::new(),
			parameters: Vec::new(),
			is_resumed: AtomicBool::new(false),
			buffers: UnsafeCell::new(ChannelBuffers::empty()),
			host,
			_binary: binary,
		};
		instance.dispatch(effect_opcodes::OPEN, 0, 0, ptr::null_mut(), 0.0);
		if instance.has_flag(effect_flags::IS_SYNTH)
			|| instance.effect().input_count == 0
		{
			return Err(PluginError::Instrument);
		}
		instance.dispatch(
			effect_opcodes::SET_SAMPLE_RATE,
			0,
			0,
			ptr::null_mut(),
			SAMPLE_RATE_HERTZ as f32,
		);
		instance.dispatch(
			effect_opcodes::SET_BLOCK_SIZE,
			0,
			block_size_value(BLOCK_SIZE_BEFORE_ACTIVATION),
			ptr::null_mut(),
			0.0,
		);
		instance.dispatch(
			effect_opcodes::SET_PROCESS_PRECISION,
			0,
			PROCESS_PRECISION_32,
			ptr::null_mut(),
			0.0,
		);
		instance.name = instance.read_name(path);
		instance.parameters = instance.read_parameters();
		if let Some(state) = state {
			instance.restore_state(state);
		}
		instance.host.has_change.store(false, Relaxed);
		Ok(instance)
	}

	fn effect(&self) -> &AEffect {
		// SAFETY: The effect stays valid until `CLOSE` in `drop`.
		unsafe { &*self.effect }
	}

	fn has_flag(&self, flag: i32) -> bool {
		self.effect().flags & flag != 0
	}

	/// `None` when the editor gives no rectangle.
	fn editor_size(&self) -> Option<EditorSize> {
		let mut rectangle: *const EditorRectangle = ptr::null();
		self.dispatch(
			effect_opcodes::EDITOR_GET_RECTANGLE,
			0,
			0,
			ptr::from_mut(&mut rectangle).cast(),
			0.0,
		);
		// SAFETY: The plugin returns null or a rectangle that it keeps.
		let rectangle = unsafe { rectangle.as_ref() }.copied()?;
		Some(EditorSize {
			width: i32::from(rectangle.right) - i32::from(rectangle.left),
			height: i32::from(rectangle.bottom) - i32::from(rectangle.top),
		})
	}

	fn dispatch(
		&self,
		opcode: i32,
		index: i32,
		value: isize,
		pointer: *mut c_void,
		option: f32,
	) -> isize {
		match self.effect().dispatcher {
			// SAFETY: Every opcode of this file passes the pointer that the opcode
			// expects.
			Some(dispatcher) => unsafe {
				dispatcher(self.effect, opcode, index, value, pointer, option)
			},
			None => 0,
		}
	}

	fn dispatch_for_string(&self, opcode: i32, index: i32) -> String {
		let mut text = [0_u8; STRING_CAPACITY];
		self.dispatch(opcode, index, 0, text.as_mut_ptr().cast(), 0.0);
		let length = text.iter().position(|byte| *byte == 0).unwrap_or(text.len());
		String::from_utf8_lossy(&text[..length]).trim().to_owned()
	}

	fn read_name(&self, path: &Path) -> String {
		[effect_opcodes::GET_EFFECT_NAME, effect_opcodes::GET_PRODUCT_STRING]
			.into_iter()
			.map(|opcode| self.dispatch_for_string(opcode, 0))
			.find(|name| !name.is_empty())
			.unwrap_or_else(|| file_stem(path))
	}

	fn read_parameters(&self) -> Vec<PluginParameter> {
		(0..self.effect().parameter_count)
			.map(|index| PluginParameter {
				name: self
					.dispatch_for_string(effect_opcodes::GET_PARAMETER_NAME, index),
				default: self.parameter_at(index),
				step_count: 0,
			})
			.collect()
	}

	fn parameter_at(&self, index: i32) -> f32 {
		match self.effect().get_parameter {
			// SAFETY: The index is below the parameter count.
			Some(get_parameter) => unsafe { get_parameter(self.effect, index) },
			None => 0.0,
		}
	}

	fn restore_state(&self, state: &PluginState) {
		match state {
			PluginState::Vst2Chunk(chunk)
				if self.has_flag(effect_flags::PROGRAM_CHUNKS) =>
			{
				// The plugin copies the chunk before it returns.
				self.dispatch(
					effect_opcodes::SET_CHUNK,
					0,
					isize::try_from(chunk.len()).unwrap_or(0),
					chunk.as_ptr().cast_mut().cast(),
					0.0,
				);
			},
			PluginState::Vst2Parameters { program_index, values } => {
				self.dispatch(
					effect_opcodes::SET_PROGRAM,
					0,
					isize::try_from(*program_index).unwrap_or(0),
					ptr::null_mut(),
					0.0,
				);
				for (index, value) in values.iter().enumerate() {
					self.set_parameter_value(index, *value);
				}
			},
			_ => {},
		}
	}

	fn read_chunk(&self) -> Option<Vec<u8>> {
		if !self.has_flag(effect_flags::PROGRAM_CHUNKS) {
			return None;
		}
		let mut chunk: *mut u8 = ptr::null_mut();
		let length = self.dispatch(
			effect_opcodes::GET_CHUNK,
			0,
			0,
			ptr::from_mut(&mut chunk).cast(),
			0.0,
		);
		let length = usize::try_from(length).ok().filter(|length| *length > 0)?;
		if chunk.is_null() {
			return None;
		}
		// SAFETY: The plugin keeps the chunk of `length` bytes until the next call.
		Some(unsafe { std::slice::from_raw_parts(chunk, length) }.to_vec())
	}

	fn suspend(&self) {
		if self.is_resumed.swap(false, Relaxed) {
			self.dispatch(effect_opcodes::STOP_PROCESS, 0, 0, ptr::null_mut(), 0.0);
			self.dispatch(effect_opcodes::MAINS_CHANGED, 0, 0, ptr::null_mut(), 0.0);
		}
	}
}

impl PluginInstance for Vst2Instance {
	fn name(&self) -> &str {
		&self.name
	}

	fn parameters(&self) -> &[PluginParameter] {
		&self.parameters
	}

	fn parameter_value(&self, index: usize) -> f32 {
		i32::try_from(index).map_or(0.0, |index| self.parameter_at(index))
	}

	fn set_parameter_value(&self, index: usize, value: f32) {
		let Ok(index) = i32::try_from(index) else {
			return;
		};
		if index < self.effect().parameter_count
			&& let Some(set_parameter) = self.effect().set_parameter
		{
			// SAFETY: The index is below the parameter count.
			unsafe { set_parameter(self.effect, index, value) };
		}
	}

	fn parameter_text(&self, index: usize) -> String {
		let Ok(index) = i32::try_from(index) else {
			return String::new();
		};
		let display =
			self.dispatch_for_string(effect_opcodes::GET_PARAMETER_DISPLAY, index);
		let label =
			self.dispatch_for_string(effect_opcodes::GET_PARAMETER_LABEL, index);
		if label.is_empty() { display } else { format!("{display} {label}") }
	}

	fn save_state(&self) -> PluginState {
		self.read_chunk().map_or_else(
			|| PluginState::Vst2Parameters {
				program_index: i32::try_from(self.dispatch(
					effect_opcodes::GET_PROGRAM,
					0,
					0,
					ptr::null_mut(),
					0.0,
				))
				.unwrap_or(0),
				values: (0..self.effect().parameter_count)
					.map(|index| self.parameter_at(index))
					.collect(),
			},
			PluginState::Vst2Chunk,
		)
	}

	fn has_editor(&self) -> bool {
		self.has_flag(effect_flags::HAS_EDITOR)
	}

	fn can_resize_editor(&self) -> bool {
		false
	}

	// VST2 has no scale for the host to pass. An editor that supports high DPI reads
	// the scale of its window itself.
	fn attach_editor(
		&self,
		window: HWND,
		_scale: f32,
	) -> Result<EditorSize, PluginError> {
		if !self.has_editor() {
			return Err(PluginError::NoEditor);
		}
		self.host.editor_window.store(window.0 as isize, Relaxed);
		// Plugins differ in what this returns, so only the rectangle tells success.
		self.dispatch(effect_opcodes::EDITOR_OPEN, 0, 0, window.0, 0.0);
		self.editor_size().ok_or_else(|| {
			self.detach_editor();
			PluginError::NoEditor
		})
	}

	fn rescale_editor(&self, _scale: f32) -> Option<EditorSize> {
		self.editor_size()
	}

	fn idle_editor(&self) {
		self.dispatch(effect_opcodes::EDITOR_IDLE, 0, 0, ptr::null_mut(), 0.0);
	}

	fn resize_editor(&self, _size: EditorSize) {}

	fn detach_editor(&self) {
		self.dispatch(effect_opcodes::EDITOR_CLOSE, 0, 0, ptr::null_mut(), 0.0);
		self.host.editor_window.store(0, Relaxed);
	}

	fn take_change(&self) -> bool {
		self.host.has_change.swap(false, Relaxed)
	}

	fn latency_samples(&self) -> usize {
		usize::try_from(self.effect().initial_delay).unwrap_or(0)
	}

	unsafe fn activate(&self, block_size: usize) -> bool {
		self.suspend();
		let block_size_value = block_size_value(block_size);
		self.host.block_size.store(block_size_value, Relaxed);
		self.dispatch(
			effect_opcodes::SET_BLOCK_SIZE,
			0,
			block_size_value,
			ptr::null_mut(),
			0.0,
		);
		let effect = self.effect();
		let buffers = ChannelBuffers::new(
			usize::try_from(effect.input_count).unwrap_or(0),
			usize::try_from(effect.output_count).unwrap_or(0),
			block_size,
		);
		// SAFETY: The caller keeps `process` out, so nothing else uses the buffers.
		unsafe { *self.buffers.get() = buffers };
		self.dispatch(effect_opcodes::MAINS_CHANGED, 0, 1, ptr::null_mut(), 0.0);
		self.dispatch(effect_opcodes::START_PROCESS, 0, 0, ptr::null_mut(), 0.0);
		self.is_resumed.store(true, Relaxed);
		effect.process_replacing.is_some() || effect.process.is_some()
	}

	unsafe fn process(&self, block: &mut [f32]) {
		// SAFETY: The caller keeps every other use of the buffers out.
		let buffers = unsafe { &mut *self.buffers.get() };
		buffers.spread(block);
		let effect = self.effect();
		// The outputs start at zero, so the old procedure that adds to them gives the
		// same result.
		let procedure = if effect.flags & effect_flags::CAN_REPLACING != 0 {
			effect.process_replacing.or(effect.process)
		} else {
			effect.process.or(effect.process_replacing)
		};
		if let (Some(procedure), Ok(sample_count)) =
			(procedure, i32::try_from(block.len()))
		{
			// SAFETY: Each pointer array holds the channel count of the plugin, and each
			// channel holds the block size that `activate` gave the plugin.
			unsafe {
				procedure(
					self.effect,
					buffers.input_pointers(),
					buffers.output_pointers(),
					sample_count,
				);
			}
		}
		buffers.mix_into(block);
	}
}

impl Drop for Vst2Instance {
	fn drop(&mut self) {
		self.suspend();
		self.dispatch(effect_opcodes::CLOSE, 0, 0, ptr::null_mut(), 0.0);
	}
}

fn steady_time_info() -> TimeInfo {
	TimeInfo {
		sample_rate: f64::from(SAMPLE_RATE_HERTZ),
		tempo: STEADY_TEMPO_BEATS_PER_MINUTE,
		time_signature_numerator: BEATS_PER_BAR,
		time_signature_denominator: BEATS_PER_BAR,
		flags: TIME_INFO_TEMPO_VALID | TIME_INFO_TIME_SIGNATURE_VALID,
		..TimeInfo::default()
	}
}

fn block_size_value(block_size: usize) -> isize {
	isize::try_from(block_size).unwrap_or(isize::MAX)
}

fn file_stem(path: &Path) -> String {
	path.file_stem().map_or_default(|stem| stem.to_string_lossy().into_owned())
}

/// Answers the plugin. It can run on the audio thread, so it never allocates or
/// blocks, and `effect` is null while the plugin creates itself.
extern "C" fn host_callback(
	effect: *mut AEffect,
	opcode: i32,
	index: i32,
	value: isize,
	pointer: *mut c_void,
	_option: f32,
) -> isize {
	// SAFETY: A plugin passes null or its own effect, whose `user` is null or the
	// context of `Vst2Instance::load`.
	let context = unsafe {
		effect.as_ref().and_then(|effect| effect.user.cast::<HostContext>().as_ref())
	};
	match opcode {
		host_opcodes::VERSION => HOST_VST_VERSION,
		host_opcodes::GET_SAMPLE_RATE => {
			isize::try_from(SAMPLE_RATE_HERTZ).unwrap_or(isize::MAX)
		},
		host_opcodes::GET_BLOCK_SIZE => context
			.map_or(block_size_value(BLOCK_SIZE_BEFORE_ACTIVATION), |context| {
				context.block_size.load(Relaxed)
			}),
		host_opcodes::GET_TIME => {
			context.map_or(0, |context| ptr::from_ref(&context.time_info) as isize)
		},
		host_opcodes::AUTOMATE
		| host_opcodes::BEGIN_EDIT
		| host_opcodes::END_EDIT
		| host_opcodes::UPDATE_DISPLAY => {
			if let Some(context) = context {
				context.has_change.store(true, Relaxed);
			}
			1
		},
		host_opcodes::SIZE_WINDOW => {
			let window =
				context.map_or(0, |context| context.editor_window.load(Relaxed));
			let size =
				EditorSize { width: index, height: i32::try_from(value).unwrap_or(0) };
			isize::from(window != 0 && resize_editor_window(window, size))
		},
		host_opcodes::CAN_DO if !pointer.is_null() => {
			// SAFETY: The plugin passes a null-terminated capability name.
			let capability = unsafe { CStr::from_ptr(pointer.cast()) }.to_bytes();
			isize::from(HOST_CAPABILITIES.contains(&capability))
		},
		host_opcodes::GET_VENDOR_STRING => {
			write_host_string(pointer, metadata::AUTHOR.display_name)
		},
		host_opcodes::GET_PRODUCT_STRING => {
			write_host_string(pointer, metadata::DISPLAY_NAME)
		},
		host_opcodes::GET_VENDOR_VERSION => 1,
		host_opcodes::GET_AUTOMATION_STATE => AUTOMATION_OFF,
		host_opcodes::GET_LANGUAGE => LANGUAGE_ENGLISH,
		// The app hosts no shell plugins, has no transport, and keeps each latency
		// that a plugin reports when the chain prepares it.
		_ => 0,
	}
}

fn write_host_string(pointer: *mut c_void, text: &str) -> isize {
	if pointer.is_null() {
		return 0;
	}
	let bytes = text.as_bytes();
	let length = bytes.len().min(HOST_STRING_CAPACITY - 1);
	// SAFETY: The plugin passes a buffer of at least `HOST_STRING_CAPACITY` bytes.
	unsafe {
		ptr::copy_nonoverlapping(bytes.as_ptr(), pointer.cast::<u8>(), length);
		pointer.cast::<u8>().add(length).write(0);
	}
	1
}
