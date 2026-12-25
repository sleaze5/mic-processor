use std::cell::Cell;
use std::rc::Rc;

use gpui::{
	AnyElement, Bounds, Context, CursorStyle, MouseButton, MouseDownEvent,
	MouseMoveEvent, MouseUpEvent, Pixels, Point, Window, canvas, prelude::*,
};

use super::{float_over_window, pointer_layer};

/// One step of a drag that started in an element.
#[derive(Clone, Copy)]
pub struct DragMove {
	pub position: Point<Pixels>,
	/// The user holds Shift.
	pub is_fine: bool,
	pub is_released: bool,
}

/// Keeps the bounds of its parent, which are known only after the layout.
pub fn measure_bounds(measured: Rc<Cell<Bounds<Pixels>>>) -> impl IntoElement {
	canvas(move |bounds, _, _| measured.set(bounds), |_, (), _, _| {})
		.absolute()
		.top_0()
		.left_0()
		.size_full()
}

/// Calls `on_press` before the part under the pointer gets the press, also when that
/// part hides the ones behind it from the pointer.
pub fn before_press<V: 'static>(
	on_press: impl Fn(&mut V, &mut Context<V>) + 'static,
	cx: &Context<V>,
) -> impl IntoElement {
	let on_press = cx.listener(move |view, _: &MouseDownEvent, _, cx| {
		on_press(view, cx);
	});
	canvas(
		|_, _, _| {},
		move |_, (), window, _| {
			window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
				if phase.capture() {
					on_press(event, window, cx);
				}
			});
		},
	)
	.absolute()
	.size_0()
}

/// Follows the pointer over the whole window until the button is up.
pub fn follow_drag<V: 'static>(
	cursor: CursorStyle,
	on_move: impl Fn(&mut V, DragMove, &mut Context<V>) + 'static,
	window: &Window,
	cx: &Context<V>,
) -> AnyElement {
	let on_move = Rc::new(on_move);
	let on_release = Rc::clone(&on_move);
	float_over_window(
		pointer_layer(window)
			.cursor(cursor)
			.on_mouse_move(cx.listener(move |view, event: &MouseMoveEvent, _, cx| {
				let drag = DragMove {
					position: event.position,
					is_fine: event.modifiers.shift,
					// A release outside the window ends the drag on the next move.
					is_released: event.pressed_button != Some(MouseButton::Left),
				};
				on_move(view, drag, cx);
			}))
			.on_mouse_up(
				MouseButton::Left,
				cx.listener(move |view, event: &MouseUpEvent, _, cx| {
					let drag = DragMove {
						position: event.position,
						is_fine: event.modifiers.shift,
						is_released: true,
					};
					on_release(view, drag, cx);
				}),
			),
	)
}
