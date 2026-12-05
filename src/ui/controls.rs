use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
	AnyElement, AnyView, App, Bounds, Context, Corner, Div, ElementId, FocusHandle,
	KeyDownEvent, KeyUpEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
	MouseUpEvent, Pixels, Point, Rgba, ScrollHandle, SharedString, Stateful, Window,
	anchored, canvas, deferred, div, fill, point, prelude::*, px, relative, size,
};

use super::keyboard::Control;
use super::{icons, theme};

const POINTER_LAYER_PRIORITY: usize = 1;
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

fn menu_widths(id: &SharedString, window: &Window) -> (Pixels, Pixels) {
	let trigger_width = TRIGGER_WIDTHS
		.with_borrow(|widths| widths.get(id).copied())
		.unwrap_or_default();
	let rem_size = window.rem_size();
	let min_width = trigger_width.max(theme::MENU_MIN_WIDTH.to_pixels(rem_size));
	(min_width, theme::MENU_MAX_WIDTH.to_pixels(rem_size).max(min_width))
}

pub fn icon(icon_font: &SharedString, glyph: &'static str, color: Rgba) -> Div {
	div()
		.flex()
		.flex_none()
		.items_center()
		.justify_center()
		.font_family(icon_font.clone())
		.text_size(theme::ICON_SIZE)
		.text_color(color)
		.child(glyph)
}

#[derive(IntoElement)]
pub struct Panel {
	header: AnyElement,
	content: Div,
	background: Rgba,
	has_content: bool,
}

impl Panel {
	fn new(header: impl IntoElement, background: Rgba) -> Self {
		Self {
			header: header.into_any_element(),
			content: div().flex().flex_col().gap_3().p(theme::PANEL_PADDING),
			background,
			has_content: false,
		}
	}
}

impl ParentElement for Panel {
	fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
		for element in elements {
			self.content.extend([element]);
			self.has_content = true;
		}
	}
}

impl RenderOnce for Panel {
	fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
		div()
			.flex()
			.flex_col()
			.flex_grow()
			.flex_shrink_0()
			.w_full()
			.min_w_0()
			.rounded(theme::RADIUS)
			.bg(self.background)
			.border_1()
			.border_color(theme::border())
			.child(
				div()
					.flex()
					.flex_col()
					.flex_none()
					.w_full()
					.px(theme::PANEL_PADDING)
					.bg(theme::panel_header())
					.when(self.has_content, |strip| {
						strip.border_b_1().border_color(theme::border())
					})
					.child(self.header),
			)
			.when(self.has_content, |panel| panel.child(self.content))
	}
}

pub fn card(header: impl IntoElement) -> Panel {
	Panel::new(header, theme::surface())
}

pub fn chain_stage(header: impl IntoElement) -> Panel {
	Panel::new(header, theme::inset())
}

/// One step of the route, such as the input device.
pub fn flow_node(header: impl IntoElement) -> Panel {
	Panel::new(header, theme::surface())
}

pub fn group_panel(title: &'static str) -> Panel {
	let header = div()
		.flex()
		.items_center()
		.h(theme::GROUP_HEADER_HEIGHT)
		.child(muted_text(title).font_weight(gpui::FontWeight::SEMIBOLD));
	Panel::new(header, theme::surface())
}

pub fn group_grid(groups: Vec<(&'static str, Div)>, window: &Window) -> Div {
	let column_width = theme::GROUP_MIN_WIDTH.to_pixels(window.rem_size());
	let fits = |column_count: usize| {
		window.viewport_size().width >= column_width * column_count as f32
	};
	let column_count = match groups.len() {
		count if fits(count) => count,
		_ if fits(2) => 2,
		_ => 1,
	};
	div().grid().grid_cols(u16::try_from(column_count).unwrap_or(1)).gap_2().children(
		groups.into_iter().map(|(title, rows)| {
			div().flex().flex_col().min_w_0().child(group_panel(title).child(rows))
		}),
	)
}

pub fn card_header(
	icon_font: &SharedString,
	glyph: &'static str,
	title: &'static str,
	trailing: impl IntoElement,
) -> Div {
	div()
		.flex()
		.items_center()
		.justify_between()
		.gap_3()
		.min_h(theme::PANEL_HEADER_HEIGHT)
		.child(
			div()
				.flex()
				.items_center()
				.gap_2()
				.child(icon(icon_font, glyph, theme::text_muted()))
				.child(
					div()
						.text_sm()
						.font_weight(gpui::FontWeight::SEMIBOLD)
						.child(title),
				),
		)
		.child(div().flex().items_center().gap_2().child(trailing))
}

pub fn field(label: &'static str, control: impl IntoElement) -> Div {
	div()
		.flex()
		.flex_col()
		.gap_1()
		.child(div().text_xs().text_color(theme::text_muted()).child(label))
		.child(control)
}

pub fn muted_text(text: impl Into<SharedString>) -> Div {
	div().text_xs().text_color(theme::text_muted()).child(text.into())
}

/// A label on a plot, with a backing that keeps it legible over the plot.
pub fn plot_label(text: impl Into<SharedString>) -> Div {
	div()
		.absolute()
		.px_0p5()
		.rounded_sm()
		.bg(theme::plot_label_background())
		.text_size(theme::METER_LABEL_SIZE)
		.line_height(theme::METER_LABEL_SIZE)
		.text_color(theme::text_muted())
		.child(text.into())
}

pub fn toned_text(text: impl Into<SharedString>, tone: Tone) -> Div {
	let color = match tone {
		Tone::Neutral => theme::text_muted(),
		Tone::Good => theme::accent(),
		Tone::Warning => theme::warning(),
		Tone::Danger => theme::danger(),
	};
	div().text_xs().text_color(color).child(text.into())
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Tone {
	#[default]
	Neutral,
	Good,
	Warning,
	Danger,
}

pub fn badge(text: impl Into<SharedString>, tone: Tone) -> Div {
	let (text_color, background) = match tone {
		Tone::Neutral => (theme::text_muted(), theme::control()),
		Tone::Good => (theme::accent(), theme::accent_tint()),
		Tone::Warning => (theme::warning(), theme::warning_tint()),
		Tone::Danger => (theme::danger(), theme::danger_tint()),
	};
	div()
		.flex_none()
		.px_2()
		.py(px(2.0))
		.rounded(theme::RADIUS)
		.text_xs()
		.font_weight(gpui::FontWeight::MEDIUM)
		.text_color(text_color)
		.bg(background)
		.child(text.into())
}

pub fn notice(icon_font: &SharedString, text: impl Into<SharedString>) -> Div {
	div()
		.flex()
		.items_center()
		.gap_2()
		.px_3()
		.py_2()
		.rounded(theme::RADIUS)
		.bg(theme::warning_tint())
		.child(icon(icon_font, icons::WARNING, theme::warning()))
		.child(
			div()
				.flex_1()
				.min_w_0()
				.text_xs()
				.text_color(theme::text())
				.child(text.into()),
		)
}

pub fn button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Control {
	let label = label.into();
	Control::new(id, |button| {
		button_face(button, label)
			.cursor_pointer()
			.bg(theme::control())
			.hover(|button| button.bg(theme::hover()))
			.active(|button| button.bg(theme::selected()))
	})
}

pub fn disabled_button(
	id: impl Into<ElementId>,
	label: &'static str,
	reason: &'static str,
) -> Stateful<Div> {
	button_face(div().id(id), label)
		.opacity(theme::INACTIVE_OPACITY)
		.tooltip(text_tooltip(reason))
}

fn button_face<E: Styled + ParentElement>(
	button: E,
	label: impl Into<SharedString>,
) -> E {
	button
		.flex()
		.flex_none()
		.items_center()
		.justify_center()
		.h(theme::CONTROL_HEIGHT)
		.px_3()
		.rounded(theme::RADIUS)
		.border_1()
		.border_color(theme::control_border())
		.text_xs()
		.font_weight(gpui::FontWeight::MEDIUM)
		.text_color(theme::text())
		.child(label.into())
}

pub fn switch(id: impl Into<ElementId>, label: &'static str, is_on: bool) -> Control {
	Control::new(id, |switch| {
		switch
			.flex()
			.items_center()
			.gap_2()
			.h(theme::SEGMENT_HEIGHT)
			.cursor_pointer()
			.text_xs()
			.text_color(theme::text())
			.when(!label.is_empty(), |switch| switch.child(label))
			.child(switch_state(is_on))
	})
}

pub fn switch_state(is_on: bool) -> Div {
	let (track_color, thumb_color, border_color) = if is_on {
		(theme::accent(), theme::window_background(), theme::accent())
	} else {
		(theme::control(), theme::text_muted(), theme::control_border())
	};
	div()
		.flex()
		.items_center()
		.gap_2()
		.child(div().text_color(theme::text_muted()).child(if is_on {
			"On"
		} else {
			"Off"
		}))
		.child(
			div()
				.w(theme::SWITCH_WIDTH)
				.h(theme::SWITCH_HEIGHT)
				.p(px(2.0))
				.rounded(theme::RADIUS)
				.bg(track_color)
				.border_1()
				.border_color(border_color)
				.flex()
				.when(is_on, Styled::justify_end)
				.child(
					div()
						.w(theme::SWITCH_THUMB_WIDTH)
						.h(theme::SWITCH_THUMB_HEIGHT)
						.rounded(theme::RADIUS)
						.bg(thumb_color),
				),
		)
}

/// A button that holds a state, such as Freeze.
pub fn toggle_button(
	id: impl Into<ElementId>,
	label: &'static str,
	is_on: bool,
) -> Control {
	Control::new(id, |button| toggle_face(button, label, is_on).cursor_pointer())
}

/// A toggle button that shows its state but takes no input, with the reason in its
/// tooltip.
pub fn disabled_toggle_button(
	id: impl Into<ElementId>,
	label: &'static str,
	is_on: bool,
	reason: impl Into<SharedString>,
) -> Stateful<Div> {
	toggle_face(div().id(id), label, is_on)
		.opacity(theme::INACTIVE_OPACITY)
		.tooltip(text_tooltip(reason))
}

fn toggle_face<E: Styled + ParentElement>(
	button: E,
	label: &'static str,
	is_on: bool,
) -> E {
	let (border, background, text) = if is_on {
		(theme::accent(), theme::accent_tint(), theme::accent())
	} else {
		(theme::control_border(), theme::control(), theme::text_muted())
	};
	button
		.flex()
		.flex_none()
		.items_center()
		.justify_center()
		.h(theme::SEGMENT_HEIGHT)
		.px_2()
		.rounded(theme::RADIUS)
		.border_1()
		.border_color(border)
		.bg(background)
		.text_xs()
		.font_weight(gpui::FontWeight::MEDIUM)
		.text_color(text)
		.child(label)
}

pub fn icon_button(
	id: impl Into<ElementId>,
	icon_font: &SharedString,
	glyph: &'static str,
	action: &'static str,
) -> Control {
	Control::new(id, |button| {
		button
			.flex()
			.flex_none()
			.items_center()
			.justify_center()
			.size(theme::CONTROL_HEIGHT)
			.rounded(theme::RADIUS)
			.cursor_pointer()
			.hover(|button| button.bg(theme::hover()))
			.active(|button| button.bg(theme::selected()))
			.tooltip(text_tooltip(action))
			.child(icon(icon_font, glyph, theme::text_muted()))
	})
}

pub fn segmented<V: 'static>(
	id: &str,
	labels: &[&'static str],
	selected: Option<usize>,
	on_select: impl Fn(&mut V, usize, &mut Context<V>) + 'static,
	cx: &Context<V>,
) -> Div {
	let on_select = Rc::new(on_select);
	div()
		.flex()
		.flex_none()
		.rounded(theme::RADIUS)
		.bg(theme::inset())
		.border_1()
		.border_color(theme::control_border())
		.children(labels.iter().enumerate().map(|(index, label)| {
			let on_select = Rc::clone(&on_select);
			let is_selected = selected == Some(index);
			Control::new(SharedString::from(format!("{id}-{index}")), |segment| {
				segment
					.flex()
					.items_center()
					.h(theme::SEGMENT_HEIGHT)
					.px_3()
					.text_xs()
					.font_weight(gpui::FontWeight::MEDIUM)
					.cursor_pointer()
					.when(index > 0, |segment| {
						segment.border_l_1().border_color(theme::control_border())
					})
					.map(|segment| {
						if is_selected {
							segment.bg(theme::accent_fill()).text_color(theme::text())
						} else {
							segment.text_color(theme::text_muted()).hover(|segment| {
								segment.bg(theme::hover()).text_color(theme::text())
							})
						}
					})
					.child(*label)
			})
			.on_click(cx.listener(move |view, _, _, cx| {
				if !is_selected {
					on_select(view, index, cx);
				}
			}))
		}))
}

pub fn text_tooltip(
	text: impl Into<SharedString>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
	let text = text.into();
	move |_, cx| cx.new(|_| TextTooltip(text.clone())).into()
}

struct TextTooltip(SharedString);

impl Render for TextTooltip {
	fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
		tooltip_frame(tooltip_surface().child(self.0.clone()))
	}
}

/// GPUI lays a tooltip out without a width, so text would get the height of one
/// long line and overlap the next. The frame gives a definite width, in which the
/// surface shrinks to its text and wraps it before its height is measured.
pub fn tooltip_frame(surface: Div) -> Div {
	div().w(theme::TOOLTIP_MAX_WIDTH).flex().items_start().child(surface.min_w_0())
}

pub fn tooltip_surface() -> Div {
	div()
		.px_2()
		.py_1()
		.rounded(theme::RADIUS)
		.bg(theme::overlay())
		.border_1()
		.border_color(theme::border_strong())
		.text_xs()
		.text_color(theme::text())
}

#[derive(Default)]
pub struct SelectOption {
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
		let (min_width, max_width) = menu_widths(&setup.id, window);
		let menu = MenuSetup {
			min_width,
			max_width,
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

/// A device that follows from another selection, in the shape of a picker.
pub fn device_box(label: SharedString, detail: SharedString) -> Div {
	div()
		.flex()
		.items_center()
		.h(theme::PICKER_HEIGHT)
		.px_3()
		.rounded(theme::RADIUS)
		.border_1()
		.border_color(theme::border_strong())
		.bg(theme::inset())
		.child(select_label(label, Some(detail)))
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
	min_width: Pixels,
	max_width: Pixels,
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
		.min_w(setup.min_width)
		.max_w(setup.max_width)
		.max_h(theme::MENU_MAX_HEIGHT)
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
	menu.children(setup.options.into_iter().enumerate().map(|(index, option)| {
		let on_hover = Rc::clone(on_event);
		let on_choose = Rc::clone(on_event);
		let is_selected = selected_index == Some(index);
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
			.on_mouse_move(cx.listener(move |view, _: &MouseMoveEvent, window, cx| {
				if highlighted_index != index {
					on_hover(view, SelectEvent::Highlight(index), window, cx);
				}
			}))
			.on_click(cx.listener(move |view, _, window, cx| {
				on_choose(view, choose_event(index), window, cx);
			}))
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
			.when(is_selected, |row| {
				row.child(icon(&setup.icon_font, icons::CHECK, theme::accent()))
			})
	}))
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

pub struct SliderSetup {
	pub id: ElementId,
	pub fraction: f32,
	pub track_bounds: Rc<Cell<Bounds<Pixels>>>,
	pub is_dragging: bool,
}

const SLIDER_STEP: f32 = 0.01;
const SLIDER_PAGE: f32 = 0.1;

// The `bool` of `on_change` is true when the drag or the key press ends.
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
			.child(
				div()
					.w_full()
					.h(theme::SLIDER_TRACK_HEIGHT)
					.rounded(theme::RADIUS)
					.bg(theme::control_border())
					.child(
						div()
							.h_full()
							.w(relative(fraction))
							.rounded(theme::RADIUS)
							.bg(theme::accent()),
					),
			)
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
			div()
				.relative()
				.flex()
				.items_center()
				.w_full()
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
				.child(slider_thumb(fraction, false)),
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

pub fn scroll_indicator(scroll: ScrollHandle) -> impl IntoElement {
	canvas(
		|_, _, _| {},
		move |bounds, (), window, _| {
			let hidden_height = scroll.max_offset().height;
			if hidden_height <= px(1.0) {
				return;
			}
			let visible_share =
				bounds.size.height / (bounds.size.height + hidden_height);
			let thumb_height = bounds.size.height * visible_share;
			let scrolled_share = -scroll.offset().y / hidden_height;
			let thumb = Bounds {
				origin: point(
					bounds.right() - theme::SCROLL_INDICATOR_WIDTH,
					bounds.top() + (bounds.size.height - thumb_height) * scrolled_share,
				),
				size: size(theme::SCROLL_INDICATOR_WIDTH, thumb_height),
			};
			window.paint_quad(fill(thumb, theme::control_border()));
		},
	)
	.absolute()
	.top_0()
	.left_0()
	.size_full()
}

pub fn pointer_layer(window: &Window) -> Stateful<Div> {
	let viewport = window.viewport_size();
	div().id("pointer-layer").w(viewport.width).h(viewport.height).occlude()
}

pub fn float_over_window(layer: Stateful<Div>) -> AnyElement {
	deferred(anchored().position(point(px(0.0), px(0.0))).child(layer))
		.with_priority(POINTER_LAYER_PRIORITY)
		.into_any_element()
}

fn fraction_at(position: Point<Pixels>, track_bounds: Bounds<Pixels>) -> f32 {
	if track_bounds.size.width <= px(0.0) {
		return 0.0;
	}
	((position.x - track_bounds.origin.x) / track_bounds.size.width).clamp(0.0, 1.0)
}
