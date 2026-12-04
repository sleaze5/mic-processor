use std::collections::BTreeSet;

use mic_processor::dsp::{EffectKind, EffectState};
use mic_processor::endpoints::{
	Cable, DefaultRoles, Endpoint, EndpointDirection, EndpointId, EndpointListError,
	EndpointVolume, EndpointWatcher, FrozenVolume, MonitorBlocker, MuteKeeper,
	RouteBlocker, RouteSelection, VolumeState, find_default_capture_endpoint,
	find_default_render_endpoint, find_vb_audio_cables, list_endpoints,
	read_default_microphone_roles, select_monitor, select_route,
	set_default_microphone, unmute_endpoint,
};
use mic_processor::engine::{
	BlockSize, CaptureMode, ChainController, ChainError, ChannelMix, Engine,
	EngineRoute, MonitorVolume, Spectra, WaveformSpan,
};
use mic_processor::logging::Log;
use mic_processor::profiles::{
	DEFAULT_PROFILE_NAME, ImportReport, NamedProfile, Profile, ProfileError,
	ProfileLibrary, export_profiles, parse_profiles,
};
use mic_processor::settings::{Settings, SettingsFile, Shortcut, SignalView};

use crate::chain_editor::{ChainEditor, ChainedEffect, EffectKey};
use crate::startup;

const SOUND_CONTROL_PANEL_RECORDING_TAB: &str = "mmsys.cpl,,1";

pub enum RouteStatus {
	Running,
	Blocked(RouteBlocker),
	Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportScope {
	Current,
	All,
}

/// A microphone whose volume, mute, and default roles in Windows the route card
/// shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Microphone {
	Input,
	Virtual,
}

#[derive(Default)]
struct WindowsMicrophone {
	volume: Option<EndpointVolume>,
	default_roles: DefaultRoles,
}

pub struct ImportSource {
	pub text: String,
	pub file_name: Option<String>,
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
	input_microphone: WindowsMicrophone,
	virtual_microphone: WindowsMicrophone,
	mute_keepers: Vec<MuteKeeper>,
	log: Option<Log>,
}

impl RouteController {
	pub fn new() -> Self {
		let settings_file = SettingsFile::in_app_data();
		let settings =
			settings_file.as_ref().map(SettingsFile::load).unwrap_or_default();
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
			input_microphone: WindowsMicrophone::default(),
			virtual_microphone: WindowsMicrophone::default(),
			mute_keepers: Vec::new(),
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

	pub fn microphone_endpoint(&self, microphone: Microphone) -> Option<&EndpointId> {
		match microphone {
			Microphone::Input => self.settings.input.as_ref(),
			Microphone::Virtual => self
				.settings
				.cable
				.as_ref()
				.and_then(|cable| cable.virtual_microphone.as_ref()),
		}
	}

	fn windows_microphone(&self, microphone: Microphone) -> &WindowsMicrophone {
		match microphone {
			Microphone::Input => &self.input_microphone,
			Microphone::Virtual => &self.virtual_microphone,
		}
	}

	fn windows_microphone_mut(
		&mut self,
		microphone: Microphone,
	) -> &mut WindowsMicrophone {
		match microphone {
			Microphone::Input => &mut self.input_microphone,
			Microphone::Virtual => &mut self.virtual_microphone,
		}
	}

	pub fn default_roles(&self, microphone: Microphone) -> DefaultRoles {
		self.windows_microphone(microphone).default_roles
	}

	/// `None` when the device is missing or Windows refused its volume.
	pub fn volume_state(&self, microphone: Microphone) -> Option<VolumeState> {
		self.windows_microphone(microphone).volume.as_ref().map(EndpointVolume::state)
	}

	pub fn frozen_volume(&self, microphone: Microphone) -> FrozenVolume {
		match microphone {
			Microphone::Input => self.settings.input_frozen,
			Microphone::Virtual => self.settings.virtual_microphone_frozen,
		}
	}

	fn frozen_volume_mut(&mut self, microphone: Microphone) -> &mut FrozenVolume {
		match microphone {
			Microphone::Input => &mut self.settings.input_frozen,
			Microphone::Virtual => &mut self.settings.virtual_microphone_frozen,
		}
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

	/// While muted, the input device, the output device, and the virtual microphone
	/// stay muted at zero volume, also when another app changes them. Unmuting
	/// restores the volume that each had.
	fn apply_windows_mute(&mut self, is_muted: bool) {
		let endpoints: Vec<EndpointId> = if is_muted {
			self.settings
				.input
				.iter()
				.cloned()
				.chain(
					self.settings
						.cable
						.iter()
						.flat_map(|cable| {
							[
								Some(cable.output.clone()),
								cable.virtual_microphone.clone(),
							]
						})
						.flatten(),
				)
				.collect()
		} else {
			Vec::new()
		};
		let mut failed = Vec::new();
		let (kept, released): (Vec<MuteKeeper>, Vec<MuteKeeper>) =
			std::mem::take(&mut self.mute_keepers)
				.into_iter()
				.partition(|keeper| endpoints.contains(keeper.endpoint()));
		self.mute_keepers = kept;
		let mut released: BTreeSet<EndpointId> =
			released.iter().map(|keeper| keeper.endpoint().clone()).collect();
		if !is_muted {
			released.extend(self.settings.volumes_before_mute.keys().cloned());
		}
		for endpoint in released {
			let volume_percent = self.settings.volumes_before_mute.remove(&endpoint);
			if let Err(error) = unmute_endpoint(
				&endpoint,
				volume_percent.map(|percent| percent / 100.0),
			) {
				failed.push((endpoint, error));
			}
		}
		for endpoint in &endpoints {
			if self.mute_keepers.iter().any(|keeper| keeper.endpoint() == endpoint) {
				continue;
			}
			match MuteKeeper::start(endpoint) {
				Ok(keeper) => {
					// A volume from before a restart while muted stays.
					self.settings
						.volumes_before_mute
						.entry(endpoint.clone())
						.or_insert(keeper.volume_before() * 100.0);
					self.mute_keepers.push(keeper);
				},
				Err(error) => failed.push((endpoint.clone(), error)),
			}
		}
		self.save_settings();
		self.apply_frozen_volumes();
		if failed.is_empty() {
			return;
		}
		let names: Vec<String> = failed
			.iter()
			.map(|(endpoint, error)| {
				self.log("could not change the mute", &[("error", error)]);
				self.endpoint(Some(endpoint)).map_or_else(
					|| "the output device".to_owned(),
					|endpoint| endpoint.name.clone(),
				)
			})
			.collect();
		let action = if is_muted { "mute" } else { "unmute" };
		self.show_notice(format!(
			"Could not {action} {} in Windows. The app still controls its own output. Try again.",
			names.join(" and ")
		));
	}

	fn keep_windows_mute(&mut self) {
		let remuted: Vec<EndpointId> = self
			.mute_keepers
			.iter_mut()
			.filter_map(|keeper| {
				keeper.follow_changes().then(|| keeper.endpoint().clone())
			})
			.collect();
		for endpoint in remuted {
			self.log("muted again", &[("endpoint", &endpoint.as_str())]);
		}
	}

	pub fn set_mute_shortcut(&mut self, shortcut: Option<Shortcut>) {
		self.settings.mute_shortcut = shortcut;
		self.save_settings();
	}

	/// While frozen, dragging moves the frozen volume along.
	pub fn set_volume(&mut self, microphone: Microphone, percent: f32, is_final: bool) {
		let percent = percent.clamp(0.0, 100.0);
		let frozen = self.frozen_volume_mut(microphone);
		if frozen.volume_percent.is_some() {
			frozen.volume_percent = Some(percent);
		}
		let frozen = *frozen;
		let outcome =
			self.windows_microphone_mut(microphone).volume.as_mut().map(|volume| {
				volume.set_frozen(frozen);
				volume.set_volume_scalar(percent / 100.0)
			});
		if let Some(Err(error)) = outcome {
			self.log("could not change the volume", &[("error", &error)]);
		}
		if is_final {
			self.save_settings();
		}
	}

	pub fn set_windows_muted(&mut self, microphone: Microphone, is_muted: bool) {
		let frozen = self.frozen_volume_mut(microphone);
		if frozen.is_muted.is_some() {
			frozen.is_muted = Some(is_muted);
		}
		let frozen = *frozen;
		self.save_settings();
		let outcome =
			self.windows_microphone_mut(microphone).volume.as_mut().map(|volume| {
				volume.set_frozen(frozen);
				volume.set_muted(is_muted)
			});
		if let Some(Err(error)) = outcome {
			self.log("could not change the windows mute", &[("error", &error)]);
		}
	}

	/// Freezes the current volume, or lets it change again.
	pub fn freeze_volume(&mut self, microphone: Microphone, is_frozen: bool) {
		let current = self.volume_state(microphone);
		self.frozen_volume_mut(microphone).volume_percent = if is_frozen {
			current.map(|state| (state.volume_scalar * 100.0).round())
		} else {
			None
		};
		self.save_settings();
		self.apply_frozen_volumes();
	}

	/// Freezes the current mute, or lets it change again.
	pub fn freeze_windows_mute(&mut self, microphone: Microphone, is_frozen: bool) {
		let current = self.volume_state(microphone);
		self.frozen_volume_mut(microphone).is_muted =
			if is_frozen { current.map(|state| state.is_muted) } else { None };
		self.save_settings();
		self.apply_frozen_volumes();
	}

	pub fn set_default_microphone(&mut self, microphone: Microphone) {
		let Some(endpoint) = self.microphone_endpoint(microphone).cloned() else {
			return;
		};
		match set_default_microphone(&endpoint) {
			Ok(roles) => {
				self.log(
					"default microphone set",
					&[("is_every_role", &roles.is_every_role())],
				);
				self.refresh_defaults();
				self.notice = (!roles.is_every_role()).then(|| {
					"Windows refused some roles. Set the default microphone in Sound settings."
						.to_owned()
				});
			},
			Err(error) => self.show_notice(error.to_string()),
		}
	}

	/// Follows the endpoints of the route. The mute keeps the devices muted at zero
	/// volume, so the frozen values wait for the unmute.
	fn apply_frozen_volumes(&mut self) {
		let is_muted = self.settings.is_output_muted;
		for microphone in [Microphone::Input, Microphone::Virtual] {
			let endpoint = self.microphone_endpoint(microphone).cloned();
			let frozen = if is_muted {
				FrozenVolume::default()
			} else {
				self.frozen_volume(microphone)
			};
			let current = self.windows_microphone_mut(microphone).volume.take();
			let (volume, failure) = follow_volume(current, endpoint, frozen);
			self.windows_microphone_mut(microphone).volume = volume;
			if let Some(error) = failure {
				self.log("could not follow the volume", &[("error", &error)]);
			}
		}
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
		Some(
			self.settings
				.channel_mix
				.clone()
				.filter(|mix| mix.channel_count() == channel_count)
				.unwrap_or_else(|| ChannelMix::equal(channel_count)),
		)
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

	pub fn shut_down(&mut self) {
		self.engine = None;
		self.log("app exited", &[]);
	}

	/// Windows ends the streams during sleep.
	pub fn follow_resume(&mut self) {
		self.log("windows resumed", &[]);
		if self.load_endpoints() {
			self.restart_route();
		}
	}

	/// Returns whether the window must render again.
	pub fn poll(&mut self) -> bool {
		let was_running = self.engine().is_some();
		let has_endpoint_change =
			self.watcher.as_ref().is_some_and(EndpointWatcher::take_change);
		if has_endpoint_change {
			self.follow_endpoint_change();
		}
		let mut has_volume_change = false;
		for microphone in [&mut self.input_microphone, &mut self.virtual_microphone] {
			if let Some(volume) = &mut microphone.volume {
				has_volume_change |= volume.follow_changes();
			}
		}
		self.keep_windows_mute();
		let format_changes = self
			.watcher
			.as_ref()
			.map(EndpointWatcher::take_format_changes)
			.unwrap_or_default();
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
		let cable = find_vb_audio_cables(&self.endpoints)
			.into_iter()
			.find(|cable| cable.output == output)
			.unwrap_or(Cable { output, virtual_microphone: None });
		self.settings.cable = Some(cable);
		self.save_settings_and_restart();
	}

	pub fn set_channel_mix(&mut self, mix: ChannelMix, should_save: bool) {
		self.apply_channel_mix(&mix);
		self.settings.channel_mix = Some(mix);
		if should_save {
			self.save_settings();
		}
	}

	pub fn set_processing(&mut self, is_processing: bool) {
		self.is_processing = is_processing;
		self.apply_processing();
	}

	pub fn profile_names(&self) -> &[String] {
		&self.profile_names
	}

	pub fn profile_name(&self) -> &str {
		self.chain_editor.profile_name()
	}

	pub fn select_profile(&mut self, name: &str) {
		let outcome =
			self.edit_chain(|editor, chain| editor.switch(name.to_owned(), chain));
		self.show_chain_error(outcome);
		self.remember_profile();
	}

	fn apply_channel_mix(&mut self, mix: &ChannelMix) {
		if let Some(engine) = self.engine()
			&& let Err(error) = engine.controls().set_channel_mix(mix)
		{
			self.show_notice(format!("Could not change the channel mix: {error}."));
		}
	}

	pub fn create_profile(&mut self) {
		let outcome = self.create_and_select_profile("Profile", &Profile::default());
		self.show_profile_error(outcome);
	}

	pub fn duplicate_profile(&mut self) {
		let base = format!("{} copy", self.chain_editor.profile_name());
		let profile = self.chain_editor.profile();
		let outcome = self.create_and_select_profile(&base, &profile);
		self.show_profile_error(outcome);
	}

	pub fn export_profiles(&mut self, scope: ExportScope) -> String {
		let current = NamedProfile {
			name: self.chain_editor.profile_name().to_owned(),
			profile: self.chain_editor.profile(),
		};
		let profiles = match (scope, self.chain_editor.library()) {
			(ExportScope::All, Some(library)) => {
				let mut profiles = library.load_all();
				// The current profile has no file before its first change.
				match profiles.iter_mut().find(|named| named.name == current.name) {
					Some(saved) => *saved = current,
					None => profiles.push(current),
				}
				profiles
			},
			_ => vec![current],
		};
		self.log("profiles exported", &[("count", &profiles.len())]);
		export_profiles(&profiles)
	}

	pub fn import_profiles(
		&mut self,
		sources: &[ImportSource],
	) -> Result<ImportReport, String> {
		let mut profiles = Vec::new();
		for source in sources {
			let parsed = parse_profiles(&source.text, source.file_name.as_deref())
				.map_err(|error| match &source.file_name {
					Some(file_name) => format!("{file_name}: {error}"),
					None => error.to_string(),
				})?;
			profiles.extend(parsed);
		}
		let Some(library) = self.chain_editor.library() else {
			return Err(
				"Could not import the profiles, because the app has no data folder."
					.to_owned(),
			);
		};
		let report = library
			.save(self.chain_editor.profile_name(), &self.chain_editor.profile())
			.and_then(|()| library.import(&profiles))
			.map_err(|error| error.to_string())?;
		self.log(
			"profiles imported",
			&[
				("imported", &report.imported.len()),
				("unchanged", &report.unchanged.len()),
			],
		);
		self.refresh_profile_names();
		if let [name] = report.imported.as_slice() {
			self.select_profile(name);
		}
		Ok(report)
	}

	fn show_profile_error(&mut self, outcome: Result<(), ProfileError>) {
		if let Err(error) = outcome {
			self.show_notice(error.to_string());
		}
	}

	fn create_and_select_profile(
		&mut self,
		base_name: &str,
		profile: &Profile,
	) -> Result<(), ProfileError> {
		let Some(library) = self.chain_editor.library() else {
			return Ok(());
		};
		// The current profile has no file before its first change.
		library.save(self.chain_editor.profile_name(), &self.chain_editor.profile())?;
		let name = library.create(&library.find_unused_name(base_name), profile)?;
		self.select_profile(&name);
		Ok(())
	}

	pub fn rename_profile(&mut self, name: &str) -> Result<(), ProfileError> {
		let Some(library) = self.chain_editor.library() else {
			return Ok(());
		};
		library.save(self.chain_editor.profile_name(), &self.chain_editor.profile())?;
		let name = library.rename(self.chain_editor.profile_name(), name)?;
		self.chain_editor.set_profile_name(name);
		self.remember_profile();
		Ok(())
	}

	pub fn reset_profile(&mut self) -> Result<(), ProfileError> {
		let name = self.chain_editor.profile_name().to_owned();
		if let Some(library) = self.chain_editor.library() {
			library.save(&name, &Profile::default())?;
		}
		self.select_profile(&name);
		Ok(())
	}

	pub fn delete_profile(&mut self) -> Result<(), ProfileError> {
		if let Some(library) = self.chain_editor.library() {
			library.delete(self.chain_editor.profile_name())?;
			self.select_profile(DEFAULT_PROFILE_NAME);
		}
		Ok(())
	}

	fn remember_profile(&mut self) {
		self.settings.profile = Some(self.chain_editor.profile_name().to_owned());
		self.save_settings();
		self.refresh_profile_names();
	}

	fn refresh_profile_names(&mut self) {
		self.profile_names =
			self.chain_editor.library().map(ProfileLibrary::names).unwrap_or_default();
		let current = self.chain_editor.profile_name().to_owned();
		if !self.profile_names.contains(&current) {
			self.profile_names.push(current);
			self.profile_names.sort_by_key(|name| name.to_lowercase());
		}
	}

	/// Profiles before version 6 held the channel mix. Only the mix of the current
	/// profile moves, and saving the profile removes it from the file.
	fn move_channel_mix_into_settings(&mut self) {
		let Some(mix) = self.chain_editor.take_channel_mix_before_version_6() else {
			return;
		};
		if self.settings.channel_mix.is_none() {
			self.settings.channel_mix = Some(mix);
			self.save_settings();
		}
		self.save_profile();
	}

	pub fn effects(&self) -> &[ChainedEffect] {
		self.chain_editor.effects()
	}

	pub fn add_effect(&mut self, kind: EffectKind) -> Option<EffectKey> {
		let outcome = self.edit_chain(|editor, chain| editor.add(kind, chain));
		let key = outcome.as_ref().ok().copied();
		self.finish_chain_edit(outcome.map(|_| ()));
		key
	}

	pub fn remove_effect(&mut self, key: EffectKey) {
		let outcome = self.edit_chain(|editor, chain| editor.remove(key, chain));
		self.finish_chain_edit(outcome);
	}

	pub fn move_effect(&mut self, key: EffectKey, index: usize) {
		let outcome =
			self.edit_chain(|editor, chain| editor.move_to(key, index, chain));
		self.finish_chain_edit(outcome);
	}

	pub fn set_effect_bypassed(&mut self, key: EffectKey, is_bypassed: bool) {
		let outcome = self
			.edit_chain(|editor, chain| editor.set_bypassed(key, is_bypassed, chain));
		self.finish_chain_edit(outcome);
	}

	pub fn set_parameter(
		&mut self,
		key: EffectKey,
		parameter_index: usize,
		value: f32,
		is_final: bool,
	) {
		let Some(effect) = self.chain_editor.find(key) else {
			return;
		};
		effect.state.values().set(parameter_index, value);
		let can_change_latency =
			effect.state.values().parameters()[parameter_index].can_change_latency;
		if is_final {
			self.finish_parameter_change(key, can_change_latency);
		}
	}

	pub fn reset_effect(&mut self, key: EffectKey) {
		self.change_every_parameter(key, |state| state.values().reset_all());
	}

	pub fn apply_preset(&mut self, key: EffectKey, preset_index: usize) {
		self.change_every_parameter(key, |state| {
			if let Some(preset) = state.kind().presets().get(preset_index) {
				state.apply_preset(preset);
			}
		});
	}

	/// Preparing an effect again restarts its sound, so only a latency change does it.
	fn change_every_parameter(
		&mut self,
		key: EffectKey,
		change: impl FnOnce(&EffectState),
	) {
		let Some(effect) = self.chain_editor.find(key) else {
			return;
		};
		let latency_values = |state: &EffectState| -> Vec<u32> {
			let values = state.values();
			(0..values.parameters().len())
				.filter(|index| values.parameters()[*index].can_change_latency)
				.map(|index| values.get(index).to_bits())
				.collect()
		};
		let latency_values_before = latency_values(&effect.state);
		change(&effect.state);
		let has_changed_latency =
			latency_values(&effect.state) != latency_values_before;
		self.finish_parameter_change(key, has_changed_latency);
	}

	fn finish_parameter_change(&mut self, key: EffectKey, can_change_latency: bool) {
		let outcome = if can_change_latency {
			self.edit_chain(|editor, chain| editor.replace(key, chain))
		} else {
			Ok(())
		};
		self.finish_chain_edit(outcome);
	}

	fn edit_chain<T>(
		&mut self,
		edit: impl FnOnce(
			&mut ChainEditor,
			Option<&mut ChainController>,
		) -> Result<T, ChainError>,
	) -> Result<T, ChainError> {
		let chain = self
			.engine
			.as_mut()
			.filter(|engine| engine.failure().is_none())
			.map(|engine| engine.controls_mut().chain_mut());
		edit(&mut self.chain_editor, chain)
	}

	fn finish_chain_edit(&mut self, outcome: Result<(), ChainError>) {
		self.show_chain_error(outcome);
		self.save_profile();
	}

	fn save_profile(&mut self) {
		if let Err(error) = self.chain_editor.save() {
			self.show_notice(error.to_string());
		}
	}

	fn show_chain_error(&mut self, outcome: Result<(), ChainError>) {
		if let Err(error) = outcome {
			self.show_notice(error.to_string());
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
			self.notice =
				Some("Could not open the Sound settings of Windows.".to_owned());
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
		let route_endpoints = [
			self.settings.input.as_ref(),
			self.settings.cable.as_ref().map(|cable| &cable.output),
		];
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
				self.log("could not list the devices", &[("error", &error)]);
				false
			},
		}
	}

	fn refresh_defaults(&mut self) {
		self.default_playback = find_default_render_endpoint().ok().flatten();
		for microphone in [Microphone::Input, Microphone::Virtual] {
			let roles = self
				.microphone_endpoint(microphone)
				.and_then(|endpoint| read_default_microphone_roles(endpoint).ok())
				.unwrap_or_default();
			self.windows_microphone_mut(microphone).default_roles = roles;
		}
	}

	fn save_settings_and_restart(&mut self) {
		self.save_settings();
		self.restart_route();
	}

	fn restart_route(&mut self) {
		// The old streams release their devices before the new streams open them.
		self.engine = None;
		let default_capture = find_default_capture_endpoint().ok().flatten();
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
			Err(blocker) => {
				self.log("route blocked", &[("reason", &blocker)]);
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
		let cable = self.settings.cable.as_ref()?;
		Some(select_monitor(
			self.settings.monitor.as_ref(),
			self.default_playback.as_ref(),
			&cable.output,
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
						("block_size", &self.settings.block_size.sample_count()),
					],
				);
				engine.controls().set_monitor_volume(self.settings.monitor_volume);
				self.engine = Some(engine);
				self.status = RouteStatus::Running;
				let outcome = self.edit_chain(|editor, chain| match chain {
					Some(chain) => editor.rebuild(chain),
					None => Ok(()),
				});
				self.show_chain_error(outcome);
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
		if let Err(error) =
			engine.controls_mut().chain_mut().set_processing(self.is_processing)
		{
			self.show_notice(error.to_string());
		}
	}

	fn show_notice(&mut self, text: String) {
		self.log("notice shown", &[("text", &text)]);
		self.notice = Some(text);
	}

	pub fn log(&mut self, message: &str, fields: &[(&str, &dyn std::fmt::Display)]) {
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

/// Keeps the current volume when it already follows the endpoint.
fn follow_volume(
	current: Option<EndpointVolume>,
	endpoint: Option<EndpointId>,
	frozen: FrozenVolume,
) -> (Option<EndpointVolume>, Option<EndpointListError>) {
	match (current, endpoint) {
		(Some(mut volume), Some(endpoint)) if *volume.endpoint() == endpoint => {
			volume.set_frozen(frozen);
			(Some(volume), None)
		},
		(_, Some(endpoint)) => match EndpointVolume::start(&endpoint, frozen) {
			Ok(volume) => (Some(volume), None),
			Err(error) => (None, Some(error)),
		},
		(_, None) => (None, None),
	}
}
