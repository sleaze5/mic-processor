use gpui::{AnyElement, Context, Div, ElementId, SharedString, div, prelude::*};
use mic_processor::dsp::{EffectKind, Parameter, ParameterKind, noise_suppression};
use mic_processor::engine::BlockSize;

use super::controls::{
	Tone, option_button, options_row, property_row, small_text, switch, toned_text,
};
use super::effect_section::BuiltInView;
use super::help::{Explained, Help};
use super::value_field::{NumberField, ParameterId, ValueId};
use super::{MainWindow, theme};

struct ParameterGroup {
	title: &'static str,
	rows: Vec<AnyElement>,
}

impl MainWindow {
	/// Every parameter of an effect, with the groups in as many columns as fit.
	pub(super) fn render_parameters(
		&mut self,
		view: &BuiltInView,
		column_count: usize,
		cx: &mut Context<Self>,
	) -> Div {
		let parameters = view.state.values().parameters();
		let mut first_index = 0;
		let mut groups = Vec::new();
		for group in parameters.chunk_by(|first, second| first.group == second.group) {
			let indices = first_index..first_index + group.len();
			first_index = indices.end;
			groups.push(ParameterGroup {
				title: group[0].group,
				rows: indices
					.map(|index| self.render_parameter(view, index, cx))
					.collect(),
			});
		}
		// Each group goes into the shortest column.
		let mut columns: Vec<(usize, Div)> = (0..column_count)
			.map(|_| (0, div().flex().flex_col().flex_1().min_w_0().gap_3()))
			.collect();
		for group in groups {
			let Some(shortest) = columns.iter_mut().min_by_key(|(rows, _)| *rows)
			else {
				break;
			};
			shortest.0 += group.rows.len() + 1;
			let column = std::mem::replace(&mut shortest.1, div());
			shortest.1 = column.child(render_group(group));
		}
		div()
			.flex()
			.flex_1()
			.min_w_0()
			.items_start()
			.gap_5()
			.children(columns.into_iter().map(|(_, column)| column))
	}

	pub(super) fn render_parameter(
		&mut self,
		view: &BuiltInView,
		index: usize,
		cx: &mut Context<Self>,
	) -> AnyElement {
		let values = view.state.values();
		let parameter = &values.parameters()[index];
		let id = (view.key, index);
		let is_active = values.is_active(index);
		let help = parameter_help(values.parameters(), parameter, parameter.label);
		let control = self.render_parameter_control(view, index, help.clone(), cx);
		let reset =
			self.render_value_reset(ValueId::Parameter(id), parameter.label, cx);
		let label = div()
			.flex()
			.items_center()
			.justify_between()
			.pr_1()
			.when(!is_active, |label| label.text_color(theme::text_low()))
			.child(parameter.label)
			.children(reset);
		Explained::new(element_id(id, "row"), help, |row| {
			row.flex()
				.flex_col()
				.gap_1()
				.child(property_row(label, theme::PARAMETER_LABEL_WIDTH, control))
				.children(self.render_parameter_status(view, index))
		})
		.into_any_element()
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
		help: Help,
		cx: &mut Context<Self>,
	) -> AnyElement {
		let values = view.state.values();
		let parameter = &values.parameters()[index];
		let id = (view.key, index);
		match parameter.kind {
			ParameterKind::Number { .. } => {
				let mut field =
					NumberField::new(ValueId::Parameter(id), help.title(), help);
				field.is_active = values.is_active(index);
				self.render_number(field, cx)
			},
			ParameterKind::Choice(options) => {
				Self::render_choice(id, parameter, options, values.choice(index), cx)
					.into_any_element()
			},
			ParameterKind::Switch => {
				let is_on = values.is_on(index);
				switch(element_id(id, "switch"), help.title(), is_on)
					.help(help)
					.on_click(cx.listener(move |main_window, _, _, cx| {
						main_window.change_parameter(id, f32::from(!is_on), true);
						cx.notify();
					}))
					.into_any_element()
			},
		}
	}

	fn render_choice(
		id: ParameterId,
		parameter: &Parameter,
		options: &[&'static str],
		selected: usize,
		cx: &Context<Self>,
	) -> Div {
		options_row().children(options.iter().enumerate().map(|(index, option)| {
			let description = parameter
				.option_descriptions
				.get(index)
				.copied()
				.unwrap_or(parameter.description);
			let title = format!("{}: {option}", parameter.label);
			option_button(
				element_id(id, &format!("option-{index}")),
				*option,
				index == selected,
			)
			.help(Help::new(title, description))
			.on_click(cx.listener(move |main_window, _, _, cx| {
				main_window.change_parameter(id, index as f32, true);
				cx.notify();
			}))
		}))
	}

	pub(super) fn change_parameter(
		&mut self,
		(key, index): ParameterId,
		value: f32,
		is_final: bool,
	) {
		self.controller.set_parameter(key, index, value, is_final);
	}
}

fn render_group(group: ParameterGroup) -> Div {
	div()
		.flex()
		.flex_col()
		.gap(theme::ROW_GAP)
		.when(!group.title.is_empty(), |rows| {
			rows.child(small_text(group.title).text_color(theme::text_low()))
		})
		.children(group.rows)
}

/// What a parameter does, when it acts, and its range, default, and key.
pub(super) fn parameter_help(
	parameters: &'static [Parameter],
	parameter: &'static Parameter,
	title: impl Into<SharedString>,
) -> Help {
	let text = match active_condition(parameters, parameter) {
		Some(condition) => format!("{} {condition}.", parameter.description),
		None => parameter.description.to_owned(),
	};
	Help::new(title, text).with_facts(move || parameter_facts(parameter))
}

fn active_condition(parameters: &[Parameter], parameter: &Parameter) -> Option<String> {
	let (choice_key, option) = parameter.active_when?;
	let choice = parameters.iter().find(|choice| choice.key == choice_key)?;
	let ParameterKind::Choice(options) = choice.kind else {
		return None;
	};
	Some(format!("Acts only when {} is {}", choice.label, options.get(option)?))
}

fn parameter_facts(parameter: &'static Parameter) -> String {
	let facts = match parameter.kind {
		ParameterKind::Number { .. } => {
			MainWindow::describe_range(parameter, Some(parameter.default))
		},
		ParameterKind::Choice(_) | ParameterKind::Switch => {
			format!("Default {}", parameter.format_value(parameter.default))
		},
	};
	let presets = if parameter.is_in_presets { "" } else { "Presets keep it · " };
	format!("{facts}\n{presets}Key {}", parameter.key)
}

fn element_id((key, index): ParameterId, part: &str) -> ElementId {
	key.element_id(&format!("{index}-{part}"))
}
