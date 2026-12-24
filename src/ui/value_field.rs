use std::cell::Cell;
use std::rc::Rc;
use std::sync::LazyLock;

use gpui::{
	AccessibleAction, AnyElement, App, Bounds, ClickEvent, ClipboardItem, Context,
	CursorStyle, Div, ElementId, KeyDownEvent, KeyUpEvent, Keystroke, MouseButton,
	MouseDownEvent, Pixels, Rgba, Role, SharedString, Stateful, Window, div,
	prelude::*, px, relative,
};
use mic_processor::dsp::{Parameter, ParameterKind, Unit};
use mic_processor::engine::{ChannelMix, MonitorVolume};

use super::controls::{DragMove, follow_drag, icon, measure_bounds};
use super::help::Help;
use super::keyboard::Control;
use super::text_field::caret;
use super::{MainWindow, theme};
use crate::app::Microphone;
use crate::chain_editor::EffectKey;
use crate::ui::assets::Icon;

/// The share of the range that an arrow key moves.
const ARROW_SHARE: f32 = 0.01;
/// The share of the range that Page Up and Page Down move.
const PAGE_SHARE: f32 = 0.1;
/// How much slower a value follows the pointer while the user holds Shift.
const FINE_DRAG_FACTOR: f32 = 0.1;
/// A shorter move of the pointer is a click.
const DRAG_THRESHOLD: Pixels = px(3.0);

const KEYS: &str = "The arrow keys change it. Shift makes small steps.";
const KEYS_WITH_DEFAULT: &str =
	"The arrow keys change it. Shift makes small steps. Delete resets it.";

/// Bounds that are known only after the layout.
pub(super) type MeasuredBounds = Rc<Cell<Bounds<Pixels>>>;

/// The effect and the index of its parameter.
pub(super) type ParameterId = (EffectKey, usize);

/// A number that the user can drag, step, and type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum ValueId {
	Parameter(ParameterId),
	PluginParameter(ParameterId),
	WindowsVolume(Microphone),
	MonitorVolume,
	ChannelWeight(usize),
}

impl ValueId {
	pub fn belongs_to(self, effect: EffectKey) -> bool {
		matches!(
			self,
			Self::Parameter((key, _)) | Self::PluginParameter((key, _)) if key == effect
		)
	}
}

static WINDOWS_VOLUME: LazyLock<Parameter> = LazyLock::new(|| {
	Parameter::number("volume", "Volume", Unit::Percent, (0.0, 100.0), 100.0)
		.with_decimals(0)
		.described("The volume of the device in Windows, which every app shares.")
});

static MONITOR_VOLUME: LazyLock<Parameter> = LazyLock::new(|| {
	let range = (MonitorVolume::LOWEST_DECIBELS, MonitorVolume::HIGHEST_DECIBELS);
	let default = MonitorVolume::default().decibels();
	Parameter::number("monitor_volume", "Volume", Unit::Decibels, range, default)
		.described("The volume of monitoring. It never changes the output device.")
});

static CHANNEL_WEIGHT: LazyLock<Parameter> = LazyLock::new(|| {
	let range = (0.0, ChannelMix::MAX_WEIGHT);
	Parameter::number("weight", "Weight", Unit::None, range, 0.0)
		.with_decimals(0)
		.described(
			"How much of the channel goes into the mono signal. The weights of all channels scale to 100% together.",
		)
});

static PLUGIN_VALUE: LazyLock<Parameter> = LazyLock::new(|| {
	Parameter::number("value", "Value", Unit::None, (0.0, 1.0), 0.0)
		.with_decimals(3)
		.described(
			"A parameter of the plugin. Type its position in the range, from 0 to 1.",
		)
});

/// What a field shows besides its number.
pub(super) struct NumberField {
	pub id: ValueId,
	pub name: SharedString,
	/// Replaces the number, such as the text that a plugin gives for its value.
	pub text: Option<SharedString>,
	/// A short name inside the field, for a field without a label.
	pub prefix: Option<SharedString>,
	pub help: Help,
	/// Whether the value has an effect now.
	pub is_active: bool,
}

impl NumberField {
	pub fn new(id: ValueId, name: impl Into<SharedString>, help: Help) -> Self {
		Self { id, name: name.into(), text: None, prefix: None, help, is_active: true }
	}
}

pub(super) struct ValueEdit {
	id: ValueId,
	text: String,
	is_replacing: bool,
}

/// A press on a number, which becomes a drag when the pointer moves.
pub(super) struct ValueDrag {
	id: ValueId,
	last_x: Pixels,
	distance: Pixels,
	fraction: f32,
	width: Pixels,
	has_moved: bool,
}

impl MainWindow {
	/// The range, the unit, and the format of a value.
	pub(super) fn quantity_of(&self, id: ValueId) -> Option<&'static Parameter> {
		Some(match id {
			ValueId::Parameter((key, index)) => {
				&self.controller.built_in_state(key)?.values().parameters()[index]
			},
			ValueId::PluginParameter(_) => &PLUGIN_VALUE,
			ValueId::WindowsVolume(_) => &WINDOWS_VOLUME,
			ValueId::MonitorVolume => &MONITOR_VOLUME,
			ValueId::ChannelWeight(_) => &CHANNEL_WEIGHT,
		})
	}

	fn value_of(&self, id: ValueId) -> Option<f32> {
		match id {
			ValueId::Parameter((key, index)) => {
				Some(self.controller.built_in_state(key)?.values().get(index))
			},
			ValueId::PluginParameter((key, index)) => {
				self.controller.plugin_parameter(key, index)
			},
			ValueId::WindowsVolume(microphone) => {
				Some(self.controller.volume_state(microphone)?.volume_scalar * 100.0)
			},
			ValueId::MonitorVolume => {
				Some(self.controller.settings().monitor_volume.decibels())
			},
			ValueId::ChannelWeight(channel) => {
				self.controller.channel_mix()?.weights().get(channel).copied()
			},
		}
	}

	/// The value of Reset, or `None` when the app knows no better value.
	fn default_of(&self, id: ValueId) -> Option<f32> {
		match id {
			ValueId::Parameter(_) | ValueId::MonitorVolume => {
				self.quantity_of(id).map(|quantity| quantity.default)
			},
			ValueId::PluginParameter((key, index)) => {
				self.controller.plugin_parameter_default(key, index)
			},
			ValueId::WindowsVolume(_) | ValueId::ChannelWeight(_) => None,
		}
	}

	/// The last change of a drag or of a long key press is final.
	fn set_value(&mut self, id: ValueId, value: f32, is_final: bool) {
		match id {
			ValueId::Parameter((key, index)) => {
				self.controller.set_parameter(key, index, value, is_final);
			},
			ValueId::PluginParameter((key, index)) => {
				self.controller.set_plugin_parameter(key, index, value, is_final);
			},
			ValueId::WindowsVolume(microphone) => {
				self.controller.set_volume(microphone, value, is_final);
			},
			ValueId::MonitorVolume => {
				self.controller
					.set_monitor_volume(MonitorVolume::nearest(value), is_final);
			},
			ValueId::ChannelWeight(channel) => {
				let Some(mix) = self.controller.channel_mix() else {
					return;
				};
				let mut weights = mix.weights().to_vec();
				if let Some(weight) = weights.get_mut(channel) {
					*weight = value;
				}
				self.controller.set_channel_mix(ChannelMix::nearest(weights), is_final);
			},
		}
	}

	/// The help of a number that is not a parameter of an effect.
	pub(super) fn help_of_value(
		&self,
		id: ValueId,
		title: impl Into<SharedString>,
	) -> Help {
		let default = self.default_of(id);
		match self.quantity_of(id) {
			Some(quantity) => {
				number_help(title, quantity.description, quantity, default)
			},
			None => Help::name(title),
		}
	}

	pub(super) fn render_number(
		&mut self,
		field: NumberField,
		cx: &mut Context<Self>,
	) -> AnyElement {
		let id = field.id;
		let (Some(quantity), Some(value)) = (self.quantity_of(id), self.value_of(id))
		else {
			return div().into_any_element();
		};
		let ParameterKind::Number { minimum, maximum, unit, .. } = quantity.kind else {
			return div().into_any_element();
		};
		let is_changing = self.active_value == Some(id);
		let is_editing = self.is_editing(id);
		let bounds = Rc::clone(self.field_bounds.entry(id).or_default());
		let bounds_for_press = Rc::clone(&bounds);
		let entity = cx.entity();
		let step = |direction: f32| {
			let entity = entity.clone();
			move |_: Option<&_>, _: &mut Window, cx: &mut App| {
				entity.update(cx, |main_window, cx| {
					let changed = stepped(quantity, value, direction * ARROW_SHARE);
					main_window.set_value(id, changed, true);
					cx.notify();
				});
			}
		};
		let content = self.render_number_content(&field, quantity, value, unit);
		let fraction = quantity.fraction_of(value);
		let zero_fraction = if minimum < 0.0 && maximum > 0.0 {
			quantity.fraction_of(0.0)
		} else {
			0.0
		};
		let track_colors = TrackColors::of(is_changing, field.is_active);
		let control = Control::new(
			element_id(id, "value"),
			Role::SpinButton,
			field.name,
			|control| {
				control
					.aria_numeric_value(f64::from(value))
					.aria_min_numeric_value(f64::from(minimum))
					.aria_max_numeric_value(f64::from(maximum))
					.aria_value(quantity.format_value_with_unit(value))
					.on_a11y_action(AccessibleAction::Increment, step(1.0))
					.on_a11y_action(AccessibleAction::Decrement, step(-1.0))
					.flex()
					.flex_1()
					.min_w_0()
					.h(theme::CONTROL_HEIGHT)
					.items_center()
					.px_2()
					.pb(theme::FIELD_TRACK_HEIGHT)
					.border_1()
					.rounded(theme::RADIUS)
					.map(|control| field_colors(control, is_changing))
					.cursor(if is_editing {
						CursorStyle::IBeam
					} else {
						CursorStyle::ResizeLeftRight
					})
					.child(measure_bounds(bounds))
					.child(range_track(fraction, zero_fraction, track_colors))
					.child(content)
					.on_mouse_down(
						MouseButton::Left,
						cx.listener(
							move |main_window, event: &MouseDownEvent, _, cx| {
								let width = bounds_for_press.get().size.width;
								main_window.press_value(id, fraction, width, event, cx);
							},
						),
					)
					.on_key_down(cx.listener(
						move |main_window, event: &KeyDownEvent, _, cx| {
							main_window.follow_value_key(id, event, cx);
						},
					))
					.on_key_up(cx.listener(
						move |main_window, event: &KeyUpEvent, _, cx| {
							if step_of(&event.keystroke).is_some() {
								main_window.set_value(id, value, true);
								main_window.active_value = None;
								cx.notify();
							}
						},
					))
			},
		)
		.help(field.help);
		let control = if is_changing { control.without_focus_ring() } else { control };
		control
			.on_click(cx.listener(move |main_window, event: &ClickEvent, _, cx| {
				// Enter already started or ended the edit when it was pressed.
				if !event.is_keyboard() {
					let drag = DragMove {
						position: event.position(),
						is_fine: false,
						is_released: true,
					};
					main_window.follow_value_drag(drag, cx);
				}
			}))
			.into_any_element()
	}

	/// The value, or the text that the user types instead.
	fn render_number_content(
		&self,
		field: &NumberField,
		quantity: &Parameter,
		value: f32,
		unit: Unit,
	) -> Div {
		let line = div()
			.relative()
			.flex()
			.flex_1()
			.min_w_0()
			.items_center()
			.justify_end()
			.overflow_hidden()
			.whitespace_nowrap()
			.font_weight(theme::WEIGHT_STRONG)
			.when(!field.is_active, |line| line.text_color(theme::text_low()))
			.children(field.prefix.clone().map(|prefix| {
				div()
					.mr_auto()
					.font_weight(theme::WEIGHT_TEXT)
					.text_color(theme::text_low())
					.child(prefix)
			}));
		if let Some(edit) = self.value_edit.as_ref().filter(|edit| edit.id == field.id)
		{
			return line
				.child(
					div()
						.when(edit.is_replacing, |text| {
							text.bg(theme::accent_surface())
						})
						.child(edit.text.clone()),
				)
				.child(caret());
		}
		if let Some(text) = &field.text {
			return line.child(div().truncate().child(text.clone()));
		}
		line.child(signed_value(quantity, value)).when(unit != Unit::None, |line| {
			let gap = if unit == Unit::Ratio { px(0.0) } else { theme::UNIT_GAP };
			line.child(
				div()
					.pl(gap)
					.font_weight(theme::WEIGHT_TEXT)
					.text_color(theme::text_low())
					.child(unit.symbol()),
			)
		})
	}

	/// Whether Reset has nothing to do.
	pub(super) fn is_at_default(&self, id: ValueId) -> bool {
		match (self.default_of(id), self.value_of(id)) {
			(Some(default), Some(value)) => (value - default).abs() <= f32::EPSILON,
			_ => true,
		}
	}

	pub(super) fn reset_value(&mut self, id: ValueId) {
		if let Some(default) = self.default_of(id) {
			self.set_value(id, default, true);
		}
	}

	/// Resets a value that is not at its default. The space stays without it.
	pub(super) fn render_value_reset(
		&self,
		id: ValueId,
		name: &str,
		cx: &Context<Self>,
	) -> Option<Control> {
		let action = format!("Reset {name}");
		(!self.is_at_default(id)).then(|| {
			Control::new(
				element_id(id, "reset"),
				Role::Button,
				action.clone(),
				|reset| {
					reset
						.flex()
						.flex_none()
						.items_center()
						.justify_center()
						.size(theme::RESET_SIZE)
						.rounded(theme::RADIUS)
						.cursor_pointer()
						.hover(|reset| reset.bg(theme::row_pressed()))
						.child(icon(
							Icon::Reset,
							theme::SMALL_ICON_SIZE,
							theme::text_low(),
						))
				},
			)
			.focus_inside()
			.help(Help::name(action))
			.on_click(cx.listener(move |main_window, _, _, cx| {
				main_window.reset_value(id);
				cx.notify();
			}))
		})
	}

	fn is_editing(&self, id: ValueId) -> bool {
		self.value_edit.as_ref().is_some_and(|edit| edit.id == id)
	}

	fn press_value(
		&mut self,
		id: ValueId,
		fraction: f32,
		width: Pixels,
		event: &MouseDownEvent,
		cx: &mut Context<Self>,
	) {
		self.active_value = Some(id);
		self.value_drag = Some(ValueDrag {
			id,
			last_x: event.position.x,
			distance: px(0.0),
			fraction,
			width,
			has_moved: false,
		});
		cx.notify();
	}

	/// A press without a move starts to edit the text of the number.
	fn follow_value_drag(&mut self, step: DragMove, cx: &mut Context<Self>) {
		let Some(drag) = &mut self.value_drag else {
			return;
		};
		let moved = step.position.x - drag.last_x;
		drag.last_x = step.position.x;
		let id = drag.id;
		if !drag.has_moved {
			drag.distance += moved;
			drag.has_moved = drag.distance.abs() > DRAG_THRESHOLD;
		} else if drag.width > px(0.0) {
			let factor = if step.is_fine { FINE_DRAG_FACTOR } else { 1.0 };
			drag.fraction =
				(drag.fraction + moved / drag.width * factor).clamp(0.0, 1.0);
		}
		let (has_moved, fraction) = (drag.has_moved, drag.fraction);
		if step.is_released {
			self.value_drag = None;
			self.active_value = None;
		}
		if has_moved {
			if let Some(quantity) = self.quantity_of(id) {
				self.set_value(id, quantity.value_at(fraction), step.is_released);
			}
		} else if step.is_released {
			self.start_value_edit(id);
		}
		cx.notify();
	}

	/// Follows the drag of a number outside its field.
	pub(super) fn render_value_drag(
		&self,
		window: &Window,
		cx: &Context<Self>,
	) -> Option<AnyElement> {
		self.value_drag.is_some().then(|| {
			follow_drag(
				CursorStyle::ResizeLeftRight,
				|main_window: &mut Self, step, cx| {
					main_window.follow_value_drag(step, cx);
				},
				window,
				cx,
			)
		})
	}

	fn start_value_edit(&mut self, id: ValueId) {
		self.commit_value_edit();
		let (Some(quantity), Some(value)) = (self.quantity_of(id), self.value_of(id))
		else {
			return;
		};
		self.value_edit = Some(ValueEdit {
			id,
			text: quantity.format_value(value),
			is_replacing: true,
		});
		self.active_value = Some(id);
	}

	/// Keeps the old value if the typed text is not a number.
	pub(super) fn commit_value_edit(&mut self) {
		self.active_value = None;
		let Some(edit) = self.value_edit.take() else {
			return;
		};
		let value =
			self.quantity_of(edit.id).and_then(|quantity| quantity.parse(&edit.text));
		if let Some(value) = value {
			self.set_value(edit.id, value, true);
		}
	}

	pub(super) fn forget_values(&mut self) {
		self.active_value = None;
		self.value_drag = None;
		self.value_edit = None;
		self.field_bounds.clear();
	}

	fn follow_value_key(
		&mut self,
		id: ValueId,
		event: &KeyDownEvent,
		cx: &mut Context<Self>,
	) {
		if self.apply_value_key(id, event, cx) {
			cx.stop_propagation();
			cx.notify();
		}
	}

	fn apply_value_key(
		&mut self,
		id: ValueId,
		event: &KeyDownEvent,
		cx: &mut Context<Self>,
	) -> bool {
		let keystroke = &event.keystroke;
		let modifiers = keystroke.modifiers;
		let is_editing = self.is_editing(id);
		if let Some(step) = step_of(keystroke) {
			self.commit_value_edit();
			if let (Some(quantity), Some(value)) =
				(self.quantity_of(id), self.value_of(id))
			{
				self.active_value = Some(id);
				self.set_value(id, step.apply(quantity, value), false);
			}
			return true;
		}
		match keystroke.key.as_str() {
			"enter" if is_editing => self.commit_value_edit(),
			"enter" => self.start_value_edit(id),
			"escape" if is_editing => {
				self.value_edit = None;
				self.active_value = None;
			},
			"backspace" | "delete" if is_editing => {
				if let Some(edit) = &mut self.value_edit {
					if edit.is_replacing {
						edit.text.clear();
					} else {
						edit.text.pop();
					}
					edit.is_replacing = false;
				}
			},
			"backspace" | "delete" => {
				if let Some(default) = self.default_of(id) {
					self.set_value(id, default, true);
				}
			},
			"c" if modifiers.control => {
				if let (Some(quantity), Some(value)) =
					(self.quantity_of(id), self.value_of(id))
				{
					cx.write_to_clipboard(ClipboardItem::new_string(
						quantity.format_value(value),
					));
				}
			},
			"v" if modifiers.control => {
				let Some(pasted) =
					cx.read_from_clipboard().and_then(|contents| contents.text())
				else {
					return false;
				};
				self.type_into_value(id, &pasted);
			},
			key if key.chars().count() == 1
				&& !modifiers.control
				&& !modifiers.alt
				&& key.chars().all(is_value_character) =>
			{
				self.type_into_value(id, key);
			},
			_ => return false,
		}
		true
	}

	fn type_into_value(&mut self, id: ValueId, typed: &str) {
		if !self.is_editing(id) {
			self.start_value_edit(id);
		}
		if let Some(edit) = &mut self.value_edit {
			if edit.is_replacing {
				edit.text.clear();
				edit.is_replacing = false;
			}
			edit.text.extend(
				typed.trim().chars().filter(|typed| is_value_character(*typed)),
			);
		}
	}
}

#[derive(Clone, Copy)]
enum Step {
	/// A share of the range.
	Share(f32),
	/// The smallest step that the value shows.
	Smallest(f32),
	First,
	Last,
}

impl Step {
	fn apply(self, quantity: &Parameter, value: f32) -> f32 {
		let ParameterKind::Number { minimum, maximum, decimal_count, .. } =
			quantity.kind
		else {
			return value;
		};
		match self {
			Self::Share(share) => stepped(quantity, value, share),
			Self::Smallest(direction) => (value
				+ direction * smallest_step(decimal_count))
			.clamp(minimum, maximum),
			Self::First => minimum,
			Self::Last => maximum,
		}
	}
}

/// The step of an arrow, Home, End, Page Up, or Page Down.
fn step_of(keystroke: &Keystroke) -> Option<Step> {
	let arrow = |direction: f32| {
		if keystroke.modifiers.shift {
			Step::Smallest(direction)
		} else {
			Step::Share(direction * ARROW_SHARE)
		}
	};
	Some(match keystroke.key.as_str() {
		"left" | "down" => arrow(-1.0),
		"right" | "up" => arrow(1.0),
		"pagedown" => Step::Share(-PAGE_SHARE),
		"pageup" => Step::Share(PAGE_SHARE),
		"home" => Step::First,
		"end" => Step::Last,
		_ => return None,
	})
}

/// Moves by a share of the range, and at least by the smallest step.
fn stepped(quantity: &Parameter, value: f32, share: f32) -> f32 {
	let ParameterKind::Number { minimum, maximum, decimal_count, .. } = quantity.kind
	else {
		return value;
	};
	let moved = quantity.value_at(quantity.fraction_of(value) + share);
	let smallest = smallest_step(decimal_count);
	if (moved - value).abs() < smallest {
		(value + smallest.copysign(share)).clamp(minimum, maximum)
	} else {
		moved
	}
}

fn smallest_step(decimal_count: usize) -> f32 {
	10_f32.powi(-i32::try_from(decimal_count).unwrap_or(0))
}

/// A value of a range on both sides of 0 shows its sign.
fn signed_value(quantity: &Parameter, value: f32) -> String {
	let text = quantity.format_value(value);
	let has_sign =
		matches!(quantity.kind, ParameterKind::Number { minimum, .. } if minimum < 0.0);
	if has_sign && value > 0.0 { format!("+{text}") } else { text }
}

fn is_value_character(character: char) -> bool {
	matches!(character, '0'..='9' | '.' | ',' | '-' | '+' | 'k' | 'K')
}

#[derive(Clone, Copy)]
struct TrackColors {
	fill: Rgba,
	handle: Rgba,
}

impl TrackColors {
	/// `is_active` is false for a value that has no effect now.
	fn of(is_changing: bool, is_active: bool) -> Self {
		if is_changing {
			Self { fill: theme::accent(), handle: theme::accent() }
		} else if is_active {
			Self { fill: theme::field_fill(), handle: theme::text() }
		} else {
			Self { fill: theme::field_border_hover(), handle: theme::text_low() }
		}
	}
}

fn field_colors(control: Stateful<Div>, is_changing: bool) -> Stateful<Div> {
	if is_changing {
		control.border_color(theme::accent()).bg(theme::field_changing())
	} else {
		control
			.border_color(theme::field_border())
			.bg(theme::field())
			.hover(|control| control.border_color(theme::field_border_hover()))
	}
}

/// Shows at the bottom edge where the value is in its range. The fill starts at 0
/// when the range goes below and above it.
fn range_track(fraction: f32, zero_fraction: f32, colors: TrackColors) -> Div {
	let fraction = fraction.clamp(0.0, 1.0);
	let start = fraction.min(zero_fraction);
	let end = fraction.max(zero_fraction);
	div()
		.absolute()
		.left_0()
		.right_0()
		.bottom_0()
		.h(theme::FIELD_HANDLE_HEIGHT)
		.overflow_hidden()
		.rounded_b(theme::RADIUS_SMALL)
		.child(
			div()
				.absolute()
				.left_0()
				.right_0()
				.bottom_0()
				.h(theme::FIELD_TRACK_HEIGHT)
				.bg(theme::field_track())
				.child(
					div()
						.absolute()
						.left(relative(start))
						.w(relative(end - start))
						.h_full()
						.bg(colors.fill),
				),
		)
		.child(
			div().absolute().left_0().right(theme::FIELD_HANDLE_WIDTH).h_full().child(
				div()
					.absolute()
					.left(relative(fraction))
					.w(theme::FIELD_HANDLE_WIDTH)
					.h_full()
					.bg(colors.handle),
			),
		)
}

fn element_id(id: ValueId, part: &str) -> ElementId {
	SharedString::from(format!("{id:?}-{part}")).into()
}
/// The help of a number, with its range and its default.
pub(super) fn number_help(
	title: impl Into<SharedString>,
	text: impl Into<SharedString>,
	quantity: &'static Parameter,
	default: Option<f32>,
) -> Help {
	let keys = if default.is_some() { KEYS_WITH_DEFAULT } else { KEYS };
	Help::new(title, text)
		.with_facts(move || describe_range(quantity, default))
		.with_keys(keys)
}

fn describe_range(quantity: &Parameter, default: Option<f32>) -> String {
	let ParameterKind::Number { minimum, maximum, .. } = quantity.kind else {
		return String::new();
	};
	let range = format!(
		"{} to {}",
		quantity.format_value(minimum),
		quantity.format_value_with_unit(maximum)
	);
	match default {
		Some(default) => {
			format!("{range} · Default {}", quantity.format_value_with_unit(default))
		},
		None => range,
	}
}
