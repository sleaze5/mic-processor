use gpui::{AnyElement, Context, Div, Role, div, prelude::*};
use mic_processor::profiles::is_default;

use super::controls::{disabled_control, heading, text_button};
use super::help::Help;
use super::keyboard::Control;
use super::profile_forms::ProfileAction;
use super::{MainWindow, theme};
use crate::app::{ExportScope, RouteController};

impl MainWindow {
	/// Every profile, and every action on the selected one.
	pub(super) fn render_profile_bar(&self, cx: &Context<Self>) -> Div {
		let names = self.controller.profile_names();
		let current = self.controller.profile_name();
		let tabs = names.iter().map(|name| {
			let is_selected = name == current;
			let profile_name = name.clone();
			Control::new(
				format!("profile-{name}"),
				Role::Tab,
				name.clone(),
				|tab| {
					tab.aria_selected(is_selected)
						.flex()
						.flex_none()
						.items_center()
						.h(theme::PROFILE_BAR_HEIGHT)
						.max_w(theme::PROFILE_TAB_MAX_WIDTH)
						.px_3p5()
						.cursor_pointer()
						.child(div().truncate().child(name.clone()))
						.map(|tab| {
							if is_selected {
								tab.bg(theme::row_selected()).child(
									div()
										.absolute()
										.left_0()
										.right_0()
										.bottom_0()
										.h(theme::SELECTION_BAR_WIDTH)
										.bg(theme::accent()),
								)
							} else {
								tab.text_color(theme::text_muted())
							}
						})
						// Also for the selected tab, because GPUI follows the pointer
						// only while an element has a hover style.
						.hover(|tab| {
							tab.text_color(theme::text()).bg(if is_selected {
								theme::row_selected()
							} else {
								theme::row_hover()
							})
						})
				},
			)
			.focus_inside()
			.help(Help::new(
				name.clone(),
				"A profile holds the effects with their values. The devices and the channel mix are the same for every profile.",
			))
			.on_click(cx.listener(move |main_window, _, _, cx| {
				if !is_selected {
					main_window.select_profile(&profile_name);
				}
				cx.notify();
			}))
		});
		div()
			.flex()
			.flex_none()
			.flex_wrap()
			.items_center()
			.justify_between()
			.gap_x_4()
			.pl(theme::PANE_PADDING)
			.pr_1()
			.border_b_1()
			.border_color(theme::separator())
			.child(
				div()
					.flex()
					.flex_1()
					.min_w(theme::PROFILE_TABS_MIN_WIDTH)
					.items_center()
					.gap_3()
					.child(heading("Profile"))
					.child(
						div()
							.id("profile-tabs")
							.track_scroll(&self.profile_scroll)
							.flex()
							.flex_1()
							.flex_wrap()
							.min_w_0()
							.max_h(theme::PROFILE_TABS_MAX_HEIGHT)
							.overflow_y_scroll()
							.children(tabs),
					),
			)
			.child(self.render_profile_actions(cx))
	}

	fn render_profile_actions(&self, cx: &Context<Self>) -> Div {
		let is_default = is_default(self.controller.profile_name());
		let create = |id: &'static str,
		              label: &'static str,
		              help: &'static str,
		              create: fn(&mut RouteController)| {
			text_button(id, label).help(Help::new(label, help)).on_click(cx.listener(
				move |main_window, _, _, cx| {
					main_window.create_profile_with(create, cx);
				},
			))
		};
		let form = |action: ProfileAction, label: &'static str, help: &'static str| {
			let is_open = self.is_profile_form_open(action);
			text_button(label, label).help(Help::new(label, help)).on_click(
				cx.listener(move |main_window, _, window, cx| {
					if is_open {
						main_window.profile_form = None;
						cx.notify();
					} else {
						main_window.open_profile_form(action, window, cx);
					}
				}),
			)
		};
		let form_of_own_profile = |action, label, help, reason| -> AnyElement {
			if !is_default {
				return form(action, label, help).into_any_element();
			}
			disabled_control(label, Role::Button, label, reason, |control| {
				control.px_2p5().child(label)
			})
			.into_any_element()
		};
		let separator = div()
			.flex_none()
			.w(theme::LINE_WIDTH)
			.h(theme::ICON_SIZE)
			.mx_1()
			.bg(theme::field_border());
		div()
			.flex()
			.flex_wrap()
			.items_center()
			.min_h(theme::PROFILE_BAR_HEIGHT)
			.child(create(
				"profile-create",
				"Create",
				"Adds a profile without effects and selects it.",
				RouteController::create_profile,
			))
			.child(create(
				"profile-duplicate",
				"Duplicate",
				"Adds a copy of the selected profile and selects it.",
				RouteController::duplicate_profile,
			))
			.child(form_of_own_profile(
				ProfileAction::Rename,
				"Rename",
				"Changes the name of the selected profile.",
				"The default profile keeps its name.",
			))
			.child(form(
				ProfileAction::Reset,
				"Reset",
				"Removes every effect of the selected profile. It asks first.",
			))
			.child(form_of_own_profile(
				ProfileAction::Delete,
				"Delete",
				"Deletes the selected profile. It asks first.",
				"Nobody can delete the default profile.",
			))
			.child(separator)
			.child(form(
				ProfileAction::Import,
				"Import",
				"Adds profiles from files or from copied JSON.",
			))
			.child(form(
				ProfileAction::Export(ExportScope::Current),
				"Export",
				"Saves or copies one profile or all of them as JSON.",
			))
	}
}
