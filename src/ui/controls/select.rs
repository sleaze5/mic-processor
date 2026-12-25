use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
	Anchor, Bounds, Context, Div, FocusHandle, KeyDownEvent, KeyUpEvent, MouseButton,
	MouseDownEvent, MouseMoveEvent, Pixels, Rgba, Role, ScrollHandle, SharedString,
	Stateful, Window, anchored, deferred, div, prelude::*,
};

use super::{float_over_window, icon, muted_text, pointer_layer};
use crate::ui::assets::Icon;
use crate::ui::keyboard::Control;
use crate::ui::theme;

const MENU_PRIORITY: usize = 2;

thread_local! {
	/// The width of each select trigger in the last frame, so that its menu opens at
	/// least as wide.
	static TRIGGER_WIDTHS: RefCell<HashMap<SharedString, Pixels>> =
		RefCell::new(HashMap::new());
}

fn remember_trigger_width(id: &SharedString, child_bounds: &[Bounds<Pixels>]) {
	if let Some(trigger) = child_bounds.first() {
		TRIGGER_WIDTHS.with_borrow_mut(|widths| {
			widths.insert(id.clone(), trigger.size.width);
		});
	}
}

struct MenuSize {
	min_width: Pixels,
	max_width: Pixels,
	max_height: Pixels,
}

fn menu_size(id: &SharedString, window: &Window) -> MenuSize {
	let trigger_width = TRIGGER_WIDTHS
		.with_borrow(|widths| widths.get(id).copied())
		.unwrap_or_default();
	let rem_size = window.rem_size();
	let min_width = trigger_width.max(theme::MENU_MIN_WIDTH.to_pixels(rem_size));
	let max_width = theme::MENU_MAX_WIDTH.to_pixels(rem_size).max(min_width);
	let window_margins = theme::MENU_MARGIN * 2.0;
	let window_size = window.viewport_size();
	MenuSize {
		min_width,
		max_width,
		max_height: theme::MENU_MAX_HEIGHT
			.to_pixels(rem_size)
			.min(window_size.height - window_margins),
	}
}

#[derive(Default)]
pub struct SelectOption {
	pub label: SharedString,
	pub icon: Option<Icon>,
	/// What the option does, in a second line.
	pub description: SharedString,
	/// A secondary fact, or the reason why nobody can select the option.
	pub detail: SharedString,
	pub is_disabled: bool,
	/// A lock at the end of the row, closed while it is `true`. A click switches it, and
	/// the menu stays open.
	pub lock: Option<bool>,
}

pub struct MenuSetup {
	pub id: SharedString,
	pub selected_index: Option<usize>,
	pub options: Vec<SelectOption>,
	pub open_menu: Option<OpenMenu>,
}

#[derive(Clone)]
pub struct OpenMenu {
	pub highlighted_index: usize,
	pub focus: FocusHandle,
	pub scroll: ScrollHandle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectEvent {
	Open(usize),
	Close,
	Highlight(usize),
	Choose(usize),
	/// Changes an option that has a lock.
	Switch(usize),
}

/// A field that shows the selected option. [`with_menu`] adds the others.
pub fn select_field(
	id: SharedString,
	label: &'static str,
	selected_label: SharedString,
	is_open: bool,
) -> Control {
	Control::new(id, Role::ComboBox, label, |field| {
		field
			.aria_value(selected_label.clone())
			.aria_expanded(is_open)
			.flex()
			.items_center()
			.gap_2()
			.w_full()
			.h(theme::CONTROL_HEIGHT)
			.pl_2()
			.pr_1p5()
			.border_1()
			.border_color(if is_open {
				theme::field_border_hover()
			} else {
				theme::field_border()
			})
			.rounded(theme::RADIUS)
			.bg(theme::field())
			.hover(|field| field.border_color(theme::field_border_hover()))
			.cursor_pointer()
			.child(div().flex_1().min_w_0().truncate().child(selected_label))
			.child(icon(Icon::ChevronDown, theme::SMALL_ICON_SIZE, theme::text_muted()))
	})
}

/// Opens a menu when the user clicks the trigger.
pub fn with_menu<V: 'static>(
	trigger: Control,
	setup: MenuSetup,
	on_event: impl Fn(&mut V, SelectEvent, &mut Window, &mut Context<V>) + 'static,
	window: &Window,
	cx: &Context<V>,
) -> Div {
	let on_event = Rc::new(on_event);
	let first_highlighted = setup
		.selected_index
		.or_else(|| setup.options.iter().position(|option| !option.is_disabled))
		.unwrap_or_default();
	let trigger =
		if setup.open_menu.is_some() { trigger.without_help() } else { trigger };
	let trigger = trigger.on_click(cx.listener({
		let on_event = Rc::clone(&on_event);
		move |view, _, window, cx| {
			on_event(view, SelectEvent::Open(first_highlighted), window, cx);
		}
	}));
	let trigger_id = setup.id.clone();
	let container = div()
		.relative()
		.min_w_0()
		.child(trigger)
		.on_children_prepainted(move |bounds, _, _| {
			remember_trigger_width(&trigger_id, &bounds);
		})
		.on_key_down(cx.listener({
			let on_event = Rc::clone(&on_event);
			let is_open = setup.open_menu.is_some();
			move |view, event: &KeyDownEvent, window, cx| {
				if !is_open && matches!(event.keystroke.key.as_str(), "up" | "down") {
					cx.stop_propagation();
					on_event(view, SelectEvent::Open(first_highlighted), window, cx);
				}
			}
		}));
	let Some(open_menu) = setup.open_menu.clone() else {
		return container;
	};
	let dismiss_layer = pointer_layer(window).on_mouse_down(
		MouseButton::Left,
		cx.listener({
			let on_event = Rc::clone(&on_event);
			move |view, _: &MouseDownEvent, window, cx| {
				on_event(view, SelectEvent::Close, window, cx);
			}
		}),
	);
	let size = menu_size(&setup.id, window);
	// An anchored element starts at the corner of its empty parent.
	let corner = div().absolute().left_0().top_full();
	container.child(float_over_window(dismiss_layer)).child(
		corner.child(
			deferred(
				anchored()
					.snap_to_window_with_margin(theme::MENU_MARGIN)
					.anchor(Anchor::TopLeft)
					.child(menu_of_options(setup, open_menu, &size, &on_event, cx)),
			)
			.with_priority(MENU_PRIORITY),
		),
	)
}

fn menu_of_options<V: 'static, F>(
	setup: MenuSetup,
	open_menu: OpenMenu,
	size: &MenuSize,
	on_event: &Rc<F>,
	cx: &Context<V>,
) -> Stateful<Div>
where
	F: Fn(&mut V, SelectEvent, &mut Window, &mut Context<V>) + 'static,
{
	let OpenMenu { highlighted_index, focus, scroll } = open_menu;
	let option_count = setup.options.len();
	let on_key_down = Rc::clone(on_event);
	let on_key_up = Rc::clone(on_event);
	let selected_index = setup.selected_index;
	let is_disabled =
		setup.options.get(highlighted_index).is_none_or(|option| option.is_disabled);
	let has_lock = setup
		.options
		.get(highlighted_index)
		.is_some_and(|option| option.lock.is_some());
	div()
		.id(SharedString::from(format!("{}-menu", setup.id)))
		.role(Role::ListBox)
		.track_focus(&focus)
		.track_scroll(&scroll)
		.my_1()
		.min_w(size.min_width)
		.max_w(size.max_width)
		.max_h(size.max_height)
		.overflow_y_scroll()
		.py_1()
		.border_1()
		.border_color(theme::menu_border())
		.rounded(theme::RADIUS_MENU)
		.bg(theme::menu_background())
		.shadow_lg()
		// Without occlusion, the pointer layer takes the press and closes the menu.
		.occlude()
		.on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx| {
			let key = event.keystroke.key.as_str();
			let select_event =
				match highlighted_after(key, highlighted_index, option_count) {
					Some(index) => SelectEvent::Highlight(index),
					None if key == "escape" => SelectEvent::Close,
					None => return,
				};
			cx.stop_propagation();
			on_key_down(view, select_event, window, cx);
		}))
		// Controls click on key release, so the menu acts on release too.
		.on_key_up(cx.listener(move |view, event: &KeyUpEvent, window, cx| {
			if matches!(event.keystroke.key.as_str(), "enter" | "space") && !is_disabled
			{
				cx.stop_propagation();
				let event = choose_event(selected_index, highlighted_index, has_lock);
				on_key_up(view, event, window, cx);
			}
		}))
		.children(setup.options.into_iter().enumerate().map(|(index, option)| {
			let on_hover = Rc::clone(on_event);
			let on_choose = Rc::clone(on_event);
			let is_selected = selected_index == Some(index);
			let is_disabled = option.is_disabled;
			let lock = option.lock;
			option_row(index, option, highlighted_index == index)
				.aria_selected(lock.unwrap_or(is_selected))
				.on_mouse_move(cx.listener(
					move |view, _: &MouseMoveEvent, window, cx| {
						if highlighted_index != index {
							on_hover(view, SelectEvent::Highlight(index), window, cx);
						}
					},
				))
				.when(!is_disabled, |row| {
					row.on_click(cx.listener(move |view, _, window, cx| {
						on_choose(
							view,
							choose_event(selected_index, index, lock.is_some()),
							window,
							cx,
						);
					}))
				})
				.when(is_selected, |row| row.child(selection_bar()))
		}))
}

/// Marks the selected row at its left edge.
pub fn selection_bar() -> Div {
	div()
		.absolute()
		.top_0()
		.bottom_0()
		.left_0()
		.w(theme::SELECTION_BAR_WIDTH)
		.bg(theme::accent())
}

/// A click on the selected option only closes the menu.
fn choose_event(
	selected_index: Option<usize>,
	index: usize,
	has_lock: bool,
) -> SelectEvent {
	if has_lock {
		SelectEvent::Switch(index)
	} else if selected_index == Some(index) {
		SelectEvent::Close
	} else {
		SelectEvent::Choose(index)
	}
}

fn option_row(
	index: usize,
	option: SelectOption,
	is_highlighted: bool,
) -> Stateful<Div> {
	let has_description = !option.description.is_empty();
	let label = div()
		.flex()
		.flex_col()
		.flex_1()
		.min_w_0()
		.when(option.is_disabled, |label| label.text_color(theme::text_low()))
		.child(div().truncate().child(option.label.clone()))
		.when(has_description, |label| {
			label.child(muted_text(option.description.clone()))
		});
	div()
		.id(index)
		.role(Role::ListBoxOption)
		.aria_label(option.label)
		.aria_description(if has_description {
			option.description
		} else {
			option.detail.clone()
		})
		.when(is_highlighted, StatefulInteractiveElement::aria_active_descendant)
		.relative()
		.flex()
		.items_center()
		.gap_2p5()
		.flex_none()
		.min_h(theme::MENU_ROW_HEIGHT)
		.when(has_description, Styled::py_1p5)
		.px_3()
		.when(is_highlighted, |row| row.bg(theme::row_selected()))
		.children(
			option.icon.map(|name| icon(name, theme::ICON_SIZE, theme::text_muted())),
		)
		.child(label)
		.when(!option.is_disabled, Styled::cursor_pointer)
		.child(
			div()
				.flex_none()
				.text_size(theme::TEXT_SMALL)
				.text_color(theme::text_muted())
				.child(option.detail),
		)
		.children(option.lock.map(|is_closed| {
			let (lock, color) = lock_look(is_closed);
			icon(lock, theme::ICON_SIZE, color)
		}))
}

/// The icon of something that the app holds, or could hold.
pub fn lock_look(is_closed: bool) -> (Icon, Rgba) {
	if is_closed {
		(Icon::Lock, theme::accent())
	} else {
		(Icon::LockOpen, theme::text_muted())
	}
}

fn highlighted_after(
	key: &str,
	highlighted_index: usize,
	option_count: usize,
) -> Option<usize> {
	let last = option_count.checked_sub(1)?;
	match key {
		"down" => Some((highlighted_index + 1).min(last)),
		"up" => Some(highlighted_index.saturating_sub(1)),
		"home" => Some(0),
		"end" => Some(last),
		_ => None,
	}
}
