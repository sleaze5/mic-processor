//! The controls of the parameters of an effect: a slider with a typed value, a
//! choice, or a switch.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
	AnyElement, Bounds, Context, Div, ElementId, KeyDownEvent, Pixels, SharedString,
	Window, div, prelude::*,
};
use mic_processor::dsp::{Parameter, ParameterKind, Unit};

use super::controls::{
	SelectOption, SelectSetup, SliderSetup, icon_button, muted_text, segmented, select,
	slider, switch, text_tooltip,
};
use super::effect_card::EffectView;
use super::keyboard::Control;
use super::{MainWindow, SelectId, icons, theme};
use crate::chain_editor::EffectKey;

/// A choice with more options than this is a select.
const MAX_SEGMENTS: usize = 4;

/// One parameter of one effect.
pub(super) type ParameterId = (EffectKey, usize);

/// The text that the user types into the value of a parameter.
pub(super) struct ValueEdit {
	parameter: ParameterId,
	text: String,
	/// The first typed character replaces the whole text.
	is_replacing: bool,
}

impl MainWindow {
	/// Every parameter of an effect, below the heading of its group.
	pub(super) fn render_parameters(
		&mut self,
		view: &EffectView,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Div {
		let parameters = view.state.values().parameters();
		let mut sections = div().flex().flex_col().gap_3();
		for group in parameters.chunk_by(|first, second| first.group == second.group) {
			let first_index = parameters
				.iter()
				.position(|parameter| parameter.key == group[0].key)
				.unwrap_or(0);
			let mut rows = div().flex().flex_wrap().gap_x_6().gap_y_2();
			for offset in 0..group.len() {
				rows = rows.child(self.render_parameter(
					view,
					first_index + offset,
					window,
					cx,
				));
			}
			// An odd last parameter keeps the width of its column.
			if group.len() % 2 == 1 {
				rows = rows.child(
					div().flex_grow().flex_basis(theme::PARAMETER_MIN_WIDTH).h_0(),
				);
			}
			sections = sections.child(
				div()
					.flex()
					.flex_col()
					.gap_2()
					.when(!group[0].group.is_empty(), |section| {
						section.child(
							muted_text(group[0].group)
								.font_weight(gpui::FontWeight::SEMIBOLD),
						)
					})
					.child(rows),
			);
		}
		sections
	}

	pub(super) fn render_parameter(
		&mut self,
		view: &EffectView,
		index: usize,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Div {
		let parameter = &view.state.values().parameters()[index];
		let value = view.state.values().get(index);
		let id = (view.key, index);
		let control = match parameter.kind {
			ParameterKind::Number { unit, .. } => {
				self.render_number(id, parameter, value, unit, window, cx)
			},
			ParameterKind::Choice(options) => self.render_choice(
				id,
				options,
				view.state.values().choice(index),
				window,
				cx,
			),
			ParameterKind::Switch => {
				let is_on = view.state.values().is_on(index);
				switch(element_id(id, "switch"), "", is_on)
					.on_click(cx.listener(move |main_window, _, _, cx| {
						main_window.change_parameter(id, f32::from(!is_on), true);
						cx.notify();
					}))
					.into_any_element()
			},
		};
		let label = div()
			.id(element_id(id, "label"))
			.w(theme::PARAMETER_LABEL_WIDTH)
			.flex_none()
			.text_xs()
			.child(parameter.label)
			.when(!parameter.description.is_empty(), |label| {
				label.tooltip(text_tooltip(parameter.description))
			});
		div()
			.flex()
			.flex_grow()
			.flex_basis(theme::PARAMETER_MIN_WIDTH)
			.min_w_0()
			.items_center()
			.gap_2()
			.min_h(theme::CONTROL_HEIGHT)
			.child(label)
			.child(control)
	}

	fn render_number(
		&mut self,
		id: ParameterId,
		parameter: &'static Parameter,
		value: f32,
		unit: Unit,
		window: &Window,
		cx: &mut Context<Self>,
	) -> AnyElement {
		let setup = SliderSetup {
			id: element_id(id, "slider"),
			fraction: parameter.fraction_of(value),
			track_bounds: self.slider_bounds(id),
			is_dragging: self.dragged_parameter == Some(id),
		};
		let value_slider = slider(
			setup,
			move |main_window: &mut Self, _| {
				main_window.dragged_parameter = Some(id);
			},
			move |main_window, fraction, is_final, cx| {
				main_window.change_parameter(
					id,
					parameter.value_at(fraction),
					is_final,
				);
				if is_final {
					main_window.dragged_parameter = None;
				}
				cx.notify();
			},
			window,
			cx,
		);
		let is_default = (value - parameter.default).abs() < f32::EPSILON;
		let reset =
			div().size(theme::CONTROL_HEIGHT).flex_none().when(!is_default, |space| {
				space.child(
					icon_button(
						element_id(id, "reset"),
						&self.icon_font,
						icons::RESET,
						"Reset",
					)
					.on_click(cx.listener(move |main_window, _, _, cx| {
						main_window.change_parameter(id, parameter.default, true);
						cx.notify();
					})),
				)
			});
		div()
			.flex()
			.flex_1()
			.min_w_0()
			.items_center()
			.gap_2()
			.child(value_slider)
			.child(self.render_value_field(id, parameter, value, unit, cx))
			.child(reset)
			.into_any_element()
	}

	/// The value as text. A click, Enter, or a typed digit starts an edit.
	pub(super) fn render_value_field(
		&self,
		id: ParameterId,
		parameter: &'static Parameter,
		value: f32,
		unit: Unit,
		cx: &Context<Self>,
	) -> Control {
		let edit = self.value_edit.as_ref().filter(|edit| edit.parameter == id);
		let is_editing = edit.is_some();
		let text = match edit {
			Some(edit) => format!("{}|", edit.text),
			None => parameter.text(value),
		};
		Control::new(element_id(id, "value"), |field| {
			field
				.flex()
				.flex_none()
				.items_center()
				.justify_end()
				.gap_1()
				.w(theme::VALUE_FIELD_WIDTH)
				.h(theme::CONTROL_HEIGHT)
				.px_2()
				.rounded(theme::RADIUS)
				.border_1()
				.border_color(if is_editing {
					theme::accent()
				} else {
					theme::control_border()
				})
				.bg(theme::control())
				.cursor_text()
				.text_xs()
				.font_family(theme::MONOSPACE_FONT)
				.child(text)
				.child(div().text_color(theme::text_muted()).child(unit.symbol()))
				.on_key_down(cx.listener(move |main_window, event, _, cx| {
					if main_window.follow_value_key(id, parameter, value, event, cx) {
						cx.stop_propagation();
						cx.notify();
					}
				}))
		})
		.on_click(cx.listener(
			move |main_window, event: &gpui::ClickEvent, _, cx| {
				// Enter already started or ended the edit when it was pressed.
				if !event.is_keyboard() && !is_editing {
					main_window.start_value_edit(id, parameter.text(value));
					cx.notify();
				}
			},
		))
	}

	fn render_choice(
		&self,
		id: ParameterId,
		options: &'static [&'static str],
		selected: usize,
		window: &Window,
		cx: &mut Context<Self>,
	) -> AnyElement {
		if options.len() <= MAX_SEGMENTS {
			return segmented(
				&format!("parameter-{}-{}", id.0.number(), id.1),
				options,
				Some(selected),
				move |main_window: &mut Self, index, cx| {
					main_window.change_parameter(id, index as f32, true);
					cx.notify();
				},
				cx,
			)
			.into_any_element();
		}
		let select_id = SelectId::Parameter(id);
		let setup = SelectSetup {
			id: SharedString::from(format!(
				"parameter-select-{}-{}",
				id.0.number(),
				id.1
			)),
			selected_label: options.get(selected).copied().unwrap_or_default().into(),
			selected_detail: None,
			selected_index: Some(selected),
			options: options
				.iter()
				.map(|option| SelectOption {
					label: (*option).into(),
					detail: "".into(),
				})
				.collect(),
			empty_text: "No options.",
			open_menu: self.open_menu_of(select_id),
			opens_upward: false,
			icon_font: self.icon_font.clone(),
		};
		div()
			.flex_1()
			.min_w_0()
			.child(select(
				setup,
				move |main_window: &mut Self, event, window, cx| {
					if let Some(index) =
						main_window.follow_select_event(select_id, event, window, cx)
					{
						main_window.change_parameter(id, index as f32, true);
					}
				},
				window,
				cx,
			))
			.into_any_element()
	}

	pub(super) fn change_parameter(
		&mut self,
		(key, index): ParameterId,
		value: f32,
		is_final: bool,
	) {
		self.controller.set_parameter(key, index, value, is_final);
	}

	fn slider_bounds(&mut self, id: ParameterId) -> Rc<Cell<Bounds<Pixels>>> {
		Rc::clone(self.parameter_track_bounds.entry(id).or_default())
	}

	fn start_value_edit(&mut self, parameter: ParameterId, text: String) {
		self.commit_value_edit();
		self.value_edit = Some(ValueEdit { parameter, text, is_replacing: true });
	}

	/// Applies the typed text. A text that is no number changes nothing.
	pub(super) fn commit_value_edit(&mut self) {
		let Some(edit) = self.value_edit.take() else {
			return;
		};
		let (key, index) = edit.parameter;
		let value =
			self.controller.effects().iter().find(|effect| effect.key == key).and_then(
				|effect| effect.state.values().parameters()[index].parse(&edit.text),
			);
		if let Some(value) = value {
			self.change_parameter(edit.parameter, value, true);
		}
	}

	/// Returns whether the value field used the key.
	fn follow_value_key(
		&mut self,
		id: ParameterId,
		parameter: &Parameter,
		value: f32,
		event: &KeyDownEvent,
		cx: &Context<Self>,
	) -> bool {
		let keystroke = &event.keystroke;
		let is_editing =
			self.value_edit.as_ref().is_some_and(|edit| edit.parameter == id);
		match keystroke.key.as_str() {
			"enter" if is_editing => self.commit_value_edit(),
			"enter" => self.start_value_edit(id, parameter.text(value)),
			"escape" if is_editing => self.value_edit = None,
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
			"v" if keystroke.modifiers.control => {
				let Some(pasted) =
					cx.read_from_clipboard().and_then(|contents| contents.text())
				else {
					return false;
				};
				self.type_into_value(id, &pasted);
			},
			key if key.len() == 1
				&& !keystroke.modifiers.control
				&& key.chars().all(is_value_character) =>
			{
				self.type_into_value(id, key);
			},
			_ => return false,
		}
		true
	}

	fn type_into_value(&mut self, id: ParameterId, typed: &str) {
		if self.value_edit.as_ref().is_none_or(|edit| edit.parameter != id) {
			self.start_value_edit(id, String::new());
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

fn is_value_character(character: char) -> bool {
	matches!(character, '0'..='9' | '.' | ',' | '-' | '+' | 'k' | 'K')
}

fn element_id((key, index): ParameterId, part: &str) -> ElementId {
	key.element_id(&format!("{index}-{part}"))
}
