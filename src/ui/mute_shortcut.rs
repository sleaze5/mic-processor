use gpui::{Context, Div, FocusHandle, KeyDownEvent, Window, div, prelude::*};
use mic_processor::settings::{Shortcut, ShortcutModifiers};

use super::controls::{Tone, button, field, muted_text, toned_text};
use super::{MainWindow, theme};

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
	pub(super) fn render_mute_shortcut(&self, cx: &mut Context<Self>) -> Div {
		let recorder = &self.shortcut_recorder;
		let shortcut = self.controller.settings().mute_shortcut.clone();
		let (text, color) = match (&shortcut, recorder.is_recording) {
			(_, true) => ("Press a shortcut".to_owned(), theme::text_muted()),
			(Some(shortcut), false) => (shortcut.to_string(), theme::text()),
			(None, false) => ("None".to_owned(), theme::text_muted()),
		};
		let keys = div()
			.id("mute-shortcut-keys")
			.track_focus(&recorder.focus)
			.on_key_down(cx.listener(|main_window, event, _, cx| {
				main_window.follow_shortcut_key(event, cx);
			}))
			.flex()
			.items_center()
			.w(theme::PROFILE_WIDTH)
			.h(theme::CONTROL_HEIGHT)
			.px_2()
			.rounded(theme::RADIUS)
			.border_1()
			.border_color(if recorder.is_recording {
				theme::focus_border()
			} else {
				theme::control_border()
			})
			.bg(theme::inset())
			.text_xs()
			.font_family(theme::MONOSPACE_FONT)
			.text_color(color)
			.child(text);
		let actions = if recorder.is_recording {
			div().child(button("mute-shortcut-cancel", "Cancel").on_click(cx.listener(
				|main_window, _, _, cx| {
					main_window.stop_recording_shortcut();
					cx.notify();
				},
			)))
		} else {
			div()
				.flex()
				.gap_2()
				.child(button("mute-shortcut-record", "Record shortcut").on_click(
					cx.listener(|main_window, _, window, cx| {
						main_window.start_recording_shortcut(window);
						cx.notify();
					}),
				))
				.when(shortcut.is_some(), |actions| {
					actions.child(
						button("mute-shortcut-remove", "Remove shortcut").on_click(
							cx.listener(|main_window, _, _, cx| {
								main_window.save_mute_shortcut(None);
								cx.notify();
							}),
						),
					)
				})
		};
		div()
			.flex()
			.flex_col()
			.gap_1()
			.child(field(
				"Mute shortcut",
				div()
					.flex()
					.flex_wrap()
					.items_center()
					.gap_2()
					.child(keys)
					.child(actions),
			))
			.child(match &recorder.problem {
				Some(problem) => toned_text(problem.clone(), Tone::Warning),
				None => muted_text(
					"Mutes or unmutes the output from any app, also while the window is hidden.",
				),
			})
	}

	/// Registers the saved shortcut, such as at start or after a recording.
	pub(super) fn register_mute_shortcut(&mut self) {
		let shortcut = self.controller.settings().mute_shortcut.clone();
		self.shortcut_recorder.problem = match (&self.tray, &shortcut) {
			(_, None) => None,
			(None, Some(_)) => Some(
				"The shortcut needs the tray icon, which Windows refused.".to_owned(),
			),
			(Some(tray), Some(shortcut)) => (!tray.set_mute_shortcut(Some(shortcut)))
				.then(|| {
					format!("Another app uses {shortcut}. Record another shortcut.")
				}),
		};
	}

	fn start_recording_shortcut(&mut self, window: &mut Window) {
		// The old shortcut would reach Windows instead of the window.
		if let Some(tray) = &self.tray {
			tray.set_mute_shortcut(None);
		}
		self.shortcut_recorder.is_recording = true;
		self.shortcut_recorder.problem = None;
		window.focus(&self.shortcut_recorder.focus);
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
		let previous = self.controller.settings().mute_shortcut.clone();
		self.controller.set_mute_shortcut(shortcut);
		self.shortcut_recorder.is_recording = false;
		self.register_mute_shortcut();
		if self.shortcut_recorder.problem.is_some() {
			// The refused shortcut gives way to the one that worked before.
			let problem = self.shortcut_recorder.problem.take();
			self.controller.set_mute_shortcut(previous);
			self.register_mute_shortcut();
			self.shortcut_recorder.problem = problem;
		}
	}
}
