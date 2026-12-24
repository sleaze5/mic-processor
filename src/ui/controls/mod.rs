mod buttons;
mod layout;
mod pointer_area;
mod select;
mod text;
mod tooltip;

use gpui::{
	AnyElement, Bounds, Div, Pixels, ScrollHandle, Stateful, Window, anchored, canvas,
	deferred, div, fill, point, prelude::*, px, size,
};

use super::theme;

pub use buttons::{
	button, colored_switch, disabled_control, disabled_icon_button, expander,
	field_face, icon_button, icon_label_button, icon_menu_button, icon_option,
	icon_switch, inactive_option_button, option_button, primary_button, switch,
	switch_state, text_button,
};
pub use layout::{options_row, pane_row, property_row, row_icon, section, warning_row};
pub use pointer_area::{DragMove, before_press, follow_drag, measure_bounds};
pub use select::{
	MenuSetup, OpenMenu, SelectEvent, SelectOption, select_field, selection_bar,
	with_menu,
};
pub use text::{
	Tone, heading, icon, measurement, muted_text, notice, small_text, toned_text,
};
pub use tooltip::text_tooltip;

const POINTER_LAYER_PRIORITY: usize = 1;
// Ignores the rounding of the layout.
const SCROLL_TOLERANCE: Pixels = px(1.0);

pub fn scroll_indicator(scroll: ScrollHandle) -> impl IntoElement {
	canvas(
		|_, _, _| {},
		move |bounds, (), window, _| {
			let hidden_height = scroll.max_offset().y;
			if hidden_height <= SCROLL_TOLERANCE {
				return;
			}
			let visible_share =
				bounds.size.height / (bounds.size.height + hidden_height);
			let thumb_height = bounds.size.height * visible_share;
			let scrolled_share = -scroll.offset().y / hidden_height;
			let thumb = Bounds {
				origin: point(
					bounds.right() - theme::SCROLL_INDICATOR_WIDTH,
					bounds.top() + (bounds.size.height - thumb_height) * scrolled_share,
				),
				size: size(theme::SCROLL_INDICATOR_WIDTH, thumb_height),
			};
			window.paint_quad(fill(thumb, theme::field_border_hover()));
		},
	)
	.absolute()
	.top_0()
	.left_0()
	.size_full()
}

pub fn pointer_layer(window: &Window) -> Stateful<Div> {
	let viewport = window.viewport_size();
	div().id("pointer-layer").w(viewport.width).h(viewport.height).occlude()
}

pub fn float_over_window(layer: Stateful<Div>) -> AnyElement {
	deferred(anchored().position(point(px(0.0), px(0.0))).child(layer))
		.with_priority(POINTER_LAYER_PRIORITY)
		.into_any_element()
}
