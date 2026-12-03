//! The editor of the Parametric EQ: the response graph with a node for each band,
//! and the controls of the selected band.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
	AnyElement, Bounds, ClickEvent, Context, Div, MouseButton, MouseDownEvent,
	MouseMoveEvent, PathBuilder, Pixels, Point, ScrollWheelEvent, Window, canvas, div,
	fill, point, prelude::*, px, relative, size,
};
use mic_processor::dsp::parametric_eq::{
	BandParameter, MAX_BANDS, OCTAVES, OUTPUT_GAIN, PEAKING, Response, band_parameter,
	has_gain, has_slope,
};
use mic_processor::dsp::{EffectState, ParameterValues, octaves_to_q, q_to_octaves};

use super::controls::{
	button, card, float_over_window, icon_button, muted_text, pointer_layer,
	text_tooltip,
};
use super::effect_card::EffectView;
use super::keyboard::Control;
use super::{MainWindow, icons, theme};
use crate::chain_editor::EffectKey;

const LOWEST_HERTZ: f32 = 20.0;
const HIGHEST_HERTZ: f32 = 20_000.0;
/// The graph shows this many dB above and below 0 dB.
const RANGE_DECIBELS: f32 = 30.0;
const GRID_DECIBELS: [i16; 5] = [-24, -12, 0, 12, 24];
const GRID_HERTZ: [(f32, &str); 10] = [
	(20.0, "20"),
	(50.0, "50"),
	(100.0, "100"),
	(200.0, "200"),
	(500.0, "500"),
	(1000.0, "1k"),
	(2000.0, "2k"),
	(5000.0, "5k"),
	(10_000.0, "10k"),
	(20_000.0, "20k"),
];
/// The curve has a point at every 2 pixels.
const CURVE_STEP: f32 = 2.0;
/// One step of the wheel makes a band this much narrower or wider.
const WHEEL_FACTOR: f32 = 1.15;

/// One band of one equalizer.
pub(super) type BandId = (EffectKey, usize);

impl MainWindow {
	pub(super) fn render_equalizer(
		&mut self,
		view: &EffectView,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Div {
		let used_bands = used_bands(view.state.values());
		let selected = self
			.effect_panels
			.selected_bands
			.get(&view.key)
			.copied()
			.filter(|band| used_bands.contains(band))
			.or_else(|| used_bands.first().copied());
		let graph = self.render_response(view, &used_bands, selected, window, cx);
		let header = self.render_band_header(view, &used_bands, selected, window, cx);
		let band_panel = match selected {
			Some(band) => {
				card(header).child(self.render_band_shape(view, band, window, cx))
			},
			None => {
				card(header).child(muted_text("Add a band, or double-click the graph."))
			},
		};
		let output_gain = self.render_parameter(view, OUTPUT_GAIN, window, cx);
		div().flex().flex_col().gap_3().child(graph).child(band_panel).child(
			// The strip ends the panel of the effect, because it acts on all bands.
			div()
				.mx(-theme::PANEL_PADDING)
				.mb(-theme::PANEL_PADDING)
				.px(theme::PANEL_PADDING)
				.py_2()
				.bg(theme::panel_header())
				.border_t_1()
				.border_color(theme::border())
				.child(output_gain),
		)
	}

	fn render_response(
		&mut self,
		view: &EffectView,
		used_bands: &[usize],
		selected: Option<usize>,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Div {
		let key = view.key;
		let bounds =
			Rc::clone(self.effect_panels.equalizer_bounds.entry(key).or_default());
		let bounds_for_layout = Rc::clone(&bounds);
		let bounds_for_click = Rc::clone(&bounds);
		let state = view.state.clone();
		let plot = canvas(
			move |bounds, _, _| bounds_for_layout.set(bounds),
			move |bounds, (), window, _| {
				paint_grid(bounds, window);
				paint_response(bounds, &state, selected, window);
			},
		)
		.size_full();
		let graph = div()
			.id(key.element_id("graph"))
			.relative()
			.h(theme::EQUALIZER_HEIGHT)
			.rounded(theme::RADIUS)
			.overflow_hidden()
			.bg(theme::chrome())
			.border_1()
			.border_color(theme::border())
			.on_click(cx.listener(move |main_window, event: &ClickEvent, _, cx| {
				if event.click_count() == 2 {
					let (frequency, gain) =
						values_at(event.position(), bounds_for_click.get());
					main_window.add_band(key, frequency, gain);
					cx.notify();
				}
			}))
			.child(plot)
			.children(grid_labels())
			.children(
				used_bands.iter().map(|band| render_node(view, *band, selected, cx)),
			);
		let mut container = div().flex().flex_col().child(graph);
		if let Some((dragged_key, band)) = self.dragged_band
			&& dragged_key == key
		{
			container =
				container.child(render_drag_layer((key, band), &bounds, window, cx));
		}
		container
	}

	/// The band selection, and beside it the switch and the type of the selected
	/// band.
	fn render_band_header(
		&mut self,
		view: &EffectView,
		used_bands: &[usize],
		selected: Option<usize>,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Div {
		let band_filter =
			selected.map(|band| self.render_band_filter(view, band, window, cx));
		let band_actions =
			selected.map(|band| self.render_band_actions(view, band, cx));
		let key = view.key;
		div()
			.flex()
			.flex_wrap()
			.items_center()
			.justify_between()
			.gap_x_4()
			.gap_y_2()
			.py_2()
			.child(render_band_tabs(view, used_bands, selected, cx))
			.children(band_filter)
			.child(div().flex().items_center().gap_2().children(band_actions).child(
				button(key.element_id("reset-bands"), "Reset bands").on_click(
					cx.listener(move |main_window, _, _, cx| {
						main_window.reset_bands(key);
						cx.notify();
					}),
				),
			))
	}

	fn render_band_filter(
		&mut self,
		view: &EffectView,
		band: usize,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Div {
		let mut control = |parameter| {
			self.render_parameter_control(
				view,
				band_parameter(band, parameter),
				window,
				cx,
			)
		};
		let (is_on, band_type) =
			(control(BandParameter::IsOn), control(BandParameter::Type));
		div()
			.flex()
			.items_center()
			.gap_3()
			.child(is_on)
			.child(div().flex().w(theme::FILTER_TYPE_WIDTH).child(band_type))
	}

	fn render_band_actions(
		&self,
		view: &EffectView,
		band: usize,
		cx: &Context<Self>,
	) -> Div {
		let key = view.key;
		let unit_label = if is_in_octaves(view.state.values(), band) {
			"Show Q"
		} else {
			"Show octaves"
		};
		div()
			.flex()
			.items_center()
			.gap_2()
			.child(button(key.element_id("bandwidth-unit"), unit_label).on_click(
				cx.listener(move |main_window, _, _, cx| {
					main_window.switch_bandwidth_unit((key, band));
					cx.notify();
				}),
			))
			.child(
				icon_button(
					key.element_id("remove-band"),
					&self.icon_font,
					icons::REMOVE,
					"Remove band",
				)
				.on_click(cx.listener(move |main_window, _, _, cx| {
					main_window.change_band(
						(key, band),
						BandParameter::IsUsed,
						0.0,
						true,
					);
					cx.notify();
				})),
			)
	}

	/// The values that shape the selected band, over the full width.
	fn render_band_shape(
		&mut self,
		view: &EffectView,
		band: usize,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Div {
		let values = view.state.values();
		let band_type = band_type(values, band);
		let frequency = values.get(band_parameter(band, BandParameter::Frequency));
		let type_parameter =
			&values.parameters()[band_parameter(band, BandParameter::Type)];
		let description = type_parameter.option_descriptions[band_type];
		let mut shape = vec![BandParameter::Frequency];
		if has_gain(band_type) {
			shape.push(BandParameter::Gain);
		}
		shape.push(if is_in_octaves(values, band) {
			BandParameter::Octaves
		} else {
			BandParameter::Q
		});
		if has_slope(band_type) {
			shape.push(BandParameter::Slope);
		}
		let indices =
			shape.into_iter().map(|parameter| band_parameter(band, parameter));
		div()
			.flex()
			.flex_col()
			.gap_2()
			.child(
				div()
					.flex()
					.flex_wrap()
					.items_center()
					.justify_between()
					.gap_x_4()
					.child(muted_text(description))
					.child(
						muted_text(note_name(frequency))
							.font_family(theme::MONOSPACE_FONT),
					),
			)
			.child(self.render_parameter_rows(view, indices, window, cx))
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

	fn drag_band(
		&mut self,
		id: BandId,
		position: Point<Pixels>,
		bounds: Bounds<Pixels>,
		is_final: bool,
	) {
		let Some(state) = self.equalizer_state(id.0) else {
			return;
		};
		let (frequency, gain) = values_at(position, bounds);
		self.change_band(id, BandParameter::Frequency, frequency.round(), false);
		if has_gain(band_type(state.values(), id.1)) {
			self.change_band(id, BandParameter::Gain, round_to_tenths(gain), is_final);
		} else if is_final {
			self.change_band(id, BandParameter::Frequency, frequency.round(), true);
		}
	}

	/// Adds a peaking band with the first free number.
	fn add_band(&mut self, key: EffectKey, frequency: f32, gain: f32) {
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
		#[expect(clippy::cast_precision_loss, reason = "The index of a type is small.")]
		let peaking = PEAKING as f32;
		self.change_band(id, BandParameter::Type, peaking, false);
		self.change_band(id, BandParameter::Frequency, frequency.round(), false);
		self.change_band(id, BandParameter::Gain, round_to_tenths(gain), false);
		self.change_band(id, BandParameter::IsUsed, 1.0, true);
		self.effect_panels.selected_bands.insert(key, band);
	}

	fn reset_bands(&mut self, key: EffectKey) {
		let Some(state) = self.equalizer_state(key) else {
			return;
		};
		for index in 0..OUTPUT_GAIN {
			state.values().reset(index);
		}
		self.effect_panels.selected_bands.remove(&key);
		// The last change saves them all.
		self.change_parameter((key, 0), state.values().get(0), true);
	}

	/// Shows the bandwidth in the other unit without a change of the response.
	fn switch_bandwidth_unit(&mut self, id: BandId) {
		let Some(state) = self.equalizer_state(id.0) else {
			return;
		};
		let get = |parameter| state.values().get(band_parameter(id.1, parameter));
		let frequency = get(BandParameter::Frequency);
		if get(BandParameter::BandwidthUnit) >= 0.5 {
			let q = octaves_to_q(get(BandParameter::Octaves), frequency);
			self.change_band(id, BandParameter::Q, q, false);
			self.change_band(id, BandParameter::BandwidthUnit, 0.0, true);
		} else {
			let octaves = q_to_octaves(get(BandParameter::Q), frequency);
			self.change_band(id, BandParameter::Octaves, octaves, false);
			self.change_band(id, BandParameter::BandwidthUnit, 1.0, true);
		}
	}

	fn scale_bandwidth(&mut self, id: BandId, is_narrower: bool) {
		let Some(state) = self.equalizer_state(id.0) else {
			return;
		};
		let get = |parameter| state.values().get(band_parameter(id.1, parameter));
		let is_in_octaves = get(BandParameter::BandwidthUnit) >= 0.5;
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
		self.controller
			.effects()
			.iter()
			.find(|effect| effect.key == key)
			.map(|effect| effect.state.clone())
	}
}

fn render_node(
	view: &EffectView,
	band: usize,
	selected: Option<usize>,
	cx: &Context<MainWindow>,
) -> AnyElement {
	let values = view.state.values();
	let key = view.key;
	let is_selected = selected == Some(band);
	let is_on = values.is_on(band_parameter(band, BandParameter::IsOn));
	let frequency = values.get(band_parameter(band, BandParameter::Frequency));
	let gain = if has_gain(band_type(values, band)) {
		values.get(band_parameter(band, BandParameter::Gain))
	} else {
		0.0
	};
	let (background, text_color) = if is_selected {
		(theme::accent(), theme::chrome())
	} else if is_on {
		(theme::selected(), theme::text())
	} else {
		(theme::chrome(), theme::text_faint())
	};
	div()
		.id(key.element_id(&format!("node-{band}")))
		.absolute()
		.left(relative(frequency_fraction(frequency)))
		.top(relative(gain_fraction(gain)))
		.ml(-theme::EQUALIZER_NODE_SIZE / 2.0)
		.mt(-theme::EQUALIZER_NODE_SIZE / 2.0)
		.size(theme::EQUALIZER_NODE_SIZE)
		.flex()
		.items_center()
		.justify_center()
		.rounded(theme::RADIUS)
		.bg(background)
		.border_1()
		.border_color(theme::control_border())
		.cursor_pointer()
		.text_size(theme::METER_LABEL_SIZE)
		.text_color(text_color)
		.tooltip(text_tooltip(
			"Drag to change the frequency and the gain. Turn the wheel to change the bandwidth",
		))
		.on_mouse_down(
			MouseButton::Left,
			cx.listener(move |main_window, event: &MouseDownEvent, _, cx| {
				if event.click_count == 1 {
					main_window.effect_panels.selected_bands.insert(key, band);
					main_window.dragged_band = Some((key, band));
				}
				cx.stop_propagation();
				cx.notify();
			}),
		)
		.on_scroll_wheel(cx.listener(
			move |main_window, event: &ScrollWheelEvent, _, cx| {
				let is_up = event.delta.pixel_delta(px(16.0)).y > px(0.0);
				main_window.effect_panels.selected_bands.insert(key, band);
				main_window.scale_bandwidth((key, band), is_up);
				cx.stop_propagation();
				cx.notify();
			},
		))
		.child((band + 1).to_string())
		.into_any_element()
}

fn render_band_tabs(
	view: &EffectView,
	used_bands: &[usize],
	selected: Option<usize>,
	cx: &Context<MainWindow>,
) -> Div {
	let key = view.key;
	let values = view.state.values();
	let mut row = div().flex().flex_wrap().items_center().gap_1();
	for band in used_bands.iter().copied() {
		let is_selected = selected == Some(band);
		let is_on = values.is_on(band_parameter(band, BandParameter::IsOn));
		row = row.child(
			Control::new(key.element_id(&format!("tab-{band}")), |tab| {
				tab.flex()
					.items_center()
					.justify_center()
					.size(theme::CONTROL_HEIGHT)
					.rounded(theme::RADIUS)
					.border_1()
					.border_color(theme::control_border())
					.text_xs()
					.cursor_pointer()
					.text_color(if is_on { theme::text() } else { theme::text_faint() })
					.when(is_selected, |tab| tab.bg(theme::accent_fill()))
					.hover(|tab| tab.bg(theme::hover()))
					.child((band + 1).to_string())
			})
			.on_click(cx.listener(move |main_window, _, _, cx| {
				main_window.effect_panels.selected_bands.insert(key, band);
				cx.notify();
			})),
		);
	}
	row.when(used_bands.len() < MAX_BANDS, |row| {
		row.child(button(key.element_id("add-band"), "Add band").on_click(cx.listener(
			move |main_window, _, _, cx| {
				main_window.add_band(key, 1000.0, 0.0);
				cx.notify();
			},
		)))
	})
}

/// Follows the pointer over the whole window while the user drags a band.
fn render_drag_layer(
	id: BandId,
	bounds: &Rc<Cell<Bounds<Pixels>>>,
	window: &Window,
	cx: &Context<MainWindow>,
) -> AnyElement {
	let bounds_for_move = Rc::clone(bounds);
	let bounds_for_release = Rc::clone(bounds);
	float_over_window(
		pointer_layer(window)
			.on_mouse_move(cx.listener(
				move |main_window, event: &MouseMoveEvent, _, cx| {
					// After a release outside the window, the next move ends the drag.
					let is_released = event.pressed_button != Some(MouseButton::Left);
					main_window.drag_band(
						id,
						event.position,
						bounds_for_move.get(),
						is_released,
					);
					if is_released {
						main_window.dragged_band = None;
					}
					cx.notify();
				},
			))
			.on_mouse_up(
				MouseButton::Left,
				cx.listener(move |main_window, event: &gpui::MouseUpEvent, _, cx| {
					main_window.drag_band(
						id,
						event.position,
						bounds_for_release.get(),
						true,
					);
					main_window.dragged_band = None;
					cx.notify();
				}),
			),
	)
}

/// The numbers of the bands in the list of the user.
pub(super) fn used_bands(values: &ParameterValues) -> Vec<usize> {
	(0..MAX_BANDS)
		.filter(|band| values.is_on(band_parameter(*band, BandParameter::IsUsed)))
		.collect()
}

fn is_in_octaves(values: &ParameterValues, band: usize) -> bool {
	values.choice(band_parameter(band, BandParameter::BandwidthUnit)) == OCTAVES
}

fn band_type(values: &ParameterValues, band: usize) -> usize {
	values.choice(band_parameter(band, BandParameter::Type))
}

fn frequency_fraction(frequency: f32) -> f32 {
	(frequency / LOWEST_HERTZ).ln() / (HIGHEST_HERTZ / LOWEST_HERTZ).ln()
}

/// The position from the top of the graph.
fn gain_fraction(gain: f32) -> f32 {
	0.5 - gain / (2.0 * RANGE_DECIBELS)
}

fn values_at(position: Point<Pixels>, bounds: Bounds<Pixels>) -> (f32, f32) {
	if bounds.size.width <= px(0.0) || bounds.size.height <= px(0.0) {
		return (1000.0, 0.0);
	}
	let across = ((position.x - bounds.left()) / bounds.size.width).clamp(0.0, 1.0);
	let down = ((position.y - bounds.top()) / bounds.size.height).clamp(0.0, 1.0);
	(
		LOWEST_HERTZ * (HIGHEST_HERTZ / LOWEST_HERTZ).powf(across),
		(0.5 - down) * 2.0 * RANGE_DECIBELS,
	)
}

fn round_to_tenths(gain: f32) -> f32 {
	(gain * 10.0).round() / 10.0
}

/// The nearest note and its distance, such as "A4 +0 cents".
fn note_name(frequency: f32) -> String {
	const NAMES: [&str; 12] =
		["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
	let distance = 12.0 * (frequency / 440.0).log2();
	let nearest = distance.round();
	#[expect(clippy::cast_possible_truncation, reason = "Audible notes are few.")]
	let note_number = nearest as i32 + 57;
	let name = usize::try_from(note_number.rem_euclid(12)).unwrap_or(0);
	format!(
		"{}{} {:+.0} cents",
		NAMES[name],
		note_number.div_euclid(12),
		(distance - nearest) * 100.0
	)
}

fn paint_grid(bounds: Bounds<Pixels>, window: &mut Window) {
	for (frequency, _) in GRID_HERTZ {
		let line = Bounds {
			origin: point(
				bounds.left() + bounds.size.width * frequency_fraction(frequency),
				bounds.top(),
			),
			size: size(px(1.0), bounds.size.height),
		};
		window.paint_quad(fill(line, theme::border()));
	}
	for gain in GRID_DECIBELS {
		let line = Bounds {
			origin: point(
				bounds.left(),
				bounds.top() + bounds.size.height * gain_fraction(f32::from(gain)),
			),
			size: size(bounds.size.width, px(1.0)),
		};
		let color = if gain == 0 { theme::border_strong() } else { theme::border() };
		window.paint_quad(fill(line, color));
	}
}

/// The response of the selected band as a thin line, and the whole response as a
/// thick one.
fn paint_response(
	bounds: Bounds<Pixels>,
	state: &EffectState,
	selected: Option<usize>,
	window: &mut Window,
) {
	let mut paint_curve = |response: &dyn Fn(f32) -> f32, width, color| {
		let mut path = PathBuilder::stroke(width);
		let mut offset = px(0.0);
		let mut is_first = true;
		while offset <= bounds.size.width {
			let (frequency, _) =
				values_at(point(bounds.left() + offset, bounds.top()), bounds);
			let position = point(
				bounds.left() + offset,
				bounds.top() + bounds.size.height * gain_fraction(response(frequency)),
			);
			if is_first {
				path.move_to(position);
				is_first = false;
			} else {
				path.line_to(position);
			}
			offset += px(CURVE_STEP);
		}
		// A path that cannot be built is not painted in this frame.
		if let Ok(path) = path.build() {
			window.paint_path(path, color);
		}
	};
	let values = state.values();
	if let Some(band) = selected {
		let response = Response::of_band(values, band);
		paint_curve(
			&|frequency| response.decibels_at(frequency),
			px(1.0),
			theme::text_faint(),
		);
	}
	let response = Response::of_effect(values);
	paint_curve(&|frequency| response.decibels_at(frequency), px(2.0), theme::accent());
}

fn grid_labels() -> Vec<Div> {
	let label = |text: String| {
		div()
			.absolute()
			.text_size(theme::METER_LABEL_SIZE)
			.line_height(theme::METER_LABEL_SIZE)
			.text_color(theme::text_muted())
			.child(text)
	};
	// The outer frequencies are the edges of the graph, so their labels are left out.
	let frequencies =
		GRID_HERTZ[1..GRID_HERTZ.len() - 1].iter().map(|(frequency, text)| {
			label((*text).to_owned())
				.bottom_1()
				.left(relative(frequency_fraction(*frequency)))
				.ml_1()
		});
	let gains = GRID_DECIBELS.into_iter().map(|gain| {
		let text = if gain == 0 { "0".to_owned() } else { format!("{gain:+}") };
		label(text).left_1().top(relative(gain_fraction(f32::from(gain))))
	});
	frequencies.chain(gains).collect()
}
