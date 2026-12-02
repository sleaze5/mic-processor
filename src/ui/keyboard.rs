//! Keyboard access: the focus of a control, its visible focus border, and the
//! scroll position that keeps a focused control in view.

use gpui::{
	AnyWindowHandle, App, ClickEvent, Div, ElementId, FocusHandle, Global, IntoElement,
	Pixels, RenderOnce, ScrollHandle, Stateful, Window, canvas, div, prelude::*, px,
};

use super::theme;

/// The space that stays between a focused control and the edge of the content.
const REVEAL_MARGIN: Pixels = px(16.0);

/// How the user moves through the window. The focus border shows only after the
/// user pressed a key, so that a click shows none.
pub struct KeyboardNavigation {
	is_focus_visible: bool,
	should_reveal_focus: bool,
	/// The window whose content scrolls.
	main_window: AnyWindowHandle,
	content_scroll: ScrollHandle,
}

impl Global for KeyboardNavigation {}

impl KeyboardNavigation {
	pub fn new(main_window: AnyWindowHandle, content_scroll: ScrollHandle) -> Self {
		Self {
			is_focus_visible: false,
			should_reveal_focus: false,
			main_window,
			content_scroll,
		}
	}

	pub fn main_window(&self) -> AnyWindowHandle {
		self.main_window
	}

	pub fn show_focus(&mut self) {
		self.is_focus_visible = true;
		self.should_reveal_focus = true;
	}

	pub fn hide_focus(&mut self) {
		self.is_focus_visible = false;
	}
}

/// An element that takes keyboard focus. Enter and Space click it.
#[derive(IntoElement)]
pub struct Control {
	id: ElementId,
	element: Stateful<Div>,
	/// A part that shows the focus by itself, in place of a border.
	focus_part: Option<Box<dyn FnOnce(bool) -> Div>>,
}

impl Control {
	pub fn new(
		id: impl Into<ElementId>,
		build: impl FnOnce(Stateful<Div>) -> Stateful<Div>,
	) -> Self {
		let id = id.into();
		Self { element: build(div().id(id.clone()).relative()), id, focus_part: None }
	}

	/// Adds a part that shows whether the control has the visible focus.
	pub fn focus_part(mut self, part: impl FnOnce(bool) -> Div + 'static) -> Self {
		self.focus_part = Some(Box::new(part));
		self
	}

	pub fn on_click(
		mut self,
		listener: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
	) -> Self {
		self.element = self.element.on_click(listener);
		self
	}
}

impl RenderOnce for Control {
	fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
		let focus = window
			.use_keyed_state(self.id, cx, |_, cx| cx.focus_handle().tab_stop(true))
			.read(cx)
			.clone();
		let is_focus_visible = focus.is_focused(window)
			&& cx.global::<KeyboardNavigation>().is_focus_visible;
		let mut element = self.element;
		let has_border =
			self.focus_part.is_some() || element.style().border_widths.top.is_some();
		element
			.track_focus(&focus)
			.when(is_focus_visible, |control| {
				control.border_color(theme::focus_border())
			})
			// A control without a border shows one inside its bounds.
			.when(is_focus_visible && !has_border, |control| {
				control.child(
					div()
						.absolute()
						.inset_0()
						.rounded(theme::RADIUS)
						.border_1()
						.border_color(theme::focus_border()),
				)
			})
			.children(self.focus_part.map(|part| part(is_focus_visible)))
			.child(reveal_when_focused(focus))
	}
}

/// Scrolls the content after the keyboard moved the focus to a control outside
/// the visible area.
fn reveal_when_focused(focus: FocusHandle) -> impl IntoElement {
	canvas(
		move |control_bounds, window, cx| {
			if !focus.is_focused(window)
				|| !cx.global::<KeyboardNavigation>().should_reveal_focus
				|| cx.global::<KeyboardNavigation>().main_window
					!= window.window_handle()
			{
				return;
			}
			let clip_bounds = window.content_mask().bounds;
			let navigation = cx.global_mut::<KeyboardNavigation>();
			navigation.should_reveal_focus = false;
			let visible_bounds = navigation.content_scroll.bounds();
			// A control of the dock lies outside of the content that scrolls.
			if clip_bounds.bottom() > visible_bounds.bottom() {
				return;
			}
			let mut offset = navigation.content_scroll.offset();
			let space_above =
				control_bounds.top() - REVEAL_MARGIN - visible_bounds.top();
			let space_below =
				visible_bounds.bottom() - control_bounds.bottom() - REVEAL_MARGIN;
			if space_above < px(0.0) {
				offset.y = (offset.y - space_above).min(px(0.0));
			} else if space_below < px(0.0) {
				offset.y += space_below;
			} else {
				return;
			}
			navigation.content_scroll.set_offset(offset);
			window.on_next_frame(|window, _| window.refresh());
		},
		|_, (), _, _| {},
	)
	.absolute()
	.top_0()
	.left_0()
	.size_full()
}
