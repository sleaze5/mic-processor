use mic_processor::profiles::{
	DEFAULT_PROFILE_NAME, ImportReport, NamedProfile, Profile, ProfileEffect,
	ProfileError, ProfileLibrary, export_profiles, parse_profiles,
};

use super::RouteController;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportScope {
	Current,
	All,
}

pub struct ImportSource {
	pub text: String,
	pub file_name: Option<String>,
}

impl RouteController {
	pub fn profile_names(&self) -> &[String] {
		&self.profile_names
	}

	pub fn profile_name(&self) -> &str {
		self.chain_editor.profile_name()
	}

	/// The effects of each profile, in the order of the names.
	pub fn profile_chains(&self) -> Vec<Vec<ProfileEffect>> {
		let library = self.chain_editor.library();
		self.profile_names
			.iter()
			.map(|name| {
				let profile = if name == self.chain_editor.profile_name() {
					self.chain_editor.profile()
				} else {
					library.map_or_default(|library| library.load(name))
				};
				profile.effects
			})
			.collect()
	}

	pub fn select_profile(&mut self, name: &str) {
		let outcome =
			self.edit_chain(|editor, chain| editor.switch(name.to_owned(), chain));
		self.show_error(outcome);
		self.remember_profile();
	}

	pub fn create_profile(&mut self) {
		let outcome =
			self.create_and_select_profile("New profile", &Profile::default());
		self.show_error(outcome);
	}

	pub fn duplicate_profile(&mut self) {
		let base = format!("{} copy", self.chain_editor.profile_name());
		let profile = self.chain_editor.profile();
		let outcome = self.create_and_select_profile(&base, &profile);
		self.show_error(outcome);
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
		let report = self
			.chain_editor
			.save()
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

	fn create_and_select_profile(
		&mut self,
		base_name: &str,
		profile: &Profile,
	) -> Result<(), ProfileError> {
		let Some(library) = self.chain_editor.library() else {
			return Ok(());
		};
		// The current profile has no file before its first change.
		self.chain_editor.save()?;
		let name = library.create(&library.find_unused_name(base_name), profile)?;
		self.select_profile(&name);
		Ok(())
	}

	pub fn rename_profile(&mut self, name: &str) -> Result<(), ProfileError> {
		let Some(library) = self.chain_editor.library() else {
			return Ok(());
		};
		self.chain_editor.save()?;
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

	pub(super) fn refresh_profile_names(&mut self) {
		self.profile_names =
			self.chain_editor.library().map_or_default(ProfileLibrary::names);
		let current = self.chain_editor.profile_name().to_owned();
		if !self.profile_names.contains(&current) {
			self.profile_names.push(current);
			self.profile_names.sort_by_key(|name| name.to_lowercase());
		}
	}

	/// Profiles before version 6 held the channel mix. Only the mix of the current
	/// profile moves, and saving the profile removes it from the file.
	pub(super) fn move_channel_mix_into_settings(&mut self) {
		let Some(mix) = self.chain_editor.take_channel_mix_before_version_6() else {
			return;
		};
		if self.settings.channel_mix.is_none() {
			self.settings.channel_mix = Some(mix);
			self.save_settings();
		}
		self.save_profile();
	}
}
