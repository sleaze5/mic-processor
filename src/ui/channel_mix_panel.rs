//! The channel mix, the first stage of the chain: the share of each input channel
//! in the mono signal. A preset takes one row, and Custom shows every channel.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{AnyElement, Bounds, Context, Div, Window, div, prelude::*};
use mic_processor::engine::ChannelMix;

use super::controls::{
	Panel, SelectOption, SelectSetup, SliderSetup, Tone, badge, card_header,
	chain_stage, muted_text, notice, segmented, select, slider,
};
use super::{MainWindow, SelectId, icons, theme};

const STEREO_PRESETS: [&str; 4] = ["Equal", "Left", "Right", "Custom"];

impl MainWindow {
	pub(super) fn render_channel_mix(
		&mut self,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Panel {
		let Some(mix) = self.controller.channel_mix() else {
			return chain_stage(card_header(
				&self.icon_font,
				icons::EQUALIZER,
				"Channel mix",
				muted_text("The channels of the input device appear here."),
			));
		};
		let channel_count = mix.channel_count();
		self.channel_track_bounds
			.resize_with(channel_count, || Rc::new(Cell::new(Bounds::default())));
		let custom_index = channel_count + 1;
		let selected =
			preset_index(&mix).filter(|_| !self.is_custom_mix).unwrap_or(custom_index);
		let trailing = match channel_count {
			1 => badge("Mono input", Tone::Neutral).into_any_element(),
			2 => segmented(
				"mix-preset",
				&STEREO_PRESETS,
				Some(selected),
				|main_window: &mut Self, index, cx| {
					main_window.select_mix_preset(index, 2);
					cx.notify();
				},
				cx,
			)
			.into_any_element(),
			_ => self.render_mix_select(selected, channel_count, window, cx),
		};
		let stage = chain_stage(card_header(
			&self.icon_font,
			icons::EQUALIZER,
			"Channel mix",
			trailing,
		));
		if selected != custom_index || channel_count == 1 {
			return stage;
		}
		let effective_percentages = mix.effective_percentages();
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
		stage
			.child(rows)
			.when(
				effective_percentages.iter().all(|percentage| *percentage == 0.0),
				|stage| {
					stage.child(notice(
						&self.icon_font,
						"Every weight is 0, so the mix is silent.",
					))
				},
			)
			.child(muted_text("Nonzero weights scale to 100%."))
	}

	/// The presets of a device with more than 2 channels.
	fn render_mix_select(
		&self,
		selected_index: usize,
		channel_count: usize,
		window: &Window,
		cx: &mut Context<Self>,
	) -> AnyElement {
		let option = |label: String| SelectOption {
			label: label.into(),
			..SelectOption::default()
		};
		let options: Vec<SelectOption> = std::iter::once(option("Equal".to_owned()))
			.chain(
				(1..=channel_count).map(|number| option(format!("Channel {number}"))),
			)
			.chain(std::iter::once(option("Custom".to_owned())))
			.collect();
		let setup = SelectSetup {
			id: "mix-select".into(),
			selected_label: options[selected_index].label.clone(),
			selected_detail: None,
			selected_index: Some(selected_index),
			options,
			empty_text: "No channels.",
			open_menu: self.open_menu_of(SelectId::ChannelMix),
			should_open_upward: false,
			icon_font: self.icon_font.clone(),
		};
		div()
			.w(theme::PICKER_MIN_WIDTH)
			.child(select(
				setup,
				move |main_window: &mut Self, event, window, cx| {
					if let Some(index) = main_window.follow_select_event(
						SelectId::ChannelMix,
						event,
						window,
						cx,
					) {
						main_window.select_mix_preset(index, channel_count);
					}
				},
				window,
				cx,
			))
			.into_any_element()
	}

	/// Index 0 is an equal mix, then each channel alone, and then a custom mix, which
	/// starts from the current weights.
	fn select_mix_preset(&mut self, index: usize, channel_count: usize) {
		self.is_custom_mix = index > channel_count;
		if self.is_custom_mix {
			return;
		}
		let mix = match index.checked_sub(1) {
			Some(channel) => ChannelMix::single_channel(channel, channel_count),
			None => ChannelMix::equal(channel_count),
		};
		self.controller.set_channel_mix(mix, true);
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
					.rounded(theme::RADIUS)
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
	}
}

/// The preset that the mix equals, if any: 0 for an equal mix, and otherwise the
/// number of the only channel.
fn preset_index(mix: &ChannelMix) -> Option<usize> {
	let percentages = mix.effective_percentages();
	let equal_percentage = 100.0 / percentages.len() as f32;
	let is_close =
		|percentage: f32, expected: f32| (percentage - expected).abs() < 0.05;
	if percentages.iter().all(|percentage| is_close(*percentage, equal_percentage)) {
		return Some(0);
	}
	percentages
		.iter()
		.position(|percentage| is_close(*percentage, 100.0))
		.map(|channel| channel + 1)
}

fn channel_short_name(channel: usize, channel_count: usize) -> String {
	match (channel_count, channel) {
		(2, 0) => "L".to_owned(),
		(2, 1) => "R".to_owned(),
		_ => (channel + 1).to_string(),
	}
}
