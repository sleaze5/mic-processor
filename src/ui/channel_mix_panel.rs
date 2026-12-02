//! The channel mix, the first stage of the chain: the share of each input channel
//! in the mono signal.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{Bounds, Context, Div, Window, div, prelude::*};
use mic_processor::engine::ChannelMix;

use super::controls::{
	SliderSetup, Tone, badge, button, card_header, chain_stage, muted_text, notice,
	segmented, slider,
};
use super::{MainWindow, icons, theme};

const STEREO_PRESETS: [&str; 3] = ["Left", "Right", "Equal"];

impl MainWindow {
	pub(super) fn render_channel_mix(
		&mut self,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Div {
		let Some(mix) = self.controller.channel_mix() else {
			return chain_stage()
				.child(card_header(
					&self.icon_font,
					icons::EQUALIZER,
					"Channel mix",
					div(),
				))
				.child(muted_text("The channels of the input device appear here."));
		};
		let channel_count = mix.channel_count();
		self.channel_track_bounds
			.resize_with(channel_count, || Rc::new(Cell::new(Bounds::default())));
		let effective_percentages = mix.effective_percentages();
		let trailing = match channel_count {
			1 => badge("Mono input", Tone::Neutral).into_any_element(),
			2 => segmented(
				"mix-preset",
				&STEREO_PRESETS,
				stereo_preset_index(&mix),
				|main_window: &mut Self, index, cx| {
					let preset = match index {
						0 => ChannelMix::single_channel(0, 2),
						1 => ChannelMix::single_channel(1, 2),
						_ => ChannelMix::equal(2),
					};
					main_window.controller.set_channel_mix(preset, true);
					cx.notify();
				},
				cx,
			)
			.into_any_element(),
			_ => button("equal-mix", "Equal mix")
				.on_click(cx.listener(move |main_window, _, _, cx| {
					main_window
						.controller
						.set_channel_mix(ChannelMix::equal(channel_count), true);
					cx.notify();
				}))
				.into_any_element(),
		};
		let mut rows = div().flex().flex_wrap().gap_x_6().gap_y_2();
		for (channel, (weight, effective_percentage)) in
			mix.weights().iter().zip(&effective_percentages).enumerate()
		{
			rows = rows.child(self.render_channel_row(
				channel,
				*weight,
				*effective_percentage,
				&mix,
				window,
				cx,
			));
		}
		chain_stage()
			.child(card_header(
				&self.icon_font,
				icons::EQUALIZER,
				"Channel mix",
				trailing,
			))
			.child(rows)
			.when(
				effective_percentages.iter().all(|percentage| *percentage == 0.0),
				|card| {
					card.child(notice(
						&self.icon_font,
						"Every weight is 0, so the mix is silent.",
					))
				},
			)
			.child(muted_text(format!(
				"{channel_count} channels to mono, also while processing is off. Nonzero weights scale to 100%."
			)))
	}

	fn render_channel_row(
		&self,
		channel: usize,
		weight: f32,
		effective_percentage: f32,
		mix: &ChannelMix,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Div {
		let setup = SliderSetup {
			id: ("channel-weight", channel).into(),
			fraction: weight / ChannelMix::MAX_WEIGHT,
			track_bounds: Rc::clone(&self.channel_track_bounds[channel]),
			is_dragging: self.dragged_channel == Some(channel),
		};
		let weights = mix.weights().to_vec();
		let channel_count = mix.channel_count();
		let weight_slider = slider(
			setup,
			move |main_window: &mut Self, _| {
				main_window.dragged_channel = Some(channel);
			},
			move |main_window, fraction, is_final, cx| {
				let mut weights = weights.clone();
				weights[channel] = (fraction * ChannelMix::MAX_WEIGHT).round();
				if let Ok(mix) = ChannelMix::from_weights(weights) {
					main_window.controller.set_channel_mix(mix, is_final);
				}
				if is_final {
					main_window.dragged_channel = None;
				}
				cx.notify();
			},
			window,
			cx,
		);
		div()
			.flex()
			.flex_grow()
			.flex_basis(theme::PICKER_MIN_WIDTH)
			.items_center()
			.gap_3()
			.child(
				div()
					.flex()
					.flex_none()
					.items_center()
					.justify_center()
					.size(theme::SEGMENT_HEIGHT)
					.rounded_sm()
					.bg(theme::inset())
					.border_1()
					.border_color(theme::border())
					.text_xs()
					.font_weight(gpui::FontWeight::SEMIBOLD)
					.text_color(theme::text_muted())
					.child(channel_short_name(channel, channel_count)),
			)
			.child(weight_slider)
			.child(
				div()
					.w(theme::WEIGHT_WIDTH)
					.flex_none()
					.flex()
					.justify_end()
					.text_sm()
					.font_family(theme::MONOSPACE_FONT)
					.child(format!("{weight:.0}")),
			)
			.child(
				div()
					.w(theme::PERCENTAGE_WIDTH)
					.flex_none()
					.flex()
					.justify_end()
					.text_xs()
					.font_family(theme::MONOSPACE_FONT)
					.text_color(theme::text_muted())
					.child(format!("{effective_percentage:.1}%")),
			)
			.when(channel_count > 2, |row| {
				row.child(button(("channel-only", channel), "Only").on_click(
					cx.listener(move |main_window, _, _, cx| {
						let mix = ChannelMix::single_channel(channel, channel_count);
						main_window.controller.set_channel_mix(mix, true);
						cx.notify();
					}),
				))
			})
	}
}

/// The stereo preset that the mix equals, if any.
fn stereo_preset_index(mix: &ChannelMix) -> Option<usize> {
	match mix.effective_percentages().as_slice() {
		[left, _] if (*left - 100.0).abs() < 0.05 => Some(0),
		[_, right] if (*right - 100.0).abs() < 0.05 => Some(1),
		[left, right]
			if (*left - 50.0).abs() < 0.05 && (*right - 50.0).abs() < 0.05 =>
		{
			Some(2)
		},
		_ => None,
	}
}

fn channel_short_name(channel: usize, channel_count: usize) -> String {
	match (channel_count, channel) {
		(2, 0) => "L".to_owned(),
		(2, 1) => "R".to_owned(),
		_ => (channel + 1).to_string(),
	}
}
