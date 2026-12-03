//! The profile strip of the chain: the selection of the profile, its actions, and
//! the forms of the actions that need a name, a confirmation, or a file.

use std::fs;
use std::path::{Path, PathBuf};

use gpui::{
	AnyElement, ClipboardItem, Context, Div, Entity, PathPromptOptions, Subscription,
	Window, div, prelude::*,
};
use mic_processor::profiles::{ImportReport, is_default};

use super::controls::{
	Panel, SelectOption, SelectSetup, Tone, button, chain_stage, disabled_button, icon,
	muted_text, segmented, select, toned_text,
};
use super::text_field::{TextField, TextFieldEvent};
use crate::app::{ExportScope, ImportSource, RouteController};

use super::{EffectPanels, MainWindow, SelectId, icons, theme};

/// An action that the user completes in a form.
#[derive(Clone, Copy)]
enum ProfileAction {
	Rename,
	Reset,
	Delete,
	Export(ExportScope),
	Import,
}

const EXPORT_SCOPES: [ExportScope; 2] = [ExportScope::Current, ExportScope::All];
const EXPORT_SCOPE_LABELS: [&str; 2] = ["This profile", "All profiles"];

/// The outcome of the last action of a form.
struct FormMessage {
	text: String,
	tone: Tone,
}

/// What the user still fills in or confirms before a profile changes.
pub(super) struct ProfileForm {
	action: ProfileAction,
	/// The name, for an action that needs one.
	name: Option<(Entity<TextField>, Subscription)>,
	message: Option<FormMessage>,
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
			})
			.child(div().w_px().h_4().mx_1().bg(theme::control_border()))
			.child(form_button("profile-import", "Import", ProfileAction::Import))
			.child(form_button(
				"profile-export",
				"Export",
				ProfileAction::Export(ExportScope::Current),
			));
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
		self.profile_form = Some(ProfileForm { action, name, message: None });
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
			ProfileAction::Export(_) | ProfileAction::Import => return,
		};
		match outcome {
			Ok(()) => match action {
				ProfileAction::Rename => self.profile_form = None,
				ProfileAction::Reset | ProfileAction::Delete => self.forget_sound(),
				ProfileAction::Export(_) | ProfileAction::Import => {},
			},
			Err(error) => self.show_form_message(error.to_string(), Tone::Warning),
		}
		cx.notify();
	}

	fn render_profile_form(&self, form: &ProfileForm, cx: &mut Context<Self>) -> Div {
		let current = self.controller.profile_name();
		let content = match form.action {
			ProfileAction::Export(scope) => self.render_export_form(scope, cx),
			ProfileAction::Import => render_import_form(cx),
			ProfileAction::Rename | ProfileAction::Reset | ProfileAction::Delete => {
				render_change_form(form, current, cx)
			},
		};
		div().flex().flex_col().gap_2().child(content).children(
			form.message
				.as_ref()
				.map(|message| toned_text(message.text.clone(), message.tone)),
		)
	}

	fn render_export_form(&self, scope: ExportScope, cx: &mut Context<Self>) -> Div {
		let explanation = match scope {
			ExportScope::Current => format!(
				"Saves {} as JSON, which this app imports on any computer.",
				self.controller.profile_name()
			),
			ExportScope::All => format!(
				"Saves all {} profiles as one JSON file, such as for a backup.",
				self.controller.profile_names().len()
			),
		};
		form_row()
			.child(segmented(
				"export-scope",
				&EXPORT_SCOPE_LABELS,
				EXPORT_SCOPES.iter().position(|option| *option == scope),
				|main_window: &mut Self, index, cx| {
					if let Some(form) = &mut main_window.profile_form {
						form.action = ProfileAction::Export(EXPORT_SCOPES[index]);
						form.message = None;
					}
					cx.notify();
				},
				cx,
			))
			.child(button("export-save", "Save as file").on_click(cx.listener(
				move |main_window, _, _, cx| main_window.save_export(scope, cx),
			)))
			.child(button("export-copy", "Copy as JSON").on_click(cx.listener(
				move |main_window, _, _, cx| main_window.copy_export(scope, cx),
			)))
			.child(cancel_button(cx))
			.child(muted_text(explanation))
	}

	/// Asks for a file, and saves the export in it.
	fn save_export(&mut self, scope: ExportScope, cx: &mut Context<Self>) {
		let text = self.controller.export_profiles(scope);
		let suggested_name = match scope {
			ExportScope::Current => format!("{}.json", self.controller.profile_name()),
			ExportScope::All => "Mic Processor profiles.json".to_owned(),
		};
		let path =
			cx.prompt_for_new_path(&documents_directory(), Some(&suggested_name));
		cx.spawn(async move |this, cx| {
			let Ok(Ok(Some(path))) = path.await else {
				return;
			};
			let path = with_json_extension(path);
			let message = match fs::write(&path, text) {
				Ok(()) => FormMessage {
					text: format!("Saved {}.", display_file_name(&path)),
					tone: Tone::Good,
				},
				Err(error) => FormMessage {
					text: format!(
						"Could not save {}: {error}. Try again.",
						display_file_name(&path)
					),
					tone: Tone::Warning,
				},
			};
			this.update(cx, |main_window, cx| {
				main_window.show_form_message(message.text, message.tone);
				cx.notify();
			})
			.ok();
		})
		.detach();
	}

	fn copy_export(&mut self, scope: ExportScope, cx: &mut Context<Self>) {
		cx.write_to_clipboard(ClipboardItem::new_string(
			self.controller.export_profiles(scope),
		));
		let copied = match scope {
			ExportScope::Current => self.controller.profile_name().to_owned(),
			ExportScope::All => "all profiles".to_owned(),
		};
		self.show_form_message(
			format!("Copied {copied} as JSON. Paste it into a file or a message."),
			Tone::Good,
		);
		cx.notify();
	}

	/// Asks for one or more files, and imports the profiles that they hold.
	fn open_import_files(cx: &mut Context<Self>) {
		let paths = cx.prompt_for_paths(PathPromptOptions {
			files: true,
			directories: false,
			multiple: true,
			prompt: Some("Import".into()),
		});
		cx.spawn(async move |this, cx| {
			let Ok(Ok(Some(paths))) = paths.await else {
				return;
			};
			let sources: Result<Vec<ImportSource>, String> = paths
				.iter()
				.map(|path| {
					fs::read_to_string(path)
						.map(|text| ImportSource {
							text,
							file_name: path
								.file_stem()
								.map(|stem| stem.to_string_lossy().into_owned()),
						})
						.map_err(|error| {
							format!(
								"Could not open {}: {error}. Try again.",
								display_file_name(path)
							)
						})
				})
				.collect();
			this.update(cx, |main_window, cx| {
				match sources {
					Ok(sources) => main_window.import(&sources),
					Err(error) => main_window.show_form_message(error, Tone::Warning),
				}
				cx.notify();
			})
			.ok();
		})
		.detach();
	}

	fn paste_import(&mut self, cx: &mut Context<Self>) {
		match cx.read_from_clipboard().and_then(|item| item.text()) {
			Some(text) => self.import(&[ImportSource { text, file_name: None }]),
			None => self.show_form_message(
				"The clipboard holds no text. Copy the JSON of an export first."
					.to_owned(),
				Tone::Warning,
			),
		}
		cx.notify();
	}

	fn import(&mut self, sources: &[ImportSource]) {
		match self.controller.import_profiles(sources) {
			Ok(report) => {
				if report.imported.len() == 1 {
					// The import selected the new profile, so the panels of the old
					// sound go, and the form stays for its result.
					let form = self.profile_form.take();
					self.forget_sound();
					self.profile_form = form;
				}
				let tone =
					if report.imported.is_empty() { Tone::Neutral } else { Tone::Good };
				self.show_form_message(describe_import(&report), tone);
			},
			Err(error) => self.show_form_message(error, Tone::Warning),
		}
	}

	fn show_form_message(&mut self, text: String, tone: Tone) {
		if let Some(form) = &mut self.profile_form {
			form.message = Some(FormMessage { text, tone });
		}
	}
}

fn render_import_form(cx: &mut Context<MainWindow>) -> Div {
	form_row()
		.child(button("import-open", "Open files").on_click(cx.listener(
			|_, _, _, cx| MainWindow::open_import_files(cx),
		)))
		.child(button("import-paste", "Paste JSON").on_click(cx.listener(
			|main_window, _, _, cx| main_window.paste_import(cx),
		)))
		.child(cancel_button(cx))
		.child(muted_text(
			"Adds the profiles of an export. A taken name gets a number, and a profile with the same sound is skipped.",
		))
}

/// The form of Rename, Reset, or Delete.
fn render_change_form(
	form: &ProfileForm,
	current: &str,
	cx: &mut Context<MainWindow>,
) -> Div {
	let (explanation, submit_label) = match form.action {
		ProfileAction::Reset => (
			format!(
				"Removes every effect and the channel mix of {current}. You cannot undo it."
			),
			"Reset profile",
		),
		ProfileAction::Delete => {
			(format!("Deletes {current}. You cannot undo it."), "Delete profile")
		},
		ProfileAction::Rename | ProfileAction::Export(_) | ProfileAction::Import => {
			(String::new(), "Rename profile")
		},
	};
	let input = form.name.as_ref().map(|(field, _)| field.clone());
	form_row()
		.children(input.map(|input| div().w(theme::PROFILE_WIDTH).child(input)))
		.child(button("profile-submit", submit_label).on_click(cx.listener(
			|main_window, _, _, cx| {
				main_window.submit_profile_form(cx);
			},
		)))
		.child(cancel_button(cx))
		.when(!explanation.is_empty(), |row| row.child(muted_text(explanation)))
}

fn form_row() -> Div {
	div().flex().flex_wrap().items_center().gap_2()
}

fn cancel_button(cx: &mut Context<MainWindow>) -> impl IntoElement {
	button("profile-cancel", "Cancel").on_click(cx.listener(|main_window, _, _, cx| {
		main_window.profile_form = None;
		cx.notify();
	}))
}

/// Names the profiles that an import added and skipped, such as "Imported Stream
/// 2. Skipped Default, which has the same sound."
fn describe_import(report: &ImportReport) -> String {
	let mut sentences = Vec::new();
	if !report.imported.is_empty() {
		sentences.push(format!("Imported {}.", list_names(&report.imported)));
	}
	if !report.unchanged.is_empty() {
		let verb = if report.unchanged.len() == 1 { "has" } else { "have" };
		sentences.push(format!(
			"Skipped {}, which already {verb} the same sound.",
			list_names(&report.unchanged)
		));
	}
	sentences.join(" ")
}

/// Up to 3 names, such as "Stream, Podcast, and Music", or a count for more.
fn list_names(names: &[String]) -> String {
	match names {
		[name] => name.clone(),
		[first, second] => format!("{first} and {second}"),
		[first, second, third] => format!("{first}, {second}, and {third}"),
		_ => format!("{} profiles", names.len()),
	}
}

/// The folder of the user's documents, where Windows file dialogs usually start.
fn documents_directory() -> PathBuf {
	std::env::var_os("USERPROFILE")
		.map(|profile| PathBuf::from(profile).join("Documents"))
		.unwrap_or_default()
}

/// A file name without an extension gets `.json`, so that the import finds it.
fn with_json_extension(path: PathBuf) -> PathBuf {
	if path.extension().is_some() { path } else { path.with_extension("json") }
}

fn display_file_name(path: &Path) -> String {
	path.file_name().map_or_else(
		|| path.display().to_string(),
		|name| name.to_string_lossy().into_owned(),
	)
}

fn name_option(name: &str) -> SelectOption {
	SelectOption { label: name.to_owned().into(), ..SelectOption::default() }
}
