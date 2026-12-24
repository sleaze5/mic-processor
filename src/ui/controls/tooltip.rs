use gpui::{AnyView, App, Context, SharedString, Window, div, prelude::*};

use crate::ui::theme;

/// The name of a button that shows only an icon.
pub fn text_tooltip(
	text: impl Into<SharedString>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
	let text = text.into();
	move |_, cx| cx.new(|_| TextTooltip(text.clone())).into()
}

struct TextTooltip(SharedString);

impl Render for TextTooltip {
	fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
		div()
			.px_2()
			.py_1()
			.border_1()
			.border_color(theme::menu_border())
			.rounded(theme::RADIUS)
			.bg(theme::menu_background())
			.shadow_md()
			.whitespace_nowrap()
			.font_family(theme::FONT)
			.font_weight(theme::WEIGHT_TEXT)
			.text_size(theme::TEXT_SMALL)
			.text_color(theme::text())
			.child(self.0.clone())
	}
}
