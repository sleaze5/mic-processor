//! The controls of the parameters of an effect: a slider with a typed value, a
//! choice, or a switch.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
	AnyElement, AnyView, App, Bounds, Context, Div, ElementId, KeyDownEvent, Pixels,
	SharedString, Window, div, prelude::*,
};
use mic_processor::dsp::{EffectKind, Parameter, ParameterKind, Unit, noise_suppression};

use super::controls::{
	SelectOption, SelectSetup, SliderSetup, Tone, group_panel, icon_button, segmented,
	muted_text, select, slider, switch, toned_text, tooltip_surface,
};
use super::effect_card::EffectView;
use super::keyboard::Control;
use super::{MainWindow, SelectId, icons, theme};
use crate::chain_editor::EffectKey;

/// A choice with more options than this is a select.
const MAX_SEGMENTS: usize = 4;

/// One parameter of one effect.
pub(super) type ParameterId = (EffectKey, usize);

/// What a parameter does exactly, its options, and its range, default, and key,
/// so that a user can tune it or describe it to someone else.
fn parameter_tooltip(
	parameter: &'static Parameter,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
	move |_, cx| cx.new(|_| ParameterTooltip(parameter)).into()
}

struct ParameterTooltip(&'static Parameter);

impl Render for ParameterTooltip {
	fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
		let parameter = self.0;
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
		tooltip_surface()
			.flex()
			.flex_col()
			.gap_1()
			.child(div().font_weight(gpui::FontWeight::MEDIUM).child(parameter.label))
			.when(!parameter.description.is_empty(), |tooltip| {
				tooltip.child(div().child(parameter.description))
			})
			.children(options)
			.child(
				muted_text(parameter_facts(parameter))
					.font_family(theme::MONOSPACE_FONT),
			)
	}
}

/// The range, the default, and the key of a parameter, such as "Range: -60.0 to
/// 40.0 dB · Default: 0.0 dB · Key: gain".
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

/// The text that the user types into the value of a parameter.
pub(super) struct ValueEdit {
	parameter: ParameterId,
	text: String,
	/// The first typed character replaces the whole text.
	is_replacing: bool,
}

impl MainWindow {
	/// Every parameter of an effect, in a panel for each group. An effect with one
	/// group needs no panel.
	pub(super) fn render_parameters(
		&mut self,
		view: &EffectView,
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

	/// The parameters below each other.
	pub(super) fn render_parameter_rows(
		&mut self,
		view: &EffectView,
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
		view: &EffectView,
		index: usize,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Div {
		let parameter = &view.state.values().parameters()[index];
		let id = (view.key, index);
		let control = self.render_parameter_control(view, index, window, cx);
		let label = div()
			.id(element_id(id, "label"))
			.w(theme::PARAMETER_LABEL_WIDTH)
			.flex_none()
			.text_xs()
			.child(parameter.label)
			.tooltip(parameter_tooltip(parameter));
		div()
			.flex()
			.w_full()
			.min_w_0()
			.items_center()
			.gap_2()
			.min_h(theme::CONTROL_HEIGHT)
			.when(!view.state.values().is_active(index), |row| {
				row.opacity(theme::INACTIVE_OPACITY)
			})
			.child(label)
			.child(control)
			.children(self.render_parameter_status(view, index))
	}

	/// A status that a parameter depends on elsewhere, such as Low latency of
	/// RNNoise, which needs a block size of a multiple of 480 samples.
	fn render_parameter_status(&self, view: &EffectView, index: usize) -> Option<Div> {
		let is_low_latency = view.state.kind() == EffectKind::NoiseSuppression
			&& index == noise_suppression::LOW_LATENCY;
		if !is_low_latency || !view.state.values().is_on(index) {
			return None;
		}
		let block_size = self.controller.settings().block_size.sample_count();
		Some(if noise_suppression::allows_low_latency(block_size) {
			toned_text("Active: 10 ms less latency", Tone::Good)
		} else {
			toned_text(
				format!("Needs a block size of 480 or 960 samples, not {block_size}"),
				Tone::Warning,
			)
		})
	}

	/// The control of a parameter without its label.
	pub(super) fn render_parameter_control(
		&mut self,
		view: &EffectView,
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

	fn slider_bounds(&mut self, id: ParameterId) -> Rc<Cell<Bounds<Pixels>>> {
		Rc::clone(self.effect_panels.parameter_track_bounds.entry(id).or_default())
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

/// Panels of related parameters, in as many columns as fit. 2 columns come before 3,
/// so that 4 groups never leave one alone.
fn group_grid(groups: Vec<(&'static str, Div)>, window: &Window) -> Div {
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

fn is_value_character(character: char) -> bool {
	matches!(character, '0'..='9' | '.' | ',' | '-' | '+' | 'k' | 'K')
}

fn element_id((key, index): ParameterId, part: &str) -> ElementId {
	key.element_id(&format!("{index}-{part}"))
}
