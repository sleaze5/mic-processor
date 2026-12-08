use std::path::PathBuf;

use gpui::{Context, Div, PathPromptOptions, SharedString, Window, div, prelude::*};
use mic_processor::plugins::PluginFormat;

use super::controls::{SliderSetup, button, icon_button, muted_text, notice, slider};
use super::parameter_controls::ParameterId;
use super::{MainWindow, icons, theme};
use crate::chain_editor::{ChainedEffect, ChainedPlugin, EffectKey};

/// Plugins can have thousands of parameters, and their own editor shows them better.
const MAX_PARAMETER_SLIDERS: usize = 128;

#[derive(Clone)]
pub(super) struct PluginView {
	pub key: EffectKey,
	pub is_bypassed: bool,
	pub index: usize,
	pub is_last: bool,
	pub name: SharedString,
	pub format: Option<PluginFormat>,
	pub file_name: SharedString,
	pub path: SharedString,
	pub load: PluginLoad,
	/// Empty while the card is collapsed, because reading them calls the plugin.
	pub parameters: Vec<PluginParameterView>,
	pub hidden_parameter_count: usize,
}

#[derive(Clone)]
pub(super) enum PluginLoad {
	Failed(SharedString),
	Loaded { has_editor: bool, has_failed_activation: bool },
}

#[derive(Clone)]
pub(super) struct PluginParameterView {
	pub name: SharedString,
	pub value: f32,
	pub default: f32,
	pub text: SharedString,
}

impl PluginView {
	pub fn new(
		effect: &ChainedEffect,
		plugin: &ChainedPlugin,
		index: usize,
		is_last: bool,
		is_expanded: bool,
	) -> Self {
		let loaded = plugin.plugin();
		let parameter_count = loaded.map_or(0, |loaded| loaded.parameters().len());
		let parameters = match loaded {
			Some(loaded) if is_expanded => loaded
				.parameters()
				.iter()
				.take(MAX_PARAMETER_SLIDERS)
				.enumerate()
				.map(|(index, parameter)| PluginParameterView {
					name: parameter.name.clone().into(),
					value: loaded.parameter_value(index),
					default: parameter.default,
					text: loaded.parameter_text(index).into(),
				})
				.collect(),
			_ => Vec::new(),
		};
		Self {
			key: effect.key,
			is_bypassed: effect.is_bypassed,
			index,
			is_last,
			name: plugin.name().into_owned().into(),
			format: plugin.format(),
			file_name: plugin
				.path()
				.file_name()
				.map_or_default(|name| name.to_string_lossy().into_owned())
				.into(),
			path: plugin.path().display().to_string().into(),
			load: match (loaded, plugin.error()) {
				(Some(loaded), _) => PluginLoad::Loaded {
					has_editor: loaded.has_editor(),
					has_failed_activation: loaded.has_failed_activation(),
				},
				(None, error) => {
					PluginLoad::Failed(error.map_or_default(ToString::to_string).into())
				},
			},
			parameters,
			hidden_parameter_count: parameter_count
				.saturating_sub(MAX_PARAMETER_SLIDERS),
		}
	}
}

impl MainWindow {
	pub(super) fn render_plugin(
		&mut self,
		view: &PluginView,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Div {
		let key = view.key;
		let content = div().flex().flex_col().gap_2();
		let (has_editor, has_failed_activation) = match &view.load {
			PluginLoad::Loaded { has_editor, has_failed_activation } => {
				(*has_editor, *has_failed_activation)
			},
			PluginLoad::Failed(error) => {
				return content.child(notice(&self.icon_font, error.clone())).child(
					div()
						.flex()
						.items_center()
						.gap_2()
						.child(
							muted_text(view.path.clone()).flex_1().min_w_0().truncate(),
						)
						.child(button(key.element_id("reload"), "Try again").on_click(
							cx.listener(move |main_window, _, _, cx| {
								main_window.controller.reload_plugin(key);
								cx.notify();
							}),
						)),
				);
			},
		};
		let owner = self.native_window.map(|native_window| native_window.0);
		let file_row = div()
			.flex()
			.items_center()
			.gap_2()
			.child(muted_text(view.path.clone()).flex_1().min_w_0().truncate())
			.when_some(owner.filter(|_| has_editor), |row, owner| {
				row.child(
					button(key.element_id("open-editor"), "Open editor").on_click(
						cx.listener(move |main_window, _, _, cx| {
							main_window.controller.open_plugin_editor(key, owner);
							cx.notify();
						}),
					),
				)
			});
		let mut rows = div().flex().flex_col().gap_2();
		for (index, parameter) in view.parameters.iter().enumerate() {
			rows = rows.child(self.render_plugin_parameter(
				(key, index),
				parameter,
				window,
				cx,
			));
		}
		content
			.child(file_row)
			.when(has_failed_activation, |content| {
				content.child(notice(
					&self.icon_font,
					"The plugin could not start at this block size, so the signal passes it unchanged. Select another block size, or remove the plugin.",
				))
			})
			.when(view.parameters.is_empty(), |content| {
				content.child(muted_text(
					"The plugin shows no parameters here. Open its editor to change it.",
				))
			})
			.child(rows)
			.when(view.hidden_parameter_count > 0, |content| {
				content.child(muted_text(format!(
					"Shows the first {MAX_PARAMETER_SLIDERS} parameters. Open the editor for the other {}.",
					view.hidden_parameter_count
				)))
			})
	}

	fn render_plugin_parameter(
		&mut self,
		id: ParameterId,
		parameter: &PluginParameterView,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Div {
		let (key, index) = id;
		let setup = SliderSetup {
			id: key.element_id(&format!("plugin-{index}-slider")),
			fraction: parameter.value,
			track_bounds: self.slider_bounds(id),
			is_dragging: self.dragged_parameter == Some(id),
		};
		let value_slider = slider(
			setup,
			move |main_window: &mut Self, _| {
				main_window.dragged_parameter = Some(id);
			},
			move |main_window, fraction, is_final, cx| {
				main_window
					.controller
					.set_plugin_parameter(key, index, fraction, is_final);
				if is_final {
					main_window.dragged_parameter = None;
				}
				cx.notify();
			},
			window,
			cx,
		);
		let default = parameter.default;
		let is_default = (parameter.value - default).abs() < f32::EPSILON;
		let reset =
			div().size(theme::CONTROL_HEIGHT).flex_none().when(!is_default, |space| {
				space.child(
					icon_button(
						key.element_id(&format!("plugin-{index}-reset")),
						&self.icon_font,
						icons::RESET,
						"Reset",
					)
					.on_click(cx.listener(
						move |main_window, _, _, cx| {
							main_window
								.controller
								.set_plugin_parameter(key, index, default, true);
							cx.notify();
						},
					)),
				)
			});
		div()
			.flex()
			.w_full()
			.min_w_0()
			.items_center()
			.gap_2()
			.min_h(theme::CONTROL_HEIGHT)
			.child(
				div()
					.w(theme::PARAMETER_LABEL_WIDTH)
					.flex_none()
					.text_xs()
					.truncate()
					.child(parameter.name.clone()),
			)
			.child(value_slider)
			.child(
				div()
					.w(theme::VALUE_FIELD_WIDTH)
					.flex_none()
					.text_xs()
					.text_right()
					.font_family(theme::MONOSPACE_FONT)
					.truncate()
					.child(parameter.text.clone()),
			)
			.child(reset)
	}

	pub(super) fn open_plugin_file(cx: &mut Context<Self>) {
		let paths = cx.prompt_for_paths(PathPromptOptions {
			files: true,
			directories: false,
			multiple: false,
			prompt: Some("Add".into()),
		});
		cx.spawn(async move |this, cx| {
			let Ok(Ok(Some(paths))) = paths.await else {
				return;
			};
			let Some(path): Option<PathBuf> = paths.into_iter().next() else {
				return;
			};
			this.update(cx, |main_window, cx| {
				if let Some(key) = main_window.controller.add_plugin(&path) {
					main_window.effect_panels.expanded.insert(key);
				}
				cx.notify();
			})
			.ok();
		})
		.detach();
	}
}
