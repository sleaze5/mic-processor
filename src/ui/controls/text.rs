use gpui::{Div, Rems, Rgba, Role, SharedString, Stateful, Svg, div, prelude::*, svg};

use crate::ui::assets::Icon;
use crate::ui::theme;

pub fn icon(icon: Icon, size: Rems, color: Rgba) -> Svg {
	svg().flex_none().path(icon.path()).size(size).text_color(color)
}

pub fn small_text(text: impl Into<SharedString>) -> Div {
	div().text_size(theme::TEXT_SMALL).child(text.into())
}

pub fn muted_text(text: impl Into<SharedString>) -> Div {
	small_text(text).text_color(theme::text_muted())
}

/// A number with its unit, which is less bright.
pub fn measurement(text: &str) -> Div {
	let row = div().flex().flex_none().gap_1().whitespace_nowrap();
	match text.rsplit_once(' ') {
		Some((number, unit)) => row
			.child(number.to_owned())
			.child(div().text_color(theme::text_low()).child(unit.to_owned())),
		None => row.child(text.to_owned()),
	}
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
	Neutral,
	Good,
	Warning,
}

/// The result of an action, or a problem that the user should act on.
pub fn toned_text(text: impl Into<SharedString>, tone: Tone) -> Div {
	let line = div().flex().gap_2().text_size(theme::TEXT_SMALL);
	let line = match tone {
		Tone::Neutral => line.text_color(theme::text_muted()),
		Tone::Good => line.text_color(theme::accent()),
		Tone::Warning => line.child(warning_icon()),
	};
	line.child(div().flex_1().min_w_0().child(text.into()))
}

pub fn heading(text: impl Into<SharedString>) -> Stateful<Div> {
	let text = text.into();
	div()
		.id(text.clone())
		.role(Role::Heading)
		.aria_label(text.clone())
		.aria_level(2)
		.flex_none()
		.font_weight(theme::WEIGHT_STRONG)
		.child(text)
}

/// A state that the user should know or act on.
pub fn notice(id: &'static str, text: impl Into<SharedString>) -> Stateful<Div> {
	let text = text.into();
	div()
		.id(id)
		.role(Role::Alert)
		.aria_label(text.clone())
		.flex()
		.flex_none()
		.items_center()
		.gap_2p5()
		.px(theme::PANE_PADDING)
		.py_2()
		.border_b_1()
		.border_color(theme::separator())
		.bg(theme::row_selected())
		.child(warning_icon())
		.child(div().flex_1().min_w_0().child(text))
}

fn warning_icon() -> Svg {
	icon(Icon::Warning, theme::ICON_SIZE, theme::warning())
}
