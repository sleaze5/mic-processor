use gpui::{Context, Div, div, prelude::*};
use mic_processor::engine::ChannelMix;

use super::controls::{Tone, muted_text, option_button, property_row, section, toned_text};
use super::help::Help;
use super::value_field::{NumberField, ValueId};
use super::{MainWindow, theme};

const MONO: usize = 1;
const STEREO: usize = 2;
const PRESET_TOLERANCE_PERCENT: f32 = 0.05;

#[derive(Clone, Copy, PartialEq)]
enum MixPreset {
	Equal,
	Channel(usize),
}

impl MixPreset {
	fn all(channel_count: usize) -> impl Iterator<Item = Self> {
		std::iter::once(Self::Equal).chain((0..channel_count).map(Self::Channel))
	}

	fn to_mix(self, channel_count: usize) -> ChannelMix {
		match self {
			Self::Equal => ChannelMix::equal(channel_count),
			Self::Channel(channel) => {
				ChannelMix::single_channel(channel, channel_count)
			},
		}
	}

	fn label(self, channel_count: usize) -> String {
		match self {
			Self::Equal => "Equal".to_owned(),
			// The names of many channels do not fit side by side.
			Self::Channel(channel) if channel_count > STEREO => {
				(channel + 1).to_string()
			},
			Self::Channel(channel) => channel_name(channel, channel_count),
		}
	}

	fn description(self, channel_count: usize) -> String {
		match self {
			Self::Equal => "Mixes every channel with the same weight.".to_owned(),
			Self::Channel(channel) => format!(
				"Takes only {} of the input device.",
				match (channel_count, channel) {
					(STEREO, 0) => "the left channel".to_owned(),
					(STEREO, _) => "the right channel".to_owned(),
					_ => format!("channel {}", channel + 1),
				}
			),
		}
	}
}

impl MainWindow {
	/// How the channels of the input device become the mono signal.
	pub(super) fn render_channel_mix(&mut self, cx: &mut Context<Self>) -> Div {
		const TITLE: &str = "Channel mix";
		let Some(mix) = self.controller.channel_mix() else {
			return section(TITLE, div()).child(muted_text(
				"The channels of the input device appear here while it runs.",
			));
		};
		let channel_count = mix.channel_count();
		if channel_count == MONO {
			return section(TITLE, muted_text("Mono input")).child(muted_text(
				"The input device has one channel, so there is nothing to mix.",
			));
		}
		let percentages = mix.effective_percentages();
		let is_silent = percentages.iter().all(|percentage| *percentage == 0.0);
		let presets = MixPreset::all(channel_count).map(|preset| {
			let label = preset.label(channel_count);
			let title = format!("Channel mix: {label}");
			let is_selected =
				is_same_sound(&percentages, &preset.to_mix(channel_count));
			option_button(format!("mix-{label}"), label, is_selected)
				.help(Help::new(title, preset.description(channel_count)))
				.on_click(cx.listener(move |main_window, _, _, cx| {
					main_window
						.controller
						.set_channel_mix(preset.to_mix(channel_count), true);
					cx.notify();
				}))
		});
		let presets = div().flex().flex_wrap().gap_1().children(presets);
		let mut rows = Vec::new();
		for (channel, percentage) in percentages.iter().enumerate() {
			rows.push(self.render_channel_weight(
				channel,
				channel_count,
				*percentage,
				cx,
			));
		}
		section(TITLE, div()).child(presets).children(rows).when(is_silent, |section| {
			section.child(toned_text(
				"Every weight is 0, so the mix is silent.",
				Tone::Warning,
			))
		})
	}

	fn render_channel_weight(
		&mut self,
		channel: usize,
		channel_count: usize,
		percentage: f32,
		cx: &mut Context<Self>,
	) -> Div {
		let id = ValueId::ChannelWeight(channel);
		let name = format!("{} weight", channel_name(channel, channel_count));
		let help = self.help_of_value(id, name.clone());
		let mut field = NumberField::new(id, name.clone(), help);
		field.detail = Some(format!("{percentage:.1}%").into());
		property_row(name, theme::LABEL_WIDTH, self.render_number(field, cx))
	}
}

fn is_same_sound(percentages: &[f32], mix: &ChannelMix) -> bool {
	percentages.iter().zip(mix.effective_percentages()).all(
		|(percentage, other_percentage)| {
			(percentage - other_percentage).abs() < PRESET_TOLERANCE_PERCENT
		},
	)
}

fn channel_name(channel: usize, channel_count: usize) -> String {
	match (channel_count, channel) {
		(STEREO, 0) => "Left".to_owned(),
		(STEREO, 1) => "Right".to_owned(),
		_ => format!("Channel {}", channel + 1),
	}
}
