use std::cell::Cell;
use std::rc::Rc;

use gpui::{
	AnyElement, AnyView, App, Bounds, Context, Div, ElementId, KeyDownEvent, Pixels,
	SharedString, Window, div, prelude::*,
};
use mic_processor::dsp::{EffectKind, Parameter, ParameterKind, Unit, noise_suppression};
use mic_processor::engine::BlockSize;

use super::controls::{
	SelectOption, SelectSetup, SliderSetup, Tone, group_grid, icon_button, segmented,
	muted_text, select, slider, switch, toned_text, tooltip_frame, tooltip_surface,
};
use super::effect_card::BuiltInView;
use super::keyboard::Control;
use super::{MainWindow, SelectId, icons, theme};
use crate::chain_editor::EffectKey;

const MAX_SEGMENTS: usize = 4;

pub(super) type ParameterId = (EffectKey, usize);

fn parameter_tooltip(
	parameter: &'static Parameter,
	condition: Option<String>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
	move |_, cx| {
		cx.new(|_| ParameterTooltip { parameter, condition: condition.clone() }).into()
	}
}

struct ParameterTooltip {
	parameter: &'static Parameter,
	condition: Option<String>,
}

impl Render for ParameterTooltip {
	fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
		let parameter = self.parameter;
		let options: Vec<Div> = match parameter.kind {
			ParameterKind::Choice(options) => options
				.iter()
				.zip(parameter.option_descriptions)
				.map(|(option, description)| {
					div().child(format!("{option}: {description}"))
				})
				.collect(),
			_ => Vec::new(),
		};
		tooltip_frame(
			tooltip_surface()
				.flex()
				.flex_col()
				.gap_1()
				.child(
					div().font_weight(gpui::FontWeight::MEDIUM).child(parameter.label),
				)
				.when(!parameter.description.is_empty(), |tooltip| {
					tooltip.child(div().child(parameter.description))
				})
				.children(options)
				.children(self.condition.clone())
				.child(
					muted_text(parameter_facts(parameter))
						.font_family(theme::MONOSPACE_FONT),
				),
		)
	}
}

fn active_condition(parameters: &[Parameter], parameter: &Parameter) -> Option<String> {
	let (choice_key, option) = parameter.active_when?;
	let choice = parameters.iter().find(|choice| choice.key == choice_key)?;
	let ParameterKind::Choice(options) = choice.kind else {
		return None;
	};
	Some(format!("Acts only when {} is {}", choice.label, options.get(option)?))
}

fn parameter_facts(parameter: &Parameter) -> String {
	let mut facts = Vec::new();
	if let ParameterKind::Number { minimum, maximum, .. } = parameter.kind {
		facts.push(format!(
			"Range: {} to {}",
			parameter.format_value(minimum),
			parameter.format_value_with_unit(maximum)
		));
	}
	facts.push(format!(
		"Default: {}",
		parameter.format_value_with_unit(parameter.default)
	));
	if !parameter.is_in_presets {
		facts.push("Presets keep it".to_owned());
	}
	facts.push(format!("Key: {}", parameter.key));
	facts.join(" · ")
}

pub(super) struct ValueEdit {
	parameter: ParameterId,
	text: String,
	is_replacing: bool,
}

impl MainWindow {
	pub(super) fn render_parameters(
		&mut self,
		view: &BuiltInView,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Div {
		let parameters = view.state.values().parameters();
		let mut first_index = 0;
		let mut groups = Vec::new();
		for group in parameters.chunk_by(|first, second| first.group == second.group) {
			let indices = first_index..first_index + group.len();
			first_index = indices.end;
			let rows = self.render_parameter_rows(view, indices, window, cx);
			groups.push((group[0].group, rows));
		}
		if groups.len() == 1 {
			return div().children(groups.into_iter().map(|(_, rows)| rows));
		}
		group_grid(groups, window)
	}

	pub(super) fn render_parameter_rows(
		&mut self,
		view: &BuiltInView,
		indices: impl IntoIterator<Item = usize>,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Div {
		let mut rows = div().flex().flex_col().gap_2();
		for index in indices {
			rows = rows.child(self.render_parameter(view, index, window, cx));
		}
		rows
	}

	pub(super) fn render_parameter(
		&mut self,
		view: &BuiltInView,
		index: usize,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Div {
		let values = view.state.values();
		let parameters = values.parameters();
		let parameter = &parameters[index];
		let id = (view.key, index);
		let control = self.render_parameter_control(view, index, window, cx);
		let label = div()
			.id(element_id(id, "label"))
			.w(theme::PARAMETER_LABEL_WIDTH)
			.flex_none()
			.text_xs()
			.when(!values.is_active(index), |label| {
				label.text_color(theme::text_faint())
			})
			.child(parameter.label)
			.tooltip(parameter_tooltip(
				parameter,
				active_condition(parameters, parameter),
			));
		div()
			.flex()
			.w_full()
			.min_w_0()
			.items_center()
			.gap_2()
			.min_h(theme::CONTROL_HEIGHT)
			.child(label)
			.child(control)
			.children(self.render_parameter_status(view, index))
	}

	fn render_parameter_status(&self, view: &BuiltInView, index: usize) -> Option<Div> {
		let is_low_latency = view.state.kind() == EffectKind::NoiseSuppression
			&& index == noise_suppression::LOW_LATENCY;
		if !is_low_latency || !view.state.values().is_on(index) {
			return None;
		}
		let block_size = self.controller.settings().block_size.sample_count();
		Some(if noise_suppression::allows_low_latency(block_size) {
			toned_text(
				format!(
					"Active: {:.0} ms less latency",
					noise_suppression::FRAME_MILLISECONDS
				),
				Tone::Good,
			)
		} else {
			let fitting_sizes: Vec<String> = BlockSize::OPTIONS
				.iter()
				.map(|option| option.sample_count())
				.filter(|samples| noise_suppression::allows_low_latency(*samples))
				.map(|samples| samples.to_string())
				.collect();
			toned_text(
				format!(
					"Needs a block size of {} samples, not {block_size}",
					fitting_sizes.join(" or ")
				),
				Tone::Warning,
			)
		})
	}

	pub(super) fn render_parameter_control(
		&mut self,
		view: &BuiltInView,
		index: usize,
		window: &Window,
		cx: &mut Context<Self>,
	) -> AnyElement {
		let parameter = &view.state.values().parameters()[index];
		let value = view.state.values().get(index);
		let id = (view.key, index);
		match parameter.kind {
			ParameterKind::Number { unit, .. } => {
				self.render_number(id, parameter, value, unit, window, cx)
			},
			ParameterKind::Choice(options) => self.render_choice(
				id,
				options,
				parameter.option_descriptions,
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
		}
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
					.on_click(cx.listener(
						move |main_window, _, _, cx| {
							main_window.change_parameter(id, parameter.default, true);
							cx.notify();
						},
					)),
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

	fn render_value_field(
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
			None => parameter.format_value(value),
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
					if main_window.apply_value_key(id, parameter, value, event, cx) {
						cx.stop_propagation();
						cx.notify();
					}
				}))
		})
		.on_click(cx.listener(
			move |main_window, event: &gpui::ClickEvent, _, cx| {
				// Enter already started or ended the edit when it was pressed.
				if !event.is_keyboard() && !is_editing {
					main_window.start_value_edit(id, parameter.format_value(value));
					cx.notify();
				}
			},
		))
	}

	fn render_choice(
		&self,
		id: ParameterId,
		options: &'static [&'static str],
		descriptions: &'static [&'static str],
		selected: usize,
		window: &Window,
		cx: &mut Context<Self>,
	) -> AnyElement {
		if options.len() <= MAX_SEGMENTS {
			return segmented(
				&element_name(id, "choice"),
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
			id: element_name(id, "select"),
			selected_label: options.get(selected).copied().unwrap_or_default().into(),
			selected_detail: None,
			selected_index: Some(selected),
			options: options
				.iter()
				.enumerate()
				.map(|(index, option)| SelectOption {
					label: (*option).into(),
					description: descriptions
						.get(index)
						.copied()
						.unwrap_or_default()
						.into(),
					..SelectOption::default()
				})
				.collect(),
			empty_text: "No options.",
			open_menu: self.open_menu_of(select_id),
			should_open_upward: false,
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

	pub(super) fn slider_bounds(
		&mut self,
		id: ParameterId,
	) -> Rc<Cell<Bounds<Pixels>>> {
		Rc::clone(self.effect_panels.parameter_track_bounds.entry(id).or_default())
	}

	fn start_value_edit(&mut self, parameter: ParameterId, text: String) {
		self.commit_value_edit();
		self.value_edit = Some(ValueEdit { parameter, text, is_replacing: true });
	}

	pub(super) fn commit_value_edit(&mut self) {
		let Some(edit) = self.value_edit.take() else {
			return;
		};
		let (key, index) = edit.parameter;
		let value = self
			.controller
			.built_in_state(key)
			.and_then(|state| state.values().parameters()[index].parse(&edit.text));
		if let Some(value) = value {
			self.change_parameter(edit.parameter, value, true);
		}
	}

	fn apply_value_key(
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
			"enter" => self.start_value_edit(id, parameter.format_value(value)),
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

fn element_name((key, index): ParameterId, part: &str) -> SharedString {
	key.element_name(&format!("{index}-{part}"))
}

fn element_id(id: ParameterId, part: &str) -> ElementId {
	element_name(id, part).into()
}
