use gpui::{Context, Window, div, prelude::*};

use super::controls::{
	Panel, Tone, badge, button, card, card_header, muted_text, notice, switch,
};
use super::{MainWindow, icons, theme};

impl MainWindow {
	pub(super) fn render_chain(
		&mut self,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Panel {
		let profile = self.render_profile(window, cx);
		let is_processing = self.controller.is_processing();
		let latency_milliseconds = self
			.controller
			.engine()
			.map(|engine| engine.latency_parts().effects.as_secs_f64() * 1000.0);
		let trailing = div()
			.flex()
			.items_center()
			.gap_3()
			.children(latency_milliseconds.map(|milliseconds| {
				badge(format!("Latency {milliseconds:.2} ms"), Tone::Neutral)
			}))
			.child(switch("processing-switch", "Processing", is_processing).on_click(
				cx.listener(move |main_window, _, _, cx| {
					main_window.controller.set_processing(!is_processing);
					cx.notify();
				}),
			));
		let views = self.effect_views();
		let body = if views.is_empty() {
			div()
				.flex()
				.flex_col()
				.items_center()
				.gap_1()
				.py_4()
				.rounded(theme::RADIUS)
				.border_1()
				.border_dashed()
				.border_color(theme::border_strong())
				.child(div().text_sm().child("No effects"))
				.child(muted_text(
					"Add an effect below. Effects process the mono signal from top to bottom.",
				))
		} else {
			self.render_effects(&views, window, cx)
		};
		let add_effect = div()
			.flex()
			.gap_2()
			.child(
				div()
					.w(theme::PICKER_MIN_WIDTH)
					.child(self.render_add_effect(window, cx)),
			)
			.child(
				button("add-plugin", "Add plugin")
					.on_click(cx.listener(|_, _, _, cx| Self::open_plugin_file(cx))),
			)
			.child(button("paste-effects", "Paste effects").on_click(cx.listener(
				|main_window, _, _, cx| {
					let text = cx
						.read_from_clipboard()
						.and_then(|item| item.text())
						.unwrap_or_default();
					let keys = main_window.controller.paste_effects(&text);
					main_window.effect_panels.expanded.extend(keys);
					cx.notify();
				},
			)));
		card(card_header(&self.icon_font, icons::LIST, "Processing chain", trailing))
			.when(!is_processing, |card| {
				card.child(notice(
					&self.icon_font,
					"Processing is off. The output is the dry signal.",
				))
			})
			.child(profile)
			.child(body)
			.child(add_effect)
	}
}
