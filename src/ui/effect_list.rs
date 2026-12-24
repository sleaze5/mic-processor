use std::collections::HashSet;

use gpui::{Context, Div, Pixels, Role, Window, div, prelude::*};
use mic_processor::dsp::{EffectCategory, EffectKind};

use super::assets::Icon;
use super::controls::{
	MenuSetup, SelectOption, button, heading, icon, muted_text, notice, text_button,
};
use super::effect_section::EffectView;
use super::help::Help;
use super::keyboard::Control;
use super::{MainWindow, SelectId, theme};
use crate::chain_editor::EffectKey;

#[derive(Clone, Copy)]
enum AddOption {
	BuiltIn(EffectKind),
	Plugin,
	Paste,
}

impl AddOption {
	/// The built-in effects by category, and then the other sources of effects.
	fn all() -> Vec<Self> {
		EffectCategory::ALL
			.into_iter()
			.flat_map(EffectCategory::effects)
			.map(Self::BuiltIn)
			.chain([Self::Plugin, Self::Paste])
			.collect()
	}

	fn to_select_option(self) -> SelectOption {
		let (label, icon, description, detail) = match self {
			Self::BuiltIn(kind) => {
				(kind.name(), kind.into(), kind.description(), kind.category().name())
			},
			Self::Plugin => (
				"Plugin file",
				Icon::Plugin,
				"Adds the effect plugin in a VST2, VST3, or CLAP file.",
				"Plugin",
			),
			Self::Paste => (
				"Paste effects",
				Icon::Paste,
				"Adds the copied effect, or the effects of a copied profile.",
				"Clipboard",
			),
		};
		SelectOption {
			label: label.into(),
			icon: Some(icon),
			description: description.into(),
			detail: detail.into(),
			is_disabled: false,
		}
	}
}

impl MainWindow {
	/// The title of the effects, with the actions on the whole chain.
	pub(super) fn render_effects_bar(
		&self,
		views: &[EffectView],
		window: &Window,
		cx: &Context<Self>,
	) -> Div {
		let actions = div()
			.flex()
			.items_center()
			.gap_1()
			.when(!views.is_empty(), |actions| {
				actions.child(self.render_expand_all(views, cx))
			})
			.child(self.render_add_effect(window, cx));
		div()
			.flex()
			.flex_none()
			.items_center()
			.justify_between()
			.gap_2p5()
			.px(theme::PANE_PADDING)
			.h(theme::EFFECT_HEADER_HEIGHT)
			.border_b_1()
			.border_color(theme::separator())
			.child(heading("Effects"))
			.child(actions)
	}

	fn render_expand_all(&self, views: &[EffectView], cx: &Context<Self>) -> Control {
		let is_every_expanded = views.iter().all(|view| self.is_expanded(view.key));
		let (label, text) = if is_every_expanded {
			("Collapse all", "Hides the controls of every effect. The levels stay.")
		} else {
			("Expand all", "Shows the controls of every effect.")
		};
		text_button("expand-all", label).help(Help::new(label, text)).on_click(
			cx.listener(move |main_window, _, _, cx| {
				main_window.expand_every_effect(!is_every_expanded);
				cx.notify();
			}),
		)
	}

	pub(super) fn is_expanded(&self, key: EffectKey) -> bool {
		self.expanded_effects.as_ref().is_some_and(|expanded| expanded.contains(&key))
	}

	pub(super) fn set_expanded(&mut self, key: EffectKey, is_expanded: bool) {
		let expanded = self.expanded_effects.get_or_insert_default();
		if is_expanded {
			expanded.insert(key);
		} else {
			expanded.remove(&key);
		}
	}

	fn expand_every_effect(&mut self, is_expanded: bool) {
		self.expands_every_effect = is_expanded;
		self.expanded_effects = Some(if is_expanded {
			self.controller.effects().iter().map(|effect| effect.key).collect()
		} else {
			HashSet::new()
		});
	}

	/// The first effect of a chain shows its controls, so that the user sees that the
	/// others have them too.
	pub(super) fn expand_new_chain(&mut self, views: &[EffectView]) {
		if self.expanded_effects.is_none() && !views.is_empty() {
			let count = if self.expands_every_effect { views.len() } else { 1 };
			self.expanded_effects =
				Some(views.iter().take(count).map(|view| view.key).collect());
		}
	}

	/// Every source of an effect is in one menu.
	fn render_add_effect(&self, window: &Window, cx: &Context<Self>) -> Div {
		const LABEL: &str = "Add effect";
		let open_menu = self.open_menu_of(SelectId::AddEffect);
		let is_open = open_menu.is_some();
		let trigger =
			Control::new("add-effect-button", Role::Button, LABEL, |trigger| {
				trigger
					.aria_expanded(is_open)
					.flex()
					.flex_none()
					.items_center()
					.gap_1p5()
					.h(theme::CONTROL_HEIGHT)
					.pl_1p5()
					.pr_2p5()
					.border_1()
					.border_color(if is_open {
						theme::field_border_hover()
					} else {
						theme::field_border()
					})
					.rounded(theme::RADIUS)
					.cursor_pointer()
					.hover(|trigger| {
						trigger
							.bg(theme::row_hover())
							.border_color(theme::field_border_hover())
					})
					.child(icon(Icon::Add, theme::ICON_SIZE, theme::text_muted()))
					.child(LABEL)
			})
			.help(Help::new(
				LABEL,
				"Adds a built-in effect, a plugin, or a copied effect to the end of the chain.",
			));
		let options = AddOption::all();
		let setup = MenuSetup {
			id: "add-effect".into(),
			selected_index: None,
			options: options.iter().map(|option| option.to_select_option()).collect(),
			open_menu,
		};
		Self::render_menu(
			SelectId::AddEffect,
			trigger,
			setup,
			move |main_window, index, cx| {
				if let Some(option) = options.get(index) {
					main_window.add_effect(*option, cx);
				}
			},
			window,
			cx,
		)
		.flex_none()
	}

	fn add_effect(&mut self, option: AddOption, cx: &mut Context<Self>) {
		let added = match option {
			AddOption::BuiltIn(kind) => self.controller.add_effect(kind),
			AddOption::Plugin => {
				Self::open_plugin_file(cx);
				None
			},
			AddOption::Paste => {
				let copied = cx
					.read_from_clipboard()
					.and_then(|contents| contents.text())
					.unwrap_or_default();
				self.controller.paste_effects(&copied).first().copied()
			},
		};
		if let Some(key) = added {
			self.show_effect(key);
		}
	}

	/// Expands the effect, and scrolls to it once its place is known.
	pub(super) fn show_effect(&mut self, key: EffectKey) {
		self.set_expanded(key, true);
		self.effect_to_show = Some(key);
	}

	/// The effects in their order, from the input to the output.
	pub(super) fn render_effects(
		&mut self,
		views: &[EffectView],
		width: Pixels,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Div {
		let is_processing = self.controller.is_processing();
		let sections: Vec<_> = views
			.iter()
			.map(|view| self.render_effect(view, width, window, cx))
			.collect();
		div()
			.flex()
			.flex_col()
			.when(!is_processing, |list| {
				list.child(
					notice(
						"processing-off",
						"Processing is off. The output is the dry signal.",
					)
					.child(
						button("turn-on-processing", "Turn on").on_click(cx.listener(
							|main_window, _, _, cx| {
								main_window.controller.set_processing(true);
								cx.notify();
							},
						)),
					),
				)
			})
			.when(views.is_empty(), |list| {
				list.child(
					div().p(theme::PANE_PADDING).child(heading("No effects")).child(
						muted_text(
							"The output is the mixed input. Add an effect to change it.",
						),
					),
				)
			})
			.children(sections)
	}
}
