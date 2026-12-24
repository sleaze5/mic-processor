use std::rc::Rc;

use gpui::{
	Context, Div, ElementId, Pixels, Role, SharedString, Stateful, Window, div,
	prelude::*,
};
use mic_processor::dsp::{EffectKind, EffectLevels, EffectState, ModelState};
use mic_processor::engine::SignalLevel;

use super::assets::Icon;
use super::controls::{
	MenuSetup, SelectOption, icon, icon_menu_button, measure_bounds, muted_text,
	select_field, small_text, switch,
};
use super::effect_drag::DraggedEffect;
use super::effect_meters::{effect_level, effect_meters};
use super::help::Help;
use super::keyboard::Control;
use super::meter::DisplayedLevel;
use super::plugin_section::PluginView;
use super::still_part::StillPart;
use super::transfer_curve::transfer_curve;
use super::{MainWindow, SelectId, theme};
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

/// An action on one effect, in the order of its menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum EffectAction {
	MoveUp,
	MoveDown,
	Copy,
	Reset,
	Remove,
}

impl EffectAction {
	const ALL: [Self; 5] =
		[Self::MoveUp, Self::MoveDown, Self::Copy, Self::Reset, Self::Remove];

	fn to_select_option(self, view: &EffectView) -> SelectOption {
		let (label, icon) = match self {
			Self::MoveUp => ("Move up", Icon::MoveUp),
			Self::MoveDown => ("Move down", Icon::MoveDown),
			Self::Copy => ("Copy effect", Icon::Copy),
			Self::Reset => ("Reset effect", Icon::Reset),
			Self::Remove => ("Remove effect", Icon::Remove),
		};
		let obstacle = self.obstacle(view);
		SelectOption {
			label: label.into(),
			icon: Some(icon),
			detail: obstacle.unwrap_or_default().into(),
			is_disabled: obstacle.is_some(),
			..SelectOption::default()
		}
	}

	/// Why the action cannot change anything now.
	fn obstacle(self, view: &EffectView) -> Option<&'static str> {
		match self {
			Self::MoveUp => (view.index == 0).then_some("First effect"),
			Self::MoveDown => view.is_last.then_some("Last effect"),
			Self::Reset => match &view.content {
				EffectContent::BuiltIn(built_in) => built_in
					.state
					.values()
					.has_only_defaults()
					.then_some("Has only defaults"),
				EffectContent::Plugin(_) => Some("Use the editor"),
			},
			Self::Copy | Self::Remove => None,
		}
	}
}

/// How the controls of an effect use the width that they have.
#[derive(Clone, Copy, PartialEq, Eq)]
struct SectionLayout {
	/// The curve is left of the parameters, and otherwise above them.
	has_side_curve: bool,
	column_count: usize,
}

impl SectionLayout {
	fn of(state: &EffectState, width: Pixels, window: &Window) -> Self {
		let rem_size = window.rem_size();
		let curve = theme::EFFECT_GRAPH_SIZE.to_pixels(rem_size);
		let column = theme::EFFECT_COLUMN_MIN_WIDTH.to_pixels(rem_size);
		let gap = theme::EFFECT_GAP.to_pixels(rem_size);
		let has_side_curve = has_curve(state) && width >= curve + gap + column;
		let free_width = if has_side_curve { width - curve - gap } else { width };
		Self {
			has_side_curve,
			column_count: if free_width >= column * 2.0 + gap { 2 } else { 1 },
		}
	}
}

fn has_curve(state: &EffectState) -> bool {
	state.transfer_decibels(0.0).is_some()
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

	/// An effect as a row with its level. Expanded, it shows its controls below the
	/// row. `width` is the space inside its padding.
	pub(super) fn render_effect(
		&mut self,
		view: &EffectView,
		width: Pixels,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Stateful<Div> {
		let bounds = Rc::clone(self.effect_bounds.entry(view.key).or_default());
		let is_expanded = self.is_expanded(view.key);
		let row = self.render_effect_row(view, width, window, cx);
		let controls = is_expanded.then(|| {
			let controls = self.still(StillPart::EffectControls(view.key), cx);
			let body = match &view.content {
				EffectContent::BuiltIn(built_in)
					if built_in.state.kind() != EffectKind::ParametricEq =>
				{
					self.render_metered(built_in, controls, width, window)
				},
				EffectContent::BuiltIn(_) | EffectContent::Plugin(_) => controls,
			};
			body.pt_1()
				.pb_4()
				.when(view.is_bypassed, |body| body.opacity(theme::BYPASSED_OPACITY))
		});
		let section = div()
			.id(view.key.element_id("section"))
			.relative()
			.flex()
			.flex_none()
			.flex_col()
			.px(theme::PANE_PADDING)
			.border_b_1()
			.border_color(theme::separator())
			.child(measure_bounds(bounds))
			.child(row)
			.children(controls);
		self.follow_drop(section, view, cx)
	}

	fn render_effect_row(
		&mut self,
		view: &EffectView,
		width: Pixels,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Div {
		let title = self.still(StillPart::EffectTitle(view.key), cx);
		let actions = self.still(StillPart::EffectActions(view.key), cx);
		let is_wide =
			width >= theme::EFFECT_WIDE_ROW_MIN_WIDTH.to_pixels(window.rem_size());
		// A plugin does not report its level.
		let level = matches!(view.content, EffectContent::BuiltIn(_)).then(|| {
			let levels =
				self.displayed_effects.get(&view.key).copied().unwrap_or_default();
			let shown_values =
				self.shown_values.effects.get(&view.key).copied().unwrap_or_default();
			let bar_width = if is_wide {
				theme::EFFECT_LEVEL_WIDTH
			} else {
				theme::EFFECT_NARROW_LEVEL_WIDTH
			};
			effect_level(view, levels.output, shown_values.output, bar_width)
		});
		div()
			.flex()
			.items_start()
			.gap_3()
			.child(div().flex_1().min_w_0().child(title))
			.children(level)
			.child(div().flex_none().w(theme::EFFECT_ACTIONS_WIDTH).child(actions))
	}

	/// The name of the effect, which expands it, and its preset while it is expanded.
	pub(super) fn render_effect_title(
		&self,
		view: &EffectView,
		window: &Window,
		cx: &Context<Self>,
	) -> Div {
		let key = view.key;
		let is_expanded = self.is_expanded(key);
		let preset = match &view.content {
			EffectContent::BuiltIn(built_in) if is_expanded => {
				self.render_preset(built_in, window, cx)
			},
			EffectContent::BuiltIn(_) | EffectContent::Plugin(_) => None,
		};
		let draggable = div()
			.id(key.element_id("drag"))
			.flex()
			.flex_grow(1.0)
			.flex_basis(theme::EFFECT_TITLE_MIN_WIDTH)
			.min_w_0()
			.items_center()
			.gap_2()
			.h(theme::EFFECT_HEADER_HEIGHT)
			.child(div().flex_none().cursor_grab().child(icon(
				Icon::Drag,
				theme::ICON_SIZE,
				theme::text_low(),
			)))
			.on_drag(DraggedEffect::new(view), |dragged, _, _, cx| dragged.preview(cx))
			.child(render_effect_name(view, is_expanded).on_click(cx.listener(
				move |main_window, _, _, cx| {
					main_window.set_expanded(key, !is_expanded);
					cx.notify();
				},
			)));
		div()
			.flex()
			.flex_wrap()
			.items_center()
			.gap_x_3()
			.child(draggable)
			.children(preset)
	}

	/// The presets of an effect. `None` when it has none.
	fn render_preset(
		&self,
		view: &BuiltInView,
		window: &Window,
		cx: &Context<Self>,
	) -> Option<Div> {
		const LABEL: &str = "Preset";
		let key = view.key;
		let presets = view.state.kind().presets();
		if presets.is_empty() {
			return None;
		}
		let applied = view.state.applied_preset();
		let select = SelectId::Preset(key);
		let open_menu = self.open_menu_of(select);
		let id = SharedString::from(format!("effect-{key}-preset"));
		let trigger = select_field(
			id.clone(),
			LABEL,
			applied.map_or("Custom", |preset| preset.name).into(),
			open_menu.is_some(),
		)
		.help(Help::new(
			LABEL,
			"Replaces the values of the effect with those of a preset. It shows Custom after you change a value.",
		));
		let setup = MenuSetup {
			id,
			selected_index: presets.iter().position(|preset| applied == Some(preset)),
			options: presets
				.iter()
				.map(|preset| SelectOption {
					label: preset.name.into(),
					description: preset.description.into(),
					..SelectOption::default()
				})
				.collect(),
			open_menu,
		};
		let menu = Self::render_menu(
			select,
			trigger,
			setup,
			move |main_window, index, _| {
				main_window.controller.apply_preset(key, index);
			},
			window,
			cx,
		);
		Some(
			div()
				.flex()
				.flex_none()
				.items_center()
				.gap_2()
				.child(muted_text(LABEL))
				.child(menu.w(theme::PRESET_WIDTH)),
		)
	}

	/// The switch of an effect, and the menu with every other action on it.
	pub(super) fn render_effect_actions(
		&self,
		view: &EffectView,
		window: &Window,
		cx: &Context<Self>,
	) -> Div {
		const LABEL: &str = "Effect actions";
		let key = view.key;
		let select = SelectId::EffectActions(key);
		let open_menu = self.open_menu_of(select);
		let trigger = icon_menu_button(
			key.element_id("actions"),
			Icon::More,
			theme::text_muted(),
			LABEL,
			open_menu.is_some(),
		)
		.help(Help::new(
			LABEL,
			"Moves, copies, resets, or removes the effect. Paste effects in the Add effect menu adds a copied effect to this or another profile.",
		));
		let setup = MenuSetup {
			id: format!("effect-{key}-actions").into(),
			selected_index: None,
			options: EffectAction::ALL
				.map(|action| action.to_select_option(view))
				.into(),
			open_menu,
		};
		let index = view.index;
		let menu = Self::render_menu(
			select,
			trigger,
			setup,
			move |main_window, option, cx| {
				if let Some(action) = EffectAction::ALL.get(option) {
					main_window.run_effect_action(*action, key, index, cx);
				}
			},
			window,
			cx,
		);
		div()
			.flex()
			.items_center()
			.justify_between()
			.min_h(theme::EFFECT_HEADER_HEIGHT)
			.child(render_effect_switch(view, cx))
			.child(menu.flex_none())
	}

	fn run_effect_action(
		&mut self,
		action: EffectAction,
		key: EffectKey,
		index: usize,
		cx: &Context<Self>,
	) {
		match action {
			EffectAction::MoveUp => {
				self.controller.move_effect(key, index.saturating_sub(1));
			},
			EffectAction::MoveDown => self.controller.move_effect(key, index + 1),
			EffectAction::Copy => self.copy_effect(key, cx),
			EffectAction::Reset => self.controller.reset_effect(key),
			EffectAction::Remove => {
				self.controller.remove_effect(key);
				self.forget_effect(key);
			},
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
				let column_count =
					SectionLayout::of(&built_in.state, width, window).column_count;
				self.render_parameters(built_in, column_count, cx)
			},
			EffectContent::Plugin(plugin) => {
				self.render_plugin(plugin, width, window, cx)
			},
		}
	}

	/// The controls with the curve beside them and the meters above them, or with the
	/// meters below the curve.
	fn render_metered(
		&self,
		view: &BuiltInView,
		controls: Div,
		width: Pixels,
		window: &Window,
	) -> Div {
		let layout = SectionLayout::of(&view.state, width, window);
		let levels = self.displayed_effects.get(&view.key).copied().unwrap_or_default();
		let shown_values =
			self.shown_values.effects.get(&view.key).copied().unwrap_or_default();
		let meters = |column_count, name_width| {
			effect_meters(view, levels, shown_values, column_count, name_width)
		};
		let body = div().flex().gap(theme::EFFECT_GAP);
		if !has_curve(&view.state) {
			return body
				.flex_col()
				.gap_2()
				.children(meters(layout.column_count, theme::PARAMETER_LABEL_WIDTH))
				.child(controls);
		}
		let curve = div()
			.flex()
			.flex_none()
			.flex_col()
			.gap_2()
			.child(transfer_curve(view.key, view.state.clone(), levels.input.peak))
			.children(meters(1, theme::METER_NAME_WIDTH));
		if layout.has_side_curve {
			body.items_start()
				.child(curve.w(theme::EFFECT_GRAPH_SIZE))
				.child(controls.flex_1().min_w_0())
		} else {
			body.flex_col().child(curve).child(controls)
		}
	}
}

fn render_effect_name(view: &EffectView, is_expanded: bool) -> Control {
	let color = if view.is_bypassed { theme::text_muted() } else { theme::text() };
	let (description, format) = match &view.content {
		EffectContent::BuiltIn(built_in) => {
			(built_in.state.kind().description().into(), None)
		},
		EffectContent::Plugin(plugin) => (plugin.path.clone(), plugin.format),
	};
	let chevron = if is_expanded { Icon::ChevronDown } else { Icon::ChevronRight };
	Control::new(view.key.element_id("name"), Role::Button, view.name.clone(), |name| {
		name.aria_expanded(is_expanded)
			.flex()
			.flex_1()
			.min_w_0()
			.items_center()
			.gap_2()
			.h(theme::CONTROL_HEIGHT)
			.rounded(theme::RADIUS)
			.cursor_pointer()
			.child(icon(chevron, theme::SMALL_ICON_SIZE, theme::text_muted()))
			.child(icon(view.icon, theme::ICON_SIZE, color))
			.child(
				div()
					.truncate()
					.font_weight(theme::WEIGHT_STRONG)
					.text_color(color)
					.child(view.name.clone()),
			)
			.children(
				format.map(|format| {
					small_text(format.name()).text_color(theme::text_low())
				}),
			)
	})
	.help(Help::new(view.name.clone(), description))
}

fn render_effect_switch(view: &EffectView, cx: &Context<MainWindow>) -> Control {
	let (key, is_bypassed) = (view.key, view.is_bypassed);
	switch(key.element_id("switch"), view.name.clone(), !is_bypassed)
		.help(Help::new(
			view.name.clone(),
			"Turns the effect on or off. The signal passes an effect that is off unchanged, and the effect keeps its values.",
		))
		.on_click(cx.listener(move |main_window, _, _, cx| {
			main_window.controller.set_effect_bypassed(key, !is_bypassed);
			cx.notify();
		}))
}
