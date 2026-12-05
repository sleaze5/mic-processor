use gpui::{AnyView, App, Context, Div, SharedString, Window, div, prelude::*};

use crate::ui::theme;

pub fn text_tooltip(
	text: impl Into<SharedString>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
	let text = text.into();
	move |_, cx| cx.new(|_| TextTooltip(text.clone())).into()
}

struct TextTooltip(SharedString);

impl Render for TextTooltip {
	fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
		tooltip_frame(tooltip_surface().child(self.0.clone()))
	}
}

/// GPUI lays a tooltip out without a width, so text would get the height of one
/// long line and overlap the next. The frame gives a definite width, in which the
/// surface shrinks to its text and wraps it before its height is measured.
pub fn tooltip_frame(surface: Div) -> Div {
	div().w(theme::TOOLTIP_MAX_WIDTH).flex().items_start().child(surface.min_w_0())
}

pub fn tooltip_surface() -> Div {
	div()
		.px_2()
		.py_1()
		.rounded(theme::RADIUS)
		.bg(theme::overlay())
		.border_1()
		.border_color(theme::border_strong())
		.text_xs()
		.text_color(theme::text())
}
