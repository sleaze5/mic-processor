mod chain_panel;
mod channel_mix_panel;
mod controls;
mod diagnostics_panel;
mod effect_card;
mod effect_drag;
mod equalizer_editor;
mod formats;
mod icons;
mod input_panel;
mod keyboard;
mod meter;
mod monitoring_panel;
mod mute_overlay;
mod mute_shortcut;
mod output_panel;
mod parameter_controls;
mod profile_panel;
mod route_notice;
mod signal_dock;
mod spectrum;
mod text_field;
mod theme;
mod title_bar;
mod transfer_curve;
mod tray_menu;
mod waveform;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
	App, Application, Bounds, Context, FocusHandle, Pixels, ScrollHandle, SharedString,
	Subscription, Task, TitlebarOptions, Window, WindowBounds, WindowOptions, div,
	point, prelude::*, px, relative, size,
};
use mic_processor::engine::{SignalLevel, Spectra};
use mic_processor::settings::SignalView;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::UI::ViewManagement::UISettings;

use crate::startup;
use crate::app::{RouteController, RouteStatus};
use crate::chain_editor::EffectKey;
use crate::shortcut_hook::ShortcutHook;
use crate::tray::{Tray, WindowHandle};
use mute_shortcut::ShortcutRecorder;
use controls::{OpenMenu, SelectEvent};
use effect_card::DisplayedEffect;
use equalizer_editor::BandId;
use keyboard::KeyboardNavigation;
use parameter_controls::{ParameterId, ValueEdit};
use profile_panel::ProfileForm;
use signal_dock::UsageReadout;
use spectrum::DisplayedSpectrum;
use title_bar::{TitleBarStatus, title_bar};
use waveform::WaveformHistory;

const POLL_INTERVAL: Duration = Duration::from_millis(33);
// A window that drew a frame this recently draws the next one on its own.
const FRAME_TIMEOUT: Duration = Duration::from_millis(100);
const PEAK_FALL_DECIBELS_PER_SECOND: f32 = 20.0;
const RMS_TIME_CONSTANT_SECONDS: f32 = 0.1;
const PEAK_HOLD_SECONDS: f32 = 1.5;
const CLIP_HOLD_SECONDS: f32 = 2.0;

// Fits the input and output cards side by side.
const DEFAULT_WINDOW_WIDTH: Pixels = px(960.0);
const DEFAULT_WINDOW_HEIGHT: Pixels = px(900.0);
// Leaves room for the taskbar on a small display.
const DISPLAY_MARGIN: Pixels = px(96.0);

pub fn run() {
	Application::new().run(|cx: &mut App| {
		let display_height = cx
			.primary_display()
			.map_or(DEFAULT_WINDOW_HEIGHT, |display| display.bounds().size.height);
		let height = DEFAULT_WINDOW_HEIGHT.min(display_height - DISPLAY_MARGIN);
		let bounds = Bounds::centered(None, size(DEFAULT_WINDOW_WIDTH, height), cx);
		let is_shown = !startup::is_started_minimized();
		let options = WindowOptions {
			window_bounds: Some(WindowBounds::Windowed(bounds)),
			show: is_shown,
			focus: is_shown,
			window_min_size: Some(size(px(560.0), px(560.0))),
			titlebar: Some(TitlebarOptions {
				title: Some(mic_processor::metadata::DISPLAY_NAME.into()),
				appears_transparent: true,
				traffic_light_position: Some(point(px(0.0), px(0.0))),
			}),
			..WindowOptions::default()
		};
		if cx
			.open_window(options, |window, cx| cx.new(|cx| MainWindow::new(window, cx)))
			.is_err()
		{
			cx.quit();
			return;
		}
		cx.on_window_closed(|cx| {
			if cx.windows().is_empty() {
				cx.quit();
			}
		})
		.detach();
		cx.activate(is_shown);
	});
}

#[expect(clippy::cast_possible_truncation, reason = "the scale is from 1 to 2.25")]
fn windows_text_scale() -> f32 {
	UISettings::new()
		.and_then(|settings| settings.TextScaleFactor())
		.map_or(1.0, |scale| scale as f32)
}

fn native_handle(window: &Window) -> Option<WindowHandle> {
	match HasWindowHandle::window_handle(window).ok()?.as_raw() {
		RawWindowHandle::Win32(handle) => Some(WindowHandle(handle.hwnd.get())),
		_ => None,
	}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SelectId {
	Input,
	Output,
	DefaultMicrophone,
	BlockSize,
	Monitor,
	AddEffect,
	ChannelMix,
	Profile,
	Preset(EffectKey),
	Parameter(ParameterId),
}

#[derive(Clone, Copy, Debug, Default)]
struct DisplayedLevel {
	peak: f32,
	rms: f32,
	held_peak: f32,
	hold_seconds_left: f32,
	clip_seconds_left: f32,
}

impl DisplayedLevel {
	fn follow(self, measured: SignalLevel, seconds: f32) -> Self {
		let peak_fall = decibels_to_factor(-PEAK_FALL_DECIBELS_PER_SECOND * seconds);
		let (held_peak, hold_seconds_left) = if measured.peak >= self.held_peak {
			(measured.peak, PEAK_HOLD_SECONDS)
		} else if self.hold_seconds_left > 0.0 {
			(self.held_peak, self.hold_seconds_left - seconds)
		} else {
			(self.held_peak * peak_fall, 0.0)
		};
		let rms_share = 1.0 - (-seconds / RMS_TIME_CONSTANT_SECONDS).exp();
		Self {
			held_peak,
			hold_seconds_left,
			peak: measured.peak.max(self.peak * peak_fall),
			rms: self.rms + (measured.rms - self.rms) * rms_share,
			clip_seconds_left: if measured.peak >= 1.0 {
				CLIP_HOLD_SECONDS
			} else {
				(self.clip_seconds_left - seconds).max(0.0)
			},
		}
	}

	fn is_clipping(self) -> bool {
		self.clip_seconds_left > 0.0
	}
}

fn decibels_to_factor(decibels: f32) -> f32 {
	10_f32.powf(decibels / 20.0)
}

#[derive(Default)]
struct EffectPanels {
	expanded: HashSet<EffectKey>,
	selected_bands: HashMap<EffectKey, usize>,
	parameter_track_bounds: HashMap<ParameterId, Rc<Cell<Bounds<Pixels>>>>,
	equalizer_bounds: HashMap<EffectKey, Rc<Cell<Bounds<Pixels>>>>,
}

impl EffectPanels {
	fn forget(&mut self, key: EffectKey) {
		self.expanded.remove(&key);
		self.selected_bands.remove(&key);
		self.parameter_track_bounds
			.retain(|(parameter_key, _), _| *parameter_key != key);
		self.equalizer_bounds.remove(&key);
	}
}

struct MainWindow {
	controller: RouteController,
	displayed_levels: [DisplayedLevel; 2],
	waveform: WaveformHistory,
	spectrum: DisplayedSpectrum,
	usage: UsageReadout,
	last_frame: Option<Instant>,
	native_handle: Option<WindowHandle>,
	open_menu: Option<(SelectId, OpenMenu)>,
	focus_before_menu: Option<FocusHandle>,
	content_scroll: ScrollHandle,
	dragged_channel: Option<usize>,
	is_custom_mix: bool,
	channel_track_bounds: Vec<Rc<Cell<Bounds<Pixels>>>>,
	is_dragging_monitor_volume: bool,
	monitor_volume_track_bounds: Rc<Cell<Bounds<Pixels>>>,
	drop_gap: Option<usize>,
	effect_panels: EffectPanels,
	displayed_effects: HashMap<EffectKey, DisplayedEffect>,
	dragged_parameter: Option<ParameterId>,
	value_edit: Option<ValueEdit>,
	profile_form: Option<ProfileForm>,
	dragged_band: Option<BandId>,
	is_diagnostics_open: bool,
	// Temporary: finds why the chain card narrows when Diagnostics opens.
	measured_card_widths: Rc<RefCell<String>>,
	measured_chain_widths: Rc<RefCell<String>>,
	logged_card_widths: String,
	icon_font: SharedString,
	tray: Option<Tray>,
	shortcut_hook: Option<ShortcutHook>,
	shortcut_recorder: ShortcutRecorder,
	_refresh: Task<()>,
	_tab_navigation: Subscription,
}

impl MainWindow {
	fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
		let main_window_handle = native_handle(window);
		let tray = main_window_handle.and_then(Tray::start);
		if tray.is_some()
			&& let Some(handle) = main_window_handle
		{
			window.on_window_should_close(cx, move |_, _| {
				handle.hide();
				false
			});
		}
		let refresh = Self::start_refresh(main_window_handle, cx);
		window.set_rem_size(px(theme::BASE_TEXT_SIZE * windows_text_scale()));
		let installed_fonts = window.text_system().all_font_names();
		let icon_font = icons::FONTS
			.into_iter()
			.find(|font| installed_fonts.iter().any(|installed| installed == font))
			.unwrap_or(icons::FONTS[0]);
		let content_scroll = ScrollHandle::new();
		cx.set_global(KeyboardNavigation::new(
			Window::window_handle(window),
			content_scroll.clone(),
		));
		let this = cx.weak_entity();
		let tab_navigation = cx.intercept_keystrokes(move |event, window, cx| {
			let keystroke = &event.keystroke;
			if keystroke.key != "tab"
				|| keystroke.modifiers.control
				|| keystroke.modifiers.alt
			{
				cx.global_mut::<KeyboardNavigation>().show_focus();
				return;
			}
			cx.stop_propagation();
			if cx.global::<KeyboardNavigation>().main_window()
				== Window::window_handle(window)
			{
				// The main window may already be closed.
				let _ = this.update(cx, |main_window, cx| {
					main_window.close_menu(window);
					main_window.commit_value_edit();
					cx.notify();
				});
			}
			if keystroke.modifiers.shift {
				window.focus_prev();
			} else {
				window.focus_next();
			}
			cx.global_mut::<KeyboardNavigation>().show_focus();
		});
		let mut main_window = Self {
			controller: RouteController::new(),
			displayed_levels: [DisplayedLevel::default(); 2],
			waveform: WaveformHistory::new(),
			spectrum: DisplayedSpectrum::new(),
			usage: UsageReadout::new(),
			last_frame: None,
			native_handle: main_window_handle,
			open_menu: None,
			focus_before_menu: None,
			content_scroll,
			dragged_channel: None,
			is_custom_mix: false,
			channel_track_bounds: Vec::new(),
			is_dragging_monitor_volume: false,
			monitor_volume_track_bounds: Rc::default(),
			drop_gap: None,
			effect_panels: EffectPanels::default(),
			displayed_effects: HashMap::new(),
			dragged_parameter: None,
			value_edit: None,
			profile_form: None,
			dragged_band: None,
			is_diagnostics_open: false,
			measured_card_widths: Rc::default(),
			measured_chain_widths: Rc::default(),
			logged_card_widths: String::new(),
			icon_font: icon_font.into(),
			tray,
			shortcut_hook: ShortcutHook::start(),
			shortcut_recorder: ShortcutRecorder::new(cx.focus_handle()),
			_refresh: refresh,
			_tab_navigation: tab_navigation,
		};
		main_window.register_mute_shortcut();
		main_window
	}

	fn log_card_widths(&mut self) {
		let measured = format!(
			"{} chain parts {}",
			self.measured_card_widths.borrow(),
			self.measured_chain_widths.borrow()
		);
		if measured.is_empty() || measured == self.logged_card_widths {
			return;
		}
		let is_open = self.is_diagnostics_open;
		self.controller.log(
			"card widths",
			&[("widths", &measured), ("diagnostics_open", &is_open)],
		);
		self.logged_card_widths = measured;
	}

	fn start_refresh(
		main_window_handle: Option<WindowHandle>,
		cx: &Context<Self>,
	) -> Task<()> {
		cx.spawn(async move |this, cx| {
			let mut tray_menu = None;
			let mut mute_overlay = None;
			let mut shown_mute = None;
			loop {
				cx.background_executor().timer(POLL_INTERVAL).await;
				let requests = this.update(cx, |main_window, cx| {
					if main_window.tray.as_ref().is_some_and(Tray::is_exit_requested) {
						main_window.controller.shut_down();
						cx.quit();
						return None;
					}
					if main_window.tray.as_ref().is_some_and(Tray::take_resume) {
						main_window.controller.follow_resume();
					}
					let presses = main_window
						.shortcut_hook
						.as_ref()
						.map_or(0, ShortcutHook::take_mute_presses);
					if presses % 2 == 1 {
						let is_muted = main_window.controller.is_output_muted();
						main_window.controller.set_output_muted(!is_muted);
						cx.notify();
					}
					main_window.log_card_widths();
					main_window.usage.follow(main_window.controller.engine());
					let is_shown =
						main_window_handle.is_none_or(WindowHandle::is_shown);
					main_window.follow_signal_view(is_shown);
					if main_window.controller.poll() {
						main_window.take_waveform_spans();
						// A window that draws frames draws the next one on its own.
						if main_window_handle.is_none_or(WindowHandle::is_shown)
							&& !main_window.is_drawing_frames()
						{
							cx.notify();
						}
					}
					Some((
						main_window.tray.as_ref().is_some_and(Tray::take_menu_request),
						main_window.controller.is_output_muted(),
						main_window.icon_font.clone(),
					))
				});
				let Ok(Some((is_menu_requested, is_muted, icon_font))) = requests
				else {
					break;
				};
				// The mute state at start is not a change.
				if shown_mute.replace(is_muted).is_some_and(|shown| shown != is_muted) {
					let previous = mute_overlay.take();
					mute_overlay = cx
						.update(|cx| {
							mute_overlay::show(previous, is_muted, icon_font, cx)
						})
						.ok()
						.flatten();
				}
				// It reads the main window at once, so it opens outside its update.
				if is_menu_requested && let Some(main_window) = this.upgrade() {
					let previous = tray_menu.take();
					tray_menu = cx
						.update(|cx| tray_menu::open(main_window, previous, cx))
						.ok()
						.flatten();
				}
			}
		})
	}

	fn is_drawing_frames(&self) -> bool {
		self.last_frame.is_some_and(|last_frame| last_frame.elapsed() < FRAME_TIMEOUT)
	}

	fn draw_frame(&mut self, window: &Window) {
		let now = Instant::now();
		let seconds = self
			.last_frame
			.map_or(0.0, |last_frame| now.duration_since(last_frame).as_secs_f32());
		self.last_frame = Some(now);
		self.update_signals(seconds);
		if self.controller.engine().is_some()
			&& self.native_handle.is_none_or(WindowHandle::is_shown)
		{
			window.request_animation_frame();
		}
	}

	fn follow_signal_view(&mut self, is_shown: bool) {
		let is_spectrum_shown =
			is_shown && self.controller.settings().signal_view == SignalView::Spectrum;
		if let Some(spectra) = self.controller.spectra_mut() {
			spectra.set_enabled(is_spectrum_shown);
		}
	}

	fn take_waveform_spans(&mut self) {
		while let Some(span) = self.controller.take_waveform_span() {
			self.waveform.push(span);
		}
	}

	fn update_signals(&mut self, seconds: f32) {
		let measured = self
			.controller
			.engine()
			.map(|engine| engine.meters().take_levels())
			.unwrap_or_default();
		let [mixed_input, processed_output] = self.displayed_levels;
		self.displayed_levels = [
			mixed_input.follow(measured.mixed_input, seconds),
			processed_output.follow(measured.processed_output, seconds),
		];
		self.displayed_effects = self
			.controller
			.effects()
			.iter()
			.map(|effect| {
				let displayed = self
					.displayed_effects
					.get(&effect.key)
					.copied()
					.unwrap_or_default();
				(effect.key, displayed.follow(effect.state.meters().take(), seconds))
			})
			.collect();
		self.take_waveform_spans();
		if self.controller.settings().signal_view == SignalView::Spectrum {
			let measured =
				self.controller.spectra_mut().and_then(Spectra::take_spectrum);
			self.spectrum.follow(measured.as_ref(), seconds);
		}
		let block_size = self.controller.settings().block_size.sample_count();
		self.waveform.advance(f64::from(seconds), block_size);
	}

	fn open_menu_of(&self, select: SelectId) -> Option<OpenMenu> {
		self.open_menu
			.as_ref()
			.filter(|(open_select, _)| *open_select == select)
			.map(|(_, menu)| menu.clone())
	}

	fn follow_select_event(
		&mut self,
		select: SelectId,
		event: SelectEvent,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> Option<usize> {
		cx.notify();
		match event {
			SelectEvent::Open(highlighted_index) => {
				let menu = OpenMenu {
					highlighted_index,
					focus: cx.focus_handle(),
					scroll: ScrollHandle::new(),
				};
				menu.scroll.scroll_to_item(highlighted_index);
				self.focus_before_menu = window.focused(cx);
				window.focus(&menu.focus);
				self.open_menu = Some((select, menu));
				None
			},
			SelectEvent::Highlight(index) => {
				if let Some((_, menu)) = &mut self.open_menu {
					menu.highlighted_index = index;
					menu.scroll.scroll_to_item(index);
				}
				None
			},
			SelectEvent::Close => {
				self.close_menu(window);
				None
			},
			SelectEvent::Choose(index) => {
				self.close_menu(window);
				Some(index)
			},
		}
	}

	fn close_menu(&mut self, window: &mut Window) {
		self.open_menu = None;
		if let Some(focus) = self.focus_before_menu.take() {
			window.focus(&focus);
		}
	}

	fn title_bar_status(&self) -> TitleBarStatus {
		match self.controller.status() {
			RouteStatus::Running if !self.controller.is_processing() => {
				TitleBarStatus {
					text: "Running · Processing off".into(),
					color: theme::warning(),
				}
			},
			RouteStatus::Running => {
				TitleBarStatus { text: "Running".into(), color: theme::accent() }
			},
			RouteStatus::Blocked(_) | RouteStatus::Failed(_) => {
				TitleBarStatus { text: "Stopped".into(), color: theme::warning() }
			},
		}
	}
}

impl Render for MainWindow {
	fn render(
		&mut self,
		window: &mut Window,
		cx: &mut Context<Self>,
	) -> impl IntoElement {
		self.draw_frame(window);
		div()
			.size_full()
			.capture_any_mouse_down(cx.listener(|main_window, _, _, cx| {
				cx.global_mut::<KeyboardNavigation>().hide_focus();
				main_window.commit_value_edit();
				cx.notify();
			}))
			.flex()
			.flex_col()
			.bg(theme::window_background())
			.text_color(theme::text())
			.line_height(relative(theme::LINE_HEIGHT))
			.child(title_bar(self.title_bar_status(), &self.icon_font, window))
			.child(
				div()
					.relative()
					.flex_1()
					.min_h_0()
					.child(
						div()
							.id("content")
							.track_scroll(&self.content_scroll)
							.size_full()
							.overflow_y_scroll()
							.child(
								div()
									.w_full()
									.flex()
									.flex_col()
									.gap_3()
									.p(theme::CONTENT_PADDING)
									.on_children_prepainted({
										let measured =
											Rc::clone(&self.measured_card_widths);
										move |bounds, window, _| {
											let widths: Vec<String> = bounds
												.iter()
												.map(|card| {
													format!(
														"{:.0}",
														f32::from(card.size.width)
													)
												})
												.collect();
											*measured.borrow_mut() = format!(
												"window {:.0} cards {}",
												f32::from(window.viewport_size().width),
												widths.join(" ")
											);
										}
									})
									.children(self.render_route_notice(cx))
									.children(self.render_action_notice(cx))
									.child(
										div()
											.flex()
											.flex_wrap()
											.gap_3()
											.child(
												div()
													.flex()
													.flex_col()
													.flex_grow()
													.flex_basis(theme::COLUMN_MIN_WIDTH)
													.min_w_0()
													.child(
														self.render_input(window, cx),
													),
											)
											.child(
												div()
													.flex()
													.flex_col()
													.flex_grow()
													.flex_basis(theme::COLUMN_MIN_WIDTH)
													.min_w_0()
													.child(
														self.render_output(window, cx),
													),
											),
									)
									.child(
										// With Diagnostics open, the chain card shrank to the
										// width of its content. A definite width keeps it as
										// wide as the other cards.
										div()
											.w(window.viewport_size().width
												- theme::CONTENT_PADDING
													.to_pixels(window.rem_size()) * 2.0)
											.flex()
											.flex_col()
											.child(self.render_chain(window, cx)),
									)
									.child(self.render_diagnostics(cx)),
							),
					)
					.child(controls::scroll_indicator(self.content_scroll.clone())),
			)
			.child(self.render_signal_dock(window, cx))
	}
}
