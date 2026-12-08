mod host_objects;

use std::cell::{RefCell, UnsafeCell};
use std::ffi::{c_char, c_void};
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use rtrb::{Consumer, RingBuffer};
use vst3::Steinberg::Vst::BusDirections_::{kInput, kOutput};
use vst3::Steinberg::Vst::MediaTypes_::kAudio;
use vst3::Steinberg::Vst::ParameterInfo_::ParameterFlags_::{
	kIsBypass, kIsHidden, kIsReadOnly,
};
use vst3::Steinberg::Vst::ProcessContext_::StatesAndFlags_::{kTempoValid, kTimeSigValid};
use vst3::Steinberg::Vst::ProcessModes_::kRealtime;
use vst3::Steinberg::Vst::SpeakerArr::{kMono, kStereo};
use vst3::Steinberg::Vst::SymbolicSampleSizes_::kSample32;
use vst3::Steinberg::Vst::ViewType::kEditor;
use vst3::Steinberg::Vst::{
	AudioBusBuffers, AudioBusBuffers__type0, BusDirections, IAudioProcessor,
	IAudioProcessorTrait, IComponent, IComponentHandler, IComponentTrait,
	IConnectionPoint, IConnectionPointTrait, IEditController, IEditControllerTrait,
	IHostApplication, IParameterChanges, ParamID, ParameterInfo, ProcessContext,
	ProcessData, ProcessSetup, SpeakerArrangement, String128,
};
use vst3::Steinberg::{
	FUnknown, IBStream, IPlugView, IPlugViewContentScaleSupport,
	IPlugViewContentScaleSupportTrait, IPlugViewTrait, IPluginBaseTrait,
	IPluginFactory, IPluginFactoryTrait, PClassInfo, ViewRect, kPlatformTypeHWND,
	kResultOk, kResultTrue,
};
use vst3::{ComPtr, ComWrapper, Interface};
use windows::Win32::Foundation::HWND;

use self::host_objects::{
	ComponentHandler, HostApplication, MAX_CHANGED_PARAMETERS, MemoryStream,
	ParameterChange, ParameterChanges, PlugFrame, read_utf16,
};
use super::binary::PluginBinary;
use super::processing::ChannelBuffers;
use super::{EditorSize, PluginError, PluginInstance, PluginParameter, PluginState};
use crate::dsp::SAMPLE_RATE_HERTZ;

// The class category of an effect, which the SDK defines as a macro.
const AUDIO_EFFECT_CATEGORY: &[u8] = b"Audio Module Class";
const STEADY_TEMPO_BEATS_PER_MINUTE: f64 = 120.0;
const BEATS_PER_BAR: i32 = 4;
// Holds the edits of many blocks, so that a fast drag on the UI thread never fills it.
const PARAMETER_QUEUE_CAPACITY: usize = 16 * MAX_CHANGED_PARAMETERS;
const MAIN_BUS_INDEX: i32 = 0;

type InitDll = unsafe extern "system" fn() -> bool;
type GetPluginFactory = unsafe extern "system" fn() -> *mut IPluginFactory;

/// The module of a VST3 plugin, which calls `ExitDll` before it unloads.
struct Vst3Module {
	binary: PluginBinary,
}

impl Drop for Vst3Module {
	fn drop(&mut self) {
		if let Some(exit) = self.binary.symbol(b"ExitDll\0") {
			// SAFETY: `ExitDll` has the signature of `InitDll`, and every object of the
			// plugin is already released.
			let exit: InitDll = unsafe { std::mem::transmute(exit) };
			// SAFETY: As above. A failure changes nothing before the unload.
			let _ = unsafe { exit() };
		}
	}
}

struct VisibleParameter {
	id: ParamID,
	unit: String,
}

/// The buffers and objects that only `activate` and `process` use.
struct ProcessState {
	main_bus: ChannelBuffers,
	auxiliary_buses: Vec<ChannelBuffers>,
	input_buses: Vec<AudioBusBuffers>,
	output_buses: Vec<AudioBusBuffers>,
	context: ProcessContext,
	input_changes: ComWrapper<ParameterChanges>,
	output_changes: ComWrapper<ParameterChanges>,
	pending_changes: Consumer<ParameterChange>,
}

pub(in crate::plugins) struct Vst3Instance {
	name: String,
	parameters: Vec<PluginParameter>,
	visible_parameters: Vec<VisibleParameter>,
	input_channel_counts: Vec<usize>,
	output_channel_counts: Vec<usize>,
	is_active: AtomicBool,
	process_state: UnsafeCell<ProcessState>,
	editor_view: RefCell<Option<ComPtr<IPlugView>>>,
	plug_frame: ComWrapper<PlugFrame>,
	handler: ComWrapper<ComponentHandler>,
	connection: Option<(ComPtr<IConnectionPoint>, ComPtr<IConnectionPoint>)>,
	processor: ComPtr<IAudioProcessor>,
	controller: ComPtr<IEditController>,
	is_controller_separate: bool,
	component: ComPtr<IComponent>,
	_host: ComWrapper<HostApplication>,
	_factory: ComPtr<IPluginFactory>,
	_module: Vst3Module,
}

// SAFETY: The controller, the editor, and the component are used only on the UI
// thread, and the processor on the audio thread, as the VST3 threading model asks.
// The process state is used only inside `activate` and `process`, which
// `SharedInstance` keeps apart.
unsafe impl Send for Vst3Instance {}
// SAFETY: As for `Send`.
unsafe impl Sync for Vst3Instance {}

impl Vst3Instance {
	pub fn load(path: &Path, state: Option<&PluginState>) -> Result<Self, PluginError> {
		let binary = PluginBinary::load(&binary_path(path))?;
		if let Some(init) = binary.symbol(b"InitDll\0") {
			// SAFETY: `InitDll` takes nothing and returns a C++ bool.
			let init: InitDll = unsafe { std::mem::transmute(init) };
			// SAFETY: As above.
			if !unsafe { init() } {
				return Err(PluginError::Refused);
			}
		}
		let module = Vst3Module { binary };
		let get_factory = module
			.binary
			.symbol(b"GetPluginFactory\0")
			.ok_or(PluginError::NotPlugin)?;
		// SAFETY: The export of every VST3 plugin has this signature.
		let get_factory: GetPluginFactory = unsafe { std::mem::transmute(get_factory) };
		// SAFETY: The factory comes with a reference for the caller.
		let factory =
			unsafe { ComPtr::from_raw(get_factory()) }.ok_or(PluginError::NotPlugin)?;
		let (class_id, name) =
			find_effect_class(&factory).ok_or(PluginError::NotPlugin)?;
		let host = ComWrapper::new(HostApplication);
		let host_context = host
			.as_com_ref::<IHostApplication>()
			.map_or(ptr::null_mut(), |host| host.as_ptr().cast::<FUnknown>());
		let component: ComPtr<IComponent> =
			create_instance(&factory, &class_id).ok_or(PluginError::NotPlugin)?;
		// SAFETY: The host outlives the component.
		if unsafe { component.initialize(host_context) } != kResultOk {
			return Err(PluginError::Refused);
		}
		let (controller, is_controller_separate) =
			create_controller(&factory, &component, host_context)?;
		let processor =
			component.cast::<IAudioProcessor>().ok_or(PluginError::NotPlugin)?;
		let connection =
			is_controller_separate.then(|| connect(&component, &controller)).flatten();
		let (change_producer, pending_changes) =
			RingBuffer::new(PARAMETER_QUEUE_CAPACITY);
		let handler = ComWrapper::new(ComponentHandler::new(change_producer));
		if let Some(handler) = handler.as_com_ref::<IComponentHandler>() {
			// SAFETY: The handler outlives the controller, which releases it in `drop`.
			unsafe { controller.setComponentHandler(handler.as_ptr()) };
		}
		let mut instance = Self {
			name,
			parameters: Vec::new(),
			visible_parameters: Vec::new(),
			input_channel_counts: Vec::new(),
			output_channel_counts: Vec::new(),
			is_active: AtomicBool::new(false),
			process_state: UnsafeCell::new(ProcessState {
				main_bus: ChannelBuffers::empty(),
				auxiliary_buses: Vec::new(),
				input_buses: Vec::new(),
				output_buses: Vec::new(),
				context: steady_process_context(),
				input_changes: ComWrapper::new(ParameterChanges::new()),
				output_changes: ComWrapper::new(ParameterChanges::new()),
				pending_changes,
			}),
			editor_view: RefCell::new(None),
			plug_frame: ComWrapper::new(PlugFrame::default()),
			handler,
			connection,
			processor,
			controller,
			is_controller_separate,
			component,
			_host: host,
			_factory: factory,
			_module: module,
		};
		instance.arrange_buses()?;
		instance.restore_state(state);
		instance.read_parameters();
		instance.handler.take_change();
		Ok(instance)
	}

	/// Asks for a mono main bus, then for a stereo one, and keeps the arrangement of
	/// the plugin when it refuses both.
	fn arrange_buses(&mut self) -> Result<(), PluginError> {
		let input_count = self.bus_count(kInput);
		let output_count = self.bus_count(kOutput);
		if input_count == 0 {
			return Err(PluginError::Instrument);
		}
		let mut inputs = self.arrangements(kInput, input_count);
		let mut outputs = self.arrangements(kOutput, output_count);
		for main_arrangement in [kMono, kStereo] {
			inputs[0] = main_arrangement;
			if let Some(output) = outputs.first_mut() {
				*output = main_arrangement;
			}
			// SAFETY: Each array holds one arrangement for each bus.
			let result = unsafe {
				self.processor.setBusArrangements(
					inputs.as_mut_ptr(),
					input_count,
					outputs.as_mut_ptr(),
					output_count,
				)
			};
			if result == kResultTrue {
				break;
			}
		}
		self.input_channel_counts =
			channel_counts(&self.arrangements(kInput, input_count));
		self.output_channel_counts =
			channel_counts(&self.arrangements(kOutput, output_count));
		for direction in [kInput, kOutput] {
			if self.bus_count(direction) > 0 {
				// SAFETY: The main bus exists.
				unsafe {
					self.component.activateBus(kAudio, direction, MAIN_BUS_INDEX, 1);
				}
			}
		}
		Ok(())
	}

	fn bus_count(&self, direction: BusDirections) -> i32 {
		// SAFETY: The component is initialized.
		unsafe { self.component.getBusCount(kAudio, direction) }
	}

	fn arrangements(
		&self,
		direction: BusDirections,
		count: i32,
	) -> Vec<SpeakerArrangement> {
		(0..count)
			.map(|index| {
				let mut arrangement = kStereo;
				// SAFETY: The index is below the bus count.
				unsafe {
					self.processor.getBusArrangement(
						direction,
						index,
						&raw mut arrangement,
					);
				}
				arrangement
			})
			.collect()
	}

	/// The controller always follows the state of the processor, also without a
	/// saved state, as the SDK asks of a host.
	fn restore_state(&self, state: Option<&PluginState>) {
		if let Some(PluginState::Vst3 { processor, .. }) = state {
			let stream = ComWrapper::new(MemoryStream::new(processor.clone()));
			// SAFETY: The stream outlives the call.
			unsafe { self.component.setState(stream_pointer(&stream)) };
		}
		let component_state = ComWrapper::new(MemoryStream::new(Vec::new()));
		// SAFETY: The stream outlives the call.
		unsafe { self.component.getState(stream_pointer(&component_state)) };
		let component_state =
			ComWrapper::new(MemoryStream::new(component_state.bytes()));
		// SAFETY: The stream outlives the call.
		unsafe { self.controller.setComponentState(stream_pointer(&component_state)) };
		if let Some(PluginState::Vst3 { controller, .. }) = state
			&& !controller.is_empty()
		{
			let stream = ComWrapper::new(MemoryStream::new(controller.clone()));
			// SAFETY: The stream outlives the call.
			unsafe { self.controller.setState(stream_pointer(&stream)) };
		}
	}

	fn read_parameters(&mut self) {
		// SAFETY: The controller is initialized.
		let count = unsafe { self.controller.getParameterCount() };
		for index in 0..count {
			// SAFETY: Every field of the information is a number or a character.
			let mut information: ParameterInfo = unsafe { std::mem::zeroed() };
			// SAFETY: The index is below the parameter count.
			if unsafe { self.controller.getParameterInfo(index, &raw mut information) }
				!= kResultOk
			{
				continue;
			}
			if information.flags & (kIsHidden | kIsReadOnly | kIsBypass) != 0 {
				continue;
			}
			self.parameters.push(PluginParameter {
				name: read_utf16(&information.title),
				default: normalized_value(information.defaultNormalizedValue),
				step_count: u32::try_from(information.stepCount).unwrap_or(0),
			});
			self.visible_parameters.push(VisibleParameter {
				id: information.id,
				unit: read_utf16(&information.units),
			});
		}
	}

	fn deactivate(&self) {
		if self.is_active.swap(false, Relaxed) {
			// SAFETY: The plugin is active, so it accepts both calls.
			unsafe {
				self.processor.setProcessing(0);
				self.component.setActive(0);
			}
		}
	}

	fn create_process_buffers(&self, state: &mut ProcessState, block_size: usize) {
		let main_input_count = self.input_channel_counts.first().copied().unwrap_or(0);
		let main_output_count =
			self.output_channel_counts.first().copied().unwrap_or(0);
		state.main_bus =
			ChannelBuffers::new(main_input_count, main_output_count, block_size);
		let auxiliary_inputs = self.input_channel_counts.iter().skip(1);
		let auxiliary_outputs = self.output_channel_counts.iter().skip(1);
		let auxiliary_input_count = auxiliary_inputs.len();
		state.auxiliary_buses = auxiliary_inputs
			.map(|count| ChannelBuffers::new(*count, 0, block_size))
			.chain(
				auxiliary_outputs
					.map(|count| ChannelBuffers::new(0, *count, block_size)),
			)
			.collect();
		let (auxiliary_inputs, auxiliary_outputs) =
			state.auxiliary_buses.split_at_mut(auxiliary_input_count);
		let main_bus = &mut state.main_bus;
		let main_input = bus_buffers(main_bus.input_count(), main_bus.input_pointers());
		let main_output =
			bus_buffers(main_bus.output_count(), main_bus.output_pointers());
		state.input_buses = std::iter::once(main_input)
			.chain(
				auxiliary_inputs
					.iter_mut()
					.map(|bus| bus_buffers(bus.input_count(), bus.input_pointers())),
			)
			.collect();
		let has_output_bus = !self.output_channel_counts.is_empty();
		state.output_buses = has_output_bus
			.then_some(main_output)
			.into_iter()
			.chain(
				auxiliary_outputs
					.iter_mut()
					.map(|bus| bus_buffers(bus.output_count(), bus.output_pointers())),
			)
			.collect();
	}

	fn visible_parameter(&self, index: usize) -> Option<&VisibleParameter> {
		self.visible_parameters.get(index)
	}
}

impl PluginInstance for Vst3Instance {
	fn name(&self) -> &str {
		&self.name
	}

	fn parameters(&self) -> &[PluginParameter] {
		&self.parameters
	}

	fn parameter_value(&self, index: usize) -> f32 {
		self.visible_parameter(index).map_or(0.0, |parameter| {
			// SAFETY: The ID belongs to the controller.
			normalized_value(unsafe {
				self.controller.getParamNormalized(parameter.id)
			})
		})
	}

	fn set_parameter_value(&self, index: usize, value: f32) {
		let Some(parameter) = self.visible_parameter(index) else {
			return;
		};
		let value = f64::from(value);
		// SAFETY: The ID belongs to the controller.
		unsafe { self.controller.setParamNormalized(parameter.id, value) };
		self.handler.pass_to_processor(ParameterChange { id: parameter.id, value });
	}

	fn parameter_text(&self, index: usize) -> String {
		let Some(parameter) = self.visible_parameter(index) else {
			return String::new();
		};
		let mut text: String128 = [0; 128];
		// SAFETY: The ID belongs to the controller, and the string has 128 characters.
		let text = unsafe {
			let value = self.controller.getParamNormalized(parameter.id);
			self.controller.getParamStringByValue(parameter.id, value, &raw mut text);
			read_utf16(&text)
		};
		if parameter.unit.is_empty() {
			text
		} else {
			format!("{text} {}", parameter.unit)
		}
	}

	fn save_state(&self) -> PluginState {
		let processor = ComWrapper::new(MemoryStream::new(Vec::new()));
		let controller = ComWrapper::new(MemoryStream::new(Vec::new()));
		// SAFETY: The streams outlive the calls.
		unsafe {
			self.component.getState(stream_pointer(&processor));
			self.controller.getState(stream_pointer(&controller));
		}
		PluginState::Vst3 {
			processor: processor.bytes(),
			controller: controller.bytes(),
		}
	}

	fn has_editor(&self) -> bool {
		true
	}

	fn can_resize_editor(&self) -> bool {
		self.editor_view.borrow().as_ref().is_some_and(|view| {
			// SAFETY: The view is attached.
			unsafe { view.canResize() == kResultTrue }
		})
	}

	fn attach_editor(
		&self,
		window: HWND,
		scale: f32,
	) -> Result<EditorSize, PluginError> {
		// SAFETY: The controller gives a new view with a reference for the caller.
		let view = unsafe { ComPtr::from_raw(self.controller.createView(kEditor)) }
			.ok_or(PluginError::NoEditor)?;
		// SAFETY: The view exists.
		if unsafe { view.isPlatformTypeSupported(kPlatformTypeHWND) } != kResultTrue {
			return Err(PluginError::NoEditor);
		}
		self.plug_frame.set_window(window.0 as isize);
		let frame = self
			.plug_frame
			.as_com_ref::<vst3::Steinberg::IPlugFrame>()
			.map_or(ptr::null_mut(), |frame| frame.as_ptr());
		// SAFETY: The frame outlives the view, which `detach_editor` releases.
		unsafe { view.setFrame(frame) };
		// The editor opens at its size for the scale, so the window never jumps.
		set_content_scale(&view, scale);
		// SAFETY: The window exists and belongs to the UI thread.
		if unsafe { view.attached(window.0, kPlatformTypeHWND) } != kResultOk {
			// SAFETY: As above.
			unsafe { view.setFrame(ptr::null_mut()) };
			self.plug_frame.set_window(0);
			return Err(PluginError::NoEditor);
		}
		let size = view_size(&view);
		*self.editor_view.borrow_mut() = Some(view);
		Ok(size)
	}

	fn rescale_editor(&self, scale: f32) -> Option<EditorSize> {
		let view = self.editor_view.borrow();
		let view = view.as_ref()?;
		set_content_scale(view, scale);
		Some(view_size(view))
	}

	fn idle_editor(&self) {}

	fn resize_editor(&self, size: EditorSize) {
		if let Some(view) = self.editor_view.borrow().as_ref() {
			let mut rectangle =
				ViewRect { left: 0, top: 0, right: size.width, bottom: size.height };
			// SAFETY: The view is attached.
			unsafe { view.onSize(&raw mut rectangle) };
		}
	}

	fn detach_editor(&self) {
		let view = self.editor_view.borrow_mut().take();
		if let Some(view) = view {
			// SAFETY: The view is attached.
			unsafe {
				view.removed();
				view.setFrame(ptr::null_mut());
			}
		}
		self.plug_frame.set_window(0);
	}

	fn take_change(&self) -> bool {
		self.handler.take_change()
	}

	fn latency_samples(&self) -> usize {
		// SAFETY: The processor is initialized.
		usize::try_from(unsafe { self.processor.getLatencySamples() }).unwrap_or(0)
	}

	unsafe fn activate(&self, block_size: usize) -> bool {
		self.deactivate();
		let Ok(max_samples_per_block) = i32::try_from(block_size) else {
			return false;
		};
		let mut setup = ProcessSetup {
			processMode: kRealtime,
			symbolicSampleSize: kSample32,
			maxSamplesPerBlock: max_samples_per_block,
			sampleRate: f64::from(SAMPLE_RATE_HERTZ),
		};
		// SAFETY: The plugin is inactive, as `setupProcessing` requires.
		if unsafe { self.processor.setupProcessing(&raw mut setup) } != kResultOk {
			return false;
		}
		// SAFETY: The caller keeps `process` out, so nothing else uses the state.
		let state = unsafe { &mut *self.process_state.get() };
		self.create_process_buffers(state, block_size);
		// SAFETY: The plugin is set up.
		let is_active = unsafe { self.component.setActive(1) } == kResultOk;
		if is_active {
			// SAFETY: The plugin is active. Some plugins return an error that means
			// nothing, so the result stays unchecked.
			unsafe { self.processor.setProcessing(1) };
		}
		self.is_active.store(is_active, Relaxed);
		is_active
	}

	unsafe fn process(&self, block: &mut [f32]) {
		// SAFETY: The caller keeps every other use of the state out.
		let state = unsafe { &mut *self.process_state.get() };
		let Ok(sample_count) = i32::try_from(block.len()) else {
			return;
		};
		for _ in 0..MAX_CHANGED_PARAMETERS {
			let Ok(change) = state.pending_changes.peek().copied() else {
				break;
			};
			if !state.input_changes.set(change) {
				break;
			}
			// The peek succeeded, so the pop does too.
			let _ = state.pending_changes.pop();
		}
		state.main_bus.spread(block);
		let changes_pointer = |changes: &ComWrapper<ParameterChanges>| {
			changes
				.as_com_ref::<IParameterChanges>()
				.map_or(ptr::null_mut(), |changes| changes.as_ptr())
		};
		let mut data = ProcessData {
			processMode: kRealtime,
			symbolicSampleSize: kSample32,
			numSamples: sample_count,
			numInputs: i32::try_from(state.input_buses.len()).unwrap_or(0),
			numOutputs: i32::try_from(state.output_buses.len()).unwrap_or(0),
			inputs: state.input_buses.as_mut_ptr(),
			outputs: state.output_buses.as_mut_ptr(),
			inputParameterChanges: changes_pointer(&state.input_changes),
			outputParameterChanges: changes_pointer(&state.output_changes),
			inputEvents: ptr::null_mut(),
			outputEvents: ptr::null_mut(),
			processContext: &raw mut state.context,
		};
		// SAFETY: Each bus holds the channels of its arrangement, each channel holds the
		// block size that `setupProcessing` gave the plugin, and every object of the
		// data outlives the call.
		unsafe { self.processor.process(&raw mut data) };
		state.main_bus.mix_into(block);
		state.input_changes.clear();
		state.output_changes.clear();
	}
}

impl Drop for Vst3Instance {
	fn drop(&mut self) {
		self.detach_editor();
		self.deactivate();
		// SAFETY: The objects are initialized. The SDK asks for this order: disconnect,
		// then terminate the controller before the component.
		unsafe {
			if let Some((component, controller)) = &self.connection {
				component.disconnect(controller.as_ptr());
				controller.disconnect(component.as_ptr());
			}
			self.controller.setComponentHandler(ptr::null_mut());
			if self.is_controller_separate {
				self.controller.terminate();
			}
			self.component.terminate();
		}
	}
}

/// A `.vst3` bundle is a folder that holds the DLL for each platform.
fn binary_path(path: &Path) -> PathBuf {
	if !path.is_dir() {
		return path.to_path_buf();
	}
	let file_name = path.file_name().unwrap_or_default();
	path.join("Contents").join("x86_64-win").join(file_name)
}

fn find_effect_class(factory: &ComPtr<IPluginFactory>) -> Option<([u8; 16], String)> {
	// SAFETY: The factory is valid.
	let count = unsafe { factory.countClasses() };
	(0..count).find_map(|index| {
		// SAFETY: Every field of the information is a number or a character.
		let mut information: PClassInfo = unsafe { std::mem::zeroed() };
		// SAFETY: The index is below the class count.
		if unsafe { factory.getClassInfo(index, &raw mut information) } != kResultOk {
			return None;
		}
		let category = c_text(&information.category);
		(category.as_bytes() == AUDIO_EFFECT_CATEGORY).then(|| {
			(information.cid.map(c_char::cast_unsigned), c_text(&information.name))
		})
	})
}

fn c_text(text: &[c_char]) -> String {
	let bytes: Vec<u8> = text
		.iter()
		.map(|character| character.cast_unsigned())
		.take_while(|byte| *byte != 0)
		.collect();
	String::from_utf8_lossy(&bytes).trim().to_owned()
}

fn create_instance<I: Interface>(
	factory: &ComPtr<IPluginFactory>,
	class_id: &[u8; 16],
) -> Option<ComPtr<I>> {
	let mut object: *mut c_void = ptr::null_mut();
	// SAFETY: Both IDs have 16 bytes, and the object comes with a reference for the
	// caller.
	unsafe {
		let result = factory.createInstance(
			class_id.as_ptr().cast(),
			I::IID.as_ptr().cast(),
			&raw mut object,
		);
		if result != kResultOk {
			return None;
		}
		ComPtr::from_raw(object.cast())
	}
}

fn create_controller(
	factory: &ComPtr<IPluginFactory>,
	component: &ComPtr<IComponent>,
	host_context: *mut FUnknown,
) -> Result<(ComPtr<IEditController>, bool), PluginError> {
	if let Some(controller) = component.cast::<IEditController>() {
		return Ok((controller, false));
	}
	let mut class_id = [0; 16];
	// SAFETY: The ID has 16 bytes.
	if unsafe { component.getControllerClassId(&raw mut class_id) } != kResultOk {
		return Err(PluginError::NotPlugin);
	}
	let class_id = class_id.map(c_char::cast_unsigned);
	let controller: ComPtr<IEditController> =
		create_instance(factory, &class_id).ok_or(PluginError::NotPlugin)?;
	// SAFETY: The host outlives the controller.
	if unsafe { controller.initialize(host_context) } != kResultOk {
		return Err(PluginError::Refused);
	}
	Ok((controller, true))
}

fn connect(
	component: &ComPtr<IComponent>,
	controller: &ComPtr<IEditController>,
) -> Option<(ComPtr<IConnectionPoint>, ComPtr<IConnectionPoint>)> {
	let component_point = component.cast::<IConnectionPoint>()?;
	let controller_point = controller.cast::<IConnectionPoint>()?;
	// SAFETY: Both points stay alive until `drop` disconnects them.
	unsafe {
		component_point.connect(controller_point.as_ptr());
		controller_point.connect(component_point.as_ptr());
	}
	Some((component_point, controller_point))
}

#[expect(
	clippy::cast_possible_truncation,
	reason = "A normalized value lies from 0 to 1, where f32 keeps enough precision."
)]
fn normalized_value(value: f64) -> f32 {
	value as f32
}

fn stream_pointer(stream: &ComWrapper<MemoryStream>) -> *mut IBStream {
	stream.as_com_ref::<IBStream>().map_or(ptr::null_mut(), |stream| stream.as_ptr())
}

fn channel_counts(arrangements: &[SpeakerArrangement]) -> Vec<usize> {
	arrangements.iter().map(|arrangement| arrangement.count_ones() as usize).collect()
}

fn bus_buffers(channel_count: usize, channels: *mut *mut f32) -> AudioBusBuffers {
	AudioBusBuffers {
		numChannels: i32::try_from(channel_count).unwrap_or(0),
		silenceFlags: 0,
		__field0: AudioBusBuffers__type0 { channelBuffers32: channels },
	}
}

fn steady_process_context() -> ProcessContext {
	// SAFETY: Every field of the context is a number.
	let mut context: ProcessContext = unsafe { std::mem::zeroed() };
	context.state = u32::try_from(kTempoValid | kTimeSigValid).unwrap_or(0);
	context.sampleRate = f64::from(SAMPLE_RATE_HERTZ);
	context.tempo = STEADY_TEMPO_BEATS_PER_MINUTE;
	context.timeSigNumerator = BEATS_PER_BAR;
	context.timeSigDenominator = BEATS_PER_BAR;
	context
}

/// An editor without content scale support reads the scale of its window itself.
fn set_content_scale(view: &ComPtr<IPlugView>, scale: f32) {
	if let Some(support) = view.cast::<IPlugViewContentScaleSupport>() {
		// SAFETY: The view exists. An editor that refuses keeps its scale.
		unsafe { support.setContentScaleFactor(scale) };
	}
}

fn view_size(view: &ComPtr<IPlugView>) -> EditorSize {
	let mut size = ViewRect { left: 0, top: 0, right: 0, bottom: 0 };
	// SAFETY: The view is attached.
	unsafe { view.getSize(&raw mut size) };
	EditorSize { width: size.right - size.left, height: size.bottom - size.top }
}
