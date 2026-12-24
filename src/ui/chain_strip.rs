use gpui::{AnyElement, Context, Div, Pixels, Role, Window, div, prelude::*, px};
use mic_processor::dsp::{EffectCategory, EffectKind};

use super::assets::Icon;
use super::controls::{
	MenuSetup, SelectOption, button, heading, icon, muted_text, notice, small_text,
};
use super::effect_drag::{DraggedEffect, DropPlace};
use super::effect_section::{EffectContent, EffectView};
use super::help::Help;
use super::keyboard::Control;
use super::meter::level_bar;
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
	/// The effects in their order, from the input to the output.
	pub(super) fn render_chain_strip(
		&self,
		views: &[EffectView],
		window: &Window,
		cx: &Context<Self>,
	) -> Div {
		let current = self.current_effect(views);
		let nodes: AnyElement =
			if views.is_empty() {
				div()
					.flex()
					.flex_col()
					.flex_1()
					.justify_center()
					.min_h(theme::CHAIN_NODE_HEIGHT)
					.child(heading("No effects"))
					.child(muted_text(
						"The output is the mixed input. Add an effect to change it.",
					))
					.into_any_element()
			} else {
				div()
					.id("chain-strip")
					.track_scroll(&self.strip_scroll)
					.flex()
					.flex_1()
					.flex_wrap()
					.min_w_0()
					.gap_y_1p5()
					.max_h(theme::CHAIN_STRIP_MAX_HEIGHT)
					.overflow_y_scroll()
					.children(views.iter().map(|view| {
						self.render_node(view, current == Some(view.key), cx)
					}))
					.into_any_element()
			};
		div()
			.flex()
			.flex_none()
			.items_start()
			.gap_2p5()
			.px(theme::PANE_PADDING)
			.py_2p5()
			.border_b_1()
			.border_color(theme::separator())
			.child(nodes)
			.child(self.render_add_effect(window, cx))
	}

	fn render_node(
		&self,
		view: &EffectView,
		is_current: bool,
		cx: &Context<Self>,
	) -> Div {
		let key = view.key;
		let color = if view.is_bypassed { theme::text_low() } else { theme::text() };
		let name = Control::new(
			key.element_id("strip-name"),
			Role::Button,
			view.name.clone(),
			|name| {
				name.flex()
					.items_center()
					.gap_2()
					.rounded(theme::RADIUS)
					.child(icon(view.icon, theme::ICON_SIZE, color))
					.child(
						div()
							.flex_1()
							.min_w_0()
							.truncate()
							.text_color(color)
							.child(view.name.clone()),
					)
			},
		)
		.help(Help::new(
			view.name.clone(),
			"Shows the controls of the effect below. Drag the effect to move it in the chain.",
		))
		.on_click(cx.listener(move |main_window, _, _, cx| {
			main_window.show_effect(key);
			cx.notify();
		}));
		let (background, border) = if is_current {
			(theme::option_selected(), theme::option_selected_border())
		} else {
			(theme::field(), theme::field_border())
		};
		let node = div()
			.id(key.element_id("node"))
			.relative()
			.flex()
			.flex_1()
			.min_w_0()
			.flex_col()
			.justify_between()
			.h(theme::CHAIN_NODE_HEIGHT)
			.px_2p5()
			.pt(theme::CHAIN_NODE_PADDING)
			.pb(theme::CHAIN_NODE_PADDING)
			.border_1()
			.border_color(border)
			.rounded(theme::RADIUS)
			.bg(background)
			.hover(|node| node.border_color(theme::field_border_hover()))
			.cursor_grab()
			.on_click(cx.listener(move |main_window, _, _, cx| {
				main_window.show_effect(key);
				cx.notify();
			}))
			.on_drag(DraggedEffect::new(view), |dragged, _, _, cx| dragged.preview(cx))
			.child(name)
			.child(
				div()
					.flex()
					.items_center()
					.gap_2()
					.child(self.render_node_level(view).flex_1())
					.child(Self::render_effect_switch(view, DropPlace::Strip, cx)),
			);
		let node = self.follow_drop(node, DropPlace::Strip, view, cx);
		div()
			.flex()
			.flex_grow(1.0)
			.items_center()
			.flex_basis(theme::CHAIN_NODE_MIN_WIDTH)
			.max_w(theme::CHAIN_NODE_MAX_WIDTH)
			.when(view.index > 0, |place| {
				place.child(
					div()
						.flex_none()
						.w(theme::CHAIN_LINE_WIDTH)
						.h(theme::LINE_WIDTH)
						.bg(theme::field_border_hover()),
				)
			})
			.child(node)
	}

	/// A plugin does not report its level, so its node shows its format.
	fn render_node_level(&self, view: &EffectView) -> Div {
		match &view.content {
			EffectContent::BuiltIn(_) => {
				let levels = self.displayed_effects.get(&view.key).copied();
				let color = if view.is_bypassed {
					theme::input_signal_dim()
				} else {
					theme::accent()
				};
				level_bar(levels.unwrap_or_default().output, color)
			},
			EffectContent::Plugin(plugin) => {
				let format = plugin.format.map_or("Plugin", |format| format.name());
				small_text(format).text_color(theme::text_low())
			},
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
					.h(theme::CHAIN_NODE_HEIGHT)
					.px_3()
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

	/// Scrolls to the effect once its place is known.
	pub(super) fn show_effect(&mut self, key: EffectKey) {
		self.current_effect = Some(key);
		self.effect_to_show = Some(key);
	}

	/// The effect that the user chose in the strip, or the one at the top of the list.
	fn current_effect(&self, views: &[EffectView]) -> Option<EffectKey> {
		self.current_effect
			.filter(|key| views.iter().any(|view| view.key == *key))
			.or_else(|| {
				let list = self.center_scroll.bounds();
				let reading_line = list.top() + list.size.height / 3.0;
				let is_above_line = |view: &&EffectView| {
					self.effect_bounds.get(&view.key).is_some_and(|bounds| {
						bounds.get().size.height > px(0.0)
							&& bounds.get().top() <= reading_line
					})
				};
				views.iter().rfind(is_above_line).map(|view| view.key)
			})
	}

	/// The effects with every control, below each other.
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
			.children(sections)
	}
}
