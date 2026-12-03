//! The profile strip of the chain: the selection of the profile, its actions, and
//! the forms of the actions that need a name or a confirmation.

use gpui::{AnyElement, Context, Div, Entity, Subscription, Window, div, prelude::*};
use mic_processor::profiles::is_default;

use super::controls::{
	Panel, SelectOption, SelectSetup, button, chain_stage, disabled_button, icon,
	muted_text, select,
};
use super::text_field::{TextField, TextFieldEvent};
use crate::app::RouteController;

use super::{EffectPanels, MainWindow, SelectId, icons, theme};

/// An action that the user completes in a form.
#[derive(Clone, Copy)]
enum ProfileAction {
	Rename,
	Reset,
	Delete,
}

/// What the user still fills in or confirms before a profile changes.
pub(super) struct ProfileForm {
	action: ProfileAction,
	/// The name, for an action that needs one.
	name: Option<(Entity<TextField>, Subscription)>,
	error: Option<String>,
}

impl MainWindow {
	pub(super) fn render_profile(
		&self,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Panel {
		let form_button =
			|id: &'static str, label: &'static str, action: ProfileAction| {
				button(id, label).on_click(cx.listener(
					move |main_window, _, window, cx| {
						main_window.open_profile_form(action, window, cx);
					},
				))
			};
		let is_default = is_default(self.controller.profile_name());
		let actions = div()
			.flex()
			.flex_wrap()
			.items_center()
			.gap_2()
			.child(button("profile-create", "Create").on_click(cx.listener(
				|main_window, _, _, cx| {
					main_window
						.create_profile_with(RouteController::create_profile, cx);
				},
			)))
			.child(button("profile-duplicate", "Duplicate").on_click(cx.listener(
				|main_window, _, _, cx| {
					main_window
						.create_profile_with(RouteController::duplicate_profile, cx);
				},
			)))
			.child(if is_default {
				disabled_button(
					"profile-rename-disabled",
					"Rename",
					"The default profile keeps its name",
				)
				.into_any_element()
			} else {
				form_button("profile-rename", "Rename", ProfileAction::Rename)
					.into_any_element()
			})
			.child(form_button("profile-reset", "Reset", ProfileAction::Reset))
			.child(if is_default {
				disabled_button(
					"profile-delete-disabled",
					"Delete",
					"The default profile cannot be deleted",
				)
				.into_any_element()
			} else {
				form_button("profile-delete", "Delete", ProfileAction::Delete)
					.into_any_element()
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
			Some(form) => panel.child(self.render_profile_form(form, cx)),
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
			should_open_upward: false,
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
					main_window.select_profile(&names[index]);
				}
			},
			window,
			cx,
		)
	}

	/// Switches the sound, and forgets what the UI remembers of the old sound.
	pub(super) fn select_profile(&mut self, name: &str) {
		self.controller.select_profile(name);
		self.forget_sound();
	}

	/// Creates a profile at once and selects it.
	fn create_profile_with(
		&mut self,
		create: impl FnOnce(&mut RouteController),
		cx: &mut Context<Self>,
	) {
		create(&mut self.controller);
		self.forget_sound();
		cx.notify();
	}

	/// Forgets the edits and the panels of the sound that the profile replaced.
	fn forget_sound(&mut self) {
		self.value_edit = None;
		self.profile_form = None;
		self.is_custom_mix = false;
		self.effect_panels = EffectPanels::default();
	}

	fn open_profile_form(
		&mut self,
		action: ProfileAction,
		window: &mut Window,
		cx: &mut Context<Self>,
	) {
		let name = matches!(action, ProfileAction::Rename).then(|| {
			let name = self.controller.profile_name().to_owned();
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
		self.profile_form = Some(ProfileForm { action, name, error: None });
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
		let action = form.action;
		let outcome = match action {
			ProfileAction::Rename => self.controller.rename_profile(&name),
			ProfileAction::Reset => self.controller.reset_profile(),
			ProfileAction::Delete => self.controller.delete_profile(),
		};
		match outcome {
			Ok(()) => match action {
				ProfileAction::Rename => self.profile_form = None,
				ProfileAction::Reset | ProfileAction::Delete => self.forget_sound(),
			},
			Err(error) => {
				if let Some(form) = &mut self.profile_form {
					form.error = Some(error.to_string());
				}
			},
		}
		cx.notify();
	}

	fn render_profile_form(&self, form: &ProfileForm, cx: &mut Context<Self>) -> Div {
		let current = self.controller.profile_name();
		let (explanation, submit_label) = match form.action {
			ProfileAction::Rename => (String::new(), "Rename profile"),
			ProfileAction::Reset => (
				format!(
					"Removes every effect and the channel mix of {current}. You cannot undo it."
				),
				"Reset profile",
			),
			ProfileAction::Delete => {
				(format!("Deletes {current}. You cannot undo it."), "Delete profile")
			},
		};
		let input = form.name.as_ref().map(|(field, _)| field.clone());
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
}

fn name_option(name: &str) -> SelectOption {
	SelectOption { label: name.to_owned().into(), ..SelectOption::default() }
}
