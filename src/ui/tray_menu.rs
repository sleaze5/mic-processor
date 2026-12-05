use gpui::{
	App, ClickEvent, Context, Div, ElementId, Entity, FocusHandle, KeyDownEvent,
	SharedString, Stateful, Subscription, TitlebarOptions, Window, WindowHandle,
	WindowKind, WindowOptions, div, prelude::*, px, relative,
};

use super::controls::{icon, muted_text, switch_state};
use super::keyboard::{Control, KeyboardNavigation};
use super::{MainWindow, icons, native_window, theme, windows_text_scale};

// Mute, Processing, Monitoring, Profiles, Start with Windows, Open window, and Exit.
const FIXED_ROW_COUNT: u8 = 7;
const SEPARATOR_COUNT: f32 = 4.0;
const MAX_VISIBLE_PROFILES: usize = 10;

pub fn open(
	main_window: Entity<MainWindow>,
	previous: Option<WindowHandle<TrayMenu>>,
	cx: &mut App,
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
		.ok()?;
	// The menu cannot be closed yet.
	let _ = menu.update(cx, |menu, window, cx| menu.show(window, cx));
	Some(menu)
}

pub struct TrayMenu {
	main_window: Entity<MainWindow>,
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
		window.focus(&focus);
		let main_window_changes = cx.observe(&main_window, |_, _, cx| cx.notify());
		let activation = cx.observe_window_activation(window, |_, window, _| {
			if !window.is_window_active() {
				window.remove_window();
			}
		});
		Self {
			main_window,
			focus,
			_main_window_changes: main_window_changes,
			_activation: activation,
		}
	}

	#[expect(
		clippy::cast_possible_truncation,
		reason = "A menu is smaller than 32767 pixels, and the cast saturates."
	)]
	fn show(&self, window: &Window, cx: &App) {
		let main_window = self.main_window.read(cx);
		let profile_count = main_window.controller.profile_names().len();
		let row_count =
			usize::from(FIXED_ROW_COUNT) + profile_count.min(MAX_VISIBLE_PROFILES);
		let rem_size = window.rem_size();
		let frame = (theme::TRAY_MENU_PADDING + theme::LINE_WIDTH) * 2.0;
		let separators =
			(theme::TRAY_MENU_PADDING * 2.0 + theme::LINE_WIDTH) * SEPARATOR_COUNT;
		let height = theme::MENU_ROW_HEIGHT.to_pixels(rem_size) * row_count as f32
			+ separators
			+ frame;
		let width = theme::TRAY_MENU_WIDTH.to_pixels(rem_size);
		if let Some(tray) = &main_window.tray
			&& let Some(handle) = native_window(window)
		{
			let (width, height) = (f32::from(width.ceil()), f32::from(height.ceil()));
			tray.show_menu(handle, width as i16, height as i16);
		}
	}

	fn follow_key(event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
		match event.keystroke.key.as_str() {
			"escape" => window.remove_window(),
			"down" => window.focus_next(),
			"up" => window.focus_prev(),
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

	fn render_profiles(&self, icon_font: &SharedString, cx: &App) -> Stateful<Div> {
		let controller = &self.main_window.read(cx).controller;
		let rows = controller.profile_names().iter().map(|name| {
			let is_current = name == controller.profile_name();
			let id = SharedString::from(format!("tray-profile-{name}"));
			let name = name.clone();
			row(id, name.clone(), |row| {
				row.when(is_current, |row| {
					row.child(icon(icon_font, icons::CHECK, theme::accent()))
				})
			})
			.on_click(self.change(move |main_window| {
				if !is_current {
					main_window.select_profile(&name);
				}
			}))
		});
		div()
			.id("tray-profiles")
			.flex()
			.flex_col()
			.flex_1()
			.min_h_0()
			.overflow_y_scroll()
			.children(rows)
	}
}

impl Render for TrayMenu {
	fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
		let main_window = self.main_window.read(cx);
		let icon_font = main_window.icon_font.clone();
		let controller = &main_window.controller;
		let is_processing = controller.is_processing();
		let is_monitoring = controller.is_monitoring();
		let has_monitor_problem = controller.monitor_problem().is_some();
		let processing = row("tray-processing", "Processing", |row| {
			row.child(switch_state(is_processing))
		})
		.on_click(self.change(move |main_window| {
			main_window.controller.set_processing(!is_processing);
		}));
		let monitoring = row("tray-monitoring", "Monitoring", |row| {
			row.child(
				div()
					.flex()
					.items_center()
					.gap_2()
					.when(has_monitor_problem, |state| {
						state.child(icon(&icon_font, icons::WARNING, theme::warning()))
					})
					.child(switch_state(is_monitoring)),
			)
		})
		.on_click(self.change(move |main_window| {
			main_window.controller.set_monitoring(!is_monitoring);
		}));
		let is_output_muted = controller.is_output_muted();
		let output_mute = row("tray-output-mute", "Mute", |row| {
			row.child(switch_state(is_output_muted))
		})
		.on_click(self.change(move |main_window| {
			main_window.controller.set_output_muted(!is_output_muted);
		}));
		let profiles = self.render_profiles(&icon_font, cx);
		let starts_with_windows = controller.starts_with_windows();
		let startup = row("tray-startup", "Start with Windows", |row| {
			row.child(switch_state(starts_with_windows))
		})
		.on_click(self.change(move |main_window| {
			main_window.controller.set_start_with_windows(!starts_with_windows);
		}));
		let open_window = row("tray-open", "Open window", |row| row).on_click(
			cx.listener(|menu, _, window, cx| {
				if let Some(tray) = &menu.main_window.read(cx).tray {
					tray.open_main_window();
				}
				window.remove_window();
			}),
		);
		let exit = row("tray-exit", "Exit", |row| row).on_click(cx.listener(
			|menu, _, window, cx| {
				if let Some(tray) = &menu.main_window.read(cx).tray {
					tray.exit();
				}
				window.remove_window();
			},
		));
		div()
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
			.p(theme::TRAY_MENU_PADDING)
			.bg(theme::overlay())
			.border_1()
			.border_color(theme::border_strong())
			.text_color(theme::text())
			.line_height(relative(theme::LINE_HEIGHT))
			.child(output_mute)
			.child(separator())
			.child(processing)
			.child(monitoring)
			.child(separator())
			.child(
				div()
					.flex()
					.flex_none()
					.items_center()
					.h(theme::MENU_ROW_HEIGHT)
					.px_2()
					.child(muted_text("Profile")),
			)
			.child(profiles)
			.child(separator())
			.child(startup)
			.child(separator())
			.child(open_window)
			.child(exit)
	}
}

fn row(
	id: impl Into<ElementId>,
	label: impl Into<SharedString>,
	trailing: impl FnOnce(Stateful<Div>) -> Stateful<Div>,
) -> Control {
	let label = label.into();
	Control::new(id, |row| {
		trailing(
			row.flex()
				.flex_none()
				.items_center()
				.justify_between()
				.gap_2()
				.h(theme::MENU_ROW_HEIGHT)
				.px_2()
				.rounded(theme::RADIUS)
				.text_xs()
				.cursor_pointer()
				.hover(|row| row.bg(theme::hover()))
				.active(|row| row.bg(theme::selected()))
				.child(div().min_w_0().truncate().child(label)),
		)
	})
}

fn separator() -> Div {
	div()
		.flex_none()
		.h(theme::LINE_WIDTH)
		.my(theme::TRAY_MENU_PADDING)
		.bg(theme::border_strong())
}
