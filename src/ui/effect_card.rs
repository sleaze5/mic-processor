use gpui::{AnyElement, Context, Div, ElementId, SharedString, Window, div, prelude::*};
use mic_processor::dsp::deep_filter_net_suppression::{
	self, HIGHEST_SIGNAL_TO_NOISE_DB, LOWEST_SIGNAL_TO_NOISE_DB,
};
use mic_processor::dsp::{
	EffectCategory, EffectKind, EffectLevels, EffectState, ModelState, ParameterKind,
	noise_suppression,
};
use mic_processor::engine::SignalLevel;

use super::controls::{
	Panel, SelectOption, SelectSetup, Tone, badge, chain_stage, icon, icon_button,
	muted_text, select, switch, toned_text,
};
use super::effect_drag::drag_strip;
use super::equalizer_editor::used_bands;
use super::keyboard::Control;
use super::meter::{
	DisplayedLevel, level_bar, level_gain_bar, level_scale, reduction_bar,
	threshold_bar,
};
use super::plugin_card::PluginView;
use super::transfer_curve::transfer_curve;
use super::{MainWindow, SelectId, icons, theme};
use crate::chain_editor::{EffectKey, EffectSource};

const SUMMARY_VALUE_COUNT: usize = 3;

const REDUCTION_FALL_DECIBELS_PER_SECOND: f32 = 30.0;

const VOICE_FALL_PER_SECOND: f32 = 2.0;

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct DisplayedEffect {
	pub input: DisplayedLevel,
	pub output: DisplayedLevel,
	pub gain_reduction_decibels: f32,
	pub voice_probability: f32,
	// The leveler values are slow, so they need no motion.
	pub loudness: Option<f32>,
	pub level_gain_decibels: f32,
	pub signal_to_noise_decibels: Option<f32>,
	pub late_frame_count: u32,
	pub model_state: ModelState,
}

impl DisplayedEffect {
	pub fn follow(self, measured: EffectLevels, seconds: f32) -> Self {
		let level = |peak| SignalLevel { peak, rms: 0.0 };
		Self {
			input: self.input.follow(level(measured.input_peak), seconds),
			output: self.output.follow(level(measured.output_peak), seconds),
			gain_reduction_decibels: measured.gain_reduction_decibels.max(
				self.gain_reduction_decibels
					- REDUCTION_FALL_DECIBELS_PER_SECOND * seconds,
			),
			voice_probability: measured
				.voice_probability
				.max(self.voice_probability - VOICE_FALL_PER_SECOND * seconds),
			loudness: measured.loudness.or(self.loudness),
			level_gain_decibels: measured
				.level_gain_decibels
				.unwrap_or(self.level_gain_decibels),
			signal_to_noise_decibels: measured
				.signal_to_noise_decibels
				.or(self.signal_to_noise_decibels),
			late_frame_count: measured.late_frame_count,
			model_state: measured.model_state,
		}
	}
}

#[derive(Clone)]
pub(super) enum EffectView {
	BuiltIn(BuiltInView),
	Plugin(PluginView),
}

impl EffectView {
	pub fn key(&self) -> EffectKey {
		match self {
			Self::BuiltIn(view) => view.key,
			Self::Plugin(view) => view.key,
		}
	}

	pub fn index(&self) -> usize {
		match self {
			Self::BuiltIn(view) => view.index,
			Self::Plugin(view) => view.index,
		}
	}

	pub fn is_last(&self) -> bool {
		match self {
			Self::BuiltIn(view) => view.is_last,
			Self::Plugin(view) => view.is_last,
		}
	}

	fn is_bypassed(&self) -> bool {
		match self {
			Self::BuiltIn(view) => view.is_bypassed,
			Self::Plugin(view) => view.is_bypassed,
		}
	}

	pub fn name(&self) -> SharedString {
		match self {
			Self::BuiltIn(view) => view.state.kind().name().into(),
			Self::Plugin(view) => view.name.clone(),
		}
	}
}

#[derive(Clone)]
pub(super) struct BuiltInView {
	pub key: EffectKey,
	pub state: EffectState,
	pub is_bypassed: bool,
	pub index: usize,
	pub is_last: bool,
}

impl EffectKey {
	pub(super) fn element_name(self, part: &str) -> SharedString {
		format!("effect-{self}-{part}").into()
	}

	pub(super) fn element_id(self, part: &str) -> ElementId {
		self.element_name(part).into()
	}
}

impl MainWindow {
	pub(super) fn effect_views(&self) -> Vec<EffectView> {
		let effects = self.controller.effects();
		effects
			.iter()
			.enumerate()
			.map(|(index, effect)| {
				let is_last = index + 1 == effects.len();
				match &effect.source {
					EffectSource::BuiltIn(state) => EffectView::BuiltIn(BuiltInView {
						key: effect.key,
						state: state.clone(),
						is_bypassed: effect.is_bypassed,
						index,
						is_last,
					}),
					EffectSource::Plugin(plugin) => {
						EffectView::Plugin(PluginView::new(
							effect,
							plugin,
							index,
							is_last,
							self.effect_panels.expanded.contains(&effect.key),
						))
					},
				}
			})
			.collect()
	}

	pub(super) fn render_effect(
		&mut self,
		view: &EffectView,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Panel {
		let is_expanded = self.effect_panels.expanded.contains(&view.key());
		let card = chain_stage(self.render_effect_header(view, is_expanded, cx));
		if !is_expanded {
			return card;
		}
		match view {
			EffectView::BuiltIn(view) => {
				self.render_built_in_effect(card, view, window, cx)
			},
			EffectView::Plugin(view) => {
				card.child(self.render_plugin(view, window, cx))
			},
		}
	}

	fn render_built_in_effect(
		&mut self,
		card: Panel,
		view: &BuiltInView,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Panel {
		let card = card.child(self.render_effect_introduction(view, window, cx));
		if view.state.kind() == EffectKind::ParametricEq {
			return card.child(self.render_equalizer(view, window, cx));
		}
		card.when(has_meters(view.state.kind()), |card| {
			let levels =
				self.displayed_effects.get(&view.key).copied().unwrap_or_default();
			let has_curve = view.state.transfer_decibels(0.0).is_some();
			card.child(
				div()
					.flex()
					.items_center()
					.gap_4()
					.when(has_curve, |row| {
						row.child(transfer_curve(view.state.clone(), levels.input.peak))
					})
					.child(render_effect_meters(levels, &view.state).flex_1()),
			)
		})
		.child(self.render_parameters(view, window, cx))
	}

	fn render_effect_header(
		&self,
		view: &EffectView,
		is_expanded: bool,
		cx: &Context<Self>,
	) -> Div {
		let (key, index, is_bypassed) = (view.key(), view.index(), view.is_bypassed());
		let (summary, format_badge, reset) = match view {
			EffectView::BuiltIn(view) => {
				(summary(&view.state).into(), None, self.render_effect_reset(view, cx))
			},
			EffectView::Plugin(view) => (
				view.file_name.clone(),
				view.format.map(|format| badge(format.name(), Tone::Neutral)),
				div().size(theme::CONTROL_HEIGHT).flex_none(),
			),
		};
		let chevron =
			if is_expanded { icons::CHEVRON_DOWN } else { icons::CHEVRON_RIGHT };
		let name_color = if is_bypassed { theme::text_muted() } else { theme::text() };
		let title = Control::new(key.element_id("expand"), |title| {
			title
				.flex()
				.flex_1()
				.min_w_0()
				.items_center()
				.gap_2()
				.h(theme::CONTROL_HEIGHT)
				.cursor_pointer()
				.child(icon(&self.icon_font, chevron, theme::text_muted()))
				.child(
					div()
						.flex_none()
						.text_sm()
						.font_weight(gpui::FontWeight::SEMIBOLD)
						.text_color(name_color)
						.child(view.name()),
				)
				.children(format_badge)
				.child(muted_text(summary).min_w_0().truncate())
		})
		.on_click(cx.listener(move |main_window, _, _, cx| {
			if !main_window.effect_panels.expanded.remove(&key) {
				main_window.effect_panels.expanded.insert(key);
			}
			cx.notify();
		}));
		div()
			.flex()
			.items_center()
			.gap_2()
			.min_h(theme::PANEL_HEADER_HEIGHT)
			.child(drag_strip(key, view.name()))
			.child(title)
			.child(switch(key.element_id("bypass"), "", !is_bypassed).on_click(
				cx.listener(move |main_window, _, _, cx| {
					main_window.controller.set_effect_bypassed(key, !is_bypassed);
					cx.notify();
				}),
			))
			.child(reset)
			.child(button_slot((index > 0).then(|| {
				icon_button(
					key.element_id("move-up"),
					&self.icon_font,
					icons::MOVE_UP,
					"Move up",
				)
				.on_click(cx.listener(move |main_window, _, _, cx| {
					main_window.controller.move_effect(key, index - 1);
					cx.notify();
				}))
			})))
			.child(button_slot((!view.is_last()).then(|| {
				icon_button(
					key.element_id("move-down"),
					&self.icon_font,
					icons::MOVE_DOWN,
					"Move down",
				)
				.on_click(cx.listener(move |main_window, _, _, cx| {
					main_window.controller.move_effect(key, index + 1);
					cx.notify();
				}))
			})))
			.child(
				icon_button(
					key.element_id("remove"),
					&self.icon_font,
					icons::REMOVE,
					"Remove effect",
				)
				.on_click(cx.listener(move |main_window, _, _, cx| {
					main_window.controller.remove_effect(key);
					main_window.effect_panels.forget(key);
					cx.notify();
				})),
			)
	}

	fn render_effect_reset(&self, view: &BuiltInView, cx: &Context<Self>) -> Div {
		let key = view.key;
		// The space stays so that the other buttons never move.
		div().size(theme::CONTROL_HEIGHT).flex_none().when(
			!view.state.values().has_only_defaults(),
			|space| {
				space.child(
					icon_button(
						key.element_id("reset"),
						&self.icon_font,
						icons::RESET,
						"Reset effect",
					)
					.on_click(cx.listener(
						move |main_window, _, _, cx| {
							main_window.controller.reset_effect(key);
							main_window.effect_panels.selected_bands.remove(&key);
							cx.notify();
						},
					)),
				)
			},
		)
	}

	fn render_effect_introduction(
		&self,
		view: &BuiltInView,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Div {
		let kind = view.state.kind();
		div()
			.flex()
			.items_center()
			.gap_2()
			.child(muted_text(kind.description()).flex_1().min_w_0())
			.when(!kind.presets().is_empty(), |row| {
				row.child(muted_text("Preset").flex_none()).child(
					div()
						.w(theme::PRESET_WIDTH)
						.flex_none()
						.child(self.render_preset_select(view, window, cx)),
				)
			})
	}

	fn render_preset_select(
		&self,
		view: &BuiltInView,
		window: &Window,
		cx: &mut Context<Self>,
	) -> AnyElement {
		let key = view.key;
		let presets = view.state.kind().presets();
		let applied = view.state.applied_preset();
		let select_id = SelectId::Preset(key);
		let setup = SelectSetup {
			id: key.element_name("preset"),
			selected_label: applied.map_or("Custom", |preset| preset.name).into(),
			selected_detail: None,
			selected_index: applied.and_then(|applied| {
				presets.iter().position(|preset| preset == applied)
			}),
			options: presets
				.iter()
				.map(|preset| SelectOption {
					label: preset.name.into(),
					description: preset.description.into(),
					..SelectOption::default()
				})
				.collect(),
			empty_text: "No presets.",
			open_menu: self.open_menu_of(select_id),
			should_open_upward: false,
			icon_font: self.icon_font.clone(),
		};
		select(
			setup,
			move |main_window: &mut Self, event, window, cx| {
				if let Some(index) =
					main_window.follow_select_event(select_id, event, window, cx)
				{
					main_window.controller.apply_preset(key, index);
					main_window.effect_panels.selected_bands.remove(&key);
				}
			},
			window,
			cx,
		)
	}

	pub(super) fn render_add_effect(
		&self,
		window: &Window,
		cx: &mut Context<Self>,
	) -> AnyElement {
		let setup = SelectSetup {
			id: "add-effect".into(),
			selected_label: "Add effect".into(),
			selected_detail: None,
			selected_index: None,
			options: effects_by_category()
				.map(|(category, kind)| SelectOption {
					group: category.name().into(),
					label: kind.name().into(),
					description: kind.description().into(),
					..SelectOption::default()
				})
				.collect(),
			empty_text: "No effects.",
			open_menu: self.open_menu_of(SelectId::AddEffect),
			should_open_upward: false,
			icon_font: self.icon_font.clone(),
		};
		select(
			setup,
			|main_window: &mut Self, event, window, cx| {
				if let Some(index) = main_window.follow_select_event(
					SelectId::AddEffect,
					event,
					window,
					cx,
				) && let Some((_, kind)) = effects_by_category().nth(index)
					&& let Some(key) = main_window.controller.add_effect(kind)
				{
					main_window.effect_panels.expanded.insert(key);
				}
			},
			window,
			cx,
		)
	}
}

fn effects_by_category() -> impl Iterator<Item = (EffectCategory, EffectKind)> {
	EffectCategory::ALL
		.into_iter()
		.flat_map(|category| category.effects().map(move |kind| (category, kind)))
}

fn render_effect_meters(levels: DisplayedEffect, state: &EffectState) -> Div {
	let kind = state.kind();
	let row = |label: &'static str, bar: Div| {
		div()
			.flex()
			.items_center()
			.gap_2()
			.child(muted_text(label).w(theme::METER_NAME_WIDTH).flex_none())
			.child(bar.flex_1())
	};
	div()
		.flex()
		.flex_col()
		.gap(theme::METER_GAP)
		.child(row("In", level_bar(levels.input)))
		.child(row("Out", level_bar(levels.output)))
		.child(row("", level_scale()))
		.when(has_gain_reduction(kind), |meters| {
			let text = format!("{:.1} dB", levels.gain_reduction_decibels);
			meters.child(
				row("GR", reduction_bar(levels.gain_reduction_decibels))
					.child(meter_text(text)),
			)
		})
		.when(kind == EffectKind::Leveler, |meters| {
			let loudness = levels
				.loudness
				.map_or_else(|| "-inf".to_owned(), |loudness| format!("{loudness:.1}"));
			meters
				.child(row("Gain", level_gain_bar(levels.level_gain_decibels)).child(
					meter_text(format!("{:+.1} dB", levels.level_gain_decibels)),
				))
				.child(
					div()
						.flex()
						.justify_end()
						.child(meter_text(format!("{loudness} LUFS")).w_auto()),
				)
		})
		.when(kind == EffectKind::NoiseSuppression, |meters| {
			let text = format!("{:.0} %", levels.voice_probability * 100.0);
			meters.child(
				row(
					"Voice",
					threshold_bar(levels.voice_probability, voice_threshold(state)),
				)
				.child(meter_text(text)),
			)
		})
		.when(kind == EffectKind::DeepFilterNetSuppression, |meters| {
			let decibels = levels.signal_to_noise_decibels;
			let bar = threshold_bar(
				decibels.map_or(0.0, signal_to_noise_fraction),
				signal_to_noise_fraction(
					state.values().get(deep_filter_net_suppression::NOISE_THRESHOLD),
				),
			);
			let text = decibels
				.map_or_else(String::new, |decibels| format!("{decibels:.0} dB"));
			meters
				.child(row("SNR", bar).child(meter_text(text)))
				.children(render_model_status(levels))
		})
}

fn signal_to_noise_fraction(decibels: f32) -> f32 {
	(decibels - LOWEST_SIGNAL_TO_NOISE_DB)
		/ (HIGHEST_SIGNAL_TO_NOISE_DB - LOWEST_SIGNAL_TO_NOISE_DB)
}

fn render_model_status(levels: DisplayedEffect) -> Option<Div> {
	let late_milliseconds =
		levels.late_frame_count * deep_filter_net_suppression::FRAME_MILLISECONDS;
	match levels.model_state {
		ModelState::Loading => Some(muted_text("Loading the model…")),
		ModelState::Failed => Some(toned_text(
			"Could not run the model. Remove the effect and add it again.",
			Tone::Warning,
		)),
		ModelState::Ready if late_milliseconds > 0 => Some(toned_text(
			format!(
				"{late_milliseconds} ms passed unprocessed because the model was late. Raise Headroom."
			),
			Tone::Warning,
		)),
		ModelState::Ready => None,
	}
}

/// The share from 0 to 1 that RNNoise must rate as voice for the sound to pass.
fn voice_threshold(state: &EffectState) -> f32 {
	state.values().get(noise_suppression::VOICE_THRESHOLD) / 100.0
}

fn meter_text(text: String) -> Div {
	muted_text(text)
		.font_family(theme::MONOSPACE_FONT)
		.w(theme::METER_TEXT_WIDTH)
		.flex_none()
		.flex()
		.justify_end()
}

fn has_meters(kind: EffectKind) -> bool {
	kind != EffectKind::Preamp
}

fn has_gain_reduction(kind: EffectKind) -> bool {
	matches!(
		kind,
		EffectKind::Compressor
			| EffectKind::NoiseGate
			| EffectKind::TruePeakLimiter
			| EffectKind::DeEsser
	)
}

fn summary(state: &EffectState) -> String {
	let values = state.values();
	let preset = state.applied_preset().map(|preset| preset.name.to_owned());
	let value_texts: Vec<String> = if state.kind() == EffectKind::ParametricEq {
		vec![format!("{} bands", used_bands(values).len())]
	} else {
		values
			.parameters()
			.iter()
			.enumerate()
			.filter(|(index, parameter)| {
				matches!(parameter.kind, ParameterKind::Number { .. })
					&& values.is_active(*index)
			})
			.map(|(index, parameter)| {
				format!(
					"{} {}",
					parameter.label,
					parameter.format_value_with_unit(values.get(index))
				)
			})
			.take(SUMMARY_VALUE_COUNT)
			.collect()
	};
	preset.into_iter().chain(value_texts).collect::<Vec<_>>().join(" · ")
}

/// The space stays when the button is missing, so that the buttons of every effect
/// line up.
fn button_slot(button: Option<Control>) -> Div {
	div().size(theme::CONTROL_HEIGHT).flex_none().children(button)
}
