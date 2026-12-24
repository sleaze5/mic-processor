use std::rc::Rc;

use gpui::{
	AnyElement, Background, Bounds, ClickEvent, Context, CursorStyle, Div, MouseButton,
	MouseDownEvent, PathBuilder, Pixels, Point, Rgba, ScrollEvent, Window, canvas, div,
	fill, point, prelude::*, px, relative, size,
};
use mic_processor::dsp::parametric_eq::{BandParameter, Response, band_parameter, has_gain};
use mic_processor::dsp::{EffectState, ParameterValues};

use super::controls::{follow_drag, measure_bounds};
use super::effect_section::BuiltInView;
use super::equalizer_table::{band_type, used_bands};
use super::frequency_scale::{frequency_at, frequency_fraction, paint_frequency_lines};
use super::help::{Explained, Help};
use super::plot_axes::axis_text;
use super::{MainWindow, theme};
use crate::chain_editor::EffectKey;

const GRID_HERTZ: [(f32, &str); 10] = [
	(20.0, "20"),
	(50.0, "50"),
	(100.0, "100"),
	(200.0, "200"),
	(500.0, "500"),
	(1000.0, "1k"),
	(2000.0, "2k"),
	(5000.0, "5k"),
	(10_000.0, "10k Hz"),
	(20_000.0, "20k"),
];
// GPUI turns a wheel step in lines into pixels with this line height.
const WHEEL_LINE_HEIGHT: Pixels = px(16.0);

pub(super) type BandId = (EffectKey, usize);

/// The gains that the graph shows above and below 0 dB.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum GraphRange {
	#[default]
	Close,
	Whole,
}

impl GraphRange {
	pub const ALL: [Self; 2] = [Self::Close, Self::Whole];

	pub fn label(self) -> &'static str {
		match self {
			Self::Close => "±15 dB",
			Self::Whole => "±30 dB",
		}
	}

	fn decibels(self) -> f32 {
		match self {
			Self::Close => 15.0,
			Self::Whole => 30.0,
		}
	}

	fn grid(self) -> [i16; 5] {
		match self {
			Self::Close => [12, 6, 0, -6, -12],
			Self::Whole => [24, 12, 0, -12, -24],
		}
	}

	/// The smallest range that shows every band.
	fn fitting(values: &ParameterValues) -> Self {
		let highest = used_bands(values)
			.into_iter()
			.map(|band| shown_gain(values, band).abs())
			.fold(0.0, f32::max);
		if highest <= Self::Close.decibels() { Self::Close } else { Self::Whole }
	}

	fn fraction_of(self, gain: f32) -> f32 {
		0.5 - gain / (2.0 * self.decibels())
	}

	/// The frequency and the gain at a point of the graph.
	fn values_at(
		self,
		position: Point<Pixels>,
		bounds: Bounds<Pixels>,
	) -> Option<(f32, f32)> {
		if bounds.size.width <= px(0.0) || bounds.size.height <= px(0.0) {
			return None;
		}
		let across = ((position.x - bounds.left()) / bounds.size.width).clamp(0.0, 1.0);
		let down = ((position.y - bounds.top()) / bounds.size.height).clamp(0.0, 1.0);
		Some((frequency_at(across), (0.5 - down) * 2.0 * self.decibels()))
	}
}

impl MainWindow {
	pub(super) fn graph_range_of(&self, view: &BuiltInView) -> GraphRange {
		self.graph_ranges
			.get(&view.key)
			.copied()
			.unwrap_or_else(|| GraphRange::fitting(view.state.values()))
	}

	pub(super) fn render_response(
		&mut self,
		view: &BuiltInView,
		used_bands: &[usize],
		selected: Option<usize>,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Div {
		let key = view.key;
		let range = self.graph_range_of(view);
		let bounds = Rc::clone(self.graph_bounds.entry(key).or_default());
		let bounds_for_click = Rc::clone(&bounds);
		let state = view.state.clone();
		let plot = canvas(
			|_, _, _| {},
			move |bounds, (), window, _| {
				paint_grid(bounds, range, window);
				paint_responses(bounds, range, &state, selected, window);
			},
		)
		.size_full();
		let help = Help::new(
			"Response",
			"How much the equalizer raises or lowers each frequency. The white line is all bands together. Drag a band to change its frequency and gain, turn the wheel on it to change its width, and double-click a free place to add a band.",
		);
		let graph = Explained::new(key.element_id("graph"), help, |graph| {
			graph
				.relative()
				.w_full()
				.h(theme::EQUALIZER_HEIGHT)
				.overflow_hidden()
				.rounded(theme::RADIUS)
				.bg(theme::plot_background())
				.on_click(cx.listener(move |main_window, event: &ClickEvent, _, cx| {
					if event.click_count() == 2
						&& let Some((frequency, gain)) =
							range.values_at(event.position(), bounds_for_click.get())
					{
						main_window.add_band(key, frequency, gain);
						cx.notify();
					}
				}))
				.child(measure_bounds(Rc::clone(&bounds)))
				.child(plot)
				.children(grid_labels(range))
				.children(
					used_bands
						.iter()
						.map(|band| render_node(view, *band, range, selected, cx)),
				)
		});
		let drag = self
			.dragged_band
			.filter(|(dragged_key, _)| *dragged_key == key)
			.map(|id| {
				follow_drag(
					CursorStyle::ClosedHand,
					move |main_window: &mut Self, drag, cx| {
						if let Some(values) =
							range.values_at(drag.position, bounds.get())
						{
							main_window.move_band(id, values, drag.is_released);
						}
						if drag.is_released {
							main_window.dragged_band = None;
						}
						cx.notify();
					},
					window,
					cx,
				)
			});
		div().child(graph).children(drag)
	}
}

/// The height of the node of a band, which is 0 for a band without a gain.
fn shown_gain(values: &ParameterValues, band: usize) -> f32 {
	if has_gain(band_type(values, band)) {
		values.get(band_parameter(band, BandParameter::Gain))
	} else {
		0.0
	}
}

fn render_node(
	view: &BuiltInView,
	band: usize,
	range: GraphRange,
	selected: Option<usize>,
	cx: &Context<MainWindow>,
) -> AnyElement {
	let values = view.state.values();
	let key = view.key;
	let is_on = values.is_on(band_parameter(band, BandParameter::IsOn));
	let frequency = values.get(band_parameter(band, BandParameter::Frequency));
	let gain = range.fraction_of(shown_gain(values, band)).clamp(0.0, 1.0);
	let (background, border, text) = if selected == Some(band) {
		(theme::accent(), theme::accent(), theme::text_on_accent())
	} else if is_on {
		(theme::plot_background(), theme::text_muted(), theme::text())
	} else {
		(theme::plot_background(), theme::switch_off_border(), theme::text_low())
	};
	div()
		.id(key.element_id(&format!("node-{band}")))
		.absolute()
		.left(relative(frequency_fraction(frequency)))
		.top(relative(gain))
		.ml(-theme::EQUALIZER_NODE_SIZE / 2.0)
		.mt(-theme::EQUALIZER_NODE_SIZE / 2.0)
		.size(theme::EQUALIZER_NODE_SIZE)
		.flex()
		.items_center()
		.justify_center()
		.border_1()
		.border_color(border)
		.rounded(theme::RADIUS_SMALL)
		.bg(background)
		.cursor_grab()
		.text_size(theme::TEXT_AXIS)
		.line_height(theme::TEXT_AXIS)
		.font_weight(theme::WEIGHT_STRONG)
		.text_color(text)
		.on_mouse_down(
			MouseButton::Left,
			cx.listener(move |main_window, event: &MouseDownEvent, _, cx| {
				if event.click_count == 1 {
					main_window.selected_bands.insert(key, band);
					main_window.dragged_band = Some((key, band));
					// The range stays while the band moves.
					main_window.graph_ranges.insert(key, range);
				}
				cx.stop_propagation();
				cx.notify();
			}),
		)
		.on_scroll(cx.listener(move |main_window, event: &ScrollEvent, _, cx| {
			let is_up = event.delta.pixel_delta(WHEEL_LINE_HEIGHT).y > px(0.0);
			main_window.selected_bands.insert(key, band);
			main_window.scale_bandwidth((key, band), is_up);
			cx.stop_propagation();
			cx.notify();
		}))
		.child((band + 1).to_string())
		.into_any_element()
}

fn paint_grid(bounds: Bounds<Pixels>, range: GraphRange, window: &mut Window) {
	paint_frequency_lines(bounds, GRID_HERTZ.map(|(frequency, _)| frequency), window);
	for gain in range.grid() {
		let top =
			bounds.top() + bounds.size.height * range.fraction_of(f32::from(gain));
		let line = Bounds {
			origin: point(bounds.left(), top),
			size: size(bounds.size.width, theme::LINE_WIDTH),
		};
		let color =
			if gain == 0 { theme::plot_line_strong() } else { theme::plot_line() };
		window.paint_quad(fill(line, color));
	}
}

/// The response of each band in gray, of the selected band filled, and of all bands
/// together in white.
fn paint_responses(
	bounds: Bounds<Pixels>,
	range: GraphRange,
	state: &EffectState,
	selected: Option<usize>,
	window: &mut Window,
) {
	let values = state.values();
	for band in used_bands(values) {
		if !values.is_on(band_parameter(band, BandParameter::IsOn)) {
			continue;
		}
		let points = response_points(bounds, range, &Response::of_band(values, band));
		if selected == Some(band) {
			let zero = bounds.top() + bounds.size.height * range.fraction_of(0.0);
			paint_area(&points, zero, theme::selected_band_area(), window);
			paint_line(&points, theme::LINE_WIDTH, theme::accent(), window);
		} else {
			paint_line(&points, theme::LINE_WIDTH, theme::input_signal_dim(), window);
		}
	}
	let points = response_points(bounds, range, &Response::of_effect(values));
	paint_line(&points, theme::CURVE_WIDTH, theme::text(), window);
}

fn response_points(
	bounds: Bounds<Pixels>,
	range: GraphRange,
	response: &Response,
) -> Vec<Point<Pixels>> {
	let mut points = Vec::new();
	let mut offset = px(0.0);
	while offset <= bounds.size.width {
		let gain = response.decibels_at(frequency_at(offset / bounds.size.width));
		// A curve far outside the graph would make a huge path.
		let fraction = range.fraction_of(gain).clamp(-1.0, 2.0);
		points.push(point(
			bounds.left() + offset,
			bounds.top() + bounds.size.height * fraction,
		));
		offset += theme::CURVE_STEP;
	}
	points
}

fn paint_line(
	points: &[Point<Pixels>],
	width: Pixels,
	color: Rgba,
	window: &mut Window,
) {
	paint_path(PathBuilder::stroke(width), points, color.into(), window);
}

fn paint_area(
	points: &[Point<Pixels>],
	zero: Pixels,
	color: Rgba,
	window: &mut Window,
) {
	let (Some(first), Some(last)) = (points.first(), points.last()) else {
		return;
	};
	let mut outline = Vec::with_capacity(points.len() + 2);
	outline.push(point(first.x, zero));
	outline.extend_from_slice(points);
	outline.push(point(last.x, zero));
	paint_path(PathBuilder::fill(), &outline, color.into(), window);
}

fn paint_path(
	mut path: PathBuilder,
	points: &[Point<Pixels>],
	color: Background,
	window: &mut Window,
) {
	for (index, point) in points.iter().enumerate() {
		if index == 0 {
			path.move_to(*point);
		} else {
			path.line_to(*point);
		}
	}
	// A path that cannot be built is not painted in this frame.
	if let Ok(path) = path.build() {
		window.paint_path(path, color);
	}
}

fn grid_labels(range: GraphRange) -> Vec<Div> {
	// The outer frequencies are the edges of the graph and get no label.
	let frequencies =
		GRID_HERTZ[1..GRID_HERTZ.len() - 1].iter().map(|(frequency, text)| {
			axis_text(*text)
				.absolute()
				.bottom_1()
				.left(relative(frequency_fraction(*frequency)))
				.ml_1()
		});
	let gains = range.grid().into_iter().map(|gain| {
		let text = if gain == 0 { "0".to_owned() } else { format!("{gain:+}") };
		axis_text(text)
			.absolute()
			.left_1()
			.top(relative(range.fraction_of(f32::from(gain))))
			.mt_0p5()
	});
	frequencies.chain(gains).collect()
}
