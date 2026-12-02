//! Dragging an effect to another place in the chain: the grip strip, the preview
//! under the pointer, and the line at the place where it lands.

use gpui::{
	Context, Div, DragMoveEvent, IntoElement, Render, SharedString, Window, div,
	prelude::*, px,
};

use super::controls::text_tooltip;
use super::effect_card::EffectView;
use super::{MainWindow, theme};
use crate::chain_editor::EffectKey;

const GRIP_ROWS: usize = 3;

/// The effect that the user drags.
#[derive(Clone)]
struct DraggedEffect {
	key: EffectKey,
	name: &'static str,
}

/// The preview under the pointer.
struct DragPreview(SharedString);

impl Render for DragPreview {
	fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
		div()
			.px_3()
			.py_1()
			.rounded(theme::RADIUS)
			.bg(theme::overlay())
			.border_1()
			.border_color(theme::accent())
			.text_xs()
			.text_color(theme::text())
			.child(self.0.clone())
	}
}

/// The strip at the left edge of the title of an effect. The user drags the effect
/// by it.
pub(super) fn drag_strip(view: &EffectView) -> impl IntoElement {
	let dragged = DraggedEffect { key: view.key, name: view.state.kind().name() };
	let dot_row = || {
		div()
			.flex()
			.gap(theme::GRIP_GAP)
			.child(div().size(theme::GRIP_DOT_SIZE).bg(theme::text_faint()))
			.child(div().size(theme::GRIP_DOT_SIZE).bg(theme::text_faint()))
	};
	div()
		.id(view.key.element_id("drag"))
		.flex()
		.flex_none()
		.flex_col()
		.items_center()
		.justify_center()
		.gap(theme::GRIP_GAP)
		.w(theme::DRAG_STRIP_WIDTH)
		.h(theme::PANEL_HEADER_HEIGHT)
		// The strip starts at the edge of the panel, outside of its padding.
		.ml(-theme::PANEL_PADDING)
		.border_r_1()
		.border_color(theme::border())
		.cursor_grab()
		.hover(|strip| strip.bg(theme::hover()))
		.tooltip(text_tooltip("Drag to move the effect"))
		.on_drag(dragged, |dragged, _, _, cx| {
			cx.new(|_| DragPreview(dragged.name.into()))
		})
		.children((0..GRIP_ROWS).map(|_| dot_row()))
}

impl MainWindow {
	/// The cards of the effects, as targets for a dragged effect.
	pub(super) fn render_effects(
		&mut self,
		views: &[EffectView],
		window: &Window,
		cx: &mut Context<Self>,
	) -> Div {
		if !cx.has_active_drag() {
			self.drop_gap = None;
		}
		let mut cards = div().flex().flex_col().gap_2();
		for view in views {
			let index = view.index;
			let card = self.render_effect(view, window, cx);
			let drop_gap = self.drop_gap;
			cards = cards.child(
				div()
					.relative()
					.flex()
					.flex_col()
					.on_drag_move(cx.listener(
						move |main_window,
						      event: &DragMoveEvent<DraggedEffect>,
						      _,
						      cx| {
							let position = event.event.position;
							if !event.bounds.contains(&position) {
								return;
							}
							let is_lower_half = position.y > event.bounds.center().y;
							main_window.drop_gap =
								Some(if is_lower_half { index + 1 } else { index });
							cx.notify();
						},
					))
					.child(card)
					.when(drop_gap == Some(index), |target| {
						target.child(drop_line().top(-theme::DROP_LINE_OFFSET))
					})
					.when(view.is_last && drop_gap == Some(index + 1), |target| {
						target.child(drop_line().bottom(-theme::DROP_LINE_OFFSET))
					}),
			);
		}
		cards.on_drop(cx.listener(|main_window, dragged: &DraggedEffect, _, cx| {
			if let Some(gap) = main_window.drop_gap.take() {
				main_window.drop_effect(dragged.key, gap);
			}
			cx.notify();
		}))
	}

	/// Moves an effect into the gap before the effect with that index.
	fn drop_effect(&mut self, key: EffectKey, gap: usize) {
		let Some(current) =
			self.controller.effects().iter().position(|effect| effect.key == key)
		else {
			return;
		};
		// The effect leaves its place first, which moves the later gaps up.
		let target = if gap > current { gap - 1 } else { gap };
		if target != current {
			self.controller.move_effect(key, target);
		}
	}
}

fn drop_line() -> Div {
	div().absolute().left_0().w_full().h(px(2.0)).bg(theme::accent())
}
