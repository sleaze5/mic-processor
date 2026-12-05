use std::rc::Rc;

use gpui::{Context, Div, ElementId, SharedString, Stateful, div, prelude::*};

use super::{icon, text_tooltip};
use crate::ui::keyboard::Control;
use crate::ui::theme;

// Lets the track of a switch follow the pointer over its label.
const SWITCH_GROUP: &str = "switch";

pub fn button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Control {
	let label = label.into();
	Control::new(id, |button| {
		button_face(button, label)
			.cursor_pointer()
			.bg(theme::control())
			.hover(|button| button.bg(theme::hover()))
			.active(|button| button.bg(theme::selected()))
	})
}

pub fn disabled_button(
	id: impl Into<ElementId>,
	label: &'static str,
	reason: &'static str,
) -> Stateful<Div> {
	button_face(div().id(id), label)
		.opacity(theme::INACTIVE_OPACITY)
		.tooltip(text_tooltip(reason))
}

fn button_face<E: Styled + ParentElement>(
	button: E,
	label: impl Into<SharedString>,
) -> E {
	button
		.flex()
		.flex_none()
		.items_center()
		.justify_center()
		.h(theme::CONTROL_HEIGHT)
		.px_3()
		.rounded(theme::RADIUS)
		.border_1()
		.border_color(theme::control_border())
		.text_xs()
		.font_weight(gpui::FontWeight::MEDIUM)
		.text_color(theme::text())
		.child(label.into())
}

pub fn switch(id: impl Into<ElementId>, label: &'static str, is_on: bool) -> Control {
	Control::new(id, |switch| {
		switch
			.flex()
			.items_center()
			.gap_2()
			.h(theme::SEGMENT_HEIGHT)
			.cursor_pointer()
			.text_xs()
			.text_color(theme::text())
			.group(SWITCH_GROUP)
			.when(!label.is_empty(), |switch| switch.child(label))
			.child(switch_state(is_on))
	})
}

pub fn switch_state(is_on: bool) -> Div {
	let (track_color, thumb_color, border_color) = if is_on {
		(theme::accent(), theme::window_background(), theme::accent())
	} else {
		(theme::control(), theme::text_muted(), theme::control_border())
	};
	div()
		.flex()
		.items_center()
		.gap_2()
		.child(div().text_color(theme::text_muted()).child(if is_on {
			"On"
		} else {
			"Off"
		}))
		.child(
			div()
				.w(theme::SWITCH_WIDTH)
				.h(theme::SWITCH_HEIGHT)
				.p(theme::SWITCH_PADDING)
				.rounded(theme::RADIUS)
				.bg(track_color)
				.border_1()
				.border_color(border_color)
				.when(!is_on, |track| {
					track.group_hover(SWITCH_GROUP, |track| track.bg(theme::hover()))
				})
				.flex()
				.when(is_on, Styled::justify_end)
				.child(
					div()
						.w(theme::SWITCH_THUMB_WIDTH)
						.h(theme::SWITCH_THUMB_HEIGHT)
						.rounded(theme::RADIUS)
						.bg(thumb_color),
				),
		)
}

/// A button that holds a state, such as Freeze.
pub fn toggle_button(
	id: impl Into<ElementId>,
	label: &'static str,
	is_on: bool,
) -> Control {
	Control::new(id, |button| {
		toggle_face(button, label, is_on)
			.cursor_pointer()
			.hover(|button| button.bg(theme::hover()))
			.active(|button| button.bg(theme::selected()))
	})
}

/// A toggle button that shows its state but takes no input, with the reason in its
/// tooltip.
pub fn disabled_toggle_button(
	id: impl Into<ElementId>,
	label: &'static str,
	is_on: bool,
	reason: impl Into<SharedString>,
) -> Stateful<Div> {
	toggle_face(div().id(id), label, is_on)
		.opacity(theme::INACTIVE_OPACITY)
		.tooltip(text_tooltip(reason))
}

fn toggle_face<E: Styled + ParentElement>(
	button: E,
	label: &'static str,
	is_on: bool,
) -> E {
	let (border, background, text) = if is_on {
		(theme::accent(), theme::accent_tint(), theme::accent())
	} else {
		(theme::control_border(), theme::control(), theme::text_muted())
	};
	button
		.flex()
		.flex_none()
		.items_center()
		.justify_center()
		.h(theme::SEGMENT_HEIGHT)
		.px_2()
		.rounded(theme::RADIUS)
		.border_1()
		.border_color(border)
		.bg(background)
		.text_xs()
		.font_weight(gpui::FontWeight::MEDIUM)
		.text_color(text)
		.child(label)
}

pub fn icon_button(
	id: impl Into<ElementId>,
	icon_font: &SharedString,
	glyph: &'static str,
	action: &'static str,
) -> Control {
	Control::new(id, |button| {
		button
			.flex()
			.flex_none()
			.items_center()
			.justify_center()
			.size(theme::CONTROL_HEIGHT)
			.rounded(theme::RADIUS)
			.cursor_pointer()
			.hover(|button| button.bg(theme::hover()))
			.active(|button| button.bg(theme::selected()))
			.tooltip(text_tooltip(action))
			.child(icon(icon_font, glyph, theme::text_muted()))
	})
}

pub fn segmented<V: 'static>(
	id: &str,
	labels: &[&'static str],
	selected: Option<usize>,
	on_select: impl Fn(&mut V, usize, &mut Context<V>) + 'static,
	cx: &Context<V>,
) -> Div {
	let on_select = Rc::new(on_select);
	div()
		.flex()
		.flex_none()
		.rounded(theme::RADIUS)
		.bg(theme::inset())
		.border_1()
		.border_color(theme::control_border())
		.children(labels.iter().enumerate().map(|(index, label)| {
			let on_select = Rc::clone(&on_select);
			let is_selected = selected == Some(index);
			Control::new(SharedString::from(format!("{id}-{index}")), |segment| {
				segment
					.flex()
					.items_center()
					.h(theme::SEGMENT_HEIGHT)
					.px_3()
					.text_xs()
					.font_weight(gpui::FontWeight::MEDIUM)
					.cursor_pointer()
					.when(index > 0, |segment| {
						segment.border_l_1().border_color(theme::control_border())
					})
					.map(|segment| {
						if is_selected {
							segment.bg(theme::accent_fill()).text_color(theme::text())
						} else {
							segment.text_color(theme::text_muted()).hover(|segment| {
								segment.bg(theme::hover()).text_color(theme::text())
							})
						}
					})
					.child(*label)
			})
			.on_click(cx.listener(move |view, _, _, cx| {
				if !is_selected {
					on_select(view, index, cx);
				}
			}))
		}))
}
