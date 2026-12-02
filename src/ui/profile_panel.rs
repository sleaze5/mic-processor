//! The profile strip of the chain: the selection of the profile, and the forms that
//! create, duplicate, rename, copy, and delete profiles.

use gpui::{AnyElement, Context, Div, Entity, Subscription, Window, div, prelude::*};
use mic_processor::profiles::ProfileError;

use super::controls::{
	Panel, SelectOption, SelectSetup, button, chain_stage, icon, muted_text, select,
};
use super::text_field::{TextField, TextFieldEvent};
use super::{MainWindow, SelectId, icons, theme};

#[derive(Clone, Copy, PartialEq, Eq)]
enum ProfileAction {
	Create,
	Duplicate,
	Rename,
	CopyTo,
	Delete,
}

/// What the user still fills in before a profile changes.
pub(super) struct ProfileForm {
	action: ProfileAction,
	/// The name, for an action that needs one.
	name: Option<(Entity<TextField>, Subscription)>,
	/// The profile whose sound a copy replaces.
	target: Option<String>,
	error: Option<String>,
}

impl MainWindow {
	pub(super) fn render_profile(
		&self,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Panel {
		let action_button =
			|id: &'static str, label: &'static str, action: ProfileAction| {
				button(id, label).on_click(cx.listener(
					move |main_window, _, window, cx| {
						main_window.open_profile_form(action, window, cx);
					},
				))
			};
		let has_others = self.controller.profile_names().len() > 1;
		let actions = div()
			.flex()
			.flex_wrap()
			.items_center()
			.gap_2()
			.child(action_button("profile-create", "Create", ProfileAction::Create))
			.child(action_button(
				"profile-duplicate",
				"Duplicate",
				ProfileAction::Duplicate,
			))
			.child(action_button("profile-rename", "Rename", ProfileAction::Rename))
			.when(has_others, |row| {
				row.child(action_button(
					"profile-copy",
					"Copy to",
					ProfileAction::CopyTo,
				))
				.child(action_button(
					"profile-delete",
					"Delete",
					ProfileAction::Delete,
				))
			});
		let header = div()
			.flex()
			.flex_wrap()
			.items_center()
			.justify_between()
			.gap_x_4()
			.gap_y_2()
			.min_h(theme::PANEL_HEADER_HEIGHT)
			.py_1()
			.child(
				div()
					.flex()
					.items_center()
					.gap_2()
					.child(icon(&self.icon_font, icons::PROFILE, theme::text_muted()))
					.child(
						div()
							.text_sm()
							.font_weight(gpui::FontWeight::SEMIBOLD)
							.child("Profile"),
					)
					.child(
						div()
							.ml_2()
							.w(theme::PROFILE_WIDTH)
							.child(self.render_profile_select(window, cx)),
					),
			)
			.child(actions);
		let panel = chain_stage(header);
		match &self.profile_form {
			Some(form) => panel.child(self.render_profile_form(form, window, cx)),
			None => panel,
		}
	}

	fn render_profile_select(
		&self,
		window: &Window,
		cx: &mut Context<Self>,
	) -> AnyElement {
		let names = self.controller.profile_names().to_vec();
		let current = self.controller.profile_name();
		let setup = SelectSetup {
			id: "profile-select".into(),
			selected_label: current.to_owned().into(),
			selected_detail: None,
			selected_index: names.iter().position(|name| name == current),
			options: names.iter().map(|name| name_option(name)).collect(),
			empty_text: "No profiles.",
			open_menu: self.open_menu_of(SelectId::Profile),
			opens_upward: false,
			icon_font: self.icon_font.clone(),
		};
		select(
			setup,
			move |main_window: &mut Self, event, window, cx| {
				if let Some(index) = main_window.follow_select_event(
					SelectId::Profile,
					event,
					window,
					cx,
				) {
					main_window.profile_form = None;
					main_window.select_profile(&names[index]);
				}
			},
			window,
			cx,
		)
	}

	/// Switches the sound, and forgets what the UI remembers of the old effects.
	pub(super) fn select_profile(&mut self, name: &str) {
		self.value_edit = None;
		self.controller.select_profile(name);
		self.forget_effects();
	}

	fn forget_effects(&mut self) {
		self.is_custom_mix = false;
		self.expanded_effects.clear();
		self.selected_bands.clear();
		self.parameter_track_bounds.clear();
		self.equalizer_bounds.clear();
	}

	fn open_profile_form(
		&mut self,
		action: ProfileAction,
		window: &mut Window,
		cx: &mut Context<Self>,
	) {
		let current = self.controller.profile_name().to_owned();
		let name = match action {
			ProfileAction::Create => Some(String::new()),
			ProfileAction::Duplicate => Some(format!("{current} copy")),
			ProfileAction::Rename => Some(current.clone()),
			ProfileAction::CopyTo | ProfileAction::Delete => None,
		};
		let name = name.map(|name| {
			let field = cx.new(|cx| TextField::new(name, window, cx));
			let subscription =
				cx.subscribe(&field, |main_window, _, event: &TextFieldEvent, cx| {
					match event {
						TextFieldEvent::Submit => main_window.submit_profile_form(cx),
						TextFieldEvent::Cancel => main_window.profile_form = None,
					}
					cx.notify();
				});
			(field, subscription)
		});
		let target = self
			.controller
			.profile_names()
			.iter()
			.find(|name| **name != current)
			.cloned();
		self.profile_form = Some(ProfileForm { action, name, target, error: None });
		cx.notify();
	}

	fn submit_profile_form(&mut self, cx: &mut Context<Self>) {
		let Some(form) = &self.profile_form else {
			return;
		};
		self.value_edit = None;
		let name = form
			.name
			.as_ref()
			.map(|(field, _)| field.read(cx).text().to_owned())
			.unwrap_or_default();
		let (action, target) = (form.action, form.target.clone());
		let outcome: Result<(), ProfileError> = match action {
			ProfileAction::Create => self.controller.create_profile(&name),
			ProfileAction::Duplicate => self.controller.duplicate_profile(&name),
			ProfileAction::Rename => self.controller.rename_profile(&name),
			ProfileAction::Delete => self.controller.delete_profile(),
			ProfileAction::CopyTo => match target {
				Some(target) => self.controller.copy_profile_to(&target),
				None => Ok(()),
			},
		};
		match outcome {
			Ok(()) => {
				self.profile_form = None;
				if !matches!(action, ProfileAction::Rename | ProfileAction::CopyTo) {
					self.forget_effects();
				}
			},
			Err(error) => {
				if let Some(form) = &mut self.profile_form {
					form.error = Some(error.to_string());
				}
			},
		}
		cx.notify();
	}

	fn render_profile_form(
		&self,
		form: &ProfileForm,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Div {
		let current = self.controller.profile_name();
		let (explanation, submit_label) = match form.action {
			ProfileAction::Create => {
				("The new profile starts without effects.".to_owned(), "Create profile")
			},
			ProfileAction::Duplicate => {
				(format!("Copies the sound of {current}."), "Duplicate profile")
			},
			ProfileAction::Rename => (String::new(), "Rename profile"),
			ProfileAction::CopyTo => (
				format!(
					"Replaces the sound of this profile with that of {current}. You cannot undo it."
				),
				"Copy to profile",
			),
			ProfileAction::Delete => {
				(format!("Deletes {current}. You cannot undo it."), "Delete profile")
			},
		};
		let input = match (form.action, &form.name) {
			(ProfileAction::CopyTo, _) => {
				Some(self.render_copy_target(form.target.as_deref(), window, cx))
			},
			(_, Some((field, _))) => Some(field.clone().into_any_element()),
			(_, None) => None,
		};
		div()
			.flex()
			.flex_col()
			.gap_2()
			.child(
				div()
					.flex()
					.flex_wrap()
					.items_center()
					.gap_2()
					.children(
						input.map(|input| div().w(theme::PROFILE_WIDTH).child(input)),
					)
					.child(button("profile-submit", submit_label).on_click(
						cx.listener(|main_window, _, _, cx| {
							main_window.submit_profile_form(cx);
						}),
					))
					.child(button("profile-cancel", "Cancel").on_click(cx.listener(
						|main_window, _, _, cx| {
							main_window.profile_form = None;
							cx.notify();
						},
					)))
					.when(!explanation.is_empty(), |row| {
						row.child(muted_text(explanation))
					}),
			)
			.children(
				form.error
					.clone()
					.map(|error| muted_text(error).text_color(theme::warning())),
			)
	}

	fn render_copy_target(
		&self,
		target: Option<&str>,
		window: &Window,
		cx: &mut Context<Self>,
	) -> AnyElement {
		let current = self.controller.profile_name();
		let names: Vec<String> = self
			.controller
			.profile_names()
			.iter()
			.filter(|name| *name != current)
			.cloned()
			.collect();
		let setup = SelectSetup {
			id: "copy-target".into(),
			selected_label: target.unwrap_or_default().to_owned().into(),
			selected_detail: None,
			selected_index: names.iter().position(|name| Some(name.as_str()) == target),
			options: names.iter().map(|name| name_option(name)).collect(),
			empty_text: "No other profiles.",
			open_menu: self.open_menu_of(SelectId::CopyTarget),
			opens_upward: false,
			icon_font: self.icon_font.clone(),
		};
		select(
			setup,
			move |main_window: &mut Self, event, window, cx| {
				if let Some(index) = main_window.follow_select_event(
					SelectId::CopyTarget,
					event,
					window,
					cx,
				) && let Some(form) = &mut main_window.profile_form
				{
					form.target = Some(names[index].clone());
				}
			},
			window,
			cx,
		)
	}
}

fn name_option(name: &str) -> SelectOption {
	SelectOption { label: name.to_owned().into(), ..SelectOption::default() }
}
