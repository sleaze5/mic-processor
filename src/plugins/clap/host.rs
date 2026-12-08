use std::cell::Cell;
use std::ffi::{CStr, CString, c_char, c_void};
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::Relaxed};
use std::sync::{Mutex, PoisonError};

use clap_sys::events::{
	CLAP_CORE_EVENT_SPACE_ID, CLAP_EVENT_PARAM_GESTURE_END, CLAP_EVENT_PARAM_VALUE,
	clap_event_header, clap_event_param_value, clap_input_events, clap_output_events,
};
use clap_sys::ext::gui::{CLAP_EXT_GUI, clap_host_gui};
use clap_sys::ext::latency::{CLAP_EXT_LATENCY, clap_host_latency};
use clap_sys::ext::log::{CLAP_EXT_LOG, clap_host_log, clap_log_severity};
use clap_sys::ext::params::{
	CLAP_EXT_PARAMS, clap_host_params, clap_param_clear_flags, clap_param_rescan_flags,
};
use clap_sys::ext::state::{CLAP_EXT_STATE, clap_host_state};
use clap_sys::ext::thread_check::{CLAP_EXT_THREAD_CHECK, clap_host_thread_check};
use clap_sys::host::clap_host;
use clap_sys::id::clap_id;
use clap_sys::stream::{clap_istream, clap_ostream};
use clap_sys::version::CLAP_VERSION;
use rtrb::Producer;
use windows::Win32::System::Threading::GetCurrentThreadId;

use super::super::EditorSize;
use super::super::editor_window::resize_editor_window;
use crate::metadata;

thread_local! {
	static IS_IN_AUDIO_ROLE: Cell<bool> = const { Cell::new(false) };
}

/// Runs `call` in the role of the audio thread, which CLAP gives the processing calls.
/// The UI thread takes the role only while `SharedInstance` keeps the audio thread out.
pub(super) fn in_audio_role<T>(call: impl FnOnce() -> T) -> T {
	let was_in_audio_role = IS_IN_AUDIO_ROLE.replace(true);
	let result = call();
	IS_IN_AUDIO_ROLE.set(was_in_audio_role);
	result
}

#[derive(Clone, Copy)]
pub(super) struct ParameterChange {
	pub id: clap_id,
	/// The cookie of the parameter as an address, so that the change can cross threads.
	pub cookie: usize,
	pub value: f64,
}

/// The host that one plugin sees. `clap_host::host_data` points to it, so it stays in
/// its box for the life of the plugin.
pub(super) struct HostContext {
	host: clap_host,
	_strings: [CString; 4],
	main_thread_id: u32,
	changes: Mutex<Producer<ParameterChange>>,
	has_change: AtomicBool,
	wants_callback: AtomicBool,
	wants_restart: AtomicBool,
	/// The window of the open editor, or 0.
	editor_window: AtomicIsize,
}

impl HostContext {
	pub fn new(changes: Producer<ParameterChange>) -> Box<Self> {
		let strings = [
			metadata::DISPLAY_NAME.to_owned(),
			metadata::AUTHOR.display_name.to_owned(),
			metadata::GITHUB.repository_url(),
			metadata::VERSION.to_owned(),
		]
		.map(|text| CString::new(text).unwrap_or_default());
		let mut context = Box::new(Self {
			host: clap_host {
				clap_version: CLAP_VERSION,
				host_data: ptr::null_mut(),
				name: strings[0].as_ptr(),
				vendor: strings[1].as_ptr(),
				url: strings[2].as_ptr(),
				version: strings[3].as_ptr(),
				get_extension: Some(get_extension),
				request_restart: Some(request_restart),
				request_process: Some(request_process),
				request_callback: Some(request_callback),
			},
			_strings: strings,
			// SAFETY: The call only reads the ID of the current thread.
			main_thread_id: unsafe { GetCurrentThreadId() },
			changes: Mutex::new(changes),
			has_change: AtomicBool::new(false),
			wants_callback: AtomicBool::new(false),
			wants_restart: AtomicBool::new(false),
			editor_window: AtomicIsize::new(0),
		});
		context.host.host_data = ptr::from_mut(context.as_mut()).cast();
		context
	}

	pub fn host(&self) -> *const clap_host {
		&raw const self.host
	}

	pub fn pass_to_processor(&self, change: ParameterChange) {
		let mut changes = self.changes.lock().unwrap_or_else(PoisonError::into_inner);
		// A full queue drops the change. The next edit of the parameter passes it again.
		let _ = changes.push(change);
		self.has_change.store(true, Relaxed);
	}

	pub fn mark_change(&self) {
		self.has_change.store(true, Relaxed);
	}

	pub fn take_change(&self) -> bool {
		self.has_change.swap(false, Relaxed)
	}

	pub fn take_callback_request(&self) -> bool {
		self.wants_callback.swap(false, Relaxed)
	}

	pub fn take_restart_request(&self) -> bool {
		self.wants_restart.swap(false, Relaxed)
	}

	pub fn set_editor_window(&self, window: isize) {
		self.editor_window.store(window, Relaxed);
	}

	/// The list into which the plugin writes its changes. It only marks a change, so it
	/// is safe on the audio thread.
	pub fn output_events(&self) -> clap_output_events {
		clap_output_events {
			ctx: ptr::from_ref(self).cast_mut().cast(),
			try_push: Some(push_output_event),
		}
	}
}

/// # Safety
///
/// `host` is the host of a `HostContext`.
unsafe fn context<'a>(host: *const clap_host) -> Option<&'a HostContext> {
	// SAFETY: The caller passes the host, whose data is its context.
	unsafe { host.as_ref()?.host_data.cast::<HostContext>().as_ref() }
}

static HOST_GUI: clap_host_gui = clap_host_gui {
	resize_hints_changed: Some(ignore_host),
	request_resize: Some(request_resize),
	request_show: Some(refuse_host),
	request_hide: Some(refuse_host),
	closed: Some(ignore_closed),
};

static HOST_LATENCY: clap_host_latency =
	clap_host_latency { changed: Some(ignore_host) };

static HOST_LOG: clap_host_log = clap_host_log { log: Some(ignore_log) };

static HOST_PARAMS: clap_host_params = clap_host_params {
	rescan: Some(rescan_parameters),
	clear: Some(ignore_clear),
	request_flush: Some(ignore_host),
};

static HOST_STATE: clap_host_state = clap_host_state { mark_dirty: Some(mark_dirty) };

static HOST_THREAD_CHECK: clap_host_thread_check = clap_host_thread_check {
	is_main_thread: Some(is_main_thread),
	is_audio_thread: Some(is_audio_thread),
};

unsafe extern "C" fn get_extension(
	_host: *const clap_host,
	id: *const c_char,
) -> *const c_void {
	if id.is_null() {
		return ptr::null();
	}
	// SAFETY: The plugin passes a null-terminated ID.
	let id = unsafe { CStr::from_ptr(id) };
	let extensions: [(&CStr, *const c_void); 6] = [
		(CLAP_EXT_GUI, ptr::from_ref(&HOST_GUI).cast()),
		(CLAP_EXT_LATENCY, ptr::from_ref(&HOST_LATENCY).cast()),
		(CLAP_EXT_LOG, ptr::from_ref(&HOST_LOG).cast()),
		(CLAP_EXT_PARAMS, ptr::from_ref(&HOST_PARAMS).cast()),
		(CLAP_EXT_STATE, ptr::from_ref(&HOST_STATE).cast()),
		(CLAP_EXT_THREAD_CHECK, ptr::from_ref(&HOST_THREAD_CHECK).cast()),
	];
	extensions
		.into_iter()
		.find(|(extension_id, _)| *extension_id == id)
		.map_or(ptr::null(), |(_, extension)| extension)
}

/// The chain prepares the plugin again on the UI thread, which deactivates and
/// activates it, and takes its new latency.
unsafe extern "C" fn request_restart(host: *const clap_host) {
	// SAFETY: The plugin passes its host.
	if let Some(context) = unsafe { context(host) } {
		context.wants_restart.store(true, Relaxed);
	}
}

// The chain processes every block, so a request to process needs nothing.
unsafe extern "C" fn request_process(_host: *const clap_host) {}

/// The UI thread calls `on_main_thread` at its next poll.
unsafe extern "C" fn request_callback(host: *const clap_host) {
	// SAFETY: The plugin passes its host.
	if let Some(context) = unsafe { context(host) } {
		context.wants_callback.store(true, Relaxed);
	}
}

unsafe extern "C" fn request_resize(
	host: *const clap_host,
	width: u32,
	height: u32,
) -> bool {
	// SAFETY: The plugin passes its host.
	let Some(context) = (unsafe { context(host) }) else {
		return false;
	};
	let window = context.editor_window.load(Relaxed);
	let (Ok(width), Ok(height)) = (i32::try_from(width), i32::try_from(height)) else {
		return false;
	};
	window != 0 && resize_editor_window(window, EditorSize { width, height })
}

unsafe extern "C" fn rescan_parameters(
	host: *const clap_host,
	_flags: clap_param_rescan_flags,
) {
	// SAFETY: The plugin passes its host.
	if let Some(context) = unsafe { context(host) } {
		context.mark_change();
	}
}

unsafe extern "C" fn mark_dirty(host: *const clap_host) {
	// SAFETY: The plugin passes its host.
	if let Some(context) = unsafe { context(host) } {
		context.mark_change();
	}
}

/// The thread that loaded the plugin is the UI thread, and the UI thread is the main
/// thread of CLAP, except while it takes the role of the audio thread.
unsafe extern "C" fn is_main_thread(host: *const clap_host) -> bool {
	// SAFETY: The plugin passes its host.
	let Some(context) = (unsafe { context(host) }) else {
		return false;
	};
	// SAFETY: The call only reads the ID of the current thread.
	let thread_id = unsafe { GetCurrentThreadId() };
	!IS_IN_AUDIO_ROLE.get() && thread_id == context.main_thread_id
}

unsafe extern "C" fn is_audio_thread(_host: *const clap_host) -> bool {
	IS_IN_AUDIO_ROLE.get()
}

// Audio threads must not log, so the messages of plugins stay out of the log.
unsafe extern "C" fn ignore_log(
	_host: *const clap_host,
	_severity: clap_log_severity,
	_message: *const c_char,
) {
}

unsafe extern "C" fn ignore_host(_host: *const clap_host) {}

unsafe extern "C" fn refuse_host(_host: *const clap_host) -> bool {
	false
}

// Only a floating editor closes itself, and the app embeds every editor.
unsafe extern "C" fn ignore_closed(_host: *const clap_host, _was_destroyed: bool) {}

unsafe extern "C" fn ignore_clear(
	_host: *const clap_host,
	_id: clap_id,
	_flags: clap_param_clear_flags,
) {
}

unsafe extern "C" fn push_output_event(
	list: *const clap_output_events,
	event: *const clap_event_header,
) -> bool {
	// SAFETY: The list is one of `HostContext::output_events`, and the plugin passes
	// a valid event.
	let (context, event) =
		unsafe { (((*list).ctx.cast::<HostContext>()).as_ref(), event.as_ref()) };
	if let (Some(context), Some(event)) = (context, event)
		&& event.space_id == CLAP_CORE_EVENT_SPACE_ID
		&& matches!(event.type_, CLAP_EVENT_PARAM_VALUE | CLAP_EVENT_PARAM_GESTURE_END)
	{
		context.mark_change();
	}
	true
}

/// Parameter changes for one call, in storage that the plugin reads through
/// [`InputEvents::list`]. Pushing never allocates past the capacity.
pub(super) struct InputEvents {
	events: Vec<clap_event_param_value>,
}

impl InputEvents {
	pub fn with_capacity(capacity: usize) -> Self {
		Self { events: Vec::with_capacity(capacity) }
	}

	/// Returns false when the list is full.
	pub fn push(&mut self, change: ParameterChange) -> bool {
		if self.events.len() == self.events.capacity() {
			return false;
		}
		self.events.push(clap_event_param_value {
			header: clap_event_header {
				size: u32::try_from(size_of::<clap_event_param_value>()).unwrap_or(0),
				time: 0,
				space_id: CLAP_CORE_EVENT_SPACE_ID,
				type_: CLAP_EVENT_PARAM_VALUE,
				flags: 0,
			},
			param_id: change.id,
			cookie: change.cookie as *mut c_void,
			note_id: -1,
			port_index: -1,
			channel: -1,
			key: -1,
			value: change.value,
		});
		true
	}

	pub fn clear(&mut self) {
		self.events.clear();
	}

	/// The list stays valid while `self` neither moves nor changes.
	pub fn list(&mut self) -> clap_input_events {
		clap_input_events {
			ctx: ptr::from_mut(self).cast(),
			size: Some(input_event_count),
			get: Some(input_event),
		}
	}
}

unsafe extern "C" fn input_event_count(list: *const clap_input_events) -> u32 {
	// SAFETY: The list is one of `InputEvents::list`.
	let events = unsafe { &*(*list).ctx.cast::<InputEvents>() };
	u32::try_from(events.events.len()).unwrap_or(0)
}

unsafe extern "C" fn input_event(
	list: *const clap_input_events,
	index: u32,
) -> *const clap_event_header {
	// SAFETY: The list is one of `InputEvents::list`.
	let events = unsafe { &*(*list).ctx.cast::<InputEvents>() };
	usize::try_from(index)
		.ok()
		.and_then(|index| events.events.get(index))
		.map_or(ptr::null(), |event| &raw const event.header)
}

/// A stream that appends what the plugin writes to `bytes`.
pub(super) fn write_stream(bytes: &mut Vec<u8>) -> clap_ostream {
	clap_ostream { ctx: ptr::from_mut(bytes).cast(), write: Some(write_bytes) }
}

unsafe extern "C" fn write_bytes(
	stream: *const clap_ostream,
	buffer: *const c_void,
	size: u64,
) -> i64 {
	let (Ok(length), Ok(written)) = (usize::try_from(size), i64::try_from(size)) else {
		return -1;
	};
	if buffer.is_null() {
		return -1;
	}
	// SAFETY: The stream is one of `write_stream`, and the plugin passes `size` bytes.
	unsafe {
		let bytes = &mut *(*stream).ctx.cast::<Vec<u8>>();
		bytes.extend_from_slice(std::slice::from_raw_parts(buffer.cast(), length));
	}
	written
}

/// The bytes that a [`read_stream`] gives the plugin, and how far it read.
pub(super) struct ReadPosition<'a> {
	bytes: &'a [u8],
	position: usize,
}

impl<'a> ReadPosition<'a> {
	pub fn new(bytes: &'a [u8]) -> Self {
		Self { bytes, position: 0 }
	}
}

/// A stream that gives the plugin the bytes of `position`.
pub(super) fn read_stream(position: &mut ReadPosition<'_>) -> clap_istream {
	clap_istream { ctx: ptr::from_mut(position).cast(), read: Some(read_bytes) }
}

unsafe extern "C" fn read_bytes(
	stream: *const clap_istream,
	buffer: *mut c_void,
	size: u64,
) -> i64 {
	if buffer.is_null() {
		return -1;
	}
	// SAFETY: The stream is one of `read_stream`.
	let position = unsafe { &mut *(*stream).ctx.cast::<ReadPosition<'_>>() };
	let remaining = &position.bytes[position.position..];
	let length =
		usize::try_from(size).map_or(remaining.len(), |size| size.min(remaining.len()));
	// SAFETY: The plugin passes room for `size` bytes, and `length` is at most `size`.
	unsafe { ptr::copy_nonoverlapping(remaining.as_ptr(), buffer.cast(), length) };
	position.position += length;
	i64::try_from(length).unwrap_or(-1)
}
