//! The chain card: the channel mix, the effects, and the processing switch.

use gpui::{Context, Div, Window, div, prelude::*};
use mic_processor::engine::PROCESSING_SAMPLE_RATE;

use super::controls::{Tone, badge, card, card_header, muted_text, notice, switch};
use super::{MainWindow, icons, theme};

impl MainWindow {
	pub(super) fn render_chain(
		&mut self,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Div {
		let channel_mix = self.render_channel_mix(window, cx);
		let is_processing = self.controller.is_processing();
		let chain = self.controller.engine().map(|engine| engine.controls().chain());
		let latency_milliseconds = chain.map(|chain| {
			chain.latency_samples() as f64 * 1000.0 / f64::from(PROCESSING_SAMPLE_RATE)
		});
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
				.rounded_md()
				.border_1()
				.border_dashed()
				.border_color(theme::border_strong())
				.child(div().text_sm().child("No effects"))
				.child(muted_text(
					"Effects process the mono signal from top to bottom.",
				))
		} else {
			let mut cards = div().flex().flex_col().gap_2();
			for view in &views {
				cards = cards.child(self.render_effect(view, window, cx));
			}
			cards
		};
		let add_effect = div().flex().child(
			div().w(theme::PICKER_MIN_WIDTH).child(self.render_add_effect(window, cx)),
		);
		card()
			.child(card_header(
				&self.icon_font,
				icons::LIST,
				"Processing chain",
				trailing,
			))
			.when(!is_processing, |card| {
				card.child(notice(
					&self.icon_font,
					"Processing is off. The output is the dry signal.",
				))
			})
			.child(channel_mix)
			.child(body)
			.child(add_effect)
	}
}
