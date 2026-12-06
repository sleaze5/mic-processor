use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
	AnyElement, Bounds, Context, Corner, Div, FocusHandle, KeyDownEvent, KeyUpEvent,
	MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, ScrollHandle, SharedString,
	Stateful, Window, anchored, deferred, div, prelude::*,
};

use super::cascading_menu::cascading_menu;
use super::{Tone, float_over_window, icon, muted_text, pointer_layer, toned_text};
use crate::ui::keyboard::Control;
use crate::ui::{icons, theme};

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

pub(super) struct MenuSize {
	pub min_width: Pixels,
	pub max_width: Pixels,
	pub max_height: Pixels,
	/// The width of the window without the margins of a menu.
	pub available_width: Pixels,
	pub rem_size: Pixels,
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
		available_width: window_size.width - window_margins,
		rem_size,
	}
}

#[derive(Default)]
pub struct SelectOption {
	/// Options with a group show in the submenu of their group, which needs the
	/// options of each group next to each other.
	pub group: SharedString,
	pub label: SharedString,
	pub detail: SharedString,
	pub description: SharedString,
	pub tone: Tone,
}

pub struct SelectSetup {
	pub id: SharedString,
	pub selected_label: SharedString,
	pub selected_detail: Option<SharedString>,
	pub selected_index: Option<usize>,
	pub options: Vec<SelectOption>,
	pub empty_text: &'static str,
	pub open_menu: Option<OpenMenu>,
	pub should_open_upward: bool,
	pub icon_font: SharedString,
}

#[derive(Clone)]
pub struct OpenMenu {
	pub highlighted_index: usize,
	/// The keyboard moves in the submenu of the highlighted option.
	pub is_in_submenu: bool,
	pub focus: FocusHandle,
	pub scroll: ScrollHandle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectEvent {
	Open(usize),
	Close,
	/// Highlights an option in the menu, or the group of the option.
	Highlight(usize),
	/// Highlights an option in the submenu of its group.
	EnterSubmenu(usize),
	Choose(usize),
}

pub fn select<V: 'static>(
	setup: SelectSetup,
	on_event: impl Fn(&mut V, SelectEvent, &mut Window, &mut Context<V>) + 'static,
	window: &Window,
	cx: &Context<V>,
) -> AnyElement {
	let on_event = Rc::new(on_event);
	let is_open = setup.open_menu.is_some();
	let first_highlighted = setup.selected_index.unwrap_or(0);
	let trigger = Control::new(setup.id.clone(), |trigger| {
		trigger
			.flex()
			.items_center()
			.justify_between()
			.gap_2()
			.h(if setup.selected_detail.is_some() {
				theme::PICKER_HEIGHT
			} else {
				theme::CONTROL_HEIGHT
			})
			.px_3()
			.rounded(theme::RADIUS)
			.border_1()
			.border_color(if is_open {
				theme::accent()
			} else {
				theme::control_border()
			})
			.bg(theme::control())
			.cursor_pointer()
			.hover(|trigger| trigger.bg(theme::hover()))
			.active(|trigger| trigger.bg(theme::selected()))
			.on_key_down(cx.listener({
				let on_event = Rc::clone(&on_event);
				move |view, event: &KeyDownEvent, window, cx| {
					if matches!(event.keystroke.key.as_str(), "up" | "down") {
						cx.stop_propagation();
						on_event(
							view,
							SelectEvent::Open(first_highlighted),
							window,
							cx,
						);
					}
				}
			}))
			.child(select_label(setup.selected_label, setup.selected_detail))
			.child(icon(&setup.icon_font, icons::CHEVRON_DOWN, theme::text_muted()))
	})
	.on_click(cx.listener({
		let on_event = Rc::clone(&on_event);
		move |view, _, window, cx| {
			on_event(view, SelectEvent::Open(first_highlighted), window, cx);
		}
	}));
	let trigger_id = setup.id.clone();
	let mut container = div()
		.flex()
		.min_w_0()
		.child(trigger)
		.map(|container| {
			if setup.should_open_upward {
				container.flex_col_reverse()
			} else {
				container.flex_col()
			}
		})
		.on_children_prepainted(move |bounds, _, _| {
			remember_trigger_width(&trigger_id, &bounds);
		});
	if let Some(open_menu) = setup.open_menu {
		let dismiss_layer = pointer_layer(window).on_mouse_down(
			MouseButton::Left,
			cx.listener({
				let on_event = Rc::clone(&on_event);
				move |view, _: &MouseDownEvent, window, cx| {
					on_event(view, SelectEvent::Close, window, cx);
				}
			}),
		);
		let menu_anchor =
			if setup.should_open_upward { Corner::BottomLeft } else { Corner::TopLeft };
		let menu = MenuSetup {
			size: menu_size(&setup.id, window),
			id: setup.id,
			options: setup.options,
			empty_text: setup.empty_text,
			selected_index: setup.selected_index,
			open_menu,
			icon_font: setup.icon_font,
		};
		// An anchored element starts at its empty parent, below the trigger.
		container = container.child(float_over_window(dismiss_layer)).child(
			div().h_0().child(
				deferred(
					anchored()
						.snap_to_window_with_margin(theme::MENU_MARGIN)
						.anchor(menu_anchor)
						.child(menu_element(menu, &on_event, cx)),
				)
				.with_priority(MENU_PRIORITY),
			),
		);
	}
	container.into_any_element()
}

fn select_label(label: SharedString, detail: Option<SharedString>) -> Div {
	div()
		.flex()
		.flex_col()
		.flex_1()
		.min_w_0()
		.child(
			div()
				.truncate()
				.map(
					|text| {
						if detail.is_some() { text.text_sm() } else { text.text_xs() }
					},
				)
				.child(label),
		)
		.children(detail.filter(|detail| !detail.is_empty()).map(|detail| {
			div()
				.truncate()
				.text_xs()
				.font_family(theme::MONOSPACE_FONT)
				.text_color(theme::text_muted())
				.child(detail)
		}))
}

pub(super) struct MenuSetup {
	pub id: SharedString,
	pub size: MenuSize,
	pub options: Vec<SelectOption>,
	pub empty_text: &'static str,
	pub selected_index: Option<usize>,
	pub open_menu: OpenMenu,
	pub icon_font: SharedString,
}

fn menu_element<V: 'static, F>(
	menu: MenuSetup,
	on_event: &Rc<F>,
	cx: &Context<V>,
) -> AnyElement
where
	F: Fn(&mut V, SelectEvent, &mut Window, &mut Context<V>) + 'static,
{
	if menu.options.iter().any(|option| !option.group.is_empty()) {
		cascading_menu(menu, on_event, cx).into_any_element()
	} else {
		select_menu(menu, on_event, cx).into_any_element()
	}
}

fn select_menu<V: 'static, F>(
	setup: MenuSetup,
	on_event: &Rc<F>,
	cx: &Context<V>,
) -> Stateful<Div>
where
	F: Fn(&mut V, SelectEvent, &mut Window, &mut Context<V>) + 'static,
{
	let OpenMenu { highlighted_index, focus, scroll, .. } = setup.open_menu;
	let option_count = setup.options.len();
	let choose_event = choose_event(setup.selected_index);
	let on_key_down = Rc::clone(on_event);
	let on_key_up = Rc::clone(on_event);
	let menu = div()
		.id(SharedString::from(format!("{}-menu", setup.id)))
		.track_focus(&focus)
		.track_scroll(&scroll)
		.my_1()
		.min_w(setup.size.min_width)
		.max_w(setup.size.max_width)
		.max_h(setup.size.max_height)
		.overflow_y_scroll()
		.p_1()
		.rounded(theme::RADIUS)
		.bg(theme::overlay())
		.border_1()
		.border_color(theme::control_border())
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
			if matches!(event.keystroke.key.as_str(), "enter" | "space")
				&& highlighted_index < option_count
			{
				cx.stop_propagation();
				on_key_up(view, choose_event(highlighted_index), window, cx);
			}
		}));
	if setup.options.is_empty() {
		return menu.child(muted_text(setup.empty_text).px_2().py_1());
	}
	let selected_index = setup.selected_index;
	menu.children(setup.options.into_iter().enumerate().map(|(index, option)| {
		let on_hover = Rc::clone(on_event);
		let on_choose = Rc::clone(on_event);
		let is_selected = selected_index == Some(index);
		option_row(index, option, highlighted_index == index)
			.on_mouse_move(cx.listener(move |view, _: &MouseMoveEvent, window, cx| {
				if highlighted_index != index {
					on_hover(view, SelectEvent::Highlight(index), window, cx);
				}
			}))
			.on_click(cx.listener(move |view, _, window, cx| {
				on_choose(view, choose_event(index), window, cx);
			}))
			.when(is_selected, |row| {
				row.child(icon(&setup.icon_font, icons::CHECK, theme::accent()))
			})
	}))
}

/// A click on the selected option only closes the menu.
pub(super) fn choose_event(
	selected_index: Option<usize>,
) -> impl Fn(usize) -> SelectEvent + Copy {
	move |index| {
		if selected_index == Some(index) {
			SelectEvent::Close
		} else {
			SelectEvent::Choose(index)
		}
	}
}

pub(super) fn option_row(
	index: usize,
	option: SelectOption,
	is_highlighted: bool,
) -> Stateful<Div> {
	div()
		.id(index)
		.debug_selector(move || format!("option-{index}"))
		.flex()
		.items_center()
		.gap_2()
		.px_2()
		.py_1()
		.rounded(theme::RADIUS)
		.text_xs()
		.cursor_pointer()
		.when(is_highlighted, |row| row.bg(theme::selected()))
		.child(
			div()
				.flex()
				.flex_col()
				.flex_1()
				.min_w_0()
				.child(div().truncate().child(option.label))
				.when(!option.description.is_empty(), |texts| {
					texts.child(toned_text(option.description, option.tone))
				}),
		)
		.child(
			div()
				.flex_none()
				.text_xs()
				.font_family(theme::MONOSPACE_FONT)
				.text_color(theme::text_muted())
				.child(option.detail),
		)
}

pub(super) fn highlighted_after(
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
