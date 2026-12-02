//! The building blocks of the UI. Every control is drawn in GPUI, never as a
//! native Windows control.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
	AnyElement, AnyView, App, Bounds, Context, Div, ElementId, MouseButton,
	MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Rgba, SharedString,
	Stateful, Window, anchored, canvas, deferred, div, point, prelude::*, px, relative,
};

use super::{icons, theme};

/// Floating layers, from lowest to highest. A full-window layer catches the
/// pointer while a menu is open or a slider is dragged.
const POINTER_LAYER_PRIORITY: usize = 1;
const MENU_PRIORITY: usize = 2;

/// One glyph of the icon font.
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

/// A surface for one part of the route.
pub fn card() -> Div {
	div()
		.flex()
		.flex_col()
		.gap_3()
		.p_4()
		.rounded_lg()
		.bg(theme::surface())
		.border_1()
		.border_color(theme::border())
}

/// The title row of a card: an icon, the title, and controls or a status on the
/// right.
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
		.min_h(px(24.0))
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

/// A control with its label above it.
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

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
	Neutral,
	Good,
	Warning,
}

/// A short status, such as an active mode.
pub fn badge(text: impl Into<SharedString>, tone: Tone) -> Div {
	let (text_color, background) = match tone {
		Tone::Neutral => (theme::text_muted(), theme::control()),
		Tone::Good => (theme::accent(), theme::accent_tint()),
		Tone::Warning => (theme::warning(), theme::warning_tint()),
	};
	div()
		.flex_none()
		.px_2()
		.py(px(2.0))
		.rounded_sm()
		.text_xs()
		.font_weight(gpui::FontWeight::MEDIUM)
		.text_color(text_color)
		.bg(background)
		.child(text.into())
}

/// A message inside a card that the user should act on or know.
pub fn notice(icon_font: &SharedString, text: impl Into<SharedString>) -> Div {
	div()
		.flex()
		.items_start()
		.gap_2()
		.px_3()
		.py_2()
		.rounded_md()
		.bg(theme::warning_tint())
		.child(icon(icon_font, icons::WARNING, theme::warning()).mt(px(1.0)))
		.child(div().flex_1().text_xs().text_color(theme::text()).child(text.into()))
}

/// A fact for power users: a small label and a value. Technical values use the
/// monospace font.
pub fn fact(label: &'static str, value: impl Into<SharedString>) -> Div {
	div()
		.flex()
		.flex_col()
		.gap(px(2.0))
		.min_w(px(180.0))
		.flex_1()
		.child(div().text_xs().text_color(theme::text_faint()).child(label))
		.child(
			div()
				.text_xs()
				.font_family(theme::MONOSPACE_FONT)
				.text_color(theme::text())
				.child(value.into()),
		)
}

pub fn button(
	id: impl Into<ElementId>,
	label: impl Into<SharedString>,
) -> Stateful<Div> {
	div()
		.id(id)
		.flex()
		.flex_none()
		.items_center()
		.justify_center()
		.h(theme::CONTROL_HEIGHT)
		.px_3()
		.rounded_md()
		.border_1()
		.border_color(theme::border())
		.text_xs()
		.font_weight(gpui::FontWeight::MEDIUM)
		.text_color(theme::text_muted())
		.cursor_pointer()
		.hover(|button| button.bg(theme::hover()).text_color(theme::text()))
		.child(label.into())
}

/// The main action of a card. A card has at most one.
pub fn primary_button(
	id: impl Into<ElementId>,
	label: impl Into<SharedString>,
) -> Stateful<Div> {
	div()
		.id(id)
		.flex()
		.flex_none()
		.items_center()
		.justify_center()
		.h(theme::CONTROL_HEIGHT)
		.px_3()
		.rounded_md()
		.bg(theme::primary_button())
		.text_xs()
		.font_weight(gpui::FontWeight::MEDIUM)
		.text_color(theme::text())
		.cursor_pointer()
		.hover(|button| button.bg(theme::primary_button_hover()))
		.child(label.into())
}

pub fn switch(
	id: impl Into<ElementId>,
	label: &'static str,
	is_on: bool,
) -> Stateful<Div> {
	let track_color = if is_on { theme::accent() } else { theme::meter_track() };
	div()
		.id(id)
		.flex()
		.items_center()
		.gap_2()
		.cursor_pointer()
		.text_xs()
		.text_color(theme::text_muted())
		.child(label)
		.child(
			div()
				.w(px(30.0))
				.h(px(16.0))
				.p(px(2.0))
				.rounded_full()
				.bg(track_color)
				.border_1()
				.border_color(theme::border_strong())
				.flex()
				.when(is_on, Styled::justify_end)
				.child(div().size(px(10.0)).rounded_full().bg(theme::text())),
		)
}

/// A row of mutually exclusive options. `selected` is `None` when no option
/// matches the current state, such as a custom channel mix.
pub fn segmented<V: 'static>(
	id: &'static str,
	labels: &[&'static str],
	selected: Option<usize>,
	on_select: impl Fn(&mut V, usize, &mut Context<V>) + 'static,
	cx: &Context<V>,
) -> Div {
	let on_select = Rc::new(on_select);
	div()
		.flex()
		.flex_none()
		.p(px(2.0))
		.gap(px(2.0))
		.rounded_md()
		.bg(theme::inset())
		.border_1()
		.border_color(theme::border())
		.children(labels.iter().enumerate().map(|(index, label)| {
			let on_select = Rc::clone(&on_select);
			let is_selected = selected == Some(index);
			div()
				.id((id, index))
				.flex()
				.items_center()
				.h(px(22.0))
				.px_3()
				.rounded_sm()
				.text_xs()
				.font_weight(gpui::FontWeight::MEDIUM)
				.cursor_pointer()
				.when(is_selected, |segment| {
					segment.bg(theme::selected()).text_color(theme::text())
				})
				.when(!is_selected, |segment| {
					segment
						.text_color(theme::text_muted())
						.hover(|segment| segment.text_color(theme::text()))
				})
				.on_click(cx.listener(move |view, _, _, cx| on_select(view, index, cx)))
				.child(*label)
		}))
}

/// A tooltip with one text, drawn in GPUI.
pub fn text_tooltip(
	text: impl Into<SharedString>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
	let text = text.into();
	move |_, cx| cx.new(|_| TextTooltip(text.clone())).into()
}

struct TextTooltip(SharedString);

impl Render for TextTooltip {
	fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
		div()
			.max_w(px(360.0))
			.px_2()
			.py_1()
			.rounded_md()
			.bg(theme::overlay())
			.border_1()
			.border_color(theme::border_strong())
			.text_xs()
			.text_color(theme::text())
			.child(self.0.clone())
	}
}

pub struct SelectOption {
	pub label: SharedString,
	pub detail: SharedString,
}

pub struct SelectSetup {
	pub id: &'static str,
	pub selected_label: SharedString,
	/// A second line under the selected label makes the select a picker, such
	/// as the format of a device.
	pub selected_detail: Option<SharedString>,
	pub selected_index: Option<usize>,
	pub options: Vec<SelectOption>,
	pub is_open: bool,
}

/// A button that opens a menu of options below it.
pub fn select<V: 'static>(
	setup: SelectSetup,
	on_toggle: impl Fn(&mut V, &mut Context<V>) + 'static,
	on_choose: impl Fn(&mut V, usize, &mut Context<V>) + 'static,
	window: &Window,
	cx: &Context<V>,
) -> AnyElement {
	let on_toggle = Rc::new(on_toggle);
	let is_picker = setup.selected_detail.is_some();
	let trigger = div()
		.id(setup.id)
		.flex()
		.items_center()
		.justify_between()
		.gap_2()
		.h(if is_picker { theme::PICKER_HEIGHT } else { theme::CONTROL_HEIGHT })
		.px_3()
		.rounded_md()
		.border_1()
		.border_color(if setup.is_open {
			theme::border_strong()
		} else {
			theme::border()
		})
		.bg(theme::control())
		.cursor_pointer()
		.hover(|trigger| trigger.bg(theme::hover()))
		.on_click(cx.listener({
			let on_toggle = Rc::clone(&on_toggle);
			move |view, _, _, cx| on_toggle(view, cx)
		}))
		.child(
			div()
				.flex()
				.flex_col()
				.min_w_0()
				.child(div().truncate().text_sm().child(setup.selected_label))
				.children(setup.selected_detail.map(|detail| {
					div()
						.truncate()
						.text_xs()
						.font_family(theme::MONOSPACE_FONT)
						.text_color(theme::text_muted())
						.child(detail)
				})),
		)
		.child(div().flex_none().text_xs().text_color(theme::text_muted()).child("▾"));
	let mut container = div().flex().flex_col().min_w_0().child(trigger);
	if setup.is_open {
		let on_choose = Rc::new(on_choose);
		let menu = div()
			.id(SharedString::from(format!("{}-menu", setup.id)))
			.mt_1()
			.min_w(px(280.0))
			.max_h(px(340.0))
			.overflow_y_scroll()
			.p_1()
			.rounded_lg()
			.bg(theme::overlay())
			.border_1()
			.border_color(theme::border_strong())
			// Without occlusion, the pointer layer below the menu would take the
			// press on an option and close the menu before the click.
			.occlude()
			.children(setup.options.into_iter().enumerate().map(|(index, option)| {
				let on_choose = Rc::clone(&on_choose);
				div()
					.id(index)
					.flex()
					.justify_between()
					.items_center()
					.gap_4()
					.px_2()
					.py_1()
					.rounded_md()
					.text_sm()
					.cursor_pointer()
					.when(setup.selected_index == Some(index), |row| {
						row.bg(theme::selected())
					})
					.hover(|row| row.bg(theme::hover()))
					.on_click(
						cx.listener(move |view, _, _, cx| on_choose(view, index, cx)),
					)
					.child(option.label)
					.child(
						div()
							.text_xs()
							.font_family(theme::MONOSPACE_FONT)
							.text_color(theme::text_muted())
							.child(option.detail),
					)
			}));
		container = container
			.child(float_over_window(pointer_layer(window).on_mouse_down(
				MouseButton::Left,
				cx.listener(move |view, _: &MouseDownEvent, _, cx| on_toggle(view, cx)),
			)))
			.child(
				deferred(anchored().snap_to_window().child(menu))
					.with_priority(MENU_PRIORITY),
			);
	}
	container.into_any_element()
}

pub struct SliderSetup {
	pub id: ElementId,
	/// The position of the thumb, from 0 to 1.
	pub fraction: f32,
	/// The layout writes the bounds of the track here, so that the pointer
	/// position becomes a fraction.
	pub track_bounds: Rc<Cell<Bounds<Pixels>>>,
	pub is_dragging: bool,
}

/// A horizontal slider. `on_change` receives the new fraction, and `true` when
/// the drag ends.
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
	let track = div()
		.id(setup.id)
		.relative()
		.flex_1()
		.h(px(18.0))
		.flex()
		.items_center()
		.cursor_pointer()
		.child(
			canvas(move |bounds, _, _| bounds_for_layout.set(bounds), |_, (), _, _| {})
				.absolute()
				.size_full(),
		)
		.child(div().w_full().h(px(4.0)).rounded_full().bg(theme::meter_track()).child(
			div().h_full().w(relative(fraction)).rounded_full().bg(theme::accent()),
		))
		.child(
			div()
				.absolute()
				.left(relative(fraction))
				.ml(px(-6.0))
				.size(px(12.0))
				.rounded_full()
				.bg(theme::text())
				.border_1()
				.border_color(theme::border_strong()),
		)
		.on_mouse_down(
			MouseButton::Left,
			cx.listener({
				let on_change = Rc::clone(&on_change);
				move |view, event: &MouseDownEvent, _, cx| {
					on_drag_start(view, cx);
					on_change(
						view,
						fraction_at(event.position, bounds_for_press.get()),
						false,
						cx,
					);
				}
			}),
		);
	let mut container = div().flex().flex_1().child(track);
	if setup.is_dragging {
		let bounds_for_move = Rc::clone(&setup.track_bounds);
		let bounds_for_release = Rc::clone(&setup.track_bounds);
		let on_release = Rc::clone(&on_change);
		container = container.child(float_over_window(
			pointer_layer(window)
				.on_mouse_move(cx.listener(
					move |view, event: &MouseMoveEvent, _, cx| {
						on_change(
							view,
							fraction_at(event.position, bounds_for_move.get()),
							false,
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

/// A transparent layer over the whole window, so that a menu closes on any
/// click, and a slider follows the pointer outside of its track.
fn pointer_layer(window: &Window) -> Stateful<Div> {
	let viewport = window.viewport_size();
	div().id("pointer-layer").w(viewport.width).h(viewport.height).occlude()
}

fn float_over_window(layer: Stateful<Div>) -> AnyElement {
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
