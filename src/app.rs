//! The lifecycle of the route: settings, endpoints, the engine, and the default
//! microphone of Windows.

use mic_processor::endpoints::{
	Cable, DefaultRoles, Endpoint, EndpointDirection, EndpointId, EndpointWatcher,
	RouteBlocker, RouteSelection, default_capture_endpoint, default_microphone_roles,
	find_vb_audio_cables, list_endpoints, select_route, set_default_microphone,
};
use mic_processor::engine::{BlockSize, CaptureMode, ChannelMix, Engine, EngineRoute};
use mic_processor::settings::{Settings, SettingsFile};

pub enum RouteStatus {
	Running,
	Blocked(RouteBlocker),
	Failed(String),
}

pub struct RouteController {
	settings_file: Option<SettingsFile>,
	settings: Settings,
	endpoints: Vec<Endpoint>,
	engine: Option<Engine>,
	status: RouteStatus,
	watcher: Option<EndpointWatcher>,
	default_roles: DefaultRoles,
	/// The result of the last action that the user started, such as a failed
	/// save.
	notice: Option<String>,
	is_processing: bool,
}

impl RouteController {
	pub fn new() -> Self {
		let settings_file = SettingsFile::in_app_data();
		let settings =
			settings_file.as_ref().map(SettingsFile::load).unwrap_or_default();
		let mut controller = Self {
			settings_file,
			settings,
			endpoints: Vec::new(),
			engine: None,
			status: RouteStatus::Running,
			watcher: EndpointWatcher::start().ok(),
			default_roles: DefaultRoles::default(),
			notice: None,
			is_processing: true,
		};
		controller.refresh_endpoints();
		controller
	}

	pub fn settings(&self) -> &Settings {
		&self.settings
	}

	pub fn endpoint(&self, id: Option<&EndpointId>) -> Option<&Endpoint> {
		id.and_then(|id| self.endpoints.iter().find(|endpoint| endpoint.id == *id))
	}

	pub fn endpoints_in(
		&self,
		direction: EndpointDirection,
	) -> impl Iterator<Item = &Endpoint> {
		self.endpoints.iter().filter(move |endpoint| endpoint.direction == direction)
	}

	/// The running engine, or `None` after a stream failed.
	pub fn engine(&self) -> Option<&Engine> {
		self.engine.as_ref().filter(|engine| engine.failure().is_none())
	}

	pub fn status(&self) -> &RouteStatus {
		&self.status
	}

	pub fn default_roles(&self) -> DefaultRoles {
		self.default_roles
	}

	pub fn notice(&self) -> Option<&str> {
		self.notice.as_deref()
	}

	pub fn dismiss_notice(&mut self) {
		self.notice = None;
	}

	pub fn is_processing(&self) -> bool {
		self.is_processing
	}

	/// The channel mix that the route applies, or would apply once it runs.
	pub fn channel_mix(&self) -> Option<ChannelMix> {
		let channel_count = self
			.engine
			.as_ref()
			.map(|engine| engine.details().input_format.channel_count)
			.or_else(|| self.endpoint(self.settings.input.as_ref())?.channel_count)?;
		Some(
			self.settings
				.channel_mix
				.clone()
				.filter(|mix| mix.channel_count() == channel_count)
				.unwrap_or_else(|| ChannelMix::equal(channel_count)),
		)
	}

	/// Runs on every UI refresh: follows endpoint changes, shows stream failures,
	/// and releases removed effects. Returns whether the window must render again.
	pub fn poll(&mut self) -> bool {
		let was_running = self.engine().is_some();
		let has_endpoint_change =
			self.watcher.as_ref().is_some_and(EndpointWatcher::take_change);
		if has_endpoint_change {
			self.follow_endpoint_change();
		}
		if let Some(engine) = &mut self.engine {
			engine.controls_mut().chain_mut().release_removed_effects();
			if let Some(failure) = engine.failure() {
				self.status = RouteStatus::Failed(failure.to_string());
			}
		}
		was_running || has_endpoint_change || self.engine().is_some()
	}

	/// Lists the endpoints again and restarts the route with them.
	pub fn refresh_endpoints(&mut self) {
		if self.list_endpoints() {
			self.restart_route();
		}
	}

	pub fn select_input(&mut self, input: EndpointId) {
		self.settings.input = Some(input);
		// A new input device starts with an equal mix of its channels.
		self.settings.channel_mix = None;
		self.save_settings_and_restart();
	}

	pub fn select_capture_mode(&mut self, capture_mode: CaptureMode) {
		self.settings.capture_mode = capture_mode;
		self.save_settings_and_restart();
	}

	pub fn select_block_size(&mut self, block_size: BlockSize) {
		self.settings.block_size = block_size;
		self.save_settings_and_restart();
	}

	/// Selects an output device. A VB-Audio cable brings its virtual microphone.
	/// For any other device, the user selects the virtual microphone.
	pub fn select_output(&mut self, output: EndpointId) {
		let cable = find_vb_audio_cables(&self.endpoints)
			.into_iter()
			.find(|cable| cable.output == output)
			.unwrap_or(Cable { output, virtual_microphone: None });
		self.settings.cable = Some(cable);
		self.save_settings_and_restart();
	}

	pub fn select_virtual_microphone(&mut self, virtual_microphone: EndpointId) {
		let Some(cable) = &mut self.settings.cable else {
			return;
		};
		cable.virtual_microphone = Some(virtual_microphone);
		self.save_settings_and_restart();
	}

	/// Applies a channel mix to the running route at once. Saves it only when
	/// `should_save` is true, such as at the end of a slider drag.
	pub fn set_channel_mix(&mut self, mix: ChannelMix, should_save: bool) {
		if let Some(engine) = &self.engine
			&& let Err(error) = engine.controls().set_channel_mix(&mix)
		{
			self.notice = Some(format!("Could not change the channel mix: {error}."));
		}
		self.settings.channel_mix = Some(mix);
		if should_save {
			self.save_settings();
		}
	}

	pub fn set_processing(&mut self, is_processing: bool) {
		self.is_processing = is_processing;
		self.apply_processing();
	}

	pub fn set_virtual_microphone_as_default(&mut self) {
		let Some(virtual_microphone) = self.virtual_microphone() else {
			return;
		};
		match set_default_microphone(&virtual_microphone) {
			Ok(roles) => {
				self.default_roles = roles;
				self.notice = (!roles.is_every_role()).then(|| {
					"Windows refused some roles. Set the default microphone in Sound settings."
						.to_owned()
				});
			},
			Err(error) => self.notice = Some(error.to_string()),
		}
	}

	/// Opens the Recording tab of the Sound control panel of Windows.
	pub fn open_sound_settings(&mut self) {
		if std::process::Command::new("control.exe")
			.arg("mmsys.cpl,,1")
			.spawn()
			.is_err()
		{
			self.notice =
				Some("Could not open the Sound settings of Windows.".to_owned());
		}
	}

	fn virtual_microphone(&self) -> Option<EndpointId> {
		self.settings.cable.as_ref()?.virtual_microphone.clone()
	}

	/// Restarts a route that does not run, such as after its saved device
	/// reconnected. A running route keeps running.
	fn follow_endpoint_change(&mut self) {
		if !self.list_endpoints() {
			return;
		}
		self.refresh_default_roles();
		let is_running =
			self.engine.as_ref().is_some_and(|engine| engine.failure().is_none());
		if !is_running {
			self.restart_route();
		}
	}

	fn list_endpoints(&mut self) -> bool {
		match list_endpoints() {
			Ok(endpoints) => {
				self.endpoints = endpoints;
				true
			},
			Err(error) => {
				self.engine = None;
				self.status = RouteStatus::Failed(error.to_string());
				false
			},
		}
	}

	fn refresh_default_roles(&mut self) {
		self.default_roles = self
			.virtual_microphone()
			.and_then(|virtual_microphone| {
				default_microphone_roles(&virtual_microphone).ok()
			})
			.unwrap_or_default();
	}

	fn save_settings_and_restart(&mut self) {
		self.save_settings();
		self.restart_route();
	}

	fn restart_route(&mut self) {
		// The old streams release their devices before the new streams open them.
		self.engine = None;
		let default_capture = default_capture_endpoint().ok().flatten();
		let selection = select_route(
			self.settings.input.as_ref(),
			self.settings.cable.as_ref(),
			&self.endpoints,
			default_capture.as_ref(),
		);
		match selection {
			Ok(selection) => {
				self.remember_selection(&selection);
				self.start_engine(&selection);
			},
			Err(blocker) => self.status = RouteStatus::Blocked(blocker),
		}
		self.refresh_default_roles();
	}

	/// Saves endpoints that the selection chose by default, so that a later
	/// launch never replaces them on its own.
	fn remember_selection(&mut self, selection: &RouteSelection) {
		let is_saved = self.settings.input.as_ref() == Some(&selection.input)
			&& self.settings.cable.as_ref() == Some(&selection.cable);
		if !is_saved {
			self.settings.input = Some(selection.input.clone());
			self.settings.cable = Some(selection.cable.clone());
			self.save_settings();
		}
	}

	fn start_engine(&mut self, selection: &RouteSelection) {
		let route = EngineRoute {
			input: selection.input.clone(),
			capture_mode: self.settings.capture_mode,
			output: selection.cable.output.clone(),
			block_size: self.settings.block_size,
			channel_mix: self.settings.channel_mix.clone(),
		};
		match Engine::start(&route) {
			Ok(engine) => {
				self.engine = Some(engine);
				self.status = RouteStatus::Running;
				self.apply_processing();
			},
			Err(error) => self.status = RouteStatus::Failed(error.to_string()),
		}
	}

	fn apply_processing(&mut self) {
		let Some(engine) = &mut self.engine else {
			return;
		};
		if let Err(error) =
			engine.controls_mut().chain_mut().set_processing(self.is_processing)
		{
			self.notice = Some(error.to_string());
		}
	}

	fn save_settings(&mut self) {
		let Some(settings_file) = &self.settings_file else {
			return;
		};
		if let Err(error) = settings_file.save(&self.settings) {
			self.notice = Some(format!("Could not save the settings: {error}"));
		}
	}
}
