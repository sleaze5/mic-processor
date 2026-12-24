use std::rc::Rc;

use gpui::{
	AnyElement, Context, Div, ElementId, Pixels, SharedString, Stateful, Window, div,
	prelude::*,
};
use mic_processor::dsp::{EffectKind, EffectLevels, EffectState, ModelState};
use mic_processor::engine::SignalLevel;

use super::assets::Icon;
use super::controls::{
	disabled_icon_button, icon, icon_button, measure_bounds, option_button, small_text,
	switch,
};
use super::effect_drag::DropPlace;
use super::effect_meters::effect_meters;
use super::help::{Explained, Help};
use super::meter::DisplayedLevel;
use super::plugin_section::PluginView;
use super::transfer_curve::transfer_curve;
use super::still_part::StillPart;
use super::{MainWindow, theme};
use crate::chain_editor::{EffectKey, EffectSource};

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
pub(super) struct EffectView {
	pub key: EffectKey,
	pub name: SharedString,
	pub icon: Icon,
	pub is_bypassed: bool,
	pub index: usize,
	pub is_last: bool,
	pub content: EffectContent,
}

#[derive(Clone)]
pub(super) enum EffectContent {
	BuiltIn(BuiltInView),
	Plugin(PluginView),
}

#[derive(Clone)]
pub(super) struct BuiltInView {
	pub key: EffectKey,
	pub state: EffectState,
}

impl EffectKey {
	pub(super) fn element_id(self, part: &str) -> ElementId {
		SharedString::from(format!("effect-{self}-{part}")).into()
	}
}

/// How the controls of an effect use the width that they have.
#[derive(Clone, Copy, PartialEq, Eq)]
struct SectionLayout {
	/// The meters are left of the parameters, and otherwise above them.
	is_row: bool,
	column_count: usize,
}

impl SectionLayout {
	fn of(width: Pixels, window: &Window) -> Self {
		let rem_size = window.rem_size();
		let meters = theme::EFFECT_GRAPH_SIZE.to_pixels(rem_size);
		let column = theme::EFFECT_COLUMN_MIN_WIDTH.to_pixels(rem_size);
		let gap = theme::EFFECT_GAP.to_pixels(rem_size);
		let is_row = width >= meters + gap + column;
		let free_width = if is_row { width - meters - gap } else { width };
		Self {
			is_row,
			column_count: if free_width >= column * 2.0 + gap { 2 } else { 1 },
		}
	}
}

impl MainWindow {
	pub(super) fn effect_view(&self, key: EffectKey) -> Option<EffectView> {
		self.effect_views().into_iter().find(|view| view.key == key)
	}

	pub(super) fn effect_views(&self) -> Vec<EffectView> {
		let effects = self.controller.effects();
		effects
			.iter()
			.enumerate()
			.map(|(index, effect)| {
				let (name, icon, content) = match &effect.source {
					EffectSource::BuiltIn(state) => (
						state.kind().name().into(),
						state.kind().into(),
						EffectContent::BuiltIn(BuiltInView {
							key: effect.key,
							state: state.clone(),
						}),
					),
					EffectSource::Plugin(plugin) => (
						plugin.name().into_owned().into(),
						Icon::Plugin,
						EffectContent::Plugin(PluginView::new(effect.key, plugin)),
					),
				};
				EffectView {
					key: effect.key,
					name,
					icon,
					is_bypassed: effect.is_bypassed,
					index,
					is_last: index + 1 == effects.len(),
					content,
				}
			})
			.collect()
	}

	/// An effect with all of its controls. `width` is the space inside its padding.
	pub(super) fn render_effect(
		&mut self,
		view: &EffectView,
		width: Pixels,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Stateful<Div> {
		let bounds = Rc::clone(self.effect_bounds.entry(view.key).or_default());
		let header = self.still(StillPart::EffectHeader(view.key), cx);
		let controls = self.still(StillPart::EffectControls(view.key), cx);
		let body = match &view.content {
			EffectContent::BuiltIn(built_in)
				if built_in.state.kind() != EffectKind::ParametricEq =>
			{
				self.render_metered(built_in, controls, width, window)
			},
			EffectContent::BuiltIn(_) | EffectContent::Plugin(_) => controls,
		};
		let section =
			div()
				.id(view.key.element_id("section"))
				.relative()
				.flex()
				.flex_none()
				.flex_col()
				.gap_2()
				.px(theme::PANE_PADDING)
				.pb_4()
				.border_b_1()
				.border_color(theme::separator())
				.child(measure_bounds(bounds))
				.child(header)
				.child(body.when(view.is_bypassed, |body| {
					body.opacity(theme::BYPASSED_OPACITY)
				}));
		self.follow_drop(section, DropPlace::List, view, cx)
	}

	pub(super) fn render_effect_header(view: &EffectView, cx: &Context<Self>) -> Div {
		let key = view.key;
		let name_color =
			if view.is_bypassed { theme::text_muted() } else { theme::text() };
		let (description, presets) = match &view.content {
			EffectContent::BuiltIn(built_in) => (
				built_in.state.kind().description().into(),
				Self::render_presets(built_in, cx),
			),
			EffectContent::Plugin(plugin) => (plugin.path.clone(), None),
		};
		let format = match &view.content {
			EffectContent::Plugin(plugin) => plugin
				.format
				.map(|format| small_text(format.name()).text_color(theme::text_low())),
			EffectContent::BuiltIn(_) => None,
		};
		let help = Help::new(view.name.clone(), description);
		let title = Explained::new(key.element_id("title"), help, |title| {
			title
				.role(gpui::Role::Heading)
				.aria_label(view.name.clone())
				.aria_level(2)
				.flex()
				.min_w_0()
				.items_center()
				.gap_2()
				.child(
					div()
						.flex_none()
						.w(theme::EFFECT_NUMBER_WIDTH)
						.text_color(theme::text_low())
						.child((view.index + 1).to_string()),
				)
				.child(icon(view.icon, theme::ICON_SIZE, name_color))
				.child(
					div()
						.truncate()
						.font_weight(theme::WEIGHT_STRONG)
						.text_color(name_color)
						.child(view.name.clone()),
				)
				.children(format)
		});
		div()
			.flex()
			.flex_wrap()
			.items_center()
			.justify_between()
			.gap_x_4()
			.gap_y_1()
			.min_h(theme::EFFECT_HEADER_HEIGHT)
			.child(
				div()
					.flex()
					.min_w_0()
					.items_center()
					.gap_2()
					.child(Self::render_grip(view))
					.child(title)
					.child(Self::render_effect_switch(view, DropPlace::List, cx)),
			)
			.child(
				div()
					.flex()
					.flex_wrap()
					.items_center()
					.gap_x_4()
					.gap_y_1()
					.children(presets)
					.child(Self::render_effect_actions(view, cx)),
			)
	}

	pub(super) fn render_effect_switch(
		view: &EffectView,
		place: DropPlace,
		cx: &Context<Self>,
	) -> impl IntoElement + use<> {
		let (key, is_bypassed) = (view.key, view.is_bypassed);
		let id = match place {
			DropPlace::Strip => key.element_id("strip-switch"),
			DropPlace::List => key.element_id("switch"),
		};
		switch(id, view.name.clone(), !is_bypassed)
			.help(Help::new(
				view.name.clone(),
				"Turns the effect on or off. The signal passes an effect that is off unchanged, and the effect keeps its values.",
			))
			.on_click(cx.listener(move |main_window, _, _, cx| {
				// A click on the node of the effect in the strip would show the effect.
				cx.stop_propagation();
				main_window.controller.set_effect_bypassed(key, !is_bypassed);
				cx.notify();
			}))
	}

	fn render_presets(view: &BuiltInView, cx: &Context<Self>) -> Option<Div> {
		let key = view.key;
		let presets = view.state.kind().presets();
		if presets.is_empty() {
			return None;
		}
		let applied = view.state.applied_preset();
		Some(div().flex().flex_wrap().items_center().gap_1().children(
			presets.iter().enumerate().map(|(index, preset)| {
				option_button(
					key.element_id(&format!("preset-{index}")),
					preset.name,
					applied == Some(preset),
				)
				.help(Help::new(
					format!("Preset {}", preset.name),
					format!(
						"{} It replaces the values of the effect.",
						preset.description
					),
				))
				.on_click(cx.listener(move |main_window, _, _, cx| {
					main_window.controller.apply_preset(key, index);
					cx.notify();
				}))
			}),
		))
	}

	fn render_effect_actions(view: &EffectView, cx: &Context<Self>) -> Div {
		let (key, index) = (view.key, view.index);
		let move_up: AnyElement = if index > 0 {
			icon_button(key.element_id("move-up"), Icon::MoveUp, "Move up")
				.help(Help::new(
					"Move up",
					"Moves the effect one place toward the input.",
				))
				.on_click(cx.listener(move |main_window, _, _, cx| {
					main_window.controller.move_effect(key, index - 1);
					cx.notify();
				}))
				.into_any_element()
		} else {
			disabled_icon_button(
				key.element_id("move-up"),
				Icon::MoveUp,
				"Move up",
				"This is the first effect",
			)
			.into_any_element()
		};
		let move_down: AnyElement = if view.is_last {
			disabled_icon_button(
				key.element_id("move-down"),
				Icon::MoveDown,
				"Move down",
				"This is the last effect",
			)
			.into_any_element()
		} else {
			icon_button(key.element_id("move-down"), Icon::MoveDown, "Move down")
				.help(Help::new(
					"Move down",
					"Moves the effect one place toward the output.",
				))
				.on_click(cx.listener(move |main_window, _, _, cx| {
					main_window.controller.move_effect(key, index + 1);
					cx.notify();
				}))
				.into_any_element()
		};
		let copy = icon_button(key.element_id("copy"), Icon::Copy, "Copy effect")
			.help(Help::new(
				"Copy effect",
				"Copies the effect with its values as JSON. Paste effects in the Add effect menu adds it to this or another profile.",
			))
			.on_click(cx.listener(move |main_window, _, _, cx| {
				main_window.copy_effect(key, cx);
				cx.notify();
			}));
		let remove =
			icon_button(key.element_id("remove"), Icon::Remove, "Remove effect")
				.help(Help::new(
					"Remove effect",
					"Removes the effect with its values from the chain.",
				))
				.on_click(cx.listener(move |main_window, _, _, cx| {
					main_window.controller.remove_effect(key);
					main_window.forget_effect(key);
					cx.notify();
				}));
		div()
			.flex()
			.flex_none()
			.items_center()
			.gap_1()
			.child(move_up)
			.child(move_down)
			.child(copy)
			.child(Self::render_reset(view, cx))
			.child(remove)
	}

	fn render_reset(view: &EffectView, cx: &Context<Self>) -> AnyElement {
		let key = view.key;
		match &view.content {
			EffectContent::BuiltIn(built_in)
				if !built_in.state.values().has_only_defaults() =>
			{
				icon_button(key.element_id("reset"), Icon::Reset, "Reset effect")
					.help(Help::new(
						"Reset effect",
						"Sets every value of the effect to its default.",
					))
					.on_click(cx.listener(move |main_window, _, _, cx| {
						main_window.controller.reset_effect(key);
						cx.notify();
					}))
					.into_any_element()
			},
			EffectContent::BuiltIn(_) => disabled_icon_button(
				key.element_id("reset"),
				Icon::Reset,
				"Reset effect",
				"Every value is at its default",
			)
			.into_any_element(),
			EffectContent::Plugin(_) => disabled_icon_button(
				key.element_id("reset"),
				Icon::Reset,
				"Reset effect",
				"Reset the plugin in its editor",
			)
			.into_any_element(),
		}
	}

	/// The controls of an effect without its meters.
	pub(super) fn render_effect_controls(
		&mut self,
		view: &EffectView,
		width: Pixels,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Div {
		match &view.content {
			EffectContent::BuiltIn(built_in)
				if built_in.state.kind() == EffectKind::ParametricEq =>
			{
				self.render_equalizer(built_in, width, window, cx)
			},
			EffectContent::BuiltIn(built_in) => {
				let column_count = SectionLayout::of(width, window).column_count;
				self.render_parameters(built_in, column_count, cx)
			},
			EffectContent::Plugin(plugin) => {
				self.render_plugin(plugin, width, window, cx)
			},
		}
	}

	/// The controls beside the meters and the curve, or below them.
	fn render_metered(
		&self,
		view: &BuiltInView,
		controls: Div,
		width: Pixels,
		window: &Window,
	) -> Div {
		let layout = SectionLayout::of(width, window);
		let levels = self.displayed_effects.get(&view.key).copied().unwrap_or_default();
		let shown_values =
			self.shown_values.effects.get(&view.key).copied().unwrap_or_default();
		let has_curve = view.state.transfer_decibels(0.0).is_some();
		let meters = div()
			.flex()
			.flex_none()
			.flex_col()
			.gap_2()
			.when(layout.is_row, |meters| meters.w(theme::EFFECT_GRAPH_SIZE))
			.when(has_curve, |meters| {
				meters.child(transfer_curve(
					view.key,
					view.state.clone(),
					levels.input.peak,
				))
			})
			.child(effect_meters(view, levels, shown_values));
		div()
			.flex()
			.when(!layout.is_row, Styled::flex_col)
			.items_start()
			.gap(theme::EFFECT_GAP)
			.child(meters.when(!layout.is_row, Styled::w_full))
			.child(
				controls
					.flex_1()
					.min_w_0()
					.when(!layout.is_row, |controls| controls.flex_none().w_full()),
			)
	}
}
