use gpui::{Context, Div, FocusHandle, KeyDownEvent, Role, Window, div, prelude::*};
use mic_processor::settings::{Shortcut, ShortcutModifiers};

use super::assets::Icon;
use super::controls::{Tone, button, icon_button, toned_text};
use super::help::{Explained, Help};
use super::{MainWindow, theme};

pub(super) const SHORTCUT_HELP: &str = "Mutes or unmutes the output from any app, also while this window is hidden. The keys still reach the app in front.";

const MODIFIER_KEYS: [&str; 8] =
	["control", "ctrl", "alt", "shift", "platform", "win", "function", "capslock"];

pub(super) struct ShortcutRecorder {
	focus: FocusHandle,
	is_recording: bool,
	problem: Option<String>,
}

impl ShortcutRecorder {
	pub(super) fn new(focus: FocusHandle) -> Self {
		Self { focus, is_recording: false, problem: None }
	}
}

impl MainWindow {
	/// The keys, and the actions that change them.
	pub(super) fn render_mute_shortcut(&self, cx: &Context<Self>) -> Div {
		let recorder = &self.shortcut_recorder;
		let shortcut = self.controller.settings().mute_shortcut.as_ref();
		let (text, color) = match (shortcut, recorder.is_recording) {
			(_, true) => ("Press the keys".to_owned(), theme::text_muted()),
			(Some(shortcut), false) => (shortcut.to_string(), theme::text()),
			(None, false) => ("None".to_owned(), theme::text_low()),
		};
		let help = Help::new("Mute shortcut", SHORTCUT_HELP);
		let keys = Explained::new("mute-shortcut-keys", help, |keys| {
			keys.role(Role::Label)
				.aria_label(text.clone())
				.track_focus(&recorder.focus)
				.on_key_down(cx.listener(|main_window, event, _, cx| {
					main_window.follow_shortcut_key(event, cx);
				}))
				.flex_1()
				.min_w_0()
				.truncate()
				.when(recorder.is_recording, |keys| {
					keys.border_b_1().border_color(theme::accent())
				})
				.text_color(color)
				.child(text)
		});
		let row = div().flex().flex_1().min_w_0().items_center().gap_1().child(keys);
		if recorder.is_recording {
			return row.child(button("mute-shortcut-cancel", "Cancel").on_click(
				cx.listener(|main_window, _, _, cx| {
					main_window.stop_recording_shortcut();
					cx.notify();
				}),
			));
		}
		let record = button("mute-shortcut-record", "Record")
			.help(Help::new(
				"Record the mute shortcut",
				"Press the new keys after it. Escape keeps the old ones.",
			))
			.on_click(cx.listener(|main_window, _, window, cx| {
				main_window.start_recording_shortcut(window, cx);
				cx.notify();
			}));
		let remove = shortcut.is_some().then(|| {
			const REMOVE: &str = "Remove the mute shortcut";
			icon_button("mute-shortcut-remove", Icon::Close, REMOVE)
				.help(Help::new(REMOVE, "No key mutes the app then."))
				.on_click(cx.listener(|main_window, _, _, cx| {
					main_window.save_mute_shortcut(None);
					cx.notify();
				}))
		});
		row.child(record).children(remove)
	}

	pub(super) fn render_shortcut_problem(&self) -> Option<Div> {
		let problem = self.shortcut_recorder.problem.clone()?;
		Some(toned_text(problem, Tone::Warning))
	}

	pub(super) fn is_recording_shortcut(&self) -> bool {
		self.shortcut_recorder.is_recording
	}

	/// Watches for the saved shortcut, such as at start or after a recording.
	pub(super) fn register_mute_shortcut(&mut self) {
		let shortcut = self.controller.settings().mute_shortcut.clone();
		if let Some(hook) = &self.shortcut_hook {
			hook.set_mute_shortcut(shortcut.as_ref());
		}
		self.shortcut_recorder.problem =
			(self.shortcut_hook.is_none() && shortcut.is_some()).then(|| {
				"Windows refused to watch the keyboard. Restart the app to use the shortcut."
					.to_owned()
			});
	}

	fn start_recording_shortcut(
		&mut self,
		window: &mut Window,
		cx: &mut Context<Self>,
	) {
		// The old shortcut would mute the output while it is recorded again.
		if let Some(hook) = &self.shortcut_hook {
			hook.set_mute_shortcut(None);
		}
		self.shortcut_recorder.is_recording = true;
		self.shortcut_recorder.problem = None;
		window.focus(&self.shortcut_recorder.focus, cx);
	}

	fn stop_recording_shortcut(&mut self) {
		self.shortcut_recorder.is_recording = false;
		self.register_mute_shortcut();
	}

	fn follow_shortcut_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
		if !self.shortcut_recorder.is_recording {
			return;
		}
		cx.stop_propagation();
		let keystroke = &event.keystroke;
		if keystroke.key == "escape" {
			self.stop_recording_shortcut();
		} else if !MODIFIER_KEYS.contains(&keystroke.key.as_str()) {
			let modifiers = ShortcutModifiers {
				control: keystroke.modifiers.control,
				alt: keystroke.modifiers.alt,
				shift: keystroke.modifiers.shift,
				windows: keystroke.modifiers.platform,
			};
			match Shortcut::new(modifiers, &keystroke.key) {
				Ok(shortcut) => self.save_mute_shortcut(Some(shortcut)),
				Err(error) => self.shortcut_recorder.problem = Some(error.to_string()),
			}
		}
		cx.notify();
	}

	fn save_mute_shortcut(&mut self, shortcut: Option<Shortcut>) {
		self.controller.set_mute_shortcut(shortcut);
		self.shortcut_recorder.is_recording = false;
		self.register_mute_shortcut();
	}
}
