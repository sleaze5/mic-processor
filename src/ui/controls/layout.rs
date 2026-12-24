use gpui::{Div, Rems, SharedString, Stateful, div, prelude::*};

use super::text::{heading, icon, small_text};
use super::tooltip::text_tooltip;
use crate::ui::assets::Icon;
use crate::ui::theme;

/// A part of a pane with a title, and a fact or a control at its right edge. Each
/// line below the title is a [`pane_row`].
pub fn section(title: &'static str, trailing: impl IntoElement) -> Div {
	div()
		.flex()
		.flex_none()
		.flex_col()
		.gap(theme::PANE_ROW_GAP)
		.px(theme::PANE_PADDING)
		.pt(theme::SECTION_TOP_PADDING)
		.pb(theme::SECTION_BOTTOM_PADDING)
		.child(
			div()
				.flex()
				.items_center()
				.justify_between()
				.gap_2p5()
				.h(theme::CONTROL_HEIGHT)
				.child(heading(title))
				.child(trailing),
		)
}

/// The line of every section: an icon or an icon button, which names the line, and its
/// control. An action on the line is an icon button after the control.
pub fn pane_row(mark: impl IntoElement, control: impl IntoElement) -> Div {
	div()
		.flex()
		.items_center()
		.gap(theme::PANE_ROW_INNER_GAP)
		.min_h(theme::CONTROL_HEIGHT)
		.child(mark_place().child(mark))
		.child(control)
}

/// The icon starts at the edge of the title above it.
fn mark_place() -> Div {
	div()
		.flex()
		.flex_none()
		.items_center()
		.justify_center()
		.w(theme::CONTROL_HEIGHT)
		.ml(-theme::ICON_BUTTON_INSET)
}

/// The icon of a line, whose tooltip names the control next to it.
pub fn row_icon(name: &'static str, icon_name: Icon) -> Stateful<Div> {
	div().id(name).tooltip(text_tooltip(name)).child(icon(
		icon_name,
		theme::ICON_SIZE,
		theme::text_low(),
	))
}

/// A problem with the line above it.
pub fn warning_row(text: impl Into<SharedString>) -> Div {
	div()
		.flex()
		.items_start()
		.gap(theme::PANE_ROW_INNER_GAP)
		.child(mark_place().child(icon(
			Icon::Warning,
			theme::ICON_SIZE,
			theme::warning(),
		)))
		.child(small_text(text).flex_1().min_w_0())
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

pub fn options_row() -> Div {
	div().flex().flex_1().min_w_0().gap_1()
}
