use std::ops::Range;

use gpui::{
	Bounds, Context, Div, ElementInputHandler, Entity, EntityInputHandler,
	EventEmitter, FocusHandle, KeyDownEvent, Pixels, Point, Render, Role, SharedString,
	UTF16Selection, Window, canvas, div, prelude::*,
};

use super::theme;

pub enum TextFieldEvent {
	Submit,
	Cancel,
}

pub struct TextField {
	label: &'static str,
	text: String,
	focus: FocusHandle,
	is_replacing: bool,
	marked_length: usize,
}

impl EventEmitter<TextFieldEvent> for TextField {}

impl TextField {
	pub fn new(
		label: &'static str,
		text: String,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Self {
		let focus = cx.focus_handle().tab_stop(true);
		window.focus(&focus, cx);
		Self { label, text, focus, is_replacing: true, marked_length: 0 }
	}

	pub fn text(&self) -> &str {
		&self.text
	}

	fn append(&mut self, typed: &str, cx: &mut Context<Self>) {
		if self.is_replacing {
			self.text.clear();
			self.is_replacing = false;
			self.marked_length = 0;
		}
		self.text.truncate(self.text.len() - self.marked_length);
		self.marked_length = 0;
		self.text.extend(typed.chars().filter(|character| !character.is_control()));
		cx.notify();
	}

	fn follow_key(
		&mut self,
		event: &KeyDownEvent,
		_: &mut Window,
		cx: &mut Context<Self>,
	) {
		let keystroke = &event.keystroke;
		match keystroke.key.as_str() {
			"enter" => cx.emit(TextFieldEvent::Submit),
			"escape" => cx.emit(TextFieldEvent::Cancel),
			"backspace" | "delete" if self.is_replacing => self.append("", cx),
			"backspace" => {
				self.text.pop();
				cx.notify();
			},
			"v" if keystroke.modifiers.control => {
				let pasted =
					cx.read_from_clipboard().and_then(|contents| contents.text());
				if let Some(pasted) = pasted {
					self.append(&pasted, cx);
				}
			},
			"a" if keystroke.modifiers.control => {
				self.is_replacing = true;
				cx.notify();
			},
			_ => return,
		}
		cx.stop_propagation();
	}

	fn utf16_length(&self) -> usize {
		self.text.encode_utf16().count()
	}
}

impl EntityInputHandler for TextField {
	fn text_for_range(
		&mut self,
		_: Range<usize>,
		_: &mut Option<Range<usize>>,
		_: &mut Window,
		_: &mut Context<Self>,
	) -> Option<String> {
		None
	}

	fn selected_text_range(
		&mut self,
		_: bool,
		_: &mut Window,
		_: &mut Context<Self>,
	) -> Option<UTF16Selection> {
		let end = self.utf16_length();
		Some(UTF16Selection { range: end..end, reversed: false })
	}

	fn marked_text_range(
		&self,
		_: &mut Window,
		_: &mut Context<Self>,
	) -> Option<Range<usize>> {
		(self.marked_length > 0).then(|| {
			let start = self.text[..self.text.len() - self.marked_length]
				.encode_utf16()
				.count();
			start..self.utf16_length()
		})
	}

	fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
		self.marked_length = 0;
	}

	fn replace_text_in_range(
		&mut self,
		_: Option<Range<usize>>,
		text: &str,
		_: &mut Window,
		cx: &mut Context<Self>,
	) {
		self.append(text, cx);
	}

	fn replace_and_mark_text_in_range(
		&mut self,
		_: Option<Range<usize>>,
		new_text: &str,
		_: Option<Range<usize>>,
		_: &mut Window,
		cx: &mut Context<Self>,
	) {
		self.append("", cx);
		let start = self.text.len();
		self.append(new_text, cx);
		self.marked_length = self.text.len() - start;
	}

	fn bounds_for_range(
		&mut self,
		_: Range<usize>,
		element_bounds: Bounds<Pixels>,
		_: &mut Window,
		_: &mut Context<Self>,
	) -> Option<Bounds<Pixels>> {
		Some(element_bounds)
	}

	fn character_index_for_point(
		&mut self,
		_: Point<Pixels>,
		_: &mut Window,
		_: &mut Context<Self>,
	) -> Option<usize> {
		None
	}
}

impl Render for TextField {
	fn render(
		&mut self,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> impl IntoElement {
		let is_focused = self.focus.is_focused(window);
		let text: SharedString = self.text.clone().into();
		let input = {
			let field: Entity<Self> = cx.entity();
			let focus = self.focus.clone();
			canvas(
				|_, _, _| {},
				move |bounds, (), window, cx| {
					let handler = ElementInputHandler::new(bounds, field);
					window.handle_input(&focus, handler, cx);
				},
			)
			.absolute()
			.top_0()
			.left_0()
			.size_full()
		};
		div()
			.id("text-field")
			.role(Role::TextInput)
			.aria_label(self.label)
			.aria_value(self.text.clone())
			.relative()
			.track_focus(&self.focus)
			.on_key_down(cx.listener(Self::follow_key))
			.flex()
			.items_center()
			.w_full()
			.h(theme::CONTROL_HEIGHT)
			.px_2()
			.border_1()
			.border_color(if is_focused {
				theme::accent()
			} else {
				theme::field_border()
			})
			.rounded(theme::RADIUS)
			.bg(theme::field())
			.overflow_hidden()
			.cursor_text()
			.child(input)
			.child(
				div()
					.when(self.is_replacing && is_focused, |text| {
						text.bg(theme::accent_surface())
					})
					.child(text),
			)
			.when(is_focused, |field| field.child(caret()))
	}
}

/// The end of the text that the user types.
pub fn caret() -> Div {
	div().flex_none().w(theme::CARET_WIDTH).h(theme::ICON_SIZE).bg(theme::text())
}
