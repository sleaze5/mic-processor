mod buttons;
mod cascading_menu;
mod panel;
mod select;
mod slider;
mod text;
mod tooltip;

use gpui::{
	AnyElement, Bounds, Div, Pixels, ScrollHandle, Stateful, Window, anchored, canvas,
	deferred, div, fill, point, prelude::*, px, size,
};

use super::theme;

pub use buttons::{
	button, disabled_button, disabled_toggle_button, icon_button, segmented, switch,
	switch_state, toggle_button,
};
pub use panel::{Panel, card, card_header, chain_stage, field, flow_node, group_grid};
pub use select::{OpenMenu, SelectEvent, SelectOption, SelectSetup, select};
pub use slider::{SliderSetup, disabled_slider, slider};
pub use text::{Tone, badge, icon, muted_text, notice, plot_label, toned_text};
pub use tooltip::{text_tooltip, tooltip_frame, tooltip_surface};

const POINTER_LAYER_PRIORITY: usize = 1;
// Ignores the rounding of the layout.
const SCROLL_TOLERANCE: Pixels = px(1.0);

pub fn scroll_indicator(scroll: ScrollHandle) -> impl IntoElement {
	canvas(
		|_, _, _| {},
		move |bounds, (), window, _| {
			let hidden_height = scroll.max_offset().height;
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
			window.paint_quad(fill(thumb, theme::control_border()));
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
