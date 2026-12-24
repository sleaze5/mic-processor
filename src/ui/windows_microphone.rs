use gpui::{AnyElement, Context, Div, Role, SharedString, Window, div, prelude::*};

use super::assets::Icon;
use super::controls::{
	MenuSetup, SelectOption, button, disabled_control, disabled_icon_button,
	field_face, icon, icon_menu_button, icon_switch, muted_text, pane_row, row_icon,
	warning_row,
};
use super::help::{Explained, Help};
use super::value_field::{NumberField, ValueId};
use super::{MainWindow, SelectId, theme};
use crate::app::Microphone;

const HELD_BY_MUTE: &str =
	"Mute holds this device muted at 0% in Windows. Turn off Mute to change it.";

/// What the app holds of a device: the volume, the mute, or both.
const FREEZE_OPTIONS: [(&str, bool, bool); 4] = [
	("Freeze nothing", false, false),
	("Freeze the volume", true, false),
	("Freeze the mute", false, true),
	("Freeze the volume and the mute", true, true),
];

impl MainWindow {
	/// The volume and the mute of a microphone in Windows.
	pub(super) fn render_windows_microphone(
		&mut self,
		microphone: Microphone,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Option<Div> {
		self.controller.microphone_endpoint(microphone)?;
		if self.controller.volume_state(microphone).is_none() {
			let text = "Windows gives no volume for this device.";
			return Some(pane_row(
				row_icon("Volume in Windows", Icon::Volume),
				muted_text(text).flex_1().min_w_0(),
			));
		}
		let mute = self.render_windows_mute(microphone, cx);
		let volume = self.render_windows_volume(microphone, cx);
		let freeze = self.render_freeze(microphone, window, cx);
		Some(pane_row(mute, volume).child(freeze))
	}

	fn render_windows_volume(
		&mut self,
		microphone: Microphone,
		cx: &mut Context<Self>,
	) -> AnyElement {
		let state = self.controller.volume_state(microphone).unwrap_or_default();
		let label = format!("Volume of {}", device_name(microphone));
		if self.controller.is_output_muted() {
			let text = format!("{:.0} %", state.volume_scalar * 100.0);
			return disabled_control(
				element_id("volume", microphone),
				Role::SpinButton,
				label,
				HELD_BY_MUTE,
				|control| control.flex_1().min_w_0().child(field_face(text)),
			)
			.into_any_element();
		}
		let id = ValueId::WindowsVolume(microphone);
		let help = self.help_of_value(id, label.clone());
		self.render_number(NumberField::new(id, label, help), cx)
	}

	fn render_windows_mute(
		&self,
		microphone: Microphone,
		cx: &Context<Self>,
	) -> AnyElement {
		let state = self.controller.volume_state(microphone).unwrap_or_default();
		let is_muted = state.is_muted;
		let id = element_id("muted", microphone);
		let name = format!("Mute {}", device_name(microphone));
		let icon = if is_muted { Icon::VolumeOff } else { Icon::Volume };
		if self.controller.is_output_muted() {
			return disabled_icon_button(id, icon, name, HELD_BY_MUTE)
				.into_any_element();
		}
		icon_switch(id, icon, name.clone(), is_muted.then(theme::danger))
			.help(Help::new(
				name,
				"Changes the mute of the device in Windows for every app. Mute in the title bar silences the output of this app too.",
			))
			.on_click(cx.listener(move |main_window, _, _, cx| {
				main_window.controller.set_windows_muted(microphone, !is_muted);
				cx.notify();
			}))
			.into_any_element()
	}

	fn render_freeze(
		&self,
		microphone: Microphone,
		window: &Window,
		cx: &Context<Self>,
	) -> AnyElement {
		let frozen = self.controller.frozen_volume(microphone);
		let (has_volume, has_mute) =
			(frozen.volume_percent.is_some(), frozen.is_muted.is_some());
		let device = device_name(microphone);
		let name = match (has_volume, has_mute) {
			(false, false) => format!("Freeze {device}"),
			(true, false) => format!("Frozen: the volume of {device}"),
			(false, true) => format!("Frozen: the mute of {device}"),
			(true, true) => format!("Frozen: the volume and the mute of {device}"),
		};
		let is_frozen = has_volume || has_mute;
		let (icon, color) = if is_frozen {
			(Icon::Lock, theme::accent())
		} else {
			(Icon::LockOpen, theme::text_muted())
		};
		let id = element_id("freeze", microphone);
		if self.controller.is_output_muted() {
			return disabled_icon_button(id, icon, name, HELD_BY_MUTE)
				.into_any_element();
		}
		let select = SelectId::Freeze(microphone);
		let open_menu = self.open_menu_of(select);
		let trigger =
			icon_menu_button(id.clone(), icon, color, name.clone(), open_menu.is_some())
				.help(Help::new(
					name,
					"Holds the volume, the mute, or both. Each time an app or Windows changes it, this app sets it back. A change here moves the held value.",
				));
		let setup = MenuSetup {
			id,
			selected_index: FREEZE_OPTIONS.iter().position(|(_, volume, mute)| {
				(*volume, *mute) == (has_volume, has_mute)
			}),
			options: FREEZE_OPTIONS
				.iter()
				.map(|(label, ..)| SelectOption {
					label: (*label).into(),
					..SelectOption::default()
				})
				.collect(),
			open_menu,
		};
		Self::render_menu(
			select,
			trigger,
			setup,
			move |main_window, index, _| {
				let Some((_, volume, mute)) = FREEZE_OPTIONS.get(index) else {
					return;
				};
				let controller = &mut main_window.controller;
				// Freezing again would hold the value of this moment.
				if *volume != has_volume {
					controller.freeze_volume(microphone, *volume);
				}
				if *mute != has_mute {
					controller.freeze_windows_mute(microphone, *mute);
				}
			},
			window,
			cx,
		)
		.flex_none()
		.into_any_element()
	}

	/// Says that apps record the virtual microphone when they follow Windows.
	pub(super) fn render_default_mark(&self) -> Option<Explained> {
		let is_default = self.controller.virtual_microphone_roles().is_every_role();
		is_default.then(|| {
			Explained::new("default-microphone", default_role_help(), |mark| {
				mark.flex()
					.items_center()
					.gap_1p5()
					.child(icon(Icon::Check, theme::SMALL_ICON_SIZE, theme::accent()))
					.child(muted_text("Default"))
			})
		})
	}

	/// Makes the virtual microphone the one that apps record when they follow Windows,
	/// unless it already is.
	pub(super) fn render_default_role(&self, cx: &Context<Self>) -> Vec<AnyElement> {
		const LABEL: &str = "Set as default microphone";
		let roles = self.controller.virtual_microphone_roles();
		if roles.is_every_role() {
			return Vec::new();
		}
		let role_names: Vec<&str> = [
			(roles.is_console_default, "console"),
			(roles.is_multimedia_default, "multimedia"),
			(roles.is_communications_default, "communications"),
		]
		.into_iter()
		.filter_map(|(is_default, role)| is_default.then_some(role))
		.collect();
		let warning = (!role_names.is_empty()).then(|| {
			warning_row(format!("Default only for {}.", role_names.join(" and ")))
				.into_any_element()
		});
		let set_default = button("set-default-microphone", LABEL)
			.help(default_role_help())
			.on_click(cx.listener(|main_window, _, _, cx| {
				main_window.controller.set_default_microphone();
				cx.notify();
			}));
		let set_default = div().flex().flex_1().flex_col().child(set_default);
		let row =
			pane_row(row_icon("Default microphone", Icon::DefaultDevice), set_default)
				.into_any_element();
		std::iter::once(row).chain(warning).collect()
	}
}

fn default_role_help() -> Help {
	Help::new(
		"Default microphone",
		"Apps that record the default microphone of Windows record the processed signal when the virtual microphone is the default for every role.",
	)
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
