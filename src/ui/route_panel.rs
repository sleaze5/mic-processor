use gpui::{AnyElement, Context, Div, SharedString, Window, div, prelude::*};
use mic_processor::engine::{Engine, PROCESSING_SAMPLE_RATE};

use super::controls::{
	Panel, Tone, badge, button, card, card_header, flow_node, muted_text, text_tooltip,
};
use super::{MainWindow, formats, icons, theme};

impl MainWindow {
	pub(super) fn render_route(
		&mut self,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Panel {
		let trailing = div()
			.flex()
			.flex_wrap()
			.justify_end()
			.items_center()
			.gap_2()
			.when(self.has_fallen_back_to_shared(), |row| {
				row.child(badge("Fell back to Shared", Tone::Warning))
			})
			.child(self.render_mute_shortcut(cx))
			.child(button("open-sound-settings", "Open Sound settings").on_click(
				cx.listener(|main_window, _, _, cx| {
					main_window.controller.open_sound_settings();
					cx.notify();
				}),
			))
			.child(self.render_mute(cx));
		let is_row = window.viewport_size().width
			>= theme::FLOW_ROW_MIN_WIDTH.to_pixels(window.rem_size());
		let input = self.render_input_node(window, cx);
		let process = self.render_process_node(window, cx);
		let cable = self.render_cable_node(window, cx);
		let is_flowing =
			self.controller.engine().is_some() && !self.controller.is_output_muted();
		let flow = if is_row {
			// The nodes stretch to one height, like units in a rack.
			div()
				.flex()
				.child(div().flex().flex_col().flex_1().min_w_0().child(input))
				.child(connector(Direction::Across, is_flowing))
				.child(
					div()
						.flex()
						.flex_col()
						.flex_none()
						.w(theme::PROCESS_NODE_WIDTH)
						.child(process),
				)
				.child(connector(Direction::Across, is_flowing))
				.child(div().flex().flex_col().flex_1().min_w_0().child(cable))
		} else {
			div()
				.flex()
				.flex_col()
				.child(input)
				.child(connector(Direction::Down, is_flowing))
				.child(process)
				.child(connector(Direction::Down, is_flowing))
				.child(cable)
		};
		card(card_header(&self.icon_font, icons::MICROPHONE, "Route", trailing))
			.child(flow)
	}

	fn render_mute(&self, cx: &mut Context<Self>) -> impl IntoElement {
		let is_muted = self.controller.is_output_muted();
		let (label, tooltip) = if is_muted {
			(
				"Unmute",
				"Sends the processed signal again, and gives the input device, the output device, and the virtual microphone in Windows their volume back and unmutes them",
			)
		} else {
			(
				"Mute",
				"Sends silence to the output device, and mutes the input device, the output device, and the virtual microphone in Windows at zero volume. They stay muted when another app unmutes them",
			)
		};
		div()
			.flex()
			.items_center()
			.gap_2()
			.when(is_muted, |row| row.child(badge("Muted", Tone::Danger)))
			.child(div().id("output-mute").tooltip(text_tooltip(tooltip)).child(
				button("output-mute-button", label).on_click(cx.listener(
					move |main_window, _, _, cx| {
						main_window.controller.set_output_muted(!is_muted);
						cx.notify();
					},
				)),
			))
	}

	fn render_process_node(&self, window: &Window, cx: &mut Context<Self>) -> Panel {
		let rate = format!("{} kHz · mono", PROCESSING_SAMPLE_RATE / 1000);
		flow_node(node_header("Process", node_facts(rate)))
			.child(self.render_block_size(window, cx))
			.child(match self.controller.engine() {
				Some(engine) => self.render_latency_parts(engine),
				None => muted_text("The route is not running.").into_any_element(),
			})
	}

	fn render_latency_parts(&self, engine: &Engine) -> AnyElement {
		let latency = engine.latency_parts(self.controller.settings().block_size);
		let row = |label: &'static str, value: String| {
			div()
				.flex()
				.justify_between()
				.gap_2()
				.child(div().text_color(theme::text_muted()).child(label))
				.child(value)
		};
		div()
			.id("latency-parts")
			.flex()
			.flex_col()
			.gap_0p5()
			.pt_3()
			.border_t_1()
			.border_color(theme::border())
			.text_xs()
			.font_family(theme::MONOSPACE_FONT)
			.tooltip(text_tooltip(
				"The delay from the input device to the output device. The cable and the recording app add their own buffers",
			))
			.child(row("Block", formats::milliseconds(latency.block)))
			.child(row("Effects", formats::milliseconds(latency.effects)))
			.child(row("Queue", formats::milliseconds(latency.queue)))
			.child(row("Resampling", formats::milliseconds(latency.resampling)))
			.child(row("Devices", formats::milliseconds(latency.device_periods)))
			.child(
				row("Latency", formats::milliseconds(latency.total()))
					.pt_1()
					.mt_0p5()
					.border_t_1()
					.border_color(theme::border())
					.font_weight(gpui::FontWeight::SEMIBOLD),
			)
			.child(row(
				"Drift",
				format!("{:+.1} ppm", engine.meters().output().drift_correction_ppm()),
			))
			.into_any_element()
	}
}

/// The title of a node and the facts of its signal, such as its format.
pub(super) fn node_header(title: &'static str, facts: impl IntoElement) -> Div {
	div()
		.flex()
		.items_center()
		.justify_between()
		.gap_2()
		.min_h(theme::GROUP_HEADER_HEIGHT)
		.child(
			div()
				.flex_none()
				.text_xs()
				.font_weight(gpui::FontWeight::SEMIBOLD)
				.text_color(theme::text_muted())
				.child(title.to_uppercase()),
		)
		.child(facts)
}

pub(super) fn node_facts(text: impl Into<SharedString>) -> Div {
	div()
		.min_w_0()
		.truncate()
		.text_xs()
		.font_family(theme::MONOSPACE_FONT)
		.text_color(theme::text_faint())
		.child(text.into())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Direction {
	Across,
	Down,
}

fn connector(direction: Direction, is_flowing: bool) -> AnyElement {
	let arrow = div()
		.flex()
		.items_center()
		.justify_center()
		.min_w(theme::FLOW_CONNECTOR_SIZE)
		.min_h(theme::FLOW_CONNECTOR_SIZE)
		.font_family(theme::MONOSPACE_FONT)
		.text_sm()
		.text_color(if is_flowing { theme::accent() } else { theme::text_faint() });
	match direction {
		// The column stretches with the nodes, and the arrow lines up with their titles.
		Direction::Across => div()
			.flex()
			.flex_col()
			.flex_none()
			.child(arrow.h(theme::GROUP_HEADER_HEIGHT).mt_px().child("→")),
		Direction::Down => div().flex().justify_center().child(arrow.child("↓")),
	}
	.into_any_element()
}
