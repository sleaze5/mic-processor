use std::path::PathBuf;

use gpui::{Context, Div, PathPromptOptions, Pixels, SharedString, Window, div, prelude::*};
use mic_processor::plugins::PluginFormat;

use super::controls::{button, muted_text, notice, property_row};
use super::help::Help;
use super::value_field::{NumberField, ParameterId, ValueId};
use super::{MainWindow, theme};
use crate::chain_editor::{ChainedPlugin, EffectKey};

/// Plugins can have thousands of parameters, and their own editor shows them better.
const MAX_SHOWN_PARAMETERS: usize = 128;

#[derive(Clone)]
pub(super) struct PluginView {
	pub key: EffectKey,
	pub format: Option<PluginFormat>,
	pub path: SharedString,
	pub load: PluginLoad,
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
	pub text: SharedString,
}

impl PluginView {
	pub fn new(key: EffectKey, plugin: &ChainedPlugin) -> Self {
		let loaded = plugin.plugin();
		let parameter_count = loaded.map_or(0, |loaded| loaded.parameters().len());
		let parameters = loaded.map_or_default(|loaded| {
			loaded
				.parameters()
				.iter()
				.take(MAX_SHOWN_PARAMETERS)
				.enumerate()
				.map(|(index, parameter)| PluginParameterView {
					name: parameter.name.clone().into(),
					text: loaded.parameter_text(index).into(),
				})
				.collect()
		});
		Self {
			key,
			format: plugin.format(),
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
				.saturating_sub(MAX_SHOWN_PARAMETERS),
		}
	}
}

impl MainWindow {
	pub(super) fn render_plugin(
		&mut self,
		view: &PluginView,
		width: Pixels,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Div {
		let key = view.key;
		let content = div().flex().flex_col().gap_2();
		let path = muted_text(view.path.clone()).flex_1().min_w_0().truncate();
		let file_row = div().flex().items_center().gap_2().child(path);
		let (has_editor, has_failed_activation) = match &view.load {
			PluginLoad::Loaded { has_editor, has_failed_activation } => {
				(*has_editor, *has_failed_activation)
			},
			PluginLoad::Failed(error) => {
				let retry = button(key.element_id("reload"), "Try again")
					.help(Help::new("Try again", "Loads the file of the plugin again."))
					.on_click(cx.listener(move |main_window, _, _, cx| {
						main_window.controller.reload_plugin(key);
						cx.notify();
					}));
				return content
					.child(notice("plugin-failure", error.clone()))
					.child(file_row.child(retry));
			},
		};
		let owner = self.native_window.map(|native_window| native_window.0);
		let file_row =
			file_row.when_some(owner.filter(|_| has_editor), |row, owner| {
				row.child(
					button(key.element_id("open-editor"), "Open editor")
						.help(Help::new(
							"Open editor",
							"Opens the window of the plugin with all of its controls.",
						))
						.on_click(cx.listener(move |main_window, _, _, cx| {
							main_window.controller.open_plugin_editor(key, owner);
							cx.notify();
						})),
				)
			});
		let rem_size = window.rem_size();
		let column = theme::EFFECT_COLUMN_MIN_WIDTH.to_pixels(rem_size)
			+ theme::EFFECT_GAP.to_pixels(rem_size);
		let has_two_columns = width >= column * 2.0;
		let rows = view.parameters.iter().enumerate().map(|(index, parameter)| {
			self.render_plugin_parameter((key, index), parameter, cx)
				.when(has_two_columns, |row| row.w(theme::HALF_ROW))
				.when(!has_two_columns, Styled::w_full)
		});
		let rows = div()
			.flex()
			.flex_wrap()
			.justify_between()
			.gap_y(theme::ROW_GAP)
			.children(rows.collect::<Vec<_>>());
		content
			.child(file_row)
			.when(has_failed_activation, |content| {
				content.child(notice(
					"plugin-activation",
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
					"Shows the first {MAX_SHOWN_PARAMETERS} parameters. Open the editor for the other {}.",
					view.hidden_parameter_count
				)))
			})
	}

	fn render_plugin_parameter(
		&mut self,
		id: ParameterId,
		parameter: &PluginParameterView,
		cx: &mut Context<Self>,
	) -> Div {
		let id = ValueId::PluginParameter(id);
		let help = self.help_of_value(id, parameter.name.clone());
		let reset = self.render_value_reset(id, &parameter.name, cx);
		let mut field = NumberField::new(id, parameter.name.clone(), help);
		field.text = Some(parameter.text.clone());
		let label = div()
			.flex()
			.items_center()
			.justify_between()
			.child(div().min_w_0().truncate().child(parameter.name.clone()))
			.children(reset);
		property_row(label, theme::PARAMETER_LABEL_WIDTH, self.render_number(field, cx))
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
					main_window.show_effect(key);
				}
				cx.notify();
			})
			.ok();
		})
		.detach();
	}
}
