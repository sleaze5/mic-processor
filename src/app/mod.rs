mod effects;
mod profiles;
mod windows_audio;

use std::time::Instant;

use mic_processor::endpoints::{
	DefaultRoles, Endpoint, EndpointDirection, EndpointId, EndpointVolume,
	EndpointWatcher, MonitorBlocker, MuteKeeper, RouteBlocker, RouteSelection,
	SavedRoute, find_default_capture_endpoint, find_default_render_endpoint,
	list_endpoints, read_default_microphone_roles, select_monitor, select_route,
};
use mic_processor::engine::{
	BlockSize, CaptureMode, ChannelMix, Engine, EngineRoute, MonitorVolume, Spectra,
	WaveformSpan,
};
use mic_processor::logging::Log;
use mic_processor::settings::{Settings, SettingsFile, Shortcut, SignalTap, SignalView};
use mic_processor::updates::{UpdateCheck, UpdateCheckError};

use crate::chain_editor::ChainEditor;
use crate::startup;

pub use profiles::{ExportScope, ImportSource};
pub use windows_audio::Microphone;

const SOUND_CONTROL_PANEL_RECORDING_TAB: &str = "mmsys.cpl,,1";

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
	chain_editor: ChainEditor,
	profile_names: Vec<String>,
	status: RouteStatus,
	watcher: Option<EndpointWatcher>,
	default_playback: Option<EndpointId>,
	/// Off at each start, so the app never plays the microphone unasked.
	is_monitoring: bool,
	monitor_problem: Option<String>,
	notice: Option<String>,
	is_processing: bool,
	starts_with_windows: bool,
	input_volume: Option<EndpointVolume>,
	virtual_microphone_volume: Option<EndpointVolume>,
	virtual_microphone_roles: DefaultRoles,
	mute_keepers: Vec<MuteKeeper>,
	/// When the editor of a plugin last changed a value that is not saved yet.
	plugin_change_at: Option<Instant>,
	log: Option<Log>,
}

impl RouteController {
	pub fn new() -> Self {
		let settings_file = SettingsFile::in_app_data();
		let settings = settings_file.as_ref().map_or_default(SettingsFile::load);
		let chain_editor = ChainEditor::load(settings.profile.as_deref());
		let mut controller = Self {
			settings_file,
			settings,
			endpoints: Vec::new(),
			engine: None,
			chain_editor,
			profile_names: Vec::new(),
			status: RouteStatus::Running,
			watcher: EndpointWatcher::start().ok(),
			default_playback: None,
			is_monitoring: false,
			monitor_problem: None,
			notice: None,
			is_processing: true,
			starts_with_windows: startup::starts_with_windows(),
			input_volume: None,
			virtual_microphone_volume: None,
			virtual_microphone_roles: DefaultRoles::default(),
			mute_keepers: Vec::new(),
			plugin_change_at: None,
			log: Log::in_app_data(),
		};
		controller
			.log("app started", &[("version", &mic_processor::metadata::VERSION)]);
		startup::follow_moved_executable();
		controller.move_channel_mix_into_settings();
		controller.refresh_profile_names();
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

	/// `None` after a stream failed.
	pub fn engine(&self) -> Option<&Engine> {
		self.engine.as_ref().filter(|engine| engine.failure().is_none())
	}

	pub fn status(&self) -> &RouteStatus {
		&self.status
	}

	pub fn default_playback(&self) -> Option<&EndpointId> {
		self.default_playback.as_ref()
	}

	pub fn starts_with_windows(&self) -> bool {
		self.starts_with_windows
	}

	pub fn set_start_with_windows(&mut self, is_on: bool) {
		match startup::set_start_with_windows(is_on) {
			Ok(()) => self.starts_with_windows = is_on,
			Err(error) => {
				self.log(
					"could not change start with windows",
					&[("error", &format!("{error:?}"))],
				);
				self.show_notice(error.to_string());
			},
		}
	}

	pub fn is_output_muted(&self) -> bool {
		self.settings.is_output_muted
	}

	pub fn set_output_muted(&mut self, is_muted: bool) {
		self.settings.is_output_muted = is_muted;
		self.save_settings();
		if let Some(engine) = self.engine() {
			engine.controls().set_output_muted(is_muted);
		}
		self.log("output mute changed", &[("muted", &is_muted)]);
		self.apply_windows_mute(is_muted);
	}

	pub fn set_mute_shortcut(&mut self, shortcut: Option<Shortcut>) {
		self.settings.mute_shortcut = shortcut;
		self.save_settings();
	}

	pub fn is_monitoring(&self) -> bool {
		self.is_monitoring
	}

	pub fn monitor_problem(&self) -> Option<&str> {
		self.monitor_problem.as_deref()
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

	pub fn channel_mix(&self) -> Option<ChannelMix> {
		let channel_count = self
			.engine
			.as_ref()
			.map(|engine| engine.details().input_format.channel_count)
			.or_else(|| self.endpoint(self.settings.input.as_ref())?.channel_count)?;
		Some(ChannelMix::saved_or_equal(
			self.settings.channel_mix.as_ref(),
			channel_count,
		))
	}

	pub fn take_waveform_span(&mut self) -> Option<WaveformSpan> {
		self.engine.as_mut()?.controls_mut().take_waveform_span()
	}

	pub fn spectra_mut(&mut self) -> Option<&mut Spectra> {
		Some(self.engine.as_mut()?.controls_mut().spectra_mut())
	}

	pub fn set_monitor_volume(&mut self, volume: MonitorVolume, is_final: bool) {
		self.settings.monitor_volume = volume;
		if let Some(engine) = &self.engine {
			engine.controls().set_monitor_volume(volume);
		}
		if is_final {
			self.save_settings();
		}
	}

	pub fn select_signal_view(&mut self, signal_view: SignalView) {
		self.settings.signal_view = signal_view;
		self.save_settings();
	}

	pub fn set_mixed_input_hidden(&mut self, is_hidden: bool) {
		self.settings.is_mixed_input_hidden = is_hidden;
		self.save_settings();
	}

	pub fn select_spectrogram_tap(&mut self, signal_tap: SignalTap) {
		self.settings.spectrogram_tap = signal_tap;
		self.save_settings();
	}

	pub fn log_update_check(
		&mut self,
		outcome: &Result<UpdateCheck, UpdateCheckError>,
	) {
		match outcome {
			Ok(UpdateCheck::UpToDate) => self.log("app is up to date", &[]),
			Ok(UpdateCheck::Available(release)) => {
				self.log("update available", &[("tag", &release.tag)]);
			},
			Err(error) => {
				self.log(
					"could not check for updates",
					&[("error", &format!("{error:?}"))],
				);
			},
		}
	}

	pub fn shut_down(&mut self) {
		self.engine = None;
		self.log("app exited", &[]);
	}

	/// Windows ends the streams during sleep.
	pub fn follow_resume(&mut self) {
		self.log("windows resumed", &[]);
		self.refresh_endpoints();
	}

	/// Returns whether the window must render again.
	pub fn poll(&mut self) -> bool {
		let was_running = self.engine().is_some();
		let has_endpoint_change =
			self.watcher.as_ref().is_some_and(EndpointWatcher::take_change);
		if has_endpoint_change {
			self.follow_endpoint_change();
		}
		let has_volume_change = self.follow_volume_changes();
		self.keep_windows_mute();
		let format_changes =
			self.watcher.as_ref().map_or_default(EndpointWatcher::take_format_changes);
		let has_format_change = !format_changes.is_empty();
		if has_format_change {
			self.follow_format_changes(&format_changes);
		}
		let (failure, monitor_failure) = match &mut self.engine {
			Some(engine) => {
				engine.controls_mut().chain_mut().release_removed_effects();
				(engine.failure(), engine.monitor_failure())
			},
			None => (None, None),
		};
		self.follow_plugin_changes();
		if let Some(failure) = failure
			&& !matches!(self.status, RouteStatus::Failed(_))
		{
			self.status = RouteStatus::Failed(failure.to_string());
			self.log("route failed", &[("error", &failure)]);
		}
		if let Some(failure) = monitor_failure
			&& self.monitor_problem.is_none()
		{
			self.monitor_problem = Some(failure.to_string());
			self.log("monitoring failed", &[("error", &failure)]);
		}
		was_running
			|| has_volume_change
			|| has_endpoint_change
			|| has_format_change
			|| self.engine().is_some()
	}

	pub fn refresh_endpoints(&mut self) {
		if self.load_endpoints() {
			self.restart_route();
		}
	}

	pub fn select_input(&mut self, input: EndpointId) {
		self.settings.input = Some(input);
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

	pub fn select_output(&mut self, output: EndpointId) {
		self.settings.output = Some(output);
		self.save_settings_and_restart();
	}

	pub fn select_virtual_microphone(&mut self, virtual_microphone: EndpointId) {
		self.settings.virtual_microphone = Some(virtual_microphone);
		self.save_settings_and_restart();
	}

	pub fn set_channel_mix(&mut self, mix: ChannelMix, is_final: bool) {
		self.apply_channel_mix(&mix);
		self.settings.channel_mix = Some(mix);
		if is_final {
			self.save_settings();
		}
	}

	pub fn set_processing(&mut self, is_processing: bool) {
		self.is_processing = is_processing;
		self.apply_processing();
	}

	fn apply_channel_mix(&mut self, mix: &ChannelMix) {
		if let Some(engine) = self.engine()
			&& let Err(error) = engine.controls().set_channel_mix(mix)
		{
			self.show_notice(format!("Could not change the channel mix: {error}."));
		}
	}

	pub fn set_monitoring(&mut self, is_monitoring: bool) {
		self.is_monitoring = is_monitoring;
		self.apply_monitoring();
	}

	pub fn select_monitor(&mut self, monitor: Option<EndpointId>) {
		self.settings.monitor = monitor;
		self.save_settings();
		self.apply_monitoring();
	}

	pub fn open_sound_settings(&mut self) {
		if std::process::Command::new("control.exe")
			.arg(SOUND_CONTROL_PANEL_RECORDING_TAB)
			.spawn()
			.is_err()
		{
			self.show_notice(
				"Could not open the Sound settings of Windows.".to_owned(),
			);
		}
	}

	fn follow_endpoint_change(&mut self) {
		if !self.load_endpoints() {
			return;
		}
		self.refresh_defaults();
		if self.engine().is_some() {
			self.follow_monitor_change();
		} else {
			self.restart_route();
		}
	}

	/// Windows ends the streams of a device whose format changes.
	fn follow_format_changes(&mut self, endpoints: &[EndpointId]) {
		let route_endpoints =
			[self.settings.input.as_ref(), self.settings.output.as_ref()];
		if endpoints.iter().any(|endpoint| route_endpoints.contains(&Some(endpoint))) {
			self.log("device format changed", &[]);
			self.restart_route();
		} else if self.is_monitoring
			&& self
				.engine
				.as_ref()
				.and_then(Engine::monitor_endpoint)
				.is_some_and(|monitor| endpoints.contains(monitor))
		{
			self.log("monitor device format changed", &[]);
			self.apply_monitoring();
		}
	}

	fn load_endpoints(&mut self) -> bool {
		match list_endpoints() {
			Ok(endpoints) => {
				self.endpoints = endpoints;
				true
			},
			Err(error) => {
				self.engine = None;
				self.status = RouteStatus::Failed(error.to_string());
				self.log(
					"could not list the devices",
					&[("error", &format!("{error:?}"))],
				);
				false
			},
		}
	}

	fn refresh_defaults(&mut self) {
		self.default_playback = find_default_render_endpoint().ok().flatten();
		self.virtual_microphone_roles = self
			.microphone_endpoint(Microphone::Virtual)
			.and_then(|endpoint| read_default_microphone_roles(endpoint).ok())
			.unwrap_or_default();
	}

	fn save_settings_and_restart(&mut self) {
		self.save_settings();
		self.restart_route();
	}

	fn restart_route(&mut self) {
		// The old streams release their devices before the new streams open them.
		self.engine = None;
		let default_capture = find_default_capture_endpoint().ok().flatten();
		let saved = SavedRoute {
			input: self.settings.input.as_ref(),
			output: self.settings.output.as_ref(),
			virtual_microphone: self.settings.virtual_microphone.as_ref(),
		};
		let selection = select_route(saved, &self.endpoints, default_capture.as_ref());
		match selection {
			Ok(selection) => {
				self.remember_selection(&selection);
				self.start_engine(&selection);
			},
			Err(blocker) => {
				self.log("route blocked", &[("reason", &blocker)]);
				if blocker == RouteBlocker::OutputNotSelected {
					self.log_output_hardware_ids();
				}
				self.status = RouteStatus::Blocked(blocker);
			},
		}
		self.refresh_defaults();
		self.apply_monitoring();
		self.apply_frozen_volumes();
		if self.settings.is_output_muted {
			self.apply_windows_mute(true);
		}
	}

	fn selected_monitor(&self) -> Option<Result<EndpointId, MonitorBlocker>> {
		let output = self.settings.output.as_ref()?;
		Some(select_monitor(
			self.settings.monitor.as_ref(),
			self.default_playback.as_ref(),
			output,
			&self.endpoints,
		))
	}

	fn apply_monitoring(&mut self) {
		self.monitor_problem = None;
		let monitor = self.selected_monitor();
		let Some(engine) = &mut self.engine else {
			return;
		};
		engine.stop_monitor();
		if !self.is_monitoring {
			return;
		}
		self.monitor_problem = match monitor {
			Some(Ok(monitor)) => {
				engine.start_monitor(&monitor).err().map(|error| error.to_string())
			},
			Some(Err(blocker)) => Some(blocker.to_string()),
			None => None,
		};
		if let Some(problem) = self.monitor_problem.clone() {
			self.log("could not start monitoring", &[("error", &problem)]);
		}
	}

	fn follow_monitor_change(&mut self) {
		if !self.is_monitoring {
			return;
		}
		let monitor = self.selected_monitor().and_then(Result::ok);
		let is_playing = self.engine.as_ref().is_some_and(|engine| {
			engine.monitor_failure().is_none()
				&& engine.monitor_endpoint() == monitor.as_ref()
		});
		if monitor.is_none() || !is_playing {
			self.apply_monitoring();
		}
	}

	fn remember_selection(&mut self, selection: &RouteSelection) {
		let is_saved = self.settings.input.as_ref() == Some(&selection.input)
			&& self.settings.output.as_ref() == Some(&selection.output)
			&& self.settings.virtual_microphone == selection.virtual_microphone;
		if !is_saved {
			self.settings.input = Some(selection.input.clone());
			self.settings.output = Some(selection.output.clone());
			self.settings.virtual_microphone.clone_from(&selection.virtual_microphone);
			self.save_settings();
		}
	}

	/// No VB-CABLE was found. The hardware IDs show which driver each output device
	/// has.
	fn log_output_hardware_ids(&mut self) {
		let hardware_ids = self
			.endpoints_in(EndpointDirection::Render)
			.flat_map(|endpoint| endpoint.adapter.iter())
			.flat_map(|adapter| adapter.hardware_ids.iter())
			.cloned()
			.collect::<Vec<_>>()
			.join(", ");
		self.log("no vb-cable found", &[("hardware_ids", &hardware_ids)]);
	}

	fn start_engine(&mut self, selection: &RouteSelection) {
		let route = EngineRoute {
			input: selection.input.clone(),
			capture_mode: self.settings.capture_mode,
			output: selection.output.clone(),
			block_size: self.settings.block_size,
			channel_mix: self.settings.channel_mix.clone(),
			is_output_muted: self.settings.is_output_muted,
		};
		match Engine::start(&route) {
			Ok(engine) => {
				let details = engine.details();
				self.log(
					"route started",
					&[
						("capture_mode", &format!("{:?}", details.active_capture_mode)),
						("input_format", &format!("{:?}", details.input_format)),
						("output_format", &format!("{:?}", details.output_format)),
						("block_size", &details.block_size.sample_count()),
					],
				);
				engine.controls().set_monitor_volume(self.settings.monitor_volume);
				self.engine = Some(engine);
				self.status = RouteStatus::Running;
				let outcome = self.edit_chain(|editor, chain| match chain {
					Some(chain) => editor.rebuild(chain),
					None => Ok(()),
				});
				self.show_error(outcome);
				self.apply_processing();
			},
			Err(error) => {
				self.log("could not start the route", &[("error", &error)]);
				self.status = RouteStatus::Failed(error.to_string());
			},
		}
	}

	fn apply_processing(&mut self) {
		let Some(engine) = &mut self.engine else {
			return;
		};
		let outcome =
			engine.controls_mut().chain_mut().set_processing(self.is_processing);
		self.show_error(outcome);
	}

	fn show_error(&mut self, outcome: Result<(), impl std::fmt::Display>) {
		if let Err(error) = outcome {
			self.show_notice(error.to_string());
		}
	}

	fn show_notice(&mut self, text: String) {
		self.log("notice shown", &[("text", &text)]);
		self.notice = Some(text);
	}

	fn log(&mut self, message: &str, fields: &[(&str, &dyn std::fmt::Display)]) {
		if let Some(log) = &mut self.log {
			log.write(message, fields);
		}
	}

	fn save_settings(&mut self) {
		let Some(settings_file) = &self.settings_file else {
			return;
		};
		if let Err(error) = settings_file.save(&self.settings) {
			self.show_notice(format!("Could not save the settings: {error}"));
		}
	}
}
