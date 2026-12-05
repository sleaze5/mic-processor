use gpui::{Div, Rgba, SharedString, div, prelude::*};

use crate::ui::{icons, theme};

pub fn icon(icon_font: &SharedString, glyph: &'static str, color: Rgba) -> Div {
	div()
		.flex()
		.flex_none()
		.items_center()
		.justify_center()
		.font_family(icon_font.clone())
		.text_size(theme::ICON_SIZE)
		.text_color(color)
		.child(glyph)
}

pub fn muted_text(text: impl Into<SharedString>) -> Div {
	div().text_xs().text_color(theme::text_muted()).child(text.into())
}

/// A label on a plot, with a backing that keeps it legible over the plot.
pub fn plot_label(text: impl Into<SharedString>) -> Div {
	div()
		.absolute()
		.px_0p5()
		.rounded(theme::RADIUS)
		.bg(theme::plot_label_background())
		.text_size(theme::METER_LABEL_SIZE)
		.line_height(theme::METER_LABEL_SIZE)
		.text_color(theme::text_muted())
		.child(text.into())
}

pub fn toned_text(text: impl Into<SharedString>, tone: Tone) -> Div {
	let color = match tone {
		Tone::Neutral => theme::text_muted(),
		Tone::Good => theme::accent(),
		Tone::Warning => theme::warning(),
		Tone::Danger => theme::danger(),
	};
	div().text_xs().text_color(color).child(text.into())
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Tone {
	#[default]
	Neutral,
	Good,
	Warning,
	Danger,
}

pub fn badge(text: impl Into<SharedString>, tone: Tone) -> Div {
	let (text_color, background) = match tone {
		Tone::Neutral => (theme::text_muted(), theme::control()),
		Tone::Good => (theme::accent(), theme::accent_tint()),
		Tone::Warning => (theme::warning(), theme::warning_tint()),
		Tone::Danger => (theme::danger(), theme::danger_tint()),
	};
	div()
		.flex_none()
		.px_2()
		.py(theme::BADGE_PADDING_Y)
		.rounded(theme::RADIUS)
		.text_xs()
		.font_weight(gpui::FontWeight::MEDIUM)
		.text_color(text_color)
		.bg(background)
		.child(text.into())
}

pub fn notice(icon_font: &SharedString, text: impl Into<SharedString>) -> Div {
	div()
		.flex()
		.items_center()
		.gap_2()
		.px_3()
		.py_2()
		.rounded(theme::RADIUS)
		.bg(theme::warning_tint())
		.child(icon(icon_font, icons::WARNING, theme::warning()))
		.child(
			div()
				.flex_1()
				.min_w_0()
				.text_xs()
				.text_color(theme::text())
				.child(text.into()),
		)
}
