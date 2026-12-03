//! One effect of the chain: its order, its bypass, its meters, and its parameters.

use gpui::{AnyElement, Context, Div, ElementId, SharedString, Window, div, prelude::*, px};
use mic_processor::dsp::{EffectKind, EffectLevels, EffectState, ParameterKind};
use mic_processor::engine::SignalLevel;

use super::controls::{
	Panel, SelectOption, SelectSetup, chain_stage, icon, icon_button, muted_text,
	select, switch,
};
use super::effect_drag::drag_strip;
use super::equalizer_editor::used_bands;
use super::keyboard::Control;
use super::meter::{level_bar, level_gain_bar, level_scale, reduction_bar, voice_bar};
use super::transfer_curve::transfer_curve;
use super::{DisplayedLevel, MainWindow, SelectId, icons, theme};
use crate::chain_editor::EffectKey;

/// The card shows this many values while it is collapsed.
const SUMMARY_VALUE_COUNT: usize = 3;

const REDUCTION_FALL_DECIBELS_PER_SECOND: f32 = 30.0;

/// A displayed voice probability falls from 1 to 0 in 0.5 seconds.
const VOICE_FALL_PER_SECOND: f32 = 2.0;

/// The levels that the meters of one effect show.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct DisplayedEffect {
	pub input: DisplayedLevel,
	pub output: DisplayedLevel,
	pub gain_reduction_decibels: f32,
	pub voice_probability: f32,
	/// The newest values of the leveler. They are slow, so they need no motion.
	pub loudness: Option<f32>,
	pub level_gain_decibels: f32,
}

impl DisplayedEffect {
	/// The levels after `seconds`, in which the effect measured `measured`.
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
		}
	}
}

/// What one card needs, apart from the window.
#[derive(Clone)]
pub(super) struct EffectView {
	pub key: EffectKey,
	pub state: EffectState,
	pub is_bypassed: bool,
	pub index: usize,
	pub is_last: bool,
}

impl EffectKey {
	/// The ID of one part of the card of this effect.
	pub(super) fn element_id(self, part: &str) -> ElementId {
		SharedString::from(format!("effect-{}-{part}", self.number())).into()
	}
}

impl MainWindow {
	pub(super) fn effect_views(&self) -> Vec<EffectView> {
		let effects = self.controller.effects();
		effects
			.iter()
			.enumerate()
			.map(|(index, effect)| EffectView {
				key: effect.key,
				state: effect.state.clone(),
				is_bypassed: effect.is_bypassed,
				index,
				is_last: index + 1 == effects.len(),
			})
			.collect()
	}

	pub(super) fn render_effect(
		&mut self,
		view: &EffectView,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Panel {
		let is_expanded = self.effect_panels.expanded.contains(&view.key);
		let card = chain_stage(self.render_effect_header(view, is_expanded, cx));
		if !is_expanded {
			return card;
		}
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
					.child(render_effect_meters(levels, view.state.kind()).flex_1()),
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
		let (key, index, is_bypassed) = (view.key, view.index, view.is_bypassed);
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
						.child(view.state.kind().name()),
				)
				.child(muted_text(summary(&view.state)).min_w_0().truncate())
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
			.child(drag_strip(view))
			.child(title)
			.child(switch(key.element_id("bypass"), "", !is_bypassed).on_click(
				cx.listener(move |main_window, _, _, cx| {
					main_window.controller.set_effect_bypassed(key, !is_bypassed);
					cx.notify();
				}),
			))
			.child(self.render_effect_reset(view, cx))
			.children((index > 0).then(|| {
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
			}))
			.children((!view.is_last).then(|| {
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
			}))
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

	fn render_effect_reset(&self, view: &EffectView, cx: &Context<Self>) -> Div {
		let key = view.key;
		// The space stays, so that the other buttons never move.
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
					.on_click(cx.listener(move |main_window, _, _, cx| {
						main_window.controller.reset_effect(key);
						main_window.effect_panels.selected_bands.remove(&key);
						cx.notify();
					})),
				)
			},
		)
	}

	/// What the effect does, for a new user, and its presets.
	fn render_effect_introduction(
		&self,
		view: &EffectView,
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

	/// The presets of the effect. It shows Custom while the values match no preset.
	fn render_preset_select(
		&self,
		view: &EffectView,
		window: &Window,
		cx: &mut Context<Self>,
	) -> AnyElement {
		let key = view.key;
		let presets = view.state.kind().presets();
		let applied = view.state.applied_preset();
		let select_id = SelectId::Preset(key);
		let setup = SelectSetup {
			id: SharedString::from(format!("effect-{}-preset", key.number())),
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

	/// The menu that adds an effect at the end of the chain.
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
			options: EffectKind::ALL
				.iter()
				.map(|kind| SelectOption {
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
				) && let Some(key) =
					main_window.controller.add_effect(EffectKind::ALL[index])
				{
					main_window.effect_panels.expanded.insert(key);
				}
			},
			window,
			cx,
		)
	}
}

fn render_effect_meters(levels: DisplayedEffect, kind: EffectKind) -> Div {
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
		.gap(px(2.0))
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
				row("Voice", voice_bar(levels.voice_probability))
					.child(meter_text(text)),
			)
		})
}

fn meter_text(text: String) -> Div {
	muted_text(text)
		.font_family(theme::MONOSPACE_FONT)
		.w(theme::METER_TEXT_WIDTH)
		.flex_none()
		.flex()
		.justify_end()
}

/// A plain gain needs no meters. The dock shows its result.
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

/// The preset and the first values of an effect, such as "Voice · Threshold
/// -20.0 dBFS". A value without a meaning in the current mode is left out.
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
