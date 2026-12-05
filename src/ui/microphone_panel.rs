use std::rc::Rc;

use gpui::{Context, Div, ElementId, Window, div, prelude::*};

use super::controls::{
	SliderSetup, Tone, button, disabled_slider, disabled_toggle_button, muted_text,
	slider, switch, switch_state, text_tooltip, toggle_button, toned_text,
};
use super::{MainWindow, theme};
use crate::app::Microphone;

const HELD_BY_MUTE: &str =
	"Mute holds this device muted at 0% in Windows. Unmute to change it";

impl MainWindow {
	/// The volume, the mute, and the default role of a microphone in Windows.
	pub(super) fn render_windows_microphone(
		&self,
		microphone: Microphone,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Div {
		let rows = match self.controller.volume_state(microphone) {
			Some(_) => div()
				.flex()
				.flex_col()
				.gap_1()
				.child(self.render_windows_volume(microphone, window, cx))
				.child(self.render_windows_mute(microphone, cx)),
			None => muted_text("Windows gave no volume for this device."),
		};
		div()
			.flex()
			.flex_col()
			.gap_2()
			.pt_3()
			.border_t_1()
			.border_color(theme::border())
			.child(muted_text("In Windows").font_weight(gpui::FontWeight::SEMIBOLD))
			.child(rows)
			// Apps should record the processed signal, so only the virtual microphone
			// offers to become the default.
			.when(microphone == Microphone::Virtual, |section| {
				section.child(self.render_default_role(cx))
			})
	}

	fn render_windows_volume(
		&self,
		microphone: Microphone,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Div {
		let state = self.controller.volume_state(microphone).unwrap_or_default();
		let frozen = self.controller.frozen_volume(microphone);
		let is_held = self.controller.is_output_muted();
		let index = microphone_index(microphone);
		let percent = (state.volume_scalar * 100.0).round();
		let control = if is_held {
			disabled_slider(state.volume_scalar).into_any_element()
		} else {
			let setup = SliderSetup {
				id: ("windows-volume", index).into(),
				fraction: state.volume_scalar,
				track_bounds: Rc::clone(&self.windows_volume_track_bounds[index]),
				is_dragging: self.dragged_windows_volume == Some(microphone),
			};
			slider(
				setup,
				move |main_window: &mut Self, _| {
					main_window.dragged_windows_volume = Some(microphone);
				},
				move |main_window, fraction, is_final, cx| {
					main_window.controller.set_volume(
						microphone,
						(fraction * 100.0).round(),
						is_final,
					);
					if is_final {
						main_window.dragged_windows_volume = None;
					}
					cx.notify();
				},
				window,
				cx,
			)
		};
		let freeze = freeze_toggle(
			("freeze-volume", index),
			frozen.volume_percent.is_some(),
			is_held,
			"Holds the volume. Each time an app or Windows changes it, the app sets it back. Moving the slider moves the held volume",
			move |main_window: &mut Self, is_frozen| {
				main_window.controller.freeze_volume(microphone, is_frozen);
			},
			cx,
		);
		windows_row("Volume", is_held)
			.child(control)
			.child(
				div()
					.w(theme::PERCENTAGE_WIDTH)
					.flex_none()
					.flex()
					.justify_end()
					.text_xs()
					.font_family(theme::MONOSPACE_FONT)
					.text_color(theme::text_muted())
					.child(format!("{percent:.0}%")),
			)
			.child(freeze)
	}

	fn render_windows_mute(
		&self,
		microphone: Microphone,
		cx: &mut Context<Self>,
	) -> Div {
		let state = self.controller.volume_state(microphone).unwrap_or_default();
		let frozen = self.controller.frozen_volume(microphone);
		let is_held = self.controller.is_output_muted();
		let index = microphone_index(microphone);
		let is_muted = state.is_muted;
		let control = if is_held {
			div()
				.id(("windows-mute-held", index))
				.flex()
				.h(theme::SEGMENT_HEIGHT)
				.items_center()
				.text_xs()
				.opacity(theme::INACTIVE_OPACITY)
				.tooltip(text_tooltip(HELD_BY_MUTE))
				.child(switch_state(is_muted))
				.into_any_element()
		} else {
			switch(("windows-mute", index), "", is_muted)
				.on_click(cx.listener(move |main_window, _, _, cx| {
					main_window.controller.set_windows_muted(microphone, !is_muted);
					cx.notify();
				}))
				.into_any_element()
		};
		let freeze = freeze_toggle(
			("freeze-mute", index),
			frozen.is_muted.is_some(),
			is_held,
			"Holds the Windows mute. Each time an app or Windows changes it, the app sets it back. Turning it on or off moves the held state",
			move |main_window: &mut Self, is_frozen| {
				main_window.controller.freeze_windows_mute(microphone, is_frozen);
			},
			cx,
		);
		windows_row("Muted", is_held)
			.child(div().flex_1().flex().child(control))
			.child(freeze)
	}

	fn render_default_role(&self, cx: &mut Context<Self>) -> Div {
		let roles = self.controller.virtual_microphone_roles();
		let role_names: Vec<&str> = [
			(roles.is_console_default, "console"),
			(roles.is_multimedia_default, "multimedia"),
			(roles.is_communications_default, "communications"),
		]
		.into_iter()
		.filter_map(|(is_default, role)| is_default.then_some(role))
		.collect();
		let (text, tone, dot_color) = if roles.is_every_role() {
			("Default microphone".to_owned(), Tone::Good, Some(theme::accent()))
		} else if role_names.is_empty() {
			("Not the default microphone".to_owned(), Tone::Neutral, None)
		} else {
			(
				format!("Default for {}", role_names.join(" and ")),
				Tone::Warning,
				Some(theme::warning()),
			)
		};
		let dot = div()
			.size(theme::STATUS_DOT_SIZE)
			.flex_none()
			.rounded(theme::RADIUS)
			.border_1()
			.border_color(dot_color.unwrap_or(theme::control_border()))
			.when_some(dot_color, Styled::bg);
		let status = div()
			.flex()
			.items_center()
			.gap_2()
			.child(dot)
			.child(toned_text(text, tone));
		div()
			.flex()
			.flex_wrap()
			.items_center()
			.justify_between()
			.gap_2()
			.min_h(theme::CONTROL_HEIGHT)
			.child(status)
			.when(!roles.is_every_role(), |row| {
				row.child(
					div()
						.id("default-microphone")
						.tooltip(text_tooltip(
							"Makes the virtual microphone the default microphone of Windows for every role. Apps that record the default microphone then record the processed signal",
						))
						.child(
							button("set-default-microphone", "Set as default microphone")
							.on_click(cx.listener(|main_window, _, _, cx| {
								main_window.controller.set_default_microphone();
								cx.notify();
							})),
						),
				)
			})
	}
}

fn microphone_index(microphone: Microphone) -> usize {
	match microphone {
		Microphone::Input => 0,
		Microphone::Virtual => 1,
	}
}

fn windows_row(label: &'static str, is_held: bool) -> Div {
	div().flex().items_center().gap_2().child(
		div()
			.w(theme::WINDOWS_LABEL_WIDTH)
			.flex_none()
			.text_xs()
			.text_color(if is_held { theme::text_faint() } else { theme::text() })
			.child(label),
	)
}

fn freeze_toggle(
	id: (&'static str, usize),
	is_frozen: bool,
	is_held: bool,
	tooltip: &'static str,
	set: impl Fn(&mut MainWindow, bool) + 'static,
	cx: &mut Context<MainWindow>,
) -> impl IntoElement {
	if is_held {
		return disabled_toggle_button(id, "Freeze", is_frozen, HELD_BY_MUTE)
			.into_any_element();
	}
	div()
		.id(ElementId::NamedChild(Box::new(id.into()), "tooltip".into()))
		.tooltip(text_tooltip(tooltip))
		.child(toggle_button(id, "Freeze", is_frozen).on_click(cx.listener(
			move |main_window, _, _, cx| {
				set(main_window, !is_frozen);
				cx.notify();
			},
		)))
		.into_any_element()
}
