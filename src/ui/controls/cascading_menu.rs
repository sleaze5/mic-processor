use std::ops::Range;
use std::rc::Rc;

use gpui::{
	Context, Div, KeyDownEvent, KeyUpEvent, MouseMoveEvent, Pixels, Rems, SharedString,
	Stateful, Window, div, prelude::*,
};

use super::select::{
	MenuSetup, OpenMenu, SelectEvent, SelectOption, choose_event, highlighted_after,
	option_row,
};
use super::{icon, muted_text};
use crate::ui::{icons, theme};

const GROUP_MENU_WIDTH: Rems = Rems(12.5);
const SUBMENU_WIDTH: Rems = Rems(15.0);
const MENU_GAP: Pixels = gpui::px(2.0);

struct OptionGroup {
	name: SharedString,
	options: Range<usize>,
}

struct MenuPosition {
	highlighted_index: usize,
	is_in_submenu: bool,
	highlighted_group: usize,
	group_starts: Vec<usize>,
	submenu_options: Range<usize>,
}

impl MenuPosition {
	fn event_for_key_down(&self, key: &str) -> Option<SelectEvent> {
		let group_start = |group: usize| self.group_starts[group];
		if self.is_in_submenu {
			let options = &self.submenu_options;
			let position = self.highlighted_index - options.start;
			match highlighted_after(key, position, options.len()) {
				Some(position) => {
					Some(SelectEvent::EnterSubmenu(options.start + position))
				},
				None if matches!(key, "left" | "escape") => {
					Some(SelectEvent::Highlight(group_start(self.highlighted_group)))
				},
				None => None,
			}
		} else {
			match key {
				"right" => {
					Some(SelectEvent::EnterSubmenu(group_start(self.highlighted_group)))
				},
				"escape" => Some(SelectEvent::Close),
				_ => highlighted_after(
					key,
					self.highlighted_group,
					self.group_starts.len(),
				)
				.map(|group| SelectEvent::Highlight(group_start(group))),
			}
		}
	}

	fn event_for_key_up(
		&self,
		key: &str,
		choose_event: impl Fn(usize) -> SelectEvent,
	) -> Option<SelectEvent> {
		if !matches!(key, "enter" | "space") {
			None
		} else if self.is_in_submenu {
			Some(choose_event(self.highlighted_index))
		} else {
			Some(SelectEvent::EnterSubmenu(self.group_starts[self.highlighted_group]))
		}
	}
}

/// The groups of the options as a menu, and the options of the highlighted group in
/// a submenu beside it, or below it when the window is too narrow.
pub(super) fn cascading_menu<V: 'static, F>(
	setup: MenuSetup,
	on_event: &Rc<F>,
	cx: &Context<V>,
) -> Div
where
	F: Fn(&mut V, SelectEvent, &mut Window, &mut Context<V>) + 'static,
{
	let OpenMenu { highlighted_index, is_in_submenu, .. } = setup.open_menu;
	let focus = setup.open_menu.focus.clone();
	let groups = option_groups(&setup.options);
	let highlighted_group = groups
		.iter()
		.position(|group| group.options.contains(&highlighted_index))
		.unwrap_or(0);
	let position = Rc::new(MenuPosition {
		highlighted_index,
		is_in_submenu,
		highlighted_group,
		group_starts: groups.iter().map(|group| group.options.start).collect(),
		submenu_options: groups[highlighted_group].options.clone(),
	});
	let choose_event = choose_event(setup.selected_index);
	let (on_key_down, on_key_up) = (Rc::clone(on_event), Rc::clone(on_event));
	let key_up_position = Rc::clone(&position);
	let group_menu = menu_surface(SharedString::from(format!("{}-menu", setup.id)))
		.track_focus(&focus)
		.w(GROUP_MENU_WIDTH)
		.max_h(setup.size.max_height)
		.on_key_down(cx.listener(move |view, event: &KeyDownEvent, window, cx| {
			if let Some(select_event) =
				position.event_for_key_down(event.keystroke.key.as_str())
			{
				cx.stop_propagation();
				on_key_down(view, select_event, window, cx);
			}
		}))
		// Controls click on key release, so the menu acts on release too.
		.on_key_up(cx.listener(move |view, event: &KeyUpEvent, window, cx| {
			if let Some(select_event) = key_up_position
				.event_for_key_up(event.keystroke.key.as_str(), choose_event)
			{
				cx.stop_propagation();
				on_key_up(view, select_event, window, cx);
			}
		}))
		.children(groups.iter().enumerate().map(|(group_index, group)| {
			let is_highlighted = group_index == highlighted_group;
			group_row(
				group_index,
				group,
				is_highlighted,
				&setup.icon_font,
				on_event,
				cx,
			)
		}));
	let menus_width = GROUP_MENU_WIDTH.to_pixels(setup.size.rem_size)
		+ SUBMENU_WIDTH.to_pixels(setup.size.rem_size)
		+ MENU_GAP;
	let is_submenu_beside = menus_width <= setup.size.available_width;
	let submenu_group = groups.into_iter().nth(highlighted_group);
	div()
		.flex()
		.map(|menus| {
			if is_submenu_beside {
				menus.items_start().gap(MENU_GAP)
			} else {
				menus.flex_col()
			}
		})
		.child(group_menu)
		.children(submenu_group.map(|group| submenu(setup, group, on_event, cx)))
}

fn option_groups(options: &[SelectOption]) -> Vec<OptionGroup> {
	let mut groups: Vec<OptionGroup> = Vec::new();
	for (index, option) in options.iter().enumerate() {
		match groups.last_mut() {
			Some(group) if group.name == option.group => group.options.end = index + 1,
			_ => groups.push(OptionGroup {
				name: option.group.clone(),
				options: index..index + 1,
			}),
		}
	}
	groups
}

fn group_row<V: 'static, F>(
	group_index: usize,
	group: &OptionGroup,
	is_highlighted: bool,
	icon_font: &SharedString,
	on_event: &Rc<F>,
	cx: &Context<V>,
) -> Stateful<Div>
where
	F: Fn(&mut V, SelectEvent, &mut Window, &mut Context<V>) + 'static,
{
	let (on_hover, on_click) = (Rc::clone(on_event), Rc::clone(on_event));
	let first_option = group.options.start;
	div()
		.id(group_index)
		.flex()
		.items_center()
		.justify_between()
		.gap_2()
		.h(theme::MENU_ROW_HEIGHT)
		.px_2()
		.rounded(theme::RADIUS)
		.text_xs()
		.cursor_pointer()
		.when(is_highlighted, |row| row.bg(theme::selected()))
		.on_mouse_move(cx.listener(move |view, _: &MouseMoveEvent, window, cx| {
			if !is_highlighted {
				on_hover(view, SelectEvent::Highlight(first_option), window, cx);
			}
		}))
		.on_click(cx.listener(move |view, _, window, cx| {
			on_click(view, SelectEvent::EnterSubmenu(first_option), window, cx);
		}))
		.child(div().min_w_0().truncate().child(group.name.clone()))
		.child(icon(icon_font, icons::CHEVRON_RIGHT, theme::text_muted()))
}

fn submenu<V: 'static, F>(
	setup: MenuSetup,
	group: OptionGroup,
	on_event: &Rc<F>,
	cx: &Context<V>,
) -> Stateful<Div>
where
	F: Fn(&mut V, SelectEvent, &mut Window, &mut Context<V>) + 'static,
{
	let OpenMenu { highlighted_index, is_in_submenu, .. } = setup.open_menu;
	let selected_index = setup.selected_index;
	let choose_event = choose_event(selected_index);
	let options = setup.options.into_iter().enumerate();
	menu_surface(SharedString::from(format!("{}-submenu", setup.id)))
		.w(SUBMENU_WIDTH)
		.max_h(setup.size.max_height)
		.child(submenu_heading(group.name))
		.children(options.filter(|(index, _)| group.options.contains(index)).map(
			|(index, option)| {
				let (on_hover, on_choose) = (Rc::clone(on_event), Rc::clone(on_event));
				let is_highlighted = is_in_submenu && highlighted_index == index;
				option_row(index, option, is_highlighted)
					.on_mouse_move(cx.listener(
						move |view, _: &MouseMoveEvent, window, cx| {
							if !is_highlighted {
								on_hover(
									view,
									SelectEvent::EnterSubmenu(index),
									window,
									cx,
								);
							}
						},
					))
					.on_click(cx.listener(move |view, _, window, cx| {
						on_choose(view, choose_event(index), window, cx);
					}))
					.when(selected_index == Some(index), |row| {
						row.child(icon(&setup.icon_font, icons::CHECK, theme::accent()))
					})
			},
		))
}

fn menu_surface(id: SharedString) -> Stateful<Div> {
	div()
		.id(id)
		.my_1()
		.overflow_y_scroll()
		.p_1()
		.rounded(theme::RADIUS)
		.bg(theme::overlay())
		.border_1()
		.border_color(theme::control_border())
		// Without occlusion, the pointer layer takes the press and closes the menu.
		.occlude()
}

fn submenu_heading(group: SharedString) -> Div {
	div()
		.flex()
		.items_center()
		.h(theme::MENU_ROW_HEIGHT)
		.mb_1()
		.px_2()
		.border_b(theme::LINE_WIDTH)
		.border_color(theme::border_strong())
		.child(muted_text(group).font_weight(gpui::FontWeight::SEMIBOLD))
}
