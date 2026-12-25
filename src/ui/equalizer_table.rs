use gpui::{
	AnyElement, Context, Div, MouseButton, Pixels, Rems, Role, SharedString, Window,
	div, prelude::*,
};
use mic_processor::dsp::parametric_eq::{
	BandParameter, MAX_BANDS, OCTAVES, OUTPUT_GAIN, PEAKING, band_parameter, has_gain,
	has_slope,
};
use mic_processor::dsp::{
	EffectState, ParameterKind, ParameterValues, octaves_to_q, q_to_octaves,
};

use super::assets::Icon;
use super::controls::{
	button, disabled_control, field_face, icon, icon_button, inactive_option_button,
	icon_label_button, icon_option, muted_text, option_button, options_row, small_text,
	switch,
};
use super::effect_section::BuiltInView;
use super::equalizer_graph::{BandId, GraphRange};
use super::help::{Explained, Help};
use super::parameter_controls::parameter_help;
use super::value_field::{NumberField, ValueId};
use super::{MainWindow, theme};
use crate::chain_editor::EffectKey;

const WHEEL_FACTOR: f32 = 1.15;
const NEW_BAND_HERTZ: f32 = 1000.0;
const A4_HERTZ: f32 = 440.0;
const SEMITONES_PER_OCTAVE: i32 = 12;
// Scientific pitch notation counts octaves from C0, and A4 is 9 semitones above C4.
const A4_SEMITONES_ABOVE_C0: i32 = 4 * SEMITONES_PER_OCTAVE + 9;
/// The icons of the band types, in the order of the options of the parameter.
const TYPE_ICONS: [Icon; 7] = [
	Icon::Peaking,
	Icon::LowShelf,
	Icon::HighShelf,
	Icon::HighPass,
	Icon::LowPass,
	Icon::Notch,
	Icon::BandPass,
];

/// A column of the table, or a labeled group when the table does not fit.
struct BandCell {
	title: &'static str,
	width: Rems,
	content: AnyElement,
}

impl MainWindow {
	/// The response, and every value of every band below it.
	pub(super) fn render_equalizer(
		&mut self,
		view: &BuiltInView,
		width: Pixels,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Div {
		let used_bands = used_bands(view.state.values());
		let selected = self
			.selected_bands
			.get(&view.key)
			.copied()
			.filter(|band| used_bands.contains(band));
		let graph = self.render_response(view, &used_bands, selected, window, cx);
		let is_table =
			width >= theme::EQUALIZER_ROW_MIN_WIDTH.to_pixels(window.rem_size());
		let mut rows = div().flex().flex_col().gap(theme::ROW_GAP);
		for (index, band) in used_bands.iter().copied().enumerate() {
			let cells = self.render_band_cells(view, band, cx);
			if is_table && index == 0 {
				rows = rows.child(render_table_header(&cells));
			}
			rows = rows.child(render_band_row(
				view,
				band,
				cells,
				is_table,
				selected == Some(band),
				cx,
			));
		}
		div()
			.flex()
			.flex_col()
			.gap_2()
			.child(graph)
			.child(rows)
			.child(self.render_equalizer_footer(view, used_bands.len(), cx))
	}

	fn render_band_cells(
		&mut self,
		view: &BuiltInView,
		band: usize,
		cx: &mut Context<Self>,
	) -> [BandCell; 6] {
		let values = view.state.values();
		let band_type = band_type(values, band);
		let is_in_octaves = is_in_octaves(values, band);
		let width_parameter =
			if is_in_octaves { BandParameter::Octaves } else { BandParameter::Q };
		[
			BandCell {
				title: "Type",
				width: theme::BAND_TYPES_WIDTH,
				content: render_band_types(view, band, cx),
			},
			BandCell {
				title: "Frequency",
				width: theme::BAND_FREQUENCY_WIDTH,
				content: self.render_band_number(
					view,
					band,
					BandParameter::Frequency,
					true,
					cx,
				),
			},
			BandCell {
				title: "Gain",
				width: theme::BAND_GAIN_WIDTH,
				content: self.render_band_number(
					view,
					band,
					BandParameter::Gain,
					has_gain(band_type),
					cx,
				),
			},
			BandCell {
				title: "Width in",
				width: theme::BAND_UNIT_WIDTH,
				content: render_bandwidth_units(view, band, is_in_octaves, cx),
			},
			BandCell {
				title: "Width",
				width: theme::BAND_WIDTH_WIDTH,
				content: self.render_band_number(view, band, width_parameter, true, cx),
			},
			BandCell {
				title: "dB per octave",
				width: theme::BAND_SLOPE_WIDTH,
				content: render_slopes(view, band, has_slope(band_type), cx),
			},
		]
	}

	fn render_band_number(
		&mut self,
		view: &BuiltInView,
		band: usize,
		parameter: BandParameter,
		is_active: bool,
		cx: &mut Context<Self>,
	) -> AnyElement {
		let index = band_parameter(band, parameter);
		let help = band_help(view, band, parameter);
		let mut field =
			NumberField::new(ValueId::Parameter((view.key, index)), help.title(), help);
		field.is_active = is_active;
		self.render_number(field, cx)
	}

	fn render_equalizer_footer(
		&mut self,
		view: &BuiltInView,
		used_count: usize,
		cx: &mut Context<Self>,
	) -> Div {
		let key = view.key;
		let range = self.graph_range_of(view);
		let add_band: AnyElement = if used_count < MAX_BANDS {
			icon_label_button(key.element_id("add-band"), Icon::Add, "Add band")
				.help(Help::new("Add band", "Adds a peaking band at 1 kHz and 0 dB."))
				.on_click(cx.listener(move |main_window, _, _, cx| {
					main_window.add_band(key, NEW_BAND_HERTZ, 0.0);
					cx.notify();
				}))
				.into_any_element()
		} else {
			disabled_control(
				key.element_id("add-band"),
				Role::Button,
				"Add band",
				"The equalizer has 16 bands at most.",
				|control| control.child(field_face("Add band")),
			)
			.into_any_element()
		};
		let ranges = GraphRange::ALL.map(|option| {
			option_button(
				key.element_id(&format!("range-{option:?}")),
				option.label(),
				option == range,
			)
			.help(Help::new(
				format!("Graph {}", option.label()),
				"The gains that the graph shows. It never changes the sound.",
			))
			.on_click(cx.listener(move |main_window, _, _, cx| {
				main_window.graph_ranges.insert(key, option);
				cx.notify();
			}))
		});
		div()
			.flex()
			.flex_wrap()
			.items_center()
			.justify_between()
			.gap_x_4()
			.gap_y(theme::ROW_GAP)
			.child(
				div()
					.flex()
					.flex_wrap()
					.items_center()
					.gap_2()
					.child(add_band)
					.child(muted_text(format!("{used_count} of {MAX_BANDS}")))
					.child(
						button(key.element_id("reset-bands"), "Reset bands")
							.help(Help::new(
								"Reset bands",
								"Sets every band to its default, and keeps the output gain.",
							))
							.on_click(cx.listener(move |main_window, _, _, cx| {
								main_window.reset_bands(key);
								cx.notify();
							})),
					)
					.child(
						div()
							.flex()
							.items_center()
							.gap_1()
							.pl_2()
							.child(render_graph_label(key))
							.children(ranges),
					),
			)
			.child(div().w(theme::OUTPUT_GAIN_WIDTH).child(self.render_parameter(
				view,
				OUTPUT_GAIN,
				cx,
			)))
	}

	fn change_band(
		&mut self,
		(key, band): BandId,
		parameter: BandParameter,
		value: f32,
		is_final: bool,
	) {
		self.change_parameter((key, band_parameter(band, parameter)), value, is_final);
	}

	pub(super) fn move_band(
		&mut self,
		id: BandId,
		(frequency, gain): (f32, f32),
		is_final: bool,
	) {
		let Some(state) = self.equalizer_state(id.0) else {
			return;
		};
		self.change_band(id, BandParameter::Frequency, frequency.round(), false);
		if has_gain(band_type(state.values(), id.1)) {
			self.change_band(id, BandParameter::Gain, round_to_tenths(gain), is_final);
		} else if is_final {
			self.change_band(id, BandParameter::Frequency, frequency.round(), true);
		}
	}

	pub(super) fn add_band(&mut self, key: EffectKey, frequency: f32, gain: f32) {
		let Some(state) = self.equalizer_state(key) else {
			return;
		};
		let used_bands = used_bands(state.values());
		let Some(band) = (0..MAX_BANDS).find(|band| !used_bands.contains(band)) else {
			return;
		};
		for parameter in [
			BandParameter::IsOn,
			BandParameter::BandwidthUnit,
			BandParameter::Q,
			BandParameter::Octaves,
			BandParameter::Slope,
		] {
			state.values().reset(band_parameter(band, parameter));
		}
		let id = (key, band);
		let peaking = PEAKING as f32;
		self.change_band(id, BandParameter::Type, peaking, false);
		self.change_band(id, BandParameter::Frequency, frequency.round(), false);
		self.change_band(id, BandParameter::Gain, round_to_tenths(gain), false);
		self.change_band(id, BandParameter::IsUsed, 1.0, true);
		self.selected_bands.insert(key, band);
	}

	fn reset_bands(&mut self, key: EffectKey) {
		let Some(state) = self.equalizer_state(key) else {
			return;
		};
		for index in 0..OUTPUT_GAIN {
			state.values().reset(index);
		}
		self.selected_bands.remove(&key);
		// The last change saves them all.
		self.change_parameter((key, 0), state.values().get(0), true);
	}

	/// Converts the width, so that the response stays the same.
	fn select_bandwidth_unit(&mut self, id: BandId, should_be_octaves: bool) {
		let Some(state) = self.equalizer_state(id.0) else {
			return;
		};
		if should_be_octaves == is_in_octaves(state.values(), id.1) {
			return;
		}
		let get = |parameter| state.values().get(band_parameter(id.1, parameter));
		let frequency = get(BandParameter::Frequency);
		if should_be_octaves {
			let octaves = q_to_octaves(get(BandParameter::Q), frequency);
			self.change_band(id, BandParameter::Octaves, octaves, false);
			self.change_band(id, BandParameter::BandwidthUnit, 1.0, true);
		} else {
			let q = octaves_to_q(get(BandParameter::Octaves), frequency);
			self.change_band(id, BandParameter::Q, q, false);
			self.change_band(id, BandParameter::BandwidthUnit, 0.0, true);
		}
	}

	pub(super) fn scale_bandwidth(&mut self, id: BandId, is_narrower: bool) {
		let Some(state) = self.equalizer_state(id.0) else {
			return;
		};
		let get = |parameter| state.values().get(band_parameter(id.1, parameter));
		let is_in_octaves = is_in_octaves(state.values(), id.1);
		let parameter =
			if is_in_octaves { BandParameter::Octaves } else { BandParameter::Q };
		// A higher Q is narrower, and more octaves are wider.
		let factor = if is_narrower == is_in_octaves {
			1.0 / WHEEL_FACTOR
		} else {
			WHEEL_FACTOR
		};
		self.change_band(id, parameter, get(parameter) * factor, true);
	}

	fn equalizer_state(&self, key: EffectKey) -> Option<EffectState> {
		self.controller.built_in_state(key).cloned()
	}
}

fn render_table_header(cells: &[BandCell]) -> Div {
	let title = |text: &'static str| small_text(text).text_color(theme::text_low());
	div()
		.flex()
		.items_center()
		.gap(theme::BAND_GAP)
		.child(div().flex_none().w(theme::BAND_NUMBER_WIDTH))
		.child(title("On").flex_none().w(theme::BAND_SWITCH_WIDTH))
		.children(cells.iter().map(|cell| {
			title(cell.title).flex_grow(1.0).flex_shrink_0().flex_basis(cell.width)
		}))
		.child(div().flex_none().w(theme::CONTROL_HEIGHT))
}

fn render_band_row(
	view: &BuiltInView,
	band: usize,
	cells: [BandCell; 6],
	is_table: bool,
	is_selected: bool,
	cx: &Context<MainWindow>,
) -> Div {
	let key = view.key;
	let is_on_index = band_parameter(band, BandParameter::IsOn);
	let is_on = view.state.values().is_on(is_on_index);
	let number = div()
		.flex_none()
		.w(theme::BAND_NUMBER_WIDTH)
		.font_weight(theme::WEIGHT_STRONG)
		.text_color(if is_selected { theme::accent() } else { theme::text_muted() })
		.child((band + 1).to_string());
	let on = switch(
		key.element_id(&format!("band-{band}-switch")),
		format!("Band {}", band + 1),
		is_on,
	)
	.help(band_help(view, band, BandParameter::IsOn))
	.on_click(cx.listener(move |main_window, _, _, cx| {
		main_window.change_parameter((key, is_on_index), f32::from(!is_on), true);
		cx.notify();
	}));
	let on = div().flex().flex_none().w(theme::BAND_SWITCH_WIDTH).child(on);
	let name = format!("Remove band {}", band + 1);
	let remove = icon_button(
		key.element_id(&format!("band-{band}-remove")),
		Icon::Close,
		name.clone(),
	)
	.on_click(cx.listener(move |main_window, _, _, cx| {
		main_window.change_band((key, band), BandParameter::IsUsed, 0.0, true);
		cx.notify();
	}));
	let row = div()
		.flex()
		.gap(theme::BAND_GAP)
		.on_mouse_down(
			MouseButton::Left,
			cx.listener(move |main_window, _, _, cx| {
				main_window.selected_bands.insert(key, band);
				cx.notify();
			}),
		)
		.when(!is_on, |row| row.opacity(theme::BYPASSED_OPACITY));
	if is_table {
		return row
			.items_center()
			.child(number)
			.child(on)
			.children(cells.map(|cell| {
				div()
					.flex()
					.flex_grow(1.0)
					.flex_shrink_0()
					.flex_basis(cell.width)
					.child(cell.content)
			}))
			.child(remove);
	}
	row.items_start()
		.py_1()
		.child(number.pt_1())
		.child(on)
		.child(
			div().flex().flex_1().min_w_0().flex_wrap().gap(theme::BAND_GAP).children(
				cells.map(|cell| {
					div()
						.flex()
						.flex_col()
						.flex_basis(cell.width)
						.child(small_text(cell.title).text_color(theme::text_low()))
						.child(div().flex().child(cell.content))
				}),
			),
		)
		.child(remove)
}

fn band_help(view: &BuiltInView, band: usize, parameter: BandParameter) -> Help {
	let values = view.state.values();
	let parameters = values.parameters();
	let parameter_index = band_parameter(band, parameter);
	let described = &parameters[parameter_index];
	let title = if parameter == BandParameter::Frequency {
		let note = note_name(values.get(parameter_index));
		format!("Frequency of band {} · {note}", band + 1)
	} else {
		format!("{} of band {}", described.label, band + 1)
	};
	parameter_help(parameters, described, title)
}

fn render_band_types(
	view: &BuiltInView,
	band: usize,
	cx: &Context<MainWindow>,
) -> AnyElement {
	let index = band_parameter(band, BandParameter::Type);
	let values = view.state.values();
	let selected = values.choice(index);
	let parameter = &values.parameters()[index];
	let ParameterKind::Choice(options) = parameter.kind else {
		return div().into_any_element();
	};
	let key = view.key;
	let types = options.iter().zip(TYPE_ICONS).enumerate();
	div()
		.flex()
		.flex_none()
		.h(theme::CONTROL_HEIGHT)
		.border_1()
		.border_color(theme::field_border())
		.rounded(theme::RADIUS)
		.overflow_hidden()
		.children(types.map(|(option, (name, icon_name))| {
			let description =
				parameter.option_descriptions.get(option).copied().unwrap_or_default();
			icon_option(
				key.element_id(&format!("band-{band}-type-{option}")),
				icon_name,
				name,
				option == selected,
			)
			.help(Help::new(*name, description))
			.on_click(cx.listener(move |main_window, _, _, cx| {
				main_window.change_parameter((key, index), option as f32, true);
				cx.notify();
			}))
		}))
		.into_any_element()
}

fn render_bandwidth_units(
	view: &BuiltInView,
	band: usize,
	is_in_octaves: bool,
	cx: &Context<MainWindow>,
) -> AnyElement {
	let key = view.key;
	let unit = |label: &'static str, is_octaves: bool| {
		option_button(
			key.element_id(&format!("band-{band}-width-in-{label}")),
			label,
			is_octaves == is_in_octaves,
		)
		.help(band_help(view, band, BandParameter::BandwidthUnit))
		.on_click(cx.listener(move |main_window, _, _, cx| {
			main_window.select_bandwidth_unit((key, band), is_octaves);
			cx.notify();
		}))
	};
	options_row()
		.child(unit("Q", false))
		.child(unit("Octaves", true))
		.into_any_element()
}

fn render_slopes(
	view: &BuiltInView,
	band: usize,
	is_active: bool,
	cx: &Context<MainWindow>,
) -> AnyElement {
	let key = view.key;
	let index = band_parameter(band, BandParameter::Slope);
	let values = view.state.values();
	let selected = values.choice(index);
	let ParameterKind::Choice(options) = values.parameters()[index].kind else {
		return div().into_any_element();
	};
	options_row()
		.children(options.iter().enumerate().map(|(option, label)| {
			// The header of the column names the unit.
			let number: SharedString =
				label.split(' ').next().unwrap_or_default().to_owned().into();
			let id = key.element_id(&format!("band-{band}-slope-{option}"));
			let is_selected = option == selected;
			let button = if is_active {
				option_button(id, number, is_selected)
			} else {
				inactive_option_button(id, number, is_selected)
			};
			button.help(band_help(view, band, BandParameter::Slope)).on_click(
				cx.listener(move |main_window, _, _, cx| {
					main_window.change_parameter((key, index), option as f32, true);
					cx.notify();
				}),
			)
		}))
		.into_any_element()
}

pub(super) fn used_bands(values: &ParameterValues) -> Vec<usize> {
	(0..MAX_BANDS)
		.filter(|band| values.is_on(band_parameter(*band, BandParameter::IsUsed)))
		.collect()
}

fn is_in_octaves(values: &ParameterValues, band: usize) -> bool {
	values.choice(band_parameter(band, BandParameter::BandwidthUnit)) == OCTAVES
}

pub(super) fn band_type(values: &ParameterValues, band: usize) -> usize {
	values.choice(band_parameter(band, BandParameter::Type))
}

fn round_to_tenths(gain: f32) -> f32 {
	(gain * 10.0).round() / 10.0
}

fn note_name(frequency: f32) -> String {
	const NAMES: [&str; 12] =
		["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
	let distance = SEMITONES_PER_OCTAVE as f32 * (frequency / A4_HERTZ).log2();
	let nearest = distance.round();
	#[expect(clippy::cast_possible_truncation, reason = "Audible notes are few.")]
	let semitones_above_c0 = nearest as i32 + A4_SEMITONES_ABOVE_C0;
	let name = usize::try_from(semitones_above_c0.rem_euclid(SEMITONES_PER_OCTAVE))
		.unwrap_or(0);
	format!(
		"{}{} {:+.0} cents",
		NAMES[name],
		semitones_above_c0.div_euclid(SEMITONES_PER_OCTAVE),
		(distance - nearest) * 100.0
	)
}
/// The graph itself has no help, which would cover the bands.
fn render_graph_label(key: EffectKey) -> Explained {
	let help = Help::new(
		"Graph",
		"The white line is all bands together. Drag a band to change its frequency and gain, turn the wheel on it to change its width, and double-click a free place to add a band.",
	);
	Explained::new(key.element_id("graph-help"), help, |label| {
		label
			.flex()
			.items_center()
			.gap_1()
			.pr_1()
			.child(muted_text("Graph"))
			.child(icon(Icon::Info, theme::SMALL_ICON_SIZE, theme::text_low()))
	})
}
