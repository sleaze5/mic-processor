use std::time::Instant;

use gpui::{
	App, AsyncApp, ClickEvent, Context, Div, ElementId, Entity, FocusHandle,
	KeyDownEvent, Pixels, Rgba, Role, SharedString, Stateful, Subscription,
	TitlebarOptions, Window, WindowHandle, WindowKind, WindowOptions, div, prelude::*,
	px, relative,
};
use mic_processor::profiles::ProfileEffect;

use super::assets::Icon;
use super::controls::{icon, selection_bar, small_text, switch_state};
use super::keyboard::{Control, KeyboardNavigation};
use super::meter::{DisplayedLevel, decibel_text, level_bar};
use super::theme::tray_menu as metrics;
use super::{MainWindow, native_window, tabular_digits, theme, windows_text_scale};

const MAX_VISIBLE_PROFILES: usize = 10;
/// A longer chain ends with the number of its other effects.
const MAX_CHAIN_ICONS: usize = 7;
/// Mute, Processing, and Monitoring, and then Start with Windows, Open window, and Exit.
const FIXED_ROW_COUNT: usize = 6;
const LEVEL_COUNT: f32 = 2.0;
const GROUP_COUNT: f32 = 4.0;

pub async fn open(
	main_window: Entity<MainWindow>,
	previous: Option<WindowHandle<TrayMenu>>,
	cx: &mut AsyncApp,
) -> Option<WindowHandle<TrayMenu>> {
	if let Some(previous) = previous {
		// The previous menu is usually closed already.
		let _ = previous.update(cx, |_, window, _| window.remove_window());
	}
	let options = WindowOptions {
		kind: WindowKind::PopUp,
		// The tray shows the window once it has a place.
		show: false,
		focus: false,
		is_resizable: false,
		titlebar: Some(TitlebarOptions::default()),
		..WindowOptions::default()
	};
	let menu = cx
		.open_window(options, |window, cx| {
			cx.new(|cx| TrayMenu::new(main_window, window, cx))
		})
		.await
		.ok()?;
	// The menu cannot be closed yet.
	let _ = menu.update(cx, |menu, window, cx| menu.show(window, cx));
	Some(menu)
}

/// A profile with the effects of its chain, which its row draws.
struct ProfileRow {
	name: SharedString,
	effects: Vec<(Icon, bool)>,
}

pub struct TrayMenu {
	main_window: Entity<MainWindow>,
	profiles: Vec<ProfileRow>,
	last_frame: Instant,
	focus: FocusHandle,
	_main_window_changes: Subscription,
	_activation: Subscription,
}

impl TrayMenu {
	fn new(
		main_window: Entity<MainWindow>,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Self {
		window.set_rem_size(px(theme::BASE_TEXT_SIZE * windows_text_scale()));
		let focus = cx.focus_handle();
		window.focus(&focus, cx);
		let main_window_changes = cx.observe(&main_window, |_, _, cx| cx.notify());
		let activation = cx.observe_window_activation(window, |_, window, _| {
			if !window.is_window_active() {
				window.remove_window();
			}
		});
		let controller = &main_window.read(cx).controller;
		let profiles = controller
			.profile_names()
			.iter()
			.zip(controller.profile_chains())
			.map(|(name, effects)| ProfileRow {
				name: name.clone().into(),
				effects: effects.iter().map(effect_icon).collect(),
			})
			.collect();
		Self {
			main_window,
			profiles,
			last_frame: Instant::now(),
			focus,
			_main_window_changes: main_window_changes,
			_activation: activation,
		}
	}

	fn height(&self, rem_size: Pixels) -> Pixels {
		let row_count = FIXED_ROW_COUNT + self.profiles.len().min(MAX_VISIBLE_PROFILES);
		let content = metrics::LEVEL_HEIGHT * LEVEL_COUNT
			+ metrics::LABEL_HEIGHT
			+ metrics::ROW_HEIGHT * row_count as f32
			+ metrics::PADDING * (2.0 * GROUP_COUNT);
		content.to_pixels(rem_size)
			+ theme::LINE_WIDTH * (GROUP_COUNT - 1.0)
			+ metrics::BORDER_WIDTH * 2.0
	}

	#[expect(
		clippy::cast_possible_truncation,
		reason = "A menu is smaller than 32767 pixels, and the cast saturates."
	)]
	fn show(&self, window: &Window, cx: &App) {
		let rem_size = window.rem_size();
		let width = f32::from(metrics::WIDTH.to_pixels(rem_size).ceil());
		let height = f32::from(self.height(rem_size).ceil());
		if let Some(tray) = &self.main_window.read(cx).tray
			&& let Some(handle) = native_window(window)
		{
			tray.show_menu(handle, width as i16, height as i16);
		}
	}

	/// The levels move as long as the menu shows, also while the main window is hidden.
	fn follow_levels(&mut self, window: &Window, cx: &mut Context<Self>) {
		let now = Instant::now();
		let seconds = now.duration_since(self.last_frame).as_secs_f32();
		self.last_frame = now;
		let is_running = self.main_window.update(cx, |main_window, _| {
			if !main_window.is_drawing_frames() {
				main_window.follow_levels(seconds);
			}
			main_window.controller.engine().is_some()
		});
		if is_running {
			window.request_animation_frame();
		}
	}

	fn follow_key(event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
		match event.keystroke.key.as_str() {
			"escape" => window.remove_window(),
			"down" => window.focus_next(cx),
			"up" => window.focus_prev(cx),
			_ => return,
		}
		cx.global_mut::<KeyboardNavigation>().show_focus();
		cx.stop_propagation();
		cx.notify();
	}

	fn change(
		&self,
		change: impl Fn(&mut MainWindow) + 'static,
	) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
		let main_window = self.main_window.clone();
		move |_, _, cx| {
			main_window.update(cx, |main_window, cx| {
				change(main_window);
				cx.notify();
			});
		}
	}

	fn render_levels(&self, cx: &App) -> Div {
		let main_window = self.main_window.read(cx);
		let [input, output] = main_window.displayed_levels;
		// Green is what others hear.
		let output_color = if main_window.controller.is_output_muted() {
			theme::input_signal()
		} else {
			theme::accent()
		};
		group().child(level_row("In", input, theme::input_signal())).child(level_row(
			"Out",
			output,
			output_color,
		))
	}

	fn render_switches(&self, cx: &App) -> Div {
		let controller = &self.main_window.read(cx).controller;
		let is_muted = controller.is_output_muted();
		let is_processing = controller.is_processing();
		let is_monitoring = controller.is_monitoring();
		let shortcut = controller.settings().mute_shortcut.as_ref().map(|shortcut| {
			small_text(shortcut.to_string()).text_color(theme::text_low())
		});
		let problem = controller
			.monitor_problem()
			.map(|_| icon(Icon::Warning, theme::ICON_SIZE, theme::warning()));
		group()
			.child(switch_row("Mute", is_muted, theme::danger(), shortcut).on_click(
				self.change(move |main_window| {
					main_window.controller.set_output_muted(!is_muted);
				}),
			))
			.child(
				switch_row("Processing", is_processing, theme::accent(), None::<Div>)
					.on_click(self.change(move |main_window| {
						main_window.controller.set_processing(!is_processing);
					})),
			)
			.child(
				switch_row("Monitoring", is_monitoring, theme::accent(), problem)
					.on_click(self.change(move |main_window| {
						main_window.controller.set_monitoring(!is_monitoring);
					})),
			)
	}

	fn render_profiles(&self, cx: &App) -> Div {
		let current = self.main_window.read(cx).controller.profile_name();
		let rows = self.profiles.iter().map(|profile| {
			let is_current = profile.name == current;
			let name = profile.name.clone();
			let color = if is_current { theme::text() } else { theme::text_muted() };
			let id = SharedString::from(format!("tray-profile-{name}"));
			row(id, Role::MenuItemRadio, name.clone(), |row| {
				row.aria_selected(is_current)
					.text_color(color)
					.when(is_current, |row| {
						row.bg(theme::row_selected()).child(selection_bar())
					})
					.child(chain_icons(&profile.effects, color))
			})
			.on_click(self.change(move |main_window| {
				if !is_current {
					main_window.select_profile(&name);
				}
			}))
		});
		group()
			.flex_1()
			.min_h_0()
			.child(
				small_text("Profile")
					.flex()
					.flex_none()
					.items_center()
					.h(metrics::LABEL_HEIGHT)
					.px(metrics::ROW_PADDING)
					.text_color(theme::text_low()),
			)
			.child(
				div()
					.id("tray-profiles")
					.flex()
					.flex_col()
					.flex_1()
					.min_h_0()
					.overflow_y_scroll()
					.children(rows),
			)
	}

	fn render_app_rows(&self, cx: &Context<Self>) -> Div {
		let starts_with_windows =
			self.main_window.read(cx).controller.starts_with_windows();
		let startup = switch_row(
			"Start with Windows",
			starts_with_windows,
			theme::accent(),
			None::<Div>,
		)
		.on_click(self.change(move |main_window| {
			main_window.controller.set_start_with_windows(!starts_with_windows);
		}));
		let open_window = row("tray-open", Role::MenuItem, "Open window", |row| row)
			.on_click(cx.listener(|menu, _, window, cx| {
				if let Some(tray) = &menu.main_window.read(cx).tray {
					tray.open_main_window();
				}
				window.remove_window();
			}));
		let exit = row("tray-exit", Role::MenuItem, "Exit", |row| row).on_click(
			cx.listener(|menu, _, window, cx| {
				if let Some(tray) = &menu.main_window.read(cx).tray {
					tray.exit();
				}
				window.remove_window();
			}),
		);
		group().child(startup).child(open_window).child(exit)
	}
}

impl Render for TrayMenu {
	fn render(
		&mut self,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> impl IntoElement {
		self.follow_levels(window, cx);
		div()
			.id("tray-menu")
			.role(Role::Menu)
			.track_focus(&self.focus)
			.on_key_down(cx.listener(|_, event, window, cx| {
				Self::follow_key(event, window, cx);
			}))
			.capture_any_mouse_down(|_, _, cx| {
				cx.global_mut::<KeyboardNavigation>().hide_focus();
			})
			.size_full()
			.flex()
			.flex_col()
			.bg(theme::menu_background())
			.border(metrics::BORDER_WIDTH)
			.border_color(theme::menu_border())
			.text_color(theme::text())
			.text_size(theme::TEXT_BODY)
			.font_family(theme::FONT)
			.font_features(tabular_digits())
			.font_weight(theme::WEIGHT_TEXT)
			.line_height(relative(theme::LINE_HEIGHT))
			.child(self.render_levels(cx))
			.child(separator())
			.child(self.render_switches(cx))
			.child(separator())
			.child(self.render_profiles(cx))
			.child(separator())
			.child(self.render_app_rows(cx))
	}
}

fn effect_icon(effect: &ProfileEffect) -> (Icon, bool) {
	let icon = match effect {
		ProfileEffect::BuiltIn(effect) => effect.kind.into(),
		ProfileEffect::Plugin(_) => Icon::Plugin,
	};
	(icon, effect.is_bypassed())
}

/// The chain of a profile as small icons. An effect that is off is dim.
fn chain_icons(effects: &[(Icon, bool)], color: Rgba) -> Div {
	let hidden_count = effects.len().saturating_sub(MAX_CHAIN_ICONS);
	let icons = effects.iter().take(MAX_CHAIN_ICONS).map(|(name, is_bypassed)| {
		let opacity = if *is_bypassed { theme::INACTIVE_OPACITY } else { 1.0 };
		icon(*name, theme::SMALL_ICON_SIZE, color).opacity(opacity)
	});
	div()
		.flex()
		.flex_none()
		.items_center()
		.gap_0p5()
		.children(icons)
		.when(hidden_count > 0, |icons| {
			icons.child(small_text(format!("+{hidden_count}")).ml_1())
		})
}

fn level_row(name: &'static str, level: DisplayedLevel, color: Rgba) -> Div {
	div()
		.flex()
		.flex_none()
		.items_center()
		.gap_2()
		.h(metrics::LEVEL_HEIGHT)
		.px(metrics::ROW_PADDING)
		.text_size(theme::TEXT_SMALL)
		.child(
			div()
				.flex_none()
				.w(metrics::LEVEL_NAME_WIDTH)
				.text_color(theme::text_muted())
				.child(name),
		)
		.child(level_bar(level, color).flex_1())
		.child(
			div()
				.flex()
				.flex_none()
				.justify_end()
				.w(metrics::LEVEL_TEXT_WIDTH)
				.child(decibel_text(level.held_peak)),
		)
}

fn switch_row(
	label: &'static str,
	is_on: bool,
	on_color: Rgba,
	detail: Option<impl IntoElement>,
) -> Control {
	row(label, Role::MenuItemCheckBox, label, |row| {
		row.aria_toggled(is_on.into()).child(
			div()
				.flex()
				.flex_none()
				.items_center()
				.gap_2p5()
				.children(detail)
				.child(switch_state(is_on, on_color)),
		)
	})
}

fn row(
	id: impl Into<ElementId>,
	role: Role,
	label: impl Into<SharedString>,
	trailing: impl FnOnce(Stateful<Div>) -> Stateful<Div>,
) -> Control {
	let label = label.into();
	Control::new(id, role, label.clone(), |row| {
		trailing(
			row.flex()
				.flex_none()
				.items_center()
				.justify_between()
				.gap_2()
				.h(metrics::ROW_HEIGHT)
				.px(metrics::ROW_PADDING)
				.cursor_pointer()
				.hover(|row| row.bg(theme::row_selected()))
				.active(|row| row.bg(theme::row_pressed()))
				.child(div().min_w_0().truncate().child(label)),
		)
	})
	.focus_inside()
}

fn group() -> Div {
	div().flex().flex_none().flex_col().py(metrics::PADDING)
}

fn separator() -> Div {
	div().flex_none().h(theme::LINE_WIDTH).bg(theme::separator())
}
