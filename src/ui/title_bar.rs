use gpui::{
	AnyElement, Div, Rgba, SharedString, Stateful, Window, WindowControlArea, div,
	prelude::*,
};
use mic_processor::metadata;

use super::{icons, theme};

pub struct TitleBarStatus {
	pub text: SharedString,
	pub color: Rgba,
}

pub fn title_bar(
	status: TitleBarStatus,
	update_check: AnyElement,
	icon_font: &SharedString,
	window: &Window,
) -> Div {
	let maximize_glyph =
		if window.is_maximized() { icons::RESTORE } else { icons::MAXIMIZE };
	// Large Windows text sizes make the update check button taller than the bar.
	let height = theme::TITLE_BAR_HEIGHT.max(
		theme::CONTROL_HEIGHT.to_pixels(window.rem_size())
			+ theme::TITLE_BAR_CONTROL_INSET * 2.0,
	);
	div()
		.flex()
		.flex_none()
		.items_center()
		.h(height)
		.bg(theme::chrome())
		.border_b_1()
		.border_color(theme::border())
		.child(
			div()
				.id("title-drag-area")
				.flex()
				.flex_1()
				.min_w_0()
				.h_full()
				.items_center()
				.gap_3()
				.px_3()
				.window_control_area(WindowControlArea::Drag)
				.child(
					div()
						.flex()
						.flex_none()
						.items_baseline()
						.gap_2()
						.child(
							div()
								.text_sm()
								.font_weight(gpui::FontWeight::SEMIBOLD)
								.child(metadata::DISPLAY_NAME),
						)
						.child(
							div()
								.text_xs()
								.text_color(theme::text_faint())
								.child(format!("v{}", metadata::VERSION)),
						),
				)
				.child(
					div()
						.flex()
						.min_w_0()
						.items_center()
						.gap_2()
						.child(
							div()
								.flex_none()
								.size(theme::STATUS_DOT_SIZE)
								.rounded(theme::RADIUS)
								.bg(status.color),
						)
						.child(
							div()
								.min_w_0()
								.truncate()
								.text_xs()
								.text_color(theme::text_muted())
								.child(status.text),
						),
				),
		)
		.child(update_check)
		.child(caption_button(
			"minimize",
			icons::MINIMIZE,
			WindowControlArea::Min,
			icon_font,
			theme::hover(),
		))
		.child(caption_button(
			"maximize",
			maximize_glyph,
			WindowControlArea::Max,
			icon_font,
			theme::hover(),
		))
		.child(caption_button(
			"close",
			icons::CLOSE,
			WindowControlArea::Close,
			icon_font,
			theme::close_hover(),
		))
}

// Windows handles the click and shows snap layouts through the control area.
fn caption_button(
	id: &'static str,
	glyph: &'static str,
	area: WindowControlArea,
	icon_font: &SharedString,
	hover_background: Rgba,
) -> Stateful<Div> {
	div()
		.id(id)
		.flex()
		.items_center()
		.justify_center()
		.w(theme::CAPTION_BUTTON_WIDTH)
		.h_full()
		.font_family(icon_font.clone())
		.text_size(theme::CAPTION_GLYPH_SIZE)
		.text_color(theme::text_muted())
		.window_control_area(area)
		.hover(move |button| button.bg(hover_background).text_color(theme::text()))
		.child(glyph)
}
