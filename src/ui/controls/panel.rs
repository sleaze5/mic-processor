use gpui::{AnyElement, App, Div, Rgba, SharedString, Window, div, prelude::*};

use super::{icon, muted_text};
use crate::ui::theme;

#[derive(IntoElement)]
pub struct Panel {
	header: AnyElement,
	content: Div,
	background: Rgba,
	has_content: bool,
}

impl Panel {
	fn new(header: impl IntoElement, background: Rgba) -> Self {
		Self {
			header: header.into_any_element(),
			content: div().flex().flex_col().gap_3().p(theme::PANEL_PADDING),
			background,
			has_content: false,
		}
	}
}

impl ParentElement for Panel {
	fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
		for element in elements {
			self.content.extend([element]);
			self.has_content = true;
		}
	}
}

impl RenderOnce for Panel {
	fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
		div()
			.flex()
			.flex_col()
			.flex_grow()
			.flex_shrink_0()
			.w_full()
			.min_w_0()
			.rounded(theme::RADIUS)
			.bg(self.background)
			.border_1()
			.border_color(theme::border())
			.child(
				div()
					.flex()
					.flex_col()
					.flex_none()
					.w_full()
					.px(theme::PANEL_PADDING)
					.bg(theme::panel_header())
					.when(self.has_content, |strip| {
						strip.border_b_1().border_color(theme::border())
					})
					.child(self.header),
			)
			.when(self.has_content, |panel| panel.child(self.content))
	}
}

pub fn card(header: impl IntoElement) -> Panel {
	Panel::new(header, theme::surface())
}

pub fn chain_stage(header: impl IntoElement) -> Panel {
	Panel::new(header, theme::inset())
}

/// One step of the route, such as the input device.
pub fn flow_node(header: impl IntoElement) -> Panel {
	Panel::new(header, theme::surface())
}

fn group_panel(title: &'static str) -> Panel {
	let header = div()
		.flex()
		.items_center()
		.h(theme::GROUP_HEADER_HEIGHT)
		.child(muted_text(title).font_weight(gpui::FontWeight::SEMIBOLD));
	Panel::new(header, theme::surface())
}

pub fn group_grid(groups: Vec<(&'static str, Div)>, window: &Window) -> Div {
	let column_width = theme::GROUP_MIN_WIDTH.to_pixels(window.rem_size());
	let fits = |column_count: usize| {
		window.viewport_size().width >= column_width * column_count as f32
	};
	let column_count = match groups.len() {
		count if fits(count) => count,
		_ if fits(2) => 2,
		_ => 1,
	};
	div().grid().grid_cols(u16::try_from(column_count).unwrap_or(1)).gap_2().children(
		groups.into_iter().map(|(title, rows)| {
			div().flex().flex_col().min_w_0().child(group_panel(title).child(rows))
		}),
	)
}

pub fn card_header(
	icon_font: &SharedString,
	glyph: &'static str,
	title: &'static str,
	trailing: impl IntoElement,
) -> Div {
	div()
		.flex()
		.items_center()
		.justify_between()
		.gap_3()
		.min_h(theme::PANEL_HEADER_HEIGHT)
		.child(
			div()
				.flex()
				.items_center()
				.gap_2()
				.child(icon(icon_font, glyph, theme::text_muted()))
				.child(
					div()
						.text_sm()
						.font_weight(gpui::FontWeight::SEMIBOLD)
						.child(title),
				),
		)
		.child(div().flex().items_center().gap_2().child(trailing))
}

pub fn field(label: &'static str, control: impl IntoElement) -> Div {
	div()
		.flex()
		.flex_col()
		.gap_1()
		.child(div().text_xs().text_color(theme::text_muted()).child(label))
		.child(control)
}
