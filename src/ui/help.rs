use std::rc::Rc;
use std::time::Duration;

use gpui::{
	App, AvailableSpace, Bounds, Context, Div, ElementId, IntoElement, Pixels, Point,
	RenderOnce, SharedString, Size, Stateful, Window, canvas, div, point, prelude::*,
	px, relative,
};

use super::theme;

/// How long the pointer or the keyboard focus rests on a part until its help shows.
/// A pointer that only passes shows nothing.
pub const HELP_DELAY: Duration = Duration::from_millis(700);

/// Keeps the pointer from covering the first line.
const POINTER_HEIGHT: Pixels = px(20.0);
const CONTROL_DISTANCE: Pixels = px(6.0);
const TOOLTIP_PRIORITY: usize = 3;

/// What a part of the window does. A tooltip shows it, and screen readers read the
/// text.
#[derive(Clone)]
pub struct Help {
	title: SharedString,
	text: SharedString,
	facts: Option<Rc<dyn Fn() -> String>>,
	keys: Option<&'static str>,
}

impl Help {
	pub fn new(title: impl Into<SharedString>, text: impl Into<SharedString>) -> Self {
		Self { title: title.into(), text: text.into(), facts: None, keys: None }
	}

	/// For an icon that needs no more than its name.
	pub fn name(name: impl Into<SharedString>) -> Self {
		Self::new(name, "")
	}

	/// Such as the range and the default. The tooltip formats them only while it shows
	/// them.
	pub fn with_facts(mut self, facts: impl Fn() -> String + 'static) -> Self {
		self.facts = Some(Rc::new(facts));
		self
	}

	/// The keys that change a control. Only a user of the keyboard sees them.
	pub fn with_keys(mut self, keys: &'static str) -> Self {
		self.keys = Some(keys);
		self
	}

	pub fn title(&self) -> SharedString {
		self.title.clone()
	}

	fn render_box(&self, has_keys: bool) -> Div {
		let line = |text: SharedString, color| {
			div().text_size(theme::TEXT_SMALL).text_color(color).child(text)
		};
		let facts = self.facts.as_ref().map(|facts| facts());
		let keys = self.keys.filter(|_| has_keys);
		div()
			.flex()
			.flex_col()
			.gap_0p5()
			.max_w(theme::TOOLTIP_MAX_WIDTH)
			.px_2()
			.py_1()
			.border_1()
			.border_color(theme::menu_border())
			.rounded(theme::RADIUS)
			.bg(theme::menu_background())
			.shadow_md()
			.whitespace_normal()
			.font_family(theme::FONT)
			.font_weight(theme::WEIGHT_TEXT)
			.line_height(relative(theme::LINE_HEIGHT))
			.child(line(self.title.clone(), theme::text()))
			.when(!self.text.is_empty(), |tooltip| {
				tooltip.child(line(self.text.clone(), theme::text_muted()))
			})
			.children(
				facts
					.filter(|facts| !facts.is_empty())
					.map(|facts| line(facts.into(), theme::text_low())),
			)
			.children(keys.map(|keys| line(keys.into(), theme::text_low())))
	}
}

/// The help of one part at the pointer. It follows the state of the part.
struct HelpTooltip {
	help: Help,
	/// The user who clicks a part knows it. It explains itself again after the pointer
	/// left it.
	is_dismissed: bool,
}

impl Render for HelpTooltip {
	fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
		div().when(!self.is_dismissed, |place| {
			place.pt(POINTER_HEIGHT).pb_2().child(self.help.render_box(false))
		})
	}
}

/// Shows the help after the pointer rests on the element.
pub fn explain(
	element: Stateful<Div>,
	id: &ElementId,
	help: Help,
	window: &mut Window,
	cx: &mut App,
) -> Stateful<Div> {
	let text = help.text.clone();
	let tooltip = window.use_keyed_state((id.clone(), "help"), cx, |_, _| {
		HelpTooltip { help: help.clone(), is_dismissed: false }
	});
	tooltip.update(cx, |tooltip, _| tooltip.help = help);
	let set_dismissed = |is_dismissed: bool| {
		let tooltip = tooltip.clone();
		move |cx: &mut App| {
			tooltip.update(cx, |tooltip, _| tooltip.is_dismissed = is_dismissed);
		}
	};
	let (dismiss, restore) = (set_dismissed(true), set_dismissed(false));
	element
		.when(!text.is_empty(), |element| element.aria_description(text))
		.capture_any_mouse_down(move |_, _, cx| dismiss(cx))
		.on_hover(move |is_hovered, _, cx| {
			if !*is_hovered {
				restore(cx);
			}
		})
		.tooltip(move |_, _| tooltip.clone().into())
		.tooltip_show_delay(HELP_DELAY)
}

/// The help of the control that fills the parent, for a user of the keyboard.
pub fn help_at_control(help: Help) -> impl IntoElement {
	canvas(
		move |control, window, cx| {
			// The root of a layout gets its height before its text wraps.
			let mut tooltip = div().child(help.render_box(true)).into_any_element();
			let size = tooltip.layout_as_root(AvailableSpace::min_size(), window, cx);
			let origin = tooltip_origin(control, size, window.viewport_size());
			window.defer_draw(tooltip, origin, TOOLTIP_PRIORITY, None);
		},
		|_, (), _, _| {},
	)
	.absolute()
	.top_0()
	.left_0()
	.size_full()
}

/// Below the control, or above it without space below.
fn tooltip_origin(
	control: Bounds<Pixels>,
	tooltip: Size<Pixels>,
	viewport: Size<Pixels>,
) -> Point<Pixels> {
	let below = control.bottom() + CONTROL_DISTANCE;
	let above = control.top() - CONTROL_DISTANCE - tooltip.height;
	let has_space_below = below + tooltip.height <= viewport.height;
	let left = control.left().min(viewport.width - tooltip.width).max(px(0.0));
	point(left, if has_space_below || above < px(0.0) { below } else { above })
}

/// A part with a help that takes no keyboard focus, such as a readout or a label.
#[derive(IntoElement)]
pub struct Explained {
	id: ElementId,
	element: Stateful<Div>,
	help: Help,
}

impl Explained {
	pub fn new(
		id: impl Into<ElementId>,
		help: Help,
		build: impl FnOnce(Stateful<Div>) -> Stateful<Div>,
	) -> Self {
		let id = id.into();
		Self { element: build(div().id(id.clone())), id, help }
	}
}

impl RenderOnce for Explained {
	fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
		explain(self.element, &self.id, self.help, window, cx)
	}
}

#[cfg(test)]
mod tests {
	use gpui::size;

	use super::*;

	const VIEWPORT: Size<Pixels> = Size { width: px(1000.0), height: px(700.0) };
	const TOOLTIP: Size<Pixels> = Size { width: px(280.0), height: px(100.0) };

	fn origin_at(left: f32, top: f32) -> Point<Pixels> {
		let control = Bounds {
			origin: point(px(left), px(top)),
			size: size(px(200.0), px(26.0)),
		};
		tooltip_origin(control, TOOLTIP, VIEWPORT)
	}

	#[test]
	fn the_help_of_the_focus_never_covers_its_control() {
		assert_eq!(origin_at(40.0, 100.0), point(px(40.0), px(132.0)));
		assert_eq!(origin_at(40.0, 660.0), point(px(40.0), px(554.0)));
	}

	#[test]
	fn the_help_of_the_focus_stays_in_the_window() {
		assert_eq!(origin_at(900.0, 100.0).x, px(720.0));
	}
}
