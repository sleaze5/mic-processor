use gpui::{AnyElement, Context, Div, Role, SharedString, div, prelude::*};

use super::controls::{
	Tone, button, disabled_control, field_face, muted_text, property_row, switch,
	switch_state, toggle_button, toggle_face, toned_text,
};
use super::help::Help;
use super::value_field::{NumberField, ValueId};
use super::{MainWindow, theme};
use crate::app::Microphone;

const HELD_BY_MUTE: &str =
	"Mute holds this device muted at 0% in Windows. Turn off Mute to change it.";

/// A state of the device that the app can hold.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Held {
	Volume,
	Mute,
}

impl MainWindow {
	/// The volume and the mute of a microphone in Windows.
	pub(super) fn render_windows_microphone(
		&mut self,
		microphone: Microphone,
		cx: &mut Context<Self>,
	) -> Vec<AnyElement> {
		if self.controller.microphone_endpoint(microphone).is_none() {
			return Vec::new();
		}
		if self.controller.volume_state(microphone).is_none() {
			let text = "Windows gives no volume for this device.";
			return vec![muted_text(text).into_any_element()];
		}
		vec![
			self.render_windows_volume(microphone, cx).into_any_element(),
			self.render_windows_mute(microphone, cx).into_any_element(),
		]
	}

	fn render_windows_volume(
		&mut self,
		microphone: Microphone,
		cx: &mut Context<Self>,
	) -> Div {
		let state = self.controller.volume_state(microphone).unwrap_or_default();
		let label = format!("Volume of {}", device_name(microphone));
		let control = if self.controller.is_output_muted() {
			let text = format!("{:.0} %", state.volume_scalar * 100.0);
			disabled_control(
				element_id("volume", microphone),
				Role::SpinButton,
				label,
				HELD_BY_MUTE,
				|control| control.flex_1().min_w_0().child(field_face(text)),
			)
			.into_any_element()
		} else {
			let id = ValueId::WindowsVolume(microphone);
			let help = self.help_of_value(id, label.clone());
			self.render_number(NumberField::new(id, label, help), cx)
		};
		property_row("Volume", theme::LABEL_WIDTH, control).child(self.render_freeze(
			Held::Volume,
			microphone,
			cx,
		))
	}

	fn render_windows_mute(&self, microphone: Microphone, cx: &Context<Self>) -> Div {
		let state = self.controller.volume_state(microphone).unwrap_or_default();
		let is_muted = state.is_muted;
		let id = element_id("muted", microphone);
		let label = format!("Muted {}", device_name(microphone));
		let control = if self.controller.is_output_muted() {
			disabled_control(id, Role::Switch, label, HELD_BY_MUTE, |control| {
				control.child(switch_state(is_muted, theme::danger()))
			})
			.into_any_element()
		} else {
			switch(id, label, is_muted)
				.help(Help::new(
					"Muted",
					"Mutes the device in Windows for every app. Mute in the title bar silences the output of this app too.",
				))
				.on_click(cx.listener(move |main_window, _, _, cx| {
					main_window.controller.set_windows_muted(microphone, !is_muted);
					cx.notify();
				}))
				.into_any_element()
		};
		property_row("Muted", theme::LABEL_WIDTH, div().flex().flex_1().child(control))
			.child(self.render_freeze(Held::Mute, microphone, cx))
	}

	fn render_freeze(
		&self,
		held: Held,
		microphone: Microphone,
		cx: &Context<Self>,
	) -> AnyElement {
		const LABEL: &str = "Freeze";
		let frozen = self.controller.frozen_volume(microphone);
		let (part, is_frozen, title, text) = match held {
			Held::Volume => (
				"freeze-volume",
				frozen.volume_percent.is_some(),
				"Freeze the volume",
				"Holds the volume of the device. Each time an app or Windows changes it, this app sets it back. A change here moves the held volume.",
			),
			Held::Mute => (
				"freeze-mute",
				frozen.is_muted.is_some(),
				"Freeze the mute",
				"Holds the mute of the device. Each time an app or Windows changes it, this app sets it back. A change here moves the held state.",
			),
		};
		let id = element_id(part, microphone);
		let freeze = if self.controller.is_output_muted() {
			disabled_control(id, Role::Button, title, HELD_BY_MUTE, |control| {
				control.w_full().child(toggle_face(LABEL, is_frozen))
			})
			.into_any_element()
		} else {
			toggle_button(id, title, LABEL, is_frozen)
				.help(Help::new(title, text))
				.on_click(cx.listener(move |main_window, _, _, cx| {
					let controller = &mut main_window.controller;
					match held {
						Held::Volume => {
							controller.freeze_volume(microphone, !is_frozen);
						},
						Held::Mute => {
							controller.freeze_windows_mute(microphone, !is_frozen);
						},
					}
					cx.notify();
				}))
				.into_any_element()
		};
		div().flex().flex_none().w(theme::FREEZE_WIDTH).child(freeze).into_any_element()
	}

	/// Whether apps record the virtual microphone when they follow Windows.
	pub(super) fn render_default_role(&self, cx: &Context<Self>) -> Div {
		let roles = self.controller.virtual_microphone_roles();
		let role_names: Vec<&str> = [
			(roles.is_console_default, "console"),
			(roles.is_multimedia_default, "multimedia"),
			(roles.is_communications_default, "communications"),
		]
		.into_iter()
		.filter_map(|(is_default, role)| is_default.then_some(role))
		.collect();
		let row = div()
			.flex()
			.flex_wrap()
			.items_center()
			.justify_between()
			.gap_x_2()
			.min_h(theme::CONTROL_HEIGHT);
		if roles.is_every_role() {
			return row
				.child(
					div().text_color(theme::text_muted()).child("Default microphone"),
				)
				.child(div().text_color(theme::accent()).child("Yes"));
		}
		let state = if role_names.is_empty() {
			muted_text("Not the default microphone")
		} else {
			toned_text(
				format!("Default for {}", role_names.join(" and ")),
				Tone::Warning,
			)
		};
		row.child(state).child(
			button("set-default-microphone", "Set as default microphone")
				.help(Help::new(
					"Default microphone",
					"Makes the virtual microphone the default microphone of Windows for every role. Apps that record the default microphone then record the processed signal.",
				))
				.on_click(cx.listener(|main_window, _, _, cx| {
					main_window.controller.set_default_microphone();
					cx.notify();
				})),
		)
	}
}

fn device_name(microphone: Microphone) -> &'static str {
	match microphone {
		Microphone::Input => "the input device",
		Microphone::Virtual => "the virtual microphone",
	}
}

fn element_id(part: &str, microphone: Microphone) -> SharedString {
	format!("{part}-{microphone:?}").into()
}
