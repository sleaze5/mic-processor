use std::fs;
use std::path::{Path, PathBuf};

use gpui::{
	ClipboardItem, Context, Div, Entity, PathPromptOptions, Subscription, Window, div,
	prelude::*,
};
use mic_processor::profiles::ImportReport;

use super::controls::{Tone, button, muted_text, option_button, primary_button, toned_text};
use super::help::Help;
use super::text_field::{TextField, TextFieldEvent};
use super::{MainWindow, theme};
use crate::app::{ExportScope, ImportSource, RouteController};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ProfileAction {
	Rename,
	Reset,
	Delete,
	Export(ExportScope),
	Import,
}

const EXPORT_SCOPES: [(ExportScope, &str, &str); 2] = [
	(ExportScope::Current, "This profile", "Exports only the selected profile."),
	(ExportScope::All, "All profiles", "Exports every profile, such as for a backup."),
];

struct FormMessage {
	text: String,
	tone: Tone,
}

pub(super) struct ProfileForm {
	action: ProfileAction,
	name: Option<(Entity<TextField>, Subscription)>,
	message: Option<FormMessage>,
}

impl MainWindow {
	pub(super) fn select_profile(&mut self, name: &str) {
		self.controller.select_profile(name);
		self.forget_sound();
	}

	pub(super) fn create_profile_with(
		&mut self,
		create: impl FnOnce(&mut RouteController),
		cx: &mut Context<Self>,
	) {
		create(&mut self.controller);
		self.forget_sound();
		cx.notify();
	}

	pub(super) fn is_profile_form_open(&self, action: ProfileAction) -> bool {
		self.profile_form.as_ref().is_some_and(|form| {
			matches!(
				(form.action, action),
				(ProfileAction::Export(_), ProfileAction::Export(_))
			) || form.action == action
		})
	}

	pub(super) fn open_profile_form(
		&mut self,
		action: ProfileAction,
		window: &mut Window,
		cx: &mut Context<Self>,
	) {
		let name = matches!(action, ProfileAction::Rename).then(|| {
			let name = self.controller.profile_name().to_owned();
			let field =
				cx.new(|cx| TextField::new("Name of the profile", name, window, cx));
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
		let name = form
			.name
			.as_ref()
			.map_or_default(|(field, _)| field.read(cx).text().to_owned());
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

	pub(super) fn render_profile_form(&self, cx: &Context<Self>) -> Option<Div> {
		let form = self.profile_form.as_ref()?;
		let current = self.controller.profile_name();
		let content = match form.action {
			ProfileAction::Export(scope) => self.render_export_form(scope, cx),
			ProfileAction::Import => render_import_form(cx),
			ProfileAction::Rename | ProfileAction::Reset | ProfileAction::Delete => {
				render_change_form(form, current, cx)
			},
		};
		let message = form
			.message
			.as_ref()
			.map(|message| toned_text(message.text.clone(), message.tone));
		Some(
			div()
				.flex()
				.flex_none()
				.flex_col()
				.gap_2()
				.px(theme::PANE_PADDING)
				.py_2()
				.border_b_1()
				.border_color(theme::separator())
				.bg(theme::row_hover())
				.child(content)
				.children(message),
		)
	}

	fn render_export_form(&self, scope: ExportScope, cx: &Context<Self>) -> Div {
		let explanation = match scope {
			ExportScope::Current => format!(
				"Exports {} as JSON, which this app imports on any computer.",
				self.controller.profile_name()
			),
			ExportScope::All => format!(
				"Exports all {} profiles as one JSON file.",
				self.controller.profile_names().len()
			),
		};
		let scopes = EXPORT_SCOPES.map(|(option, label, description)| {
			option_button(label, label, option == scope)
				.help(Help::new(label, description))
				.on_click(cx.listener(move |main_window, _, _, cx| {
					if let Some(form) = &mut main_window.profile_form {
						form.action = ProfileAction::Export(option);
						form.message = None;
					}
					cx.notify();
				}))
		});
		form_row()
			.child(div().flex().gap_1().children(scopes))
			.child(primary_button("export-save", "Save as file").on_click(cx.listener(
				move |main_window, _, _, cx| main_window.save_export(scope, cx),
			)))
			.child(button("export-copy", "Copy as JSON").on_click(cx.listener(
				move |main_window, _, _, cx| main_window.copy_export(scope, cx),
			)))
			.child(cancel_button(cx))
			.child(muted_text(explanation))
	}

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
					// The import selected the new profile but keeps the form.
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

fn render_import_form(cx: &Context<MainWindow>) -> Div {
	form_row()
		.child(primary_button("import-open", "Open files").on_click(cx.listener(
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

fn render_change_form(
	form: &ProfileForm,
	current: &str,
	cx: &Context<MainWindow>,
) -> Div {
	let (explanation, submit_label) = match form.action {
		ProfileAction::Reset => (
			format!("Removes every effect of {current}. You cannot undo it."),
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
		.children(input.map(|input| div().w(theme::PROFILE_NAME_WIDTH).child(input)))
		.child(primary_button("profile-submit", submit_label).on_click(cx.listener(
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

fn cancel_button(cx: &Context<MainWindow>) -> impl IntoElement {
	button("profile-cancel", "Cancel").on_click(cx.listener(|main_window, _, _, cx| {
		main_window.profile_form = None;
		cx.notify();
	}))
}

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

fn list_names(names: &[String]) -> String {
	match names {
		[name] => name.clone(),
		[first, second] => format!("{first} and {second}"),
		[first, second, third] => format!("{first}, {second}, and {third}"),
		_ => format!("{} profiles", names.len()),
	}
}

fn documents_directory() -> PathBuf {
	std::env::var_os("USERPROFILE")
		.map_or_default(|profile| PathBuf::from(profile).join("Documents"))
}

fn with_json_extension(path: PathBuf) -> PathBuf {
	if path.extension().is_some() { path } else { path.with_extension("json") }
}

fn display_file_name(path: &Path) -> String {
	path.file_name().map_or_else(
		|| path.display().to_string(),
		|name| name.to_string_lossy().into_owned(),
	)
}
