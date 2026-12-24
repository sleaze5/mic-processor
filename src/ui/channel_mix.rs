use gpui::{AnyElement, Context, Div, div, prelude::*};
use mic_processor::engine::ChannelMix;

use super::assets::Icon;
use super::controls::{muted_text, option_button, pane_row, row_icon, section, warning_row};
use super::help::Help;
use super::value_field::{NumberField, ValueId};
use super::MainWindow;

const MONO: usize = 1;
const STEREO: usize = 2;
/// The weights that share a line.
const WEIGHTS_PER_ROW: usize = 2;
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
		let presets =
			div().flex().flex_1().min_w_0().flex_wrap().gap_1().children(presets);
		let mut weights = div().flex().flex_1().min_w_0().flex_col().gap_1();
		for (row, row_percentages) in percentages.chunks(WEIGHTS_PER_ROW).enumerate() {
			let mut fields = div().flex().gap_1();
			for (column, percentage) in row_percentages.iter().enumerate() {
				let channel = row * WEIGHTS_PER_ROW + column;
				fields = fields.child(self.render_channel_weight(
					channel,
					channel_count,
					*percentage,
					cx,
				));
			}
			weights = weights.child(fields);
		}
		section(TITLE, div())
			.child(pane_row(row_icon("Channels", Icon::ChannelMix), presets))
			.child(pane_row(row_icon("Weights", Icon::Weights), weights))
			.when(is_silent, |section| {
				section.child(warning_row("Every weight is 0, so the mix is silent."))
			})
	}

	fn render_channel_weight(
		&mut self,
		channel: usize,
		channel_count: usize,
		percentage: f32,
		cx: &mut Context<Self>,
	) -> AnyElement {
		let id = ValueId::ChannelWeight(channel);
		let name = format!("{} weight", channel_name(channel, channel_count));
		let help =
			self.help_of_value(id, format!("{name} · {percentage:.1}% of the mix"));
		let mut field = NumberField::new(id, name, help);
		field.prefix = Some(channel_mark(channel, channel_count).into());
		self.render_number(field, cx)
	}
}

fn is_same_sound(percentages: &[f32], mix: &ChannelMix) -> bool {
	percentages.iter().zip(mix.effective_percentages()).all(
		|(percentage, other_percentage)| {
			(percentage - other_percentage).abs() < PRESET_TOLERANCE_PERCENT
		},
	)
}

/// The name of a channel inside its field.
fn channel_mark(channel: usize, channel_count: usize) -> String {
	match (channel_count, channel) {
		(STEREO, 0) => "L".to_owned(),
		(STEREO, 1) => "R".to_owned(),
		_ => (channel + 1).to_string(),
	}
}

fn channel_name(channel: usize, channel_count: usize) -> String {
	match (channel_count, channel) {
		(STEREO, 0) => "Left".to_owned(),
		(STEREO, 1) => "Right".to_owned(),
		_ => format!("Channel {}", channel + 1),
	}
}
