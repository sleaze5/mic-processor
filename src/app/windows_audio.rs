use std::collections::BTreeSet;

use mic_processor::endpoints::{
	DefaultRoles, EndpointId, EndpointListError, EndpointVolume, FrozenVolume,
	MuteKeeper, VolumeState, set_default_microphone, unmute_endpoint,
};

use super::RouteController;

/// A microphone whose volume and mute in Windows the route card shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Microphone {
	Input,
	Virtual,
}

impl RouteController {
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

	pub(super) fn endpoint_volume_mut(
		&mut self,
		microphone: Microphone,
	) -> &mut Option<EndpointVolume> {
		match microphone {
			Microphone::Input => &mut self.input_volume,
			Microphone::Virtual => &mut self.virtual_microphone_volume,
		}
	}

	/// The roles for which Windows uses the virtual microphone as its default.
	pub fn virtual_microphone_roles(&self) -> DefaultRoles {
		self.virtual_microphone_roles
	}

	/// `None` when the device is missing or Windows refused its volume.
	pub fn volume_state(&self, microphone: Microphone) -> Option<VolumeState> {
		self.endpoint_volume(microphone).map(EndpointVolume::state)
	}

	fn endpoint_volume(&self, microphone: Microphone) -> Option<&EndpointVolume> {
		match microphone {
			Microphone::Input => self.input_volume.as_ref(),
			Microphone::Virtual => self.virtual_microphone_volume.as_ref(),
		}
	}

	pub fn frozen_volume(&self, microphone: Microphone) -> FrozenVolume {
		match microphone {
			Microphone::Input => self.settings.input_frozen,
			Microphone::Virtual => self.settings.virtual_microphone_frozen,
		}
	}

	pub(super) fn frozen_volume_mut(
		&mut self,
		microphone: Microphone,
	) -> &mut FrozenVolume {
		match microphone {
			Microphone::Input => &mut self.settings.input_frozen,
			Microphone::Virtual => &mut self.settings.virtual_microphone_frozen,
		}
	}

	/// While muted, the input device, the output device, and the virtual microphone
	/// stay muted at zero volume, also when another app changes them. Unmuting
	/// restores the volume that each had.
	pub(super) fn apply_windows_mute(&mut self, is_muted: bool) {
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
				self.log(
					"could not change the mute",
					&[("error", &format!("{error:?}"))],
				);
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

	pub(super) fn keep_windows_mute(&mut self) {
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

	/// While frozen, dragging moves the frozen volume along.
	pub fn set_volume(&mut self, microphone: Microphone, percent: f32, is_final: bool) {
		let percent = percent.clamp(0.0, 100.0);
		let frozen = self.frozen_volume_mut(microphone);
		if frozen.volume_percent.is_some() {
			frozen.volume_percent = Some(percent);
		}
		let frozen = *frozen;
		let outcome = self.endpoint_volume_mut(microphone).as_mut().map(|volume| {
			volume.set_frozen(frozen);
			volume.set_volume_scalar(percent / 100.0)
		});
		if let Some(Err(error)) = outcome {
			self.log(
				"could not change the volume",
				&[("error", &format!("{error:?}"))],
			);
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
		let outcome = self.endpoint_volume_mut(microphone).as_mut().map(|volume| {
			volume.set_frozen(frozen);
			volume.set_muted(is_muted)
		});
		if let Some(Err(error)) = outcome {
			self.log(
				"could not change the windows mute",
				&[("error", &format!("{error:?}"))],
			);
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

	/// Makes the virtual microphone the default microphone of Windows.
	pub fn set_default_microphone(&mut self) {
		let Some(endpoint) = self.microphone_endpoint(Microphone::Virtual).cloned()
		else {
			return;
		};
		match set_default_microphone(&endpoint) {
			Ok(roles) => {
				self.log(
					"default microphone set",
					&[("is_every_role", &roles.is_every_role())],
				);
				self.refresh_defaults();
				if roles.is_every_role() {
					self.notice = None;
				} else {
					self.show_notice(
						"Windows refused some roles. Set the default microphone in Sound settings."
							.to_owned(),
					);
				}
			},
			Err(error) => self.show_notice(error.to_string()),
		}
	}

	/// Follows the endpoints of the route. The mute keeps the devices muted at zero
	/// volume, so the frozen values wait for the unmute.
	pub(super) fn apply_frozen_volumes(&mut self) {
		let is_muted = self.settings.is_output_muted;
		for microphone in [Microphone::Input, Microphone::Virtual] {
			let endpoint = self.microphone_endpoint(microphone).cloned();
			let frozen = if is_muted {
				FrozenVolume::default()
			} else {
				self.frozen_volume(microphone)
			};
			let current = self.endpoint_volume_mut(microphone).take();
			let (volume, failure) = follow_volume(current, endpoint, frozen);
			*self.endpoint_volume_mut(microphone) = volume;
			if let Some(error) = failure {
				self.log(
					"could not follow the volume",
					&[("error", &format!("{error:?}"))],
				);
			}
		}
	}

	/// Returns whether a volume or a mute changed.
	pub(super) fn follow_volume_changes(&mut self) -> bool {
		let mut has_changed = false;
		for volume in [&mut self.input_volume, &mut self.virtual_microphone_volume]
			.into_iter()
			.flatten()
		{
			has_changed |= volume.follow_changes();
		}
		has_changed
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
