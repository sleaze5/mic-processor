use std::cell::Cell;
use std::rc::Rc;

use gpui::{
	AnyElement, Bounds, Context, Div, ElementId, KeyDownEvent, KeyUpEvent, MouseButton,
	MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Window, canvas, div,
	prelude::*, px, relative,
};

use super::{float_over_window, pointer_layer};
use crate::ui::keyboard::Control;
use crate::ui::theme;

pub struct SliderSetup {
	pub id: ElementId,
	pub fraction: f32,
	pub track_bounds: Rc<Cell<Bounds<Pixels>>>,
	pub is_dragging: bool,
}

const SLIDER_STEP: f32 = 0.01;

const SLIDER_PAGE: f32 = 0.1;

/// The `bool` of `on_change` is true when the drag or the key press ends.
pub fn slider<V: 'static>(
	setup: SliderSetup,
	on_drag_start: impl Fn(&mut V, &mut Context<V>) + 'static,
	on_change: impl Fn(&mut V, f32, bool, &mut Context<V>) + 'static,
	window: &Window,
	cx: &Context<V>,
) -> AnyElement {
	let on_change = Rc::new(on_change);
	let fraction = setup.fraction.clamp(0.0, 1.0);
	let bounds_for_layout = Rc::clone(&setup.track_bounds);
	let bounds_for_press = Rc::clone(&setup.track_bounds);
	let on_press = Rc::clone(&on_change);
	let on_key_down = Rc::clone(&on_change);
	let on_key_up = Rc::clone(&on_change);
	let track = Control::new(setup.id, |track| {
		track
			.flex_1()
			.h(theme::SEGMENT_HEIGHT)
			.flex()
			.items_center()
			.cursor_pointer()
			.child(
				canvas(
					move |bounds, _, _| bounds_for_layout.set(bounds),
					|_, (), _, _| {},
				)
				.absolute()
				.size_full(),
			)
			.child(slider_track(fraction).w_full())
			.on_mouse_down(
				MouseButton::Left,
				cx.listener(move |view, event: &MouseDownEvent, _, cx| {
					on_drag_start(view, cx);
					let fraction = fraction_at(event.position, bounds_for_press.get());
					on_press(view, fraction, false, cx);
				}),
			)
			.on_key_down(cx.listener(move |view, event: &KeyDownEvent, _, cx| {
				if let Some(fraction) =
					fraction_after(event.keystroke.key.as_str(), fraction)
				{
					cx.stop_propagation();
					on_key_down(view, fraction, false, cx);
				}
			}))
			.on_key_up(cx.listener(move |view, event: &KeyUpEvent, _, cx| {
				if fraction_after(event.keystroke.key.as_str(), fraction).is_some() {
					on_key_up(view, fraction, true, cx);
				}
			}))
	})
	.focus_part(move |is_focused| slider_thumb(fraction, is_focused));
	let mut container = div().flex().flex_1().child(track);
	if setup.is_dragging {
		let bounds_for_move = Rc::clone(&setup.track_bounds);
		let bounds_for_release = Rc::clone(&setup.track_bounds);
		let on_release = Rc::clone(&on_change);
		container = container.child(float_over_window(
			pointer_layer(window)
				.on_mouse_move(cx.listener(
					move |view, event: &MouseMoveEvent, _, cx| {
						// A release outside the window ends the drag on the next move.
						let is_released =
							event.pressed_button != Some(MouseButton::Left);
						on_change(
							view,
							fraction_at(event.position, bounds_for_move.get()),
							is_released,
							cx,
						);
					},
				))
				.on_mouse_up(
					MouseButton::Left,
					cx.listener(move |view, event: &MouseUpEvent, _, cx| {
						on_release(
							view,
							fraction_at(event.position, bounds_for_release.get()),
							true,
							cx,
						);
					}),
				),
		));
	}
	container.into_any_element()
}

/// A slider that shows its value but takes no input.
pub fn disabled_slider(fraction: f32) -> Div {
	let fraction = fraction.clamp(0.0, 1.0);
	div()
		.flex_1()
		.h(theme::SEGMENT_HEIGHT)
		.flex()
		.items_center()
		.opacity(theme::INACTIVE_OPACITY)
		.child(
			slider_track(fraction)
				.relative()
				.flex()
				.items_center()
				.w_full()
				.child(slider_thumb(fraction, false)),
		)
}

fn slider_track(fraction: f32) -> Div {
	div()
		.h(theme::SLIDER_TRACK_HEIGHT)
		.rounded(theme::RADIUS)
		.bg(theme::control_border())
		.child(
			div()
				.h_full()
				.w(relative(fraction))
				.rounded(theme::RADIUS)
				.bg(theme::accent()),
		)
}

fn slider_thumb(fraction: f32, is_focused: bool) -> Div {
	div()
		.absolute()
		.left(relative(fraction))
		.ml(-theme::SLIDER_THUMB_WIDTH / 2.0)
		.w(theme::SLIDER_THUMB_WIDTH)
		.h(theme::SLIDER_THUMB_HEIGHT)
		.rounded(theme::RADIUS)
		.bg(if is_focused { theme::accent() } else { theme::text() })
		.when(is_focused, |thumb| thumb.border_1().border_color(theme::focus_border()))
}

fn fraction_after(key: &str, fraction: f32) -> Option<f32> {
	let changed = match key {
		"left" | "down" => fraction - SLIDER_STEP,
		"right" | "up" => fraction + SLIDER_STEP,
		"pagedown" => fraction - SLIDER_PAGE,
		"pageup" => fraction + SLIDER_PAGE,
		"home" => 0.0,
		"end" => 1.0,
		_ => return None,
	};
	Some(changed.clamp(0.0, 1.0))
}

fn fraction_at(position: Point<Pixels>, track_bounds: Bounds<Pixels>) -> f32 {
	if track_bounds.size.width <= px(0.0) {
		return 0.0;
	}
	((position.x - track_bounds.origin.x) / track_bounds.size.width).clamp(0.0, 1.0)
}
