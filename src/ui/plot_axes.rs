use gpui::{
	Bounds, Div, Pixels, Point, SharedString, Window, div, fill, point, prelude::*,
	relative, size,
};

use super::controls::small_text;
use super::theme;

pub struct AxisLabel {
	/// From 0 at the top or the left edge of the plot to 1 at the opposite edge.
	fraction: f32,
	text: SharedString,
}

impl AxisLabel {
	pub fn new(fraction: f32, text: impl Into<SharedString>) -> Self {
		Self { fraction, text: text.into() }
	}
}

/// The pointer over a plot, as fractions of its width and height from the top left.
#[derive(Clone, Copy)]
pub struct PlotPointer {
	pub x: f32,
	pub y: f32,
	pub plot_width: Pixels,
}

impl PlotPointer {
	pub fn new(position: Point<Pixels>, bounds: Bounds<Pixels>) -> Option<Self> {
		if !bounds.contains(&position)
			|| bounds.size.width <= Pixels::ZERO
			|| bounds.size.height <= Pixels::ZERO
		{
			return None;
		}
		Some(Self {
			x: (position.x - bounds.left()) / bounds.size.width,
			y: (position.y - bounds.top()) / bounds.size.height,
			plot_width: bounds.size.width,
		})
	}
}

/// The labels of the vertical axis, right-aligned in the gutter left of a plot.
pub fn vertical_axis(labels: Vec<AxisLabel>) -> Div {
	let half_height = theme::TEXT_AXIS / 2.0;
	div().relative().size_full().children(labels.into_iter().map(|label| {
		let text = axis_text(label.text).absolute().right_0();
		if label.fraction <= 0.0 {
			text.top_0()
		} else if label.fraction >= 1.0 {
			text.bottom_0()
		} else {
			text.top(relative(label.fraction)).mt(-half_height)
		}
	}))
}

/// The labels of the horizontal axis below a plot.
pub fn horizontal_axis(labels: Vec<AxisLabel>) -> Div {
	div().relative().h(theme::TEXT_AXIS).children(labels.into_iter().map(|label| {
		let text = axis_text(label.text).absolute();
		if label.fraction <= 0.0 {
			text.left_0()
		} else if label.fraction >= 1.0 {
			text.right_0()
		} else {
			div()
				.absolute()
				.flex()
				.justify_center()
				.w(theme::PLOT_LABEL_WIDTH)
				.left(relative(label.fraction))
				.ml(-theme::PLOT_LABEL_WIDTH / 2.0)
				.child(text.relative())
		}
	}))
}

pub fn axis_text(text: impl Into<SharedString>) -> Div {
	div()
		.whitespace_nowrap()
		.text_size(theme::TEXT_AXIS)
		.line_height(theme::TEXT_AXIS)
		.text_color(theme::text_low())
		.child(text.into())
}

/// A label for each second, with the newest time and the unit at the right edge.
pub fn time_labels(window_seconds: f64) -> Vec<AxisLabel> {
	whole_seconds(window_seconds)
		.map(|(second, fraction)| {
			let text =
				if second == 0 { "0 s".to_owned() } else { format!("-{second}") };
			AxisLabel::new(fraction, text)
		})
		.collect()
}

pub fn paint_time_lines(
	bounds: Bounds<Pixels>,
	window_seconds: f64,
	window: &mut Window,
) {
	let inner_seconds = whole_seconds(window_seconds)
		.filter(|(_, fraction)| *fraction > 0.0 && *fraction < 1.0);
	for (_, fraction) in inner_seconds {
		let line = Bounds {
			origin: point(bounds.left() + bounds.size.width * fraction, bounds.top()),
			size: size(theme::LINE_WIDTH, bounds.size.height),
		};
		window.paint_quad(fill(line, theme::plot_line()));
	}
}

/// Each whole second ago with its position from the left edge.
#[expect(
	clippy::cast_possible_truncation,
	clippy::cast_sign_loss,
	reason = "A plot shows a few positive seconds, and a fraction fits f32."
)]
fn whole_seconds(window_seconds: f64) -> impl Iterator<Item = (u32, f32)> {
	(0..=window_seconds as u32)
		.map(move |second| (second, (1.0 - f64::from(second) / window_seconds) as f32))
}

pub fn seconds_ago_text(x: f32, window_seconds: f64) -> String {
	format!("-{:.2} s", f64::from(1.0 - x) * window_seconds)
}

pub fn frequency_text(frequency: f32) -> String {
	format!("{frequency:.0} Hz")
}

/// A line through the pointer, and the values under it in a label that stays
/// inside the plot.
pub fn pointer_marker(
	pointer: PlotPointer,
	readout: String,
	has_horizontal_line: bool,
) -> Div {
	let vertical_line = div()
		.absolute()
		.top_0()
		.h_full()
		.left(relative(pointer.x))
		.w(theme::LINE_WIDTH)
		.bg(theme::plot_pointer());
	let horizontal_line = has_horizontal_line.then(|| {
		div()
			.absolute()
			.left_0()
			.w_full()
			.top(relative(pointer.y))
			.h(theme::LINE_WIDTH)
			.bg(theme::plot_pointer())
	});
	let label = small_text(readout)
		.absolute()
		.top_1()
		.px_1p5()
		.py_0p5()
		.rounded(theme::RADIUS_SMALL)
		.whitespace_nowrap()
		.bg(theme::plot_label_background());
	let label = if pointer.x < 0.5 {
		label.left(relative(pointer.x)).ml_1()
	} else {
		label.right(relative(1.0 - pointer.x)).mr_1()
	};
	div()
		.absolute()
		.top_0()
		.left_0()
		.size_full()
		.child(vertical_line)
		.children(horizontal_line)
		.child(label)
}
