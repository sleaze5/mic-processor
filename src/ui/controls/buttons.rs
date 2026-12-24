use gpui::{Div, ElementId, Rgba, Role, SharedString, Stateful, Toggled, div, prelude::*};

use super::{icon, text_tooltip};
use crate::ui::assets::Icon;
use crate::ui::help::{Explained, Help};
use crate::ui::keyboard::Control;
use crate::ui::theme;

pub fn button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Control {
	let label = label.into();
	Control::new(id, Role::Button, label.clone(), |button| {
		quiet_button_face(button).child(label)
	})
}

pub fn icon_label_button(
	id: impl Into<ElementId>,
	icon_name: Icon,
	label: impl Into<SharedString>,
) -> Control {
	let label = label.into();
	Control::new(id, Role::Button, label.clone(), |button| {
		quiet_button_face(button)
			.gap_1p5()
			.child(icon(icon_name, theme::ICON_SIZE, theme::text_muted()))
			.child(label)
	})
}

/// The action that a form is for.
pub fn primary_button(
	id: impl Into<ElementId>,
	label: impl Into<SharedString>,
) -> Control {
	let label = label.into();
	Control::new(id, Role::Button, label.clone(), |button| {
		button_face(button)
			.bg(theme::option_selected())
			.border_color(theme::option_selected_border())
			.cursor_pointer()
			.hover(|button| button.border_color(theme::text_muted()))
			.active(|button| button.bg(theme::row_pressed()))
			.child(label)
	})
}

fn quiet_button_face(button: Stateful<Div>) -> Stateful<Div> {
	button_face(button)
		.bg(theme::field())
		.border_color(theme::field_border())
		.cursor_pointer()
		.hover(|button| button.border_color(theme::field_border_hover()))
		.active(|button| button.bg(theme::row_pressed()))
}

fn button_face(button: Stateful<Div>) -> Stateful<Div> {
	button
		.flex()
		.flex_none()
		.items_center()
		.justify_center()
		.h(theme::CONTROL_HEIGHT)
		.px_2p5()
		.border_1()
		.rounded(theme::RADIUS)
		.whitespace_nowrap()
}

pub fn switch(
	id: impl Into<ElementId>,
	label: impl Into<SharedString>,
	is_on: bool,
) -> Control {
	colored_switch(id, label, is_on, theme::accent())
}

/// The target is larger than the visible switch.
pub fn colored_switch(
	id: impl Into<ElementId>,
	label: impl Into<SharedString>,
	is_on: bool,
	on_color: Rgba,
) -> Control {
	Control::new(id, Role::Switch, label, |switch| {
		switch
			.aria_toggled(toggled(is_on))
			.flex()
			.flex_none()
			.items_center()
			.h(theme::CONTROL_HEIGHT)
			.px_1()
			.mx_neg_1()
			.rounded(theme::RADIUS)
			.cursor_pointer()
			.child(switch_state(is_on, on_color))
	})
}

/// The visible part of a switch, for a row that is a switch as a whole.
pub fn switch_state(is_on: bool, on_color: Rgba) -> Div {
	let (border, block) = if is_on {
		(on_color, on_color)
	} else {
		(theme::switch_off_border(), theme::switch_off_block())
	};
	div()
		.flex()
		.flex_none()
		.when(is_on, Styled::justify_end)
		.w(theme::SWITCH_WIDTH)
		.h(theme::SWITCH_HEIGHT)
		.p(theme::SWITCH_INSET)
		.border_1()
		.border_color(border)
		.rounded(theme::RADIUS_SMALL)
		.child(div().w(theme::SWITCH_BLOCK_WIDTH).h_full().rounded_xs().bg(block))
}

fn toggled(is_on: bool) -> Toggled {
	if is_on { Toggled::True } else { Toggled::False }
}

pub fn icon_button(
	id: impl Into<ElementId>,
	icon: Icon,
	action: impl Into<SharedString>,
) -> Control {
	let action = action.into();
	Control::new(id, Role::Button, action.clone(), |button| {
		icon_button_face(button, icon)
			.cursor_pointer()
			.hover(|button| button.bg(theme::row_pressed()))
			.tooltip(text_tooltip(action))
	})
}

/// An icon that opens a menu.
pub fn icon_menu_button(
	id: impl Into<ElementId>,
	icon: Icon,
	name: &'static str,
	is_open: bool,
) -> Control {
	Control::new(id, Role::Button, name, |button| {
		icon_button_face(button, icon)
			.aria_expanded(is_open)
			.cursor_pointer()
			.when(is_open, |button| button.bg(theme::row_pressed()))
			.hover(|button| button.bg(theme::row_pressed()))
			// It would cover the menu.
			.when(!is_open, |button| button.tooltip(text_tooltip(name)))
	})
}

fn icon_button_face(button: Stateful<Div>, icon_name: Icon) -> Stateful<Div> {
	button
		.flex()
		.flex_none()
		.items_center()
		.justify_center()
		.size(theme::CONTROL_HEIGHT)
		.rounded(theme::RADIUS)
		.child(icon(icon_name, theme::ICON_SIZE, theme::text_muted()))
}

/// One of several options, of which one is selected.
pub fn option_button(
	id: impl Into<ElementId>,
	label: impl Into<SharedString>,
	is_selected: bool,
) -> Control {
	let label = label.into();
	Control::new(id, Role::RadioButton, label.clone(), |option| {
		option
			.aria_toggled(toggled(is_selected))
			.flex()
			.flex_1()
			.cursor_pointer()
			.child(toggle_face(label, is_selected))
	})
}

/// An option without an effect now, which the user can still select.
pub fn inactive_option_button(
	id: impl Into<ElementId>,
	label: impl Into<SharedString>,
	is_selected: bool,
) -> Control {
	let label = label.into();
	Control::new(id, Role::RadioButton, label.clone(), |option| {
		option
			.aria_toggled(toggled(is_selected))
			.flex()
			.flex_1()
			.cursor_pointer()
			.text_color(theme::text_low())
			.child(face(
				label,
				theme::window_background(),
				if is_selected {
					theme::field_border_hover()
				} else {
					theme::separator()
				},
				theme::text_low(),
			))
	})
}

/// A button that stays pressed while its state is on.
pub fn toggle_button(
	id: impl Into<ElementId>,
	name: impl Into<SharedString>,
	label: impl Into<SharedString>,
	is_on: bool,
) -> Control {
	Control::new(id, Role::Button, name, |button| {
		button
			.aria_toggled(toggled(is_on))
			.flex()
			.flex_1()
			.cursor_pointer()
			.child(toggle_face(label, is_on))
	})
}

/// The visible part of an option and of a toggle button.
pub fn toggle_face(label: impl Into<SharedString>, is_on: bool) -> Div {
	if is_on {
		face(
			label,
			theme::option_selected(),
			theme::option_selected_border(),
			theme::text_low(),
		)
		.text_color(theme::text())
	} else {
		face(
			label,
			theme::window_background(),
			theme::field_border(),
			theme::field_border_hover(),
		)
		.text_color(theme::text_muted())
	}
}

fn face(
	label: impl Into<SharedString>,
	background: Rgba,
	border: Rgba,
	border_hover: Rgba,
) -> Div {
	div()
		.flex()
		.flex_1()
		.items_center()
		.justify_center()
		.h(theme::CONTROL_HEIGHT)
		.px_1p5()
		.border_1()
		.border_color(border)
		.rounded(theme::RADIUS)
		.bg(background)
		.whitespace_nowrap()
		.hover(|option| option.border_color(border_hover))
		.child(label.into())
}

/// Shows the state of a control that nobody can change now, and explains why.
pub fn disabled_control(
	id: impl Into<ElementId>,
	role: Role,
	label: impl Into<SharedString>,
	reason: &'static str,
	build: impl FnOnce(Stateful<Div>) -> Stateful<Div>,
) -> Explained {
	let label = label.into();
	Explained::new(id, Help::new(label.clone(), reason), |control| {
		build(control.role(role).aria_label(label).opacity(theme::INACTIVE_OPACITY))
	})
}

/// The visible part of a field without a track.
pub fn field_face(text: impl Into<SharedString>) -> Div {
	div()
		.flex()
		.items_center()
		.justify_end()
		.h(theme::CONTROL_HEIGHT)
		.px_2()
		.border_1()
		.border_color(theme::field_border())
		.rounded(theme::RADIUS)
		.bg(theme::field())
		.whitespace_nowrap()
		.child(text.into())
}

/// An action in a bar, without a frame.
pub fn text_button(
	id: impl Into<ElementId>,
	label: impl Into<SharedString>,
) -> Control {
	let label = label.into();
	Control::new(id, Role::Button, label.clone(), |button| {
		button
			.flex()
			.flex_none()
			.items_center()
			.h(theme::CONTROL_HEIGHT)
			.px_2p5()
			.rounded(theme::RADIUS)
			.whitespace_nowrap()
			.text_color(theme::text_muted())
			.cursor_pointer()
			.hover(|button| button.bg(theme::row_hover()).text_color(theme::text()))
			.active(|button| button.bg(theme::row_pressed()))
			.child(label)
	})
}

/// One of several options that share one frame.
pub fn icon_option(
	id: impl Into<ElementId>,
	icon_name: Icon,
	label: &'static str,
	is_selected: bool,
) -> Control {
	let color = if is_selected { theme::text() } else { theme::text_muted() };
	Control::new(id, Role::RadioButton, label, |option| {
		option
			.aria_toggled(toggled(is_selected))
			.flex()
			.flex_none()
			.items_center()
			.justify_center()
			.w(theme::CONTROL_HEIGHT)
			.h_full()
			.cursor_pointer()
			.map(|option| {
				if is_selected {
					option.bg(theme::option_selected_border())
				} else {
					option.hover(|option| option.bg(theme::row_pressed()))
				}
			})
			.tooltip(text_tooltip(label))
			.child(icon(icon_name, theme::ICON_SIZE, color))
	})
	.focus_inside()
}
