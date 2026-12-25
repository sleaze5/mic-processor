use gpui::{
	Context, Div, DragMoveEvent, IntoElement, Render, SharedString, Stateful, Window,
	div, prelude::*,
};

use super::assets::Icon;
use super::controls::icon;
use super::effect_section::EffectView;
use super::{MainWindow, theme};
use crate::chain_editor::EffectKey;

/// The place before the effect with this index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct DropGap(usize);

#[derive(Clone)]
pub(super) struct DraggedEffect {
	key: EffectKey,
	name: SharedString,
	icon: Icon,
}

impl DraggedEffect {
	pub fn new(view: &EffectView) -> Self {
		Self { key: view.key, name: view.name.clone(), icon: view.icon }
	}

	pub fn preview(&self, cx: &mut gpui::App) -> gpui::Entity<DragPreview> {
		cx.new(|_| DragPreview(self.clone()))
	}
}

pub(super) struct DragPreview(DraggedEffect);

impl Render for DragPreview {
	fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
		div()
			.flex()
			.items_center()
			.gap_2()
			.h(theme::CONTROL_HEIGHT)
			.px_2p5()
			.border_1()
			.border_color(theme::accent())
			.rounded(theme::RADIUS)
			.bg(theme::menu_background())
			.font_family(theme::FONT)
			.text_size(theme::TEXT_BODY)
			.text_color(theme::text())
			.child(icon(self.0.icon, theme::ICON_SIZE, theme::text()))
			.child(self.0.name.clone())
	}
}

impl MainWindow {
	/// Shows where a dragged effect would go, next to this one.
	pub(super) fn follow_drop(
		&self,
		element: Stateful<Div>,
		view: &EffectView,
		cx: &Context<Self>,
	) -> Stateful<Div> {
		let index = view.index;
		let line = || {
			div()
				.absolute()
				.left_0()
				.right_0()
				.h(theme::DROP_LINE_WIDTH)
				.bg(theme::accent())
		};
		let gap = self.drop_gap;
		element
			.on_drag_move(cx.listener(
				move |main_window, event: &DragMoveEvent<DraggedEffect>, _, cx| {
					let position = event.event.position;
					// An effect that is scrolled out of view keeps its bounds.
					let visible = main_window.center_scroll.bounds();
					if !event.bounds.contains(&position) || !visible.contains(&position)
					{
						return;
					}
					let is_after = position.y > event.bounds.center().y;
					main_window.drop_gap = Some(DropGap(index + usize::from(is_after)));
					cx.notify();
				},
			))
			.on_drop(cx.listener(|main_window, dragged: &DraggedEffect, _, cx| {
				if let Some(gap) = main_window.drop_gap.take() {
					main_window.drop_effect(dragged.key, gap.0);
				}
				cx.notify();
			}))
			.when(gap == Some(DropGap(index)), |element| element.child(line().top_0()))
			.when(view.is_last && gap == Some(DropGap(index + 1)), |element| {
				element.child(line().bottom_0())
			})
	}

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
