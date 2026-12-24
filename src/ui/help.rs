use std::rc::Rc;

use gpui::{
	App, BorrowAppContext, Context, Div, ElementId, Global, IntoElement, RenderOnce,
	SharedString, Stateful, Window, div, prelude::*,
};

use super::keyboard::KeyboardNavigation;
use super::{MainWindow, theme};

const EMPTY_TEXT: &str =
	"Point at a control, or move to it with Tab, to read here what it does.";

/// What a part of the window does. The help area shows it while the pointer or the
/// keyboard focus is on the part, and screen readers read the text.
#[derive(Clone)]
pub struct Help {
	title: SharedString,
	text: SharedString,
	facts: Option<Rc<dyn Fn() -> String>>,
}

impl Help {
	pub fn new(title: impl Into<SharedString>, text: impl Into<SharedString>) -> Self {
		Self { title: title.into(), text: text.into(), facts: None }
	}

	/// Such as the range and the default. The help area formats them only while it
	/// shows them.
	pub fn with_facts(mut self, facts: impl Fn() -> String + 'static) -> Self {
		self.facts = Some(Rc::new(facts));
		self
	}

	pub fn title(&self) -> SharedString {
		self.title.clone()
	}

	pub fn text(&self) -> SharedString {
		self.text.clone()
	}
}

struct ShownHelp {
	id: ElementId,
	help: Help,
	/// A control explains itself better than the row around it.
	is_control: bool,
	/// A part that is gone never reports that the pointer left it.
	last_frame: u64,
}

#[derive(Default)]
pub struct HelpArea {
	complete_frame: u64,
	pointed: Vec<ShownHelp>,
	focused: Option<ShownHelp>,
}

impl Global for HelpArea {}

impl HelpArea {
	/// Forgets the parts that the last complete frame did not draw.
	pub fn start_frame(&mut self, is_complete: bool) {
		let last_complete = self.complete_frame;
		self.pointed.retain(|shown| shown.last_frame >= last_complete);
		self.focused.take_if(|shown| shown.last_frame < last_complete);
		if is_complete {
			self.complete_frame += 1;
		}
	}

	fn point_at(&mut self, id: &ElementId, help: Help, is_control: bool) {
		self.leave(id);
		self.pointed.push(ShownHelp {
			id: id.clone(),
			help,
			is_control,
			last_frame: self.complete_frame,
		});
	}

	fn leave(&mut self, id: &ElementId) {
		self.pointed.retain(|shown| shown.id != *id);
	}

	/// Follows a part that is in this frame. Returns whether its help is new.
	fn follow(&mut self, id: &ElementId, help: &Help, is_focused: bool) -> bool {
		let frame = self.complete_frame;
		if let Some(shown) = self.pointed.iter_mut().find(|shown| shown.id == *id) {
			shown.last_frame = frame;
			shown.help = help.clone();
		}
		if !is_focused {
			return false;
		}
		let is_new = self.focused.as_ref().is_none_or(|shown| shown.id != *id);
		self.focused = Some(ShownHelp {
			id: id.clone(),
			help: help.clone(),
			is_control: true,
			last_frame: frame,
		});
		is_new
	}

	fn shown(&self, is_focus_visible: bool) -> Option<&Help> {
		let focused = self.focused.as_ref().filter(|_| is_focus_visible);
		focused
			.or_else(|| self.pointed.iter().rfind(|shown| shown.is_control))
			.or(self.pointed.last())
			.map(|shown| &shown.help)
	}
}

/// Shows the help while the pointer is on the element. `focus` is `None` for a part
/// that is not a control, and otherwise whether it has the keyboard focus.
pub fn follow_help(
	element: Stateful<Div>,
	id: &ElementId,
	help: Help,
	focus: Option<bool>,
	window: &Window,
	cx: &mut App,
) -> Stateful<Div> {
	let is_focused = focus.unwrap_or_default();
	let is_control = focus.is_some();
	let is_new =
		cx.update_global(|area: &mut HelpArea, _| area.follow(id, &help, is_focused));
	if is_new {
		window.on_next_frame(|window, _| window.refresh());
	}
	let id = id.clone();
	element.aria_description(help.text()).on_hover(move |is_hovered, window, cx| {
		cx.update_global(|area: &mut HelpArea, _| {
			if *is_hovered {
				area.point_at(&id, help.clone(), is_control);
			} else {
				area.leave(&id);
			}
		});
		window.refresh();
	})
}

/// A part with a help that takes no keyboard focus, such as a readout or a row.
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
		follow_help(self.element, &self.id, self.help, None, window, cx)
	}
}

impl MainWindow {
	/// Explains the part under the pointer, or the one with the keyboard focus.
	pub(super) fn render_help(cx: &Context<Self>) -> Div {
		let is_focus_visible = cx.global::<KeyboardNavigation>().is_focus_visible();
		let area = div()
			.flex()
			.flex_col()
			.flex_none()
			.gap_1()
			.px(theme::PANE_PADDING)
			.py_2p5()
			.overflow_hidden()
			.border_t_1()
			.border_color(theme::separator());
		let Some(help) = cx.global::<HelpArea>().shown(is_focus_visible) else {
			return area.text_color(theme::text_low()).child(EMPTY_TEXT);
		};
		area.child(
			div()
				.font_weight(theme::WEIGHT_STRONG)
				.truncate()
				.child(help.title.clone()),
		)
		.child(
			div()
				.text_size(theme::TEXT_SMALL)
				.text_color(theme::text_muted())
				.child(help.text.clone()),
		)
		.children(help.facts.as_ref().map(|facts| {
			div()
				.text_size(theme::TEXT_SMALL)
				.text_color(theme::text_low())
				.child(facts())
		}))
	}
}
