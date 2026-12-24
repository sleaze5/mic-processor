use gpui::{Context, Div, FocusHandle, KeyDownEvent, Role, Stateful, Window, prelude::*};
use mic_processor::settings::{Shortcut, ShortcutModifiers};

use super::assets::Icon;
use super::controls::{icon_button, pane_row, row_icon};
use super::help::{Explained, Help};
use super::keyboard::Control;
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
	/// The keys. A click records other ones.
	pub(super) fn render_mute_shortcut(&self, cx: &Context<Self>) -> Div {
		const NAME: &str = "Mute shortcut";
		let mark = row_icon(NAME, Icon::Keyboard);
		if self.shortcut_recorder.is_recording {
			return pane_row(mark, self.render_recorded_keys(cx)).child(
				icon_button("mute-shortcut-cancel", Icon::Close, "Cancel").on_click(
					cx.listener(|main_window, _, _, cx| {
						main_window.stop_recording_shortcut();
						cx.notify();
					}),
				),
			);
		}
		let shortcut = self.controller.settings().mute_shortcut.as_ref();
		let (text, color) = match shortcut {
			Some(shortcut) => (shortcut.to_string(), theme::text()),
			None => ("Record a mute shortcut".to_owned(), theme::text_muted()),
		};
		let keys = Control::new(
			"mute-shortcut-record",
			Role::Button,
			"Record the mute shortcut",
			|keys| {
				shortcut_face(keys)
					.aria_value(text.clone())
					.border_color(theme::field_border())
					.bg(theme::field())
					.hover(|keys| keys.border_color(theme::field_border_hover()))
					.cursor_pointer()
					.text_color(color)
					.child(text)
			},
		)
		.help(Help::new(
			NAME,
			format!("{SHORTCUT_HELP} Click it, and then press the new keys."),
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
		pane_row(mark, keys).children(remove)
	}

	fn render_recorded_keys(&self, cx: &Context<Self>) -> Explained {
		const TEXT: &str = "Press the keys";
		let help = Help::new(
			"Record the mute shortcut",
			"Press the new keys. Escape keeps the old ones.",
		);
		Explained::new("mute-shortcut-keys", help, |keys| {
			shortcut_face(keys)
				.role(Role::Label)
				.aria_label(TEXT)
				.track_focus(&self.shortcut_recorder.focus)
				.on_key_down(cx.listener(|main_window, event, _, cx| {
					main_window.follow_shortcut_key(event, cx);
				}))
				.border_color(theme::accent())
				.bg(theme::field_changing())
				.text_color(theme::text_muted())
				.child(TEXT)
		})
	}

	pub(super) fn shortcut_problem(&self) -> Option<String> {
		self.shortcut_recorder.problem.clone()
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

fn shortcut_face(keys: Stateful<Div>) -> Stateful<Div> {
	keys.flex()
		.flex_1()
		.min_w_0()
		.items_center()
		.h(theme::CONTROL_HEIGHT)
		.px_2()
		.border_1()
		.rounded(theme::RADIUS)
		.whitespace_nowrap()
		.overflow_hidden()
}
