use gpui::{Div, Rems, SharedString, div, prelude::*};

use super::text::heading;
use crate::ui::theme;

/// A part of a pane with a title, and a fact or a control at its right edge.
pub fn section(title: &'static str, trailing: impl IntoElement) -> Div {
	div()
		.flex()
		.flex_none()
		.flex_col()
		.gap(theme::ROW_GAP)
		.px(theme::PANE_PADDING)
		.pb_3()
		.border_b_1()
		.border_color(theme::separator())
		.child(
			div()
				.flex()
				.items_center()
				.justify_between()
				.gap_2p5()
				.h(theme::SECTION_HEADER_HEIGHT)
				.child(heading(title))
				.child(trailing),
		)
}

/// A property with its label at the left.
pub fn property_row(
	label: impl IntoElement,
	label_width: Rems,
	control: impl IntoElement,
) -> Div {
	div()
		.flex()
		.items_center()
		.gap_2()
		.min_h(theme::CONTROL_HEIGHT)
		.child(
			div()
				.flex_none()
				.w(label_width)
				.text_color(theme::text_muted())
				.child(label),
		)
		.child(control)
}

/// A control with its label above it.
pub fn labeled(label: impl Into<SharedString>, control: impl IntoElement) -> Div {
	div()
		.flex()
		.flex_col()
		.gap_1()
		.child(div().text_color(theme::text_muted()).child(label.into()))
		.child(control)
}

pub fn options_row() -> Div {
	div().flex().flex_1().min_w_0().gap_1()
}
