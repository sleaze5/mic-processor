use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
	AnyElement, Bounds, Context, Corner, Div, FocusHandle, KeyDownEvent, KeyUpEvent,
	MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, ScrollHandle, SharedString,
	Stateful, Window, anchored, deferred, div, prelude::*,
};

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
	let window_height = window.viewport_size().height - theme::MENU_MARGIN * 2.0;
	MenuSize {
		min_width,
		max_width: theme::MENU_MAX_WIDTH.to_pixels(rem_size).max(min_width),
		max_height: theme::MENU_MAX_HEIGHT.to_pixels(rem_size).min(window_height),
	}
}

#[derive(Default)]
pub struct SelectOption {
	/// The heading above the first option of each run of equal groups.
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
	pub focus: FocusHandle,
	pub scroll: ScrollHandle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectEvent {
	Open(usize),
	Close,
	Highlight(usize),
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
						.child(select_menu(menu, &on_event, cx)),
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

struct MenuSetup {
	id: SharedString,
	size: MenuSize,
	options: Vec<SelectOption>,
	empty_text: &'static str,
	selected_index: Option<usize>,
	open_menu: OpenMenu,
	icon_font: SharedString,
}

fn select_menu<V: 'static, F>(
	setup: MenuSetup,
	on_event: &Rc<F>,
	cx: &Context<V>,
) -> Stateful<Div>
where
	F: Fn(&mut V, SelectEvent, &mut Window, &mut Context<V>) + 'static,
{
	let OpenMenu { highlighted_index, focus, scroll } = setup.open_menu;
	let option_count = setup.options.len();
	let selected_index = setup.selected_index;
	let choose_event = move |index| {
		if selected_index == Some(index) {
			SelectEvent::Close
		} else {
			SelectEvent::Choose(index)
		}
	};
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
	let mut previous_group = SharedString::default();
	menu.children(setup.options.into_iter().enumerate().map(|(index, option)| {
		let on_hover = Rc::clone(on_event);
		let on_choose = Rc::clone(on_event);
		let is_selected = selected_index == Some(index);
		let starts_group = !option.group.is_empty() && option.group != previous_group;
		let group_heading =
			starts_group.then(|| menu_group_heading(option.group.clone(), index));
		previous_group.clone_from(&option.group);
		let row = option_row(index, option, highlighted_index)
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
			});
		// The heading shares the child of its option, so that each child index stays
		// the option index that the scroll handle uses.
		match group_heading {
			Some(heading) => {
				div().flex().flex_col().child(heading).child(row).into_any_element()
			},
			None => row.into_any_element(),
		}
	}))
}

fn option_row(
	index: usize,
	option: SelectOption,
	highlighted_index: usize,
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
		.when(highlighted_index == index, |row| row.bg(theme::selected()))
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

fn menu_group_heading(group: SharedString, option_index: usize) -> Div {
	div()
		.px_2()
		.pb_1()
		.map(|heading| if option_index == 0 { heading.pt_1() } else { heading.pt_2() })
		.child(muted_text(group).font_weight(gpui::FontWeight::SEMIBOLD))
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
