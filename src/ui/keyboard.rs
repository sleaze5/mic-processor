use gpui::{
	AbsoluteLength, AnyWindowHandle, App, Bounds, ClickEvent, Div, ElementId,
	FocusHandle, Global, IntoElement, Pixels, RenderOnce, Role, ScrollHandle,
	SharedString, Stateful, Task, Window, canvas, div, prelude::*, px,
};

use super::help::{HELP_DELAY, Help, explain, help_at_control};
use super::theme;

const REVEAL_MARGIN: Pixels = px(16.0);
/// The distance from the edge of the control to the outer edge of its ring.
const FOCUS_RING_DISTANCE: Pixels = px(3.0);

pub struct KeyboardNavigation {
	is_focus_visible: bool,
	should_reveal_focus: bool,
	/// The focus rests on a control, so its help shows.
	is_focus_explained: bool,
	explanation: Option<Task<()>>,
	main_window: AnyWindowHandle,
	scrolls: Vec<ScrollHandle>,
}

impl Global for KeyboardNavigation {}

impl KeyboardNavigation {
	/// The scroll areas of the main window keep the focused control in view.
	pub fn new(main_window: AnyWindowHandle, scrolls: Vec<ScrollHandle>) -> Self {
		Self {
			is_focus_visible: false,
			should_reveal_focus: false,
			is_focus_explained: false,
			explanation: None,
			main_window,
			scrolls,
		}
	}

	pub fn main_window(&self) -> AnyWindowHandle {
		self.main_window
	}

	pub fn show_focus(&mut self) {
		self.is_focus_visible = true;
		self.should_reveal_focus = true;
		self.hide_help();
	}

	pub fn hide_focus(&mut self) {
		self.is_focus_visible = false;
		self.hide_help();
	}

	/// Explains the control that Tab reached, unless the user goes on before.
	pub fn explain_focus_later(window: &Window, cx: &mut App) {
		let explanation = window.spawn(cx, async move |cx| {
			cx.background_executor().timer(HELP_DELAY).await;
			// The window may already be closed.
			let _ = cx.update(|window, cx| {
				cx.global_mut::<Self>().is_focus_explained = true;
				window.refresh();
			});
		});
		cx.global_mut::<Self>().explanation = Some(explanation);
	}

	fn hide_help(&mut self) {
		self.is_focus_explained = false;
		self.explanation = None;
	}

	/// The scroll area that shows a part with this clip.
	fn scroll_of(&self, clip: Bounds<Pixels>) -> Option<&ScrollHandle> {
		self.scrolls.iter().find(|scroll| {
			let bounds = scroll.bounds();
			(bounds.top(), bounds.bottom()) == (clip.top(), clip.bottom())
				&& (bounds.left(), bounds.right()) == (clip.left(), clip.right())
		})
	}
}

/// An element that takes the keyboard focus and has a name for screen readers.
#[derive(IntoElement)]
pub struct Control {
	id: ElementId,
	element: Stateful<Div>,
	ring_distance: Pixels,
	has_focus_ring: bool,
	help: Option<Help>,
}

impl Control {
	pub fn new(
		id: impl Into<ElementId>,
		role: Role,
		label: impl Into<SharedString>,
		build: impl FnOnce(Stateful<Div>) -> Stateful<Div>,
	) -> Self {
		let id = id.into();
		let element = div().id(id.clone()).role(role).aria_label(label).relative();
		Self {
			element: build(element),
			id,
			ring_distance: FOCUS_RING_DISTANCE,
			has_focus_ring: true,
			help: None,
		}
	}

	/// Shows the focus inside the control, which touches the edge of its area.
	pub fn focus_inside(mut self) -> Self {
		self.ring_distance = px(0.0);
		self
	}

	/// For a control that already looks active, such as a field with a caret.
	pub fn without_focus_ring(mut self) -> Self {
		self.has_focus_ring = false;
		self
	}

	pub fn help(mut self, help: Help) -> Self {
		self.help = Some(help);
		self
	}

	/// For a control whose menu is open, which its help would cover.
	pub fn without_help(mut self) -> Self {
		self.help = None;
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
			.use_keyed_state(self.id.clone(), cx, |_, cx| {
				cx.focus_handle().tab_stop(true)
			})
			.read(cx)
			.clone();
		let is_focused = focus.is_focused(window);
		let navigation = cx.global::<KeyboardNavigation>();
		let is_focus_visible = is_focused && navigation.is_focus_visible;
		let is_focus_explained = is_focus_visible && navigation.is_focus_explained;
		let focus_help = self.help.clone().filter(|_| is_focus_explained);
		let mut element = match self.help {
			Some(help) => explain(self.element, &self.id, help, window, cx),
			None => self.element,
		};
		let radius = element.style().corner_radii.top_left.unwrap_or_default();
		let ring_distance = self.ring_distance;
		element
			.track_focus(&focus)
			.when(is_focus_visible && self.has_focus_ring, |control| {
				control.child(focus_ring(radius, ring_distance, window))
			})
			.child(reveal_when_focused(focus))
			.children(focus_help.map(help_at_control))
	}
}

fn focus_ring(radius: AbsoluteLength, distance: Pixels, window: &Window) -> Div {
	div()
		.absolute()
		.inset(-distance)
		.rounded(radius.to_pixels(window.rem_size()) + distance)
		.border(theme::FOCUS_RING_WIDTH)
		.border_color(theme::text())
}

fn reveal_when_focused(focus: FocusHandle) -> impl IntoElement {
	canvas(
		move |control_bounds, window, cx| {
			let navigation = cx.global::<KeyboardNavigation>();
			if !focus.is_focused(window)
				|| !navigation.should_reveal_focus
				|| navigation.main_window != window.window_handle()
			{
				return;
			}
			let clip = window.content_mask().bounds;
			let navigation = cx.global_mut::<KeyboardNavigation>();
			navigation.should_reveal_focus = false;
			let Some(scroll) = navigation.scroll_of(clip) else {
				return;
			};
			let visible_bounds = scroll.bounds();
			let mut offset = scroll.offset();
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
			scroll.set_offset(offset);
			window.on_next_frame(|window, _| window.refresh());
		},
		|_, (), _, _| {},
	)
	.absolute()
	.top_0()
	.left_0()
	.size_full()
}
