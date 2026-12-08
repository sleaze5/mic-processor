use std::ffi::c_void;

/// `VstP` in ASCII, the first field of every plugin.
pub const EFFECT_MAGIC: i32 = i32::from_be_bytes(*b"VstP");
/// VST 2.4.
pub const HOST_VST_VERSION: isize = 2400;

pub type HostCallback = extern "C" fn(
	effect: *mut AEffect,
	opcode: i32,
	index: i32,
	value: isize,
	pointer: *mut c_void,
	option: f32,
) -> isize;

pub type EntryPoint = unsafe extern "C" fn(host: HostCallback) -> *mut AEffect;

type DispatcherProcedure = unsafe extern "C" fn(
	effect: *mut AEffect,
	opcode: i32,
	index: i32,
	value: isize,
	pointer: *mut c_void,
	option: f32,
) -> isize;
type ProcessProcedure = unsafe extern "C" fn(
	effect: *mut AEffect,
	inputs: *mut *mut f32,
	outputs: *mut *mut f32,
	sample_frames: i32,
);
type SetParameterProcedure =
	unsafe extern "C" fn(effect: *mut AEffect, index: i32, value: f32);
type GetParameterProcedure =
	unsafe extern "C" fn(effect: *mut AEffect, index: i32) -> f32;

// Steinberg no longer licenses the VST2 SDK, so this file defines the binary interface
// of VST 2.4 from the layout that every VST2 plugin expects.
/// The plugin owns this structure.
#[repr(C)]
pub struct AEffect {
	pub magic: i32,
	pub dispatcher: Option<DispatcherProcedure>,
	/// Adds to the outputs. Plugins before VST 2.4 may have only this.
	pub process: Option<ProcessProcedure>,
	pub set_parameter: Option<SetParameterProcedure>,
	pub get_parameter: Option<GetParameterProcedure>,
	pub program_count: i32,
	pub parameter_count: i32,
	pub input_count: i32,
	pub output_count: i32,
	pub flags: i32,
	pub reserved_for_host_1: isize,
	pub reserved_for_host_2: isize,
	pub initial_delay: i32,
	pub real_qualities: i32,
	pub off_qualities: i32,
	pub io_ratio: f32,
	pub object: *mut c_void,
	/// The host may keep its own pointer here.
	pub user: *mut c_void,
	pub unique_id: i32,
	pub version: i32,
	pub process_replacing: Option<ProcessProcedure>,
	pub process_double_replacing: Option<unsafe extern "C" fn()>,
	pub future: [u8; 56],
}

/// The size of the editor in pixels.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct EditorRectangle {
	pub top: i16,
	pub left: i16,
	pub bottom: i16,
	pub right: i16,
}

/// The time info that `GET_TIME` returns. The app has no transport, so it only
/// gives the sample rate and a steady tempo.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct TimeInfo {
	pub sample_position: f64,
	pub sample_rate: f64,
	pub nanoseconds: f64,
	pub quarter_note_position: f64,
	pub tempo: f64,
	pub bar_start_position: f64,
	pub cycle_start_position: f64,
	pub cycle_end_position: f64,
	pub time_signature_numerator: i32,
	pub time_signature_denominator: i32,
	pub smpte_offset: i32,
	pub smpte_frame_rate: i32,
	pub samples_to_next_clock: i32,
	pub flags: i32,
}

pub const TIME_INFO_TEMPO_VALID: i32 = 1 << 10;
pub const TIME_INFO_TIME_SIGNATURE_VALID: i32 = 1 << 13;

pub mod effect_flags {
	pub const HAS_EDITOR: i32 = 1 << 0;
	pub const CAN_REPLACING: i32 = 1 << 4;
	pub const PROGRAM_CHUNKS: i32 = 1 << 5;
	pub const IS_SYNTH: i32 = 1 << 8;
}

/// The opcodes that the host sends to the plugin.
pub mod effect_opcodes {
	pub const OPEN: i32 = 0;
	pub const CLOSE: i32 = 1;
	pub const SET_PROGRAM: i32 = 2;
	pub const GET_PROGRAM: i32 = 3;
	pub const GET_PARAMETER_LABEL: i32 = 6;
	pub const GET_PARAMETER_DISPLAY: i32 = 7;
	pub const GET_PARAMETER_NAME: i32 = 8;
	pub const SET_SAMPLE_RATE: i32 = 10;
	pub const SET_BLOCK_SIZE: i32 = 11;
	pub const MAINS_CHANGED: i32 = 12;
	pub const EDITOR_GET_RECTANGLE: i32 = 13;
	pub const EDITOR_OPEN: i32 = 14;
	pub const EDITOR_CLOSE: i32 = 15;
	pub const EDITOR_IDLE: i32 = 19;
	pub const GET_CHUNK: i32 = 23;
	pub const SET_CHUNK: i32 = 24;
	pub const GET_EFFECT_NAME: i32 = 45;
	pub const GET_PRODUCT_STRING: i32 = 48;
	pub const START_PROCESS: i32 = 71;
	pub const STOP_PROCESS: i32 = 72;
	pub const SET_PROCESS_PRECISION: i32 = 77;
}

/// The opcodes that the plugin sends to the host.
pub mod host_opcodes {
	pub const AUTOMATE: i32 = 0;
	pub const VERSION: i32 = 1;
	pub const GET_TIME: i32 = 7;
	pub const SIZE_WINDOW: i32 = 15;
	pub const GET_SAMPLE_RATE: i32 = 16;
	pub const GET_BLOCK_SIZE: i32 = 17;
	pub const GET_AUTOMATION_STATE: i32 = 24;
	pub const GET_VENDOR_STRING: i32 = 32;
	pub const GET_PRODUCT_STRING: i32 = 33;
	pub const GET_VENDOR_VERSION: i32 = 34;
	pub const CAN_DO: i32 = 37;
	pub const GET_LANGUAGE: i32 = 38;
	pub const UPDATE_DISPLAY: i32 = 42;
	pub const BEGIN_EDIT: i32 = 43;
	pub const END_EDIT: i32 = 44;
}

pub const PROCESS_PRECISION_32: isize = 0;
/// The automation state "off".
pub const AUTOMATION_OFF: isize = 1;
pub const LANGUAGE_ENGLISH: isize = 1;
/// Plugins write longer strings than the SDK limits allow, so every string buffer has
/// this size.
pub const STRING_CAPACITY: usize = 256;
