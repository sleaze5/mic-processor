use gpui::{
	Context, Div, Rems, Rgba, Role, Stateful, Window, WindowControlArea, div,
	prelude::*,
};
use mic_processor::metadata;

use super::assets::Icon;
use super::controls::{colored_switch, icon, small_text, switch};
use super::help::{Explained, Help};
use super::mute_shortcut::SHORTCUT_HELP;
use super::{MainWindow, theme};

impl MainWindow {
	/// The two controls of the whole app. The free space moves the window.
	pub(super) fn render_title_bar(
		&self,
		window: &Window,
		cx: &Context<Self>,
	) -> Stateful<Div> {
		let is_processing = self.controller.is_processing();
		let processing = switch("processing", "Processing", is_processing)
			.help(Help::new(
				"Processing",
				"Turns every effect on or off. While it is off, the output is the dry signal, so that you can compare the two.",
			))
			.on_click(cx.listener(move |main_window, _, _, cx| {
				main_window.controller.set_processing(!is_processing);
				cx.notify();
			}));
		let is_muted = self.controller.is_output_muted();
		let mute = colored_switch("mute", "Mute", is_muted, theme::danger())
			.help(Help::new(
				"Mute",
				"Sends silence to the output device, and mutes the devices of the route in Windows at 0% volume. They stay muted when another app unmutes them. Turning it off gives them their volume back.",
			))
			.on_click(cx.listener(move |main_window, _, _, cx| {
				main_window.controller.set_output_muted(!is_muted);
				cx.notify();
			}));
		let shortcut = self.controller.settings().mute_shortcut.as_ref();
		let shortcut = shortcut.map(|shortcut| {
			let help = Help::new("Mute shortcut", SHORTCUT_HELP);
			Explained::new("title-mute-shortcut", help, |chip| {
				chip.px_1p5()
					.py_0p5()
					.border_1()
					.border_color(theme::field_border())
					.rounded(theme::RADIUS)
					.child(
						small_text(shortcut.to_string())
							.text_color(theme::text_muted()),
					)
			})
		});
		// Without occlusion, a press on a control would drag the window.
		let controls = || div().flex().flex_none().items_center().occlude();
		div()
			.id("title-bar")
			.window_control_area(WindowControlArea::Drag)
			.flex()
			.flex_none()
			.items_center()
			.w_full()
			.h(theme::TITLE_BAR_HEIGHT)
			.border_b_1()
			.border_color(theme::separator())
			.child(
				div()
					.flex_1()
					.min_w_0()
					.truncate()
					.pl(theme::PANE_PADDING)
					.font_weight(theme::WEIGHT_STRONG)
					.child(metadata::DISPLAY_NAME),
			)
			.child(
				controls()
					.pr_3()
					.gap_4()
					.child(labeled_switch("Processing", is_processing, processing))
					.child(labeled_switch("Mute", is_muted, mute).children(shortcut)),
			)
			.child(controls().h_full().children(caption_buttons(window)))
	}
}

fn labeled_switch(label: &'static str, is_on: bool, control: impl IntoElement) -> Div {
	let color = if is_on { theme::text() } else { theme::text_muted() };
	div()
		.flex()
		.items_center()
		.gap_2()
		.child(div().text_color(color).child(label))
		.child(control)
}

fn caption_buttons(window: &Window) -> [Stateful<Div>; 3] {
	let (maximize_icon, maximize_label) = if window.is_maximized() {
		(Icon::Restore, "Restore")
	} else {
		(Icon::Maximize, "Maximize")
	};
	// The square fills its icon, so it looks larger than the other icons.
	let (normal, small) = (theme::ICON_SIZE, theme::SMALL_ICON_SIZE);
	let hover = theme::row_pressed();
	[
		caption_button(
			"Minimize",
			Icon::Minimize,
			normal,
			WindowControlArea::Min,
			hover,
		),
		caption_button(
			maximize_label,
			maximize_icon,
			small,
			WindowControlArea::Max,
			hover,
		),
		caption_button(
			"Close",
			Icon::Close,
			normal,
			WindowControlArea::Close,
			theme::close_hover(),
		),
	]
}

/// Windows handles the click and shows snap layouts through the control area.
fn caption_button(
	label: &'static str,
	icon_name: Icon,
	icon_size: Rems,
	area: WindowControlArea,
	hover_background: Rgba,
) -> Stateful<Div> {
	div()
		.id(label)
		.role(Role::Button)
		.aria_label(label)
		.flex()
		.flex_none()
		.items_center()
		.justify_center()
		.w(theme::CAPTION_BUTTON_WIDTH)
		.h_full()
		.window_control_area(area)
		.hover(move |button| button.bg(hover_background))
		.child(icon(icon_name, icon_size, theme::text_muted()))
}
