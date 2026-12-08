use std::cell::Cell;
use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_void};
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::Relaxed};
use std::sync::{Mutex, PoisonError};

use rtrb::Producer;
use vst3::Steinberg::IBStream_::IStreamSeekMode_::{kIBSeekCur, kIBSeekEnd, kIBSeekSet};
use vst3::Steinberg::Vst::{
	IAttributeList, IAttributeListTrait, IComponentHandler, IComponentHandlerTrait,
	IHostApplication, IHostApplicationTrait, IMessage, IMessageTrait, IParamValueQueue,
	IParamValueQueueTrait, IParameterChanges, IParameterChangesTrait, ParamID,
	ParamValue, String128, TChar,
};
use vst3::Steinberg::{
	IBStream, IBStreamTrait, IPlugFrame, IPlugFrameTrait, IPlugView, TUID, ViewRect,
	int32, int64, kInvalidArgument, kNoInterface, kResultFalse, kResultOk, tresult,
	uint32,
};
use vst3::{Class, ComWrapper, Interface};

use super::super::EditorSize;
use super::super::editor_window::resize_editor_window;
use crate::metadata;

/// A parameter value that the controller passes to the processor.
#[derive(Clone, Copy)]
pub(super) struct ParameterChange {
	pub id: ParamID,
	pub value: ParamValue,
}

pub(super) struct HostApplication;

impl Class for HostApplication {
	type Interfaces = (IHostApplication,);
}

impl IHostApplicationTrait for HostApplication {
	unsafe fn getName(&self, name: *mut String128) -> tresult {
		// SAFETY: The plugin passes a string of 128 characters.
		match unsafe { name.as_mut() } {
			Some(name) => {
				write_utf16(metadata::DISPLAY_NAME, name);
				kResultOk
			},
			None => kInvalidArgument,
		}
	}

	unsafe fn createInstance(
		&self,
		class_id: *mut TUID,
		_interface_id: *mut TUID,
		object: *mut *mut c_void,
	) -> tresult {
		if class_id.is_null() || object.is_null() {
			return kInvalidArgument;
		}
		// SAFETY: The plugin passes a class ID of 16 bytes.
		let class_id = unsafe { *class_id.cast::<[u8; 16]>() };
		let created = if class_id == IMessage::IID {
			ComWrapper::new(HostMessage::new())
				.to_com_ptr::<IMessage>()
				.map(|message| message.into_raw().cast())
		} else if class_id == IAttributeList::IID {
			ComWrapper::new(HostAttributeList::default())
				.to_com_ptr::<IAttributeList>()
				.map(|attributes| attributes.into_raw().cast())
		} else {
			None
		};
		// SAFETY: The plugin passes a place for the object.
		unsafe { object.write(created.unwrap_or(ptr::null_mut())) };
		if created.is_some() { kResultOk } else { kNoInterface }
	}
}

/// Takes the edits of the controller and its editor, and passes them to the processor.
pub(super) struct ComponentHandler {
	changes: Mutex<Producer<ParameterChange>>,
	has_change: AtomicBool,
}

impl ComponentHandler {
	pub fn new(changes: Producer<ParameterChange>) -> Self {
		Self { changes: Mutex::new(changes), has_change: AtomicBool::new(false) }
	}

	/// Runs only on the UI thread, so the lock never waits for the audio thread.
	pub fn pass_to_processor(&self, change: ParameterChange) {
		let mut changes = self.changes.lock().unwrap_or_else(PoisonError::into_inner);
		// A full queue drops the change. The controller keeps the value, and the next
		// edit of the parameter passes it again.
		let _ = changes.push(change);
		self.has_change.store(true, Relaxed);
	}

	pub fn take_change(&self) -> bool {
		self.has_change.swap(false, Relaxed)
	}

	pub fn mark_change(&self) {
		self.has_change.store(true, Relaxed);
	}
}

impl Class for ComponentHandler {
	type Interfaces = (IComponentHandler,);
}

impl IComponentHandlerTrait for ComponentHandler {
	unsafe fn beginEdit(&self, _id: ParamID) -> tresult {
		kResultOk
	}

	unsafe fn performEdit(&self, id: ParamID, value: ParamValue) -> tresult {
		self.pass_to_processor(ParameterChange { id, value });
		kResultOk
	}

	unsafe fn endEdit(&self, _id: ParamID) -> tresult {
		self.mark_change();
		kResultOk
	}

	unsafe fn restartComponent(&self, _flags: int32) -> tresult {
		self.mark_change();
		kResultOk
	}
}

/// Resizes the editor window when the editor asks for it.
#[derive(Default)]
pub(super) struct PlugFrame {
	window: AtomicIsize,
}

impl PlugFrame {
	pub fn set_window(&self, window: isize) {
		self.window.store(window, Relaxed);
	}
}

impl Class for PlugFrame {
	type Interfaces = (IPlugFrame,);
}

impl IPlugFrameTrait for PlugFrame {
	unsafe fn resizeView(
		&self,
		_view: *mut IPlugView,
		new_size: *mut ViewRect,
	) -> tresult {
		// SAFETY: The editor passes its new size.
		let Some(new_size) = (unsafe { new_size.as_ref() }) else {
			return kInvalidArgument;
		};
		let window = self.window.load(Relaxed);
		let size = EditorSize {
			width: new_size.right - new_size.left,
			height: new_size.bottom - new_size.top,
		};
		// The window passes its new client size to the editor with `onSize`.
		if window != 0 && resize_editor_window(window, size) {
			kResultOk
		} else {
			kResultFalse
		}
	}
}

/// A stream in memory for the states of the processor and the controller.
pub(super) struct MemoryStream {
	contents: Mutex<StreamContents>,
}

struct StreamContents {
	bytes: Vec<u8>,
	position: usize,
}

impl MemoryStream {
	pub fn new(bytes: Vec<u8>) -> Self {
		Self { contents: Mutex::new(StreamContents { bytes, position: 0 }) }
	}

	pub fn bytes(&self) -> Vec<u8> {
		self.lock().bytes.clone()
	}

	fn lock(&self) -> std::sync::MutexGuard<'_, StreamContents> {
		self.contents.lock().unwrap_or_else(PoisonError::into_inner)
	}
}

impl Class for MemoryStream {
	type Interfaces = (IBStream,);
}

impl IBStreamTrait for MemoryStream {
	unsafe fn read(
		&self,
		buffer: *mut c_void,
		byte_count: int32,
		read_count: *mut int32,
	) -> tresult {
		let mut contents = self.lock();
		let available = contents.bytes.len().saturating_sub(contents.position);
		let count = usize::try_from(byte_count).unwrap_or(0).min(available);
		if count > 0 && buffer.is_null() {
			return kInvalidArgument;
		}
		if count > 0 {
			// SAFETY: The plugin passes a buffer of `byte_count` bytes.
			unsafe {
				ptr::copy_nonoverlapping(
					contents.bytes.as_ptr().add(contents.position),
					buffer.cast::<u8>(),
					count,
				);
			}
		}
		contents.position += count;
		write_count(read_count, count);
		kResultOk
	}

	unsafe fn write(
		&self,
		buffer: *mut c_void,
		byte_count: int32,
		written_count: *mut int32,
	) -> tresult {
		let count = usize::try_from(byte_count).unwrap_or(0);
		if count > 0 && buffer.is_null() {
			return kInvalidArgument;
		}
		let mut contents = self.lock();
		let end = contents.position + count;
		if contents.bytes.len() < end {
			contents.bytes.resize(end, 0);
		}
		if count > 0 {
			let position = contents.position;
			// SAFETY: The plugin passes `byte_count` bytes.
			let written =
				unsafe { std::slice::from_raw_parts(buffer.cast::<u8>(), count) };
			contents.bytes[position..end].copy_from_slice(written);
		}
		contents.position = end;
		write_count(written_count, count);
		kResultOk
	}

	unsafe fn seek(&self, position: int64, mode: int32, result: *mut int64) -> tresult {
		let mut contents = self.lock();
		let origin = match mode {
			mode if mode == kIBSeekSet => 0,
			mode if mode == kIBSeekCur => contents.position,
			mode if mode == kIBSeekEnd => contents.bytes.len(),
			_ => return kInvalidArgument,
		};
		let Some(new_position) = i64::try_from(origin)
			.ok()
			.and_then(|origin| origin.checked_add(position))
			.and_then(|new_position| usize::try_from(new_position).ok())
		else {
			return kInvalidArgument;
		};
		contents.position = new_position;
		// SAFETY: The plugin passes null or a place for the position.
		if let Some(result) = unsafe { result.as_mut() } {
			*result = i64::try_from(new_position).unwrap_or(i64::MAX);
		}
		kResultOk
	}

	unsafe fn tell(&self, position: *mut int64) -> tresult {
		// SAFETY: The plugin passes null or a place for the position.
		match unsafe { position.as_mut() } {
			Some(position) => {
				*position = i64::try_from(self.lock().position).unwrap_or(i64::MAX);
				kResultOk
			},
			None => kInvalidArgument,
		}
	}
}

fn write_count(place: *mut int32, count: usize) {
	// SAFETY: The plugin passes null or a place for the count.
	if let Some(place) = unsafe { place.as_mut() } {
		*place = i32::try_from(count).unwrap_or(i32::MAX);
	}
}

/// A message between the processor and the controller of a plugin.
struct HostMessage {
	id: Mutex<CString>,
	attributes: ComWrapper<HostAttributeList>,
}

impl HostMessage {
	fn new() -> Self {
		Self {
			id: Mutex::new(CString::default()),
			attributes: ComWrapper::new(HostAttributeList::default()),
		}
	}
}

impl Class for HostMessage {
	type Interfaces = (IMessage,);
}

impl IMessageTrait for HostMessage {
	unsafe fn getMessageID(&self) -> *const c_char {
		// The ID stays valid until the next `setMessageID`, as the SDK defines it.
		self.id.lock().unwrap_or_else(PoisonError::into_inner).as_ptr()
	}

	unsafe fn setMessageID(&self, id: *const c_char) {
		let id = if id.is_null() {
			CString::default()
		} else {
			// SAFETY: The plugin passes a null-terminated ID.
			unsafe { CStr::from_ptr(id) }.to_owned()
		};
		*self.id.lock().unwrap_or_else(PoisonError::into_inner) = id;
	}

	unsafe fn getAttributes(&self) -> *mut IAttributeList {
		// The message keeps its attributes, so the SDK adds no reference here.
		self.attributes
			.as_com_ref::<IAttributeList>()
			.map_or(ptr::null_mut(), |attributes| attributes.as_ptr())
	}
}

enum AttributeValue {
	Integer(i64),
	Float(f64),
	Text(Vec<TChar>),
	Binary(Vec<u8>),
}

#[derive(Default)]
struct HostAttributeList {
	values: Mutex<HashMap<CString, AttributeValue>>,
}

impl HostAttributeList {
	fn set(&self, id: *const c_char, value: AttributeValue) -> tresult {
		if id.is_null() {
			return kInvalidArgument;
		}
		// SAFETY: The plugin passes a null-terminated ID.
		let id = unsafe { CStr::from_ptr(id) }.to_owned();
		self.values.lock().unwrap_or_else(PoisonError::into_inner).insert(id, value);
		kResultOk
	}

	fn read<T>(
		&self,
		id: *const c_char,
		read: impl FnOnce(&AttributeValue) -> Option<T>,
	) -> Option<T> {
		if id.is_null() {
			return None;
		}
		// SAFETY: The plugin passes a null-terminated ID.
		let id = unsafe { CStr::from_ptr(id) };
		read(self.values.lock().unwrap_or_else(PoisonError::into_inner).get(id)?)
	}
}

impl Class for HostAttributeList {
	type Interfaces = (IAttributeList,);
}

impl IAttributeListTrait for HostAttributeList {
	unsafe fn setInt(&self, id: *const c_char, value: int64) -> tresult {
		self.set(id, AttributeValue::Integer(value))
	}

	unsafe fn getInt(&self, id: *const c_char, value: *mut int64) -> tresult {
		let found = self.read(id, |stored| match stored {
			AttributeValue::Integer(stored) => Some(*stored),
			_ => None,
		});
		// SAFETY: The plugin passes null or a place for the value.
		match (found, unsafe { value.as_mut() }) {
			(Some(found), Some(value)) => {
				*value = found;
				kResultOk
			},
			_ => kResultFalse,
		}
	}

	unsafe fn setFloat(&self, id: *const c_char, value: f64) -> tresult {
		self.set(id, AttributeValue::Float(value))
	}

	unsafe fn getFloat(&self, id: *const c_char, value: *mut f64) -> tresult {
		let found = self.read(id, |stored| match stored {
			AttributeValue::Float(stored) => Some(*stored),
			_ => None,
		});
		// SAFETY: The plugin passes null or a place for the value.
		match (found, unsafe { value.as_mut() }) {
			(Some(found), Some(value)) => {
				*value = found;
				kResultOk
			},
			_ => kResultFalse,
		}
	}

	unsafe fn setString(&self, id: *const c_char, text: *const TChar) -> tresult {
		if text.is_null() {
			return kInvalidArgument;
		}
		let mut length = 0;
		// SAFETY: The plugin passes a null-terminated string.
		while unsafe { *text.add(length) } != 0 {
			length += 1;
		}
		// SAFETY: The string has `length` characters before its null.
		let text = unsafe { std::slice::from_raw_parts(text, length) }.to_vec();
		self.set(id, AttributeValue::Text(text))
	}

	unsafe fn getString(
		&self,
		id: *const c_char,
		text: *mut TChar,
		byte_capacity: uint32,
	) -> tresult {
		let capacity = usize::try_from(byte_capacity).unwrap_or(0) / size_of::<TChar>();
		if text.is_null() || capacity == 0 {
			return kInvalidArgument;
		}
		let copied = self.read(id, |stored| match stored {
			AttributeValue::Text(stored) => {
				let length = stored.len().min(capacity - 1);
				// SAFETY: The plugin passes a buffer of `byte_capacity` bytes.
				unsafe {
					ptr::copy_nonoverlapping(stored.as_ptr(), text, length);
					text.add(length).write(0);
				}
				Some(())
			},
			_ => None,
		});
		if copied.is_some() { kResultOk } else { kResultFalse }
	}

	unsafe fn setBinary(
		&self,
		id: *const c_char,
		data: *const c_void,
		byte_count: uint32,
	) -> tresult {
		let count = usize::try_from(byte_count).unwrap_or(0);
		let bytes = if count == 0 || data.is_null() {
			Vec::new()
		} else {
			// SAFETY: The plugin passes `byte_count` bytes.
			unsafe { std::slice::from_raw_parts(data.cast::<u8>(), count) }.to_vec()
		};
		self.set(id, AttributeValue::Binary(bytes))
	}

	unsafe fn getBinary(
		&self,
		id: *const c_char,
		data: *mut *const c_void,
		byte_count: *mut uint32,
	) -> tresult {
		// The bytes stay valid while the attribute exists, as the SDK defines it.
		let found = self.read(id, |stored| match stored {
			AttributeValue::Binary(stored) => Some((stored.as_ptr(), stored.len())),
			_ => None,
		});
		// SAFETY: The plugin passes null or places for the data and its size.
		match (found, unsafe { data.as_mut() }, unsafe { byte_count.as_mut() }) {
			(Some((bytes, length)), Some(data), Some(byte_count)) => {
				*data = bytes.cast();
				*byte_count = u32::try_from(length).unwrap_or(0);
				kResultOk
			},
			_ => kResultFalse,
		}
	}
}

// Bounds the parameter changes of one block. A change beyond them waits for the next
// block in the queue of the handler.
pub(super) const MAX_CHANGED_PARAMETERS: usize = 64;
const MAX_POINTS_PER_PARAMETER: usize = 16;

/// The parameter changes of one block. Only the audio thread uses it, during
/// `process`, so it has no locks.
pub(super) struct ParameterChanges {
	queues: Vec<ComWrapper<ParameterQueue>>,
	used_count: Cell<usize>,
}

impl ParameterChanges {
	pub fn new() -> Self {
		Self {
			queues: (0..MAX_CHANGED_PARAMETERS)
				.map(|_| ComWrapper::new(ParameterQueue::default()))
				.collect(),
			used_count: Cell::new(0),
		}
	}

	pub fn clear(&self) {
		self.used_count.set(0);
	}

	/// Returns whether the change fit into this block.
	pub fn set(&self, change: ParameterChange) -> bool {
		match self.queue_index_for(change.id) {
			Some(index) => {
				self.queues[index].set_single_point(change.value);
				true
			},
			None => false,
		}
	}

	fn queue_index_for(&self, id: ParamID) -> Option<usize> {
		let used_count = self.used_count.get();
		if let Some(index) =
			self.queues[..used_count].iter().position(|queue| queue.id.get() == id)
		{
			return Some(index);
		}
		let queue = self.queues.get(used_count)?;
		queue.id.set(id);
		queue.point_count.set(0);
		self.used_count.set(used_count + 1);
		Some(used_count)
	}

	fn queue_pointer(&self, index: usize) -> *mut IParamValueQueue {
		self.queues
			.get(index)
			.and_then(ComWrapper::as_com_ref::<IParamValueQueue>)
			.map_or(ptr::null_mut(), |queue| queue.as_ptr())
	}
}

impl Class for ParameterChanges {
	type Interfaces = (IParameterChanges,);
}

impl IParameterChangesTrait for ParameterChanges {
	unsafe fn getParameterCount(&self) -> int32 {
		i32::try_from(self.used_count.get()).unwrap_or(0)
	}

	unsafe fn getParameterData(&self, index: int32) -> *mut IParamValueQueue {
		let used_count = self.used_count.get();
		usize::try_from(index)
			.ok()
			.filter(|index| *index < used_count)
			.map_or(ptr::null_mut(), |index| self.queue_pointer(index))
	}

	unsafe fn addParameterData(
		&self,
		id: *const ParamID,
		index: *mut int32,
	) -> *mut IParamValueQueue {
		// SAFETY: The plugin passes the ID of a parameter.
		let Some(id) = (unsafe { id.as_ref() }).copied() else {
			return ptr::null_mut();
		};
		let Some(queue_index) = self.queue_index_for(id) else {
			return ptr::null_mut();
		};
		// SAFETY: The plugin passes null or a place for the index.
		if let Some(index) = unsafe { index.as_mut() } {
			*index = i32::try_from(queue_index).unwrap_or(0);
		}
		self.queue_pointer(queue_index)
	}
}

#[derive(Default)]
struct ParameterQueue {
	id: Cell<ParamID>,
	point_count: Cell<usize>,
	points: [Cell<(int32, ParamValue)>; MAX_POINTS_PER_PARAMETER],
}

impl ParameterQueue {
	fn set_single_point(&self, value: ParamValue) {
		self.points[0].set((0, value));
		self.point_count.set(1);
	}
}

impl Class for ParameterQueue {
	type Interfaces = (IParamValueQueue,);
}

impl IParamValueQueueTrait for ParameterQueue {
	unsafe fn getParameterId(&self) -> ParamID {
		self.id.get()
	}

	unsafe fn getPointCount(&self) -> int32 {
		i32::try_from(self.point_count.get()).unwrap_or(0)
	}

	unsafe fn getPoint(
		&self,
		index: int32,
		sample_offset: *mut int32,
		value: *mut ParamValue,
	) -> tresult {
		let point = usize::try_from(index)
			.ok()
			.filter(|index| *index < self.point_count.get())
			.map(|index| self.points[index].get());
		// SAFETY: The plugin passes null or places for the offset and the value.
		match (point, unsafe { sample_offset.as_mut() }, unsafe { value.as_mut() }) {
			(Some((offset, point_value)), Some(sample_offset), Some(value)) => {
				*sample_offset = offset;
				*value = point_value;
				kResultOk
			},
			_ => kResultFalse,
		}
	}

	unsafe fn addPoint(
		&self,
		sample_offset: int32,
		value: ParamValue,
		index: *mut int32,
	) -> tresult {
		let point_count = self.point_count.get();
		let Some(point) = self.points.get(point_count) else {
			return kResultFalse;
		};
		point.set((sample_offset, value));
		self.point_count.set(point_count + 1);
		// SAFETY: The plugin passes null or a place for the index.
		if let Some(index) = unsafe { index.as_mut() } {
			*index = i32::try_from(point_count).unwrap_or(0);
		}
		kResultOk
	}
}

/// Writes `text` with a null into `target`, cut to fit.
pub(super) fn write_utf16(text: &str, target: &mut [TChar]) {
	let capacity = target.len().saturating_sub(1);
	let mut length = 0;
	for (place, unit) in target.iter_mut().zip(text.encode_utf16().take(capacity)) {
		*place = unit;
		length += 1;
	}
	if let Some(end) = target.get_mut(length) {
		*end = 0;
	}
}

/// Reads a null-terminated string of the plugin.
pub(super) fn read_utf16(text: &[TChar]) -> String {
	let length = text.iter().position(|unit| *unit == 0).unwrap_or(text.len());
	String::from_utf16_lossy(&text[..length]).trim().to_owned()
}
