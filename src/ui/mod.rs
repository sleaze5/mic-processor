mod app_settings;
mod assets;
mod channel_mix;
mod controls;
mod effect_drag;
mod effect_list;
mod effect_meters;
mod effect_section;
mod equalizer_graph;
mod equalizer_table;
mod formats;
mod frequency_scale;
mod help;
mod input_pane;
mod keyboard;
mod layout;
mod meter;
mod mute_overlay;
mod mute_shortcut;
mod output_pane;
mod parameter_controls;
mod playhead;
mod plot_axes;
mod plugin_section;
mod profile_bar;
mod profile_forms;
mod signal_view;
mod spectrogram;
mod spectrum;
mod status_bar;
mod still_part;
mod text_field;
mod theme;
mod title_bar;
mod transfer_curve;
mod tray_menu;
mod update_check;
mod value_field;
mod waveform;
mod windows_microphone;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
	App, AsyncApp, Bounds, ClipboardItem, Context, Div, FocusHandle, FontFeatures,
	Pixels, Point, ScrollHandle, Size, Subscription, Task, TitlebarOptions, WeakEntity,
	Window, WindowBounds, WindowDecorations, WindowOptions, prelude::*, px, size,
};
use mic_processor::engine::Spectra;
use mic_processor::logging::Log;
use mic_processor::metadata;
use mic_processor::settings::SignalView;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::UI::ViewManagement::UISettings;

use crate::app::{Microphone, RouteController};
use crate::chain_editor::{EffectKey, EffectSource};
use crate::native_window::NativeWindow;
use crate::shortcut_hook::ShortcutHook;
use crate::startup;
use crate::tray::Tray;
use assets::Assets;
use controls::{MenuSetup, OpenMenu, SelectEvent, with_menu};
use effect_drag::DropGap;
use effect_section::DisplayedEffect;
use equalizer_graph::{BandId, GraphRange};
use keyboard::{Control, KeyboardNavigation};
use meter::DisplayedLevel;
use mute_shortcut::ShortcutRecorder;
use profile_forms::ProfileForm;
use spectrogram::SpectrogramHistory;
use spectrum::DisplayedSpectrum;
use status_bar::UsageReadout;
use still_part::StillParts;
use update_check::UpdateCheckState;
use value_field::{MeasuredBounds, ValueDrag, ValueEdit, ValueId};
use waveform::WaveformHistory;

const POLL_INTERVAL: Duration = Duration::from_millis(33);
/// A window that drew a frame this recently draws the next one on its own.
const FRAME_TIMEOUT: Duration = Duration::from_millis(100);

/// The shortest time between two frames, which skips the extra frames of a display
/// faster than 80 Hz.
const FRAME_INTERVAL: Duration = Duration::from_millis(12);
/// While another app is in front.
const BACKGROUND_FRAME_INTERVAL: Duration = Duration::from_millis(30);
/// Digits that change on every frame are hard to read, and slow to draw.
const SHOWN_VALUES_INTERVAL: Duration = Duration::from_millis(100);

/// 11:6, which shows both panes beside the effects. The window grows with the text
/// size of Windows.
const WINDOW_SIZE: Size<Pixels> = size(px(1364.0), px(744.0));
const MIN_WINDOW_SIZE: Size<Pixels> = size(px(560.0), px(560.0));

pub fn run() {
	gpui_platform::application().with_assets(Assets).run(|cx: &mut App| {
		if let Err(error) = assets::load_fonts(cx)
			&& let Some(mut log) = Log::in_app_data()
		{
			log.write("could not load the font", &[("error", &format!("{error:#}"))]);
		}
		let is_shown = !startup::is_started_minimized();
		let options = window_options(is_shown, cx);
		cx.on_window_closed(|cx, _| {
			if cx.windows().is_empty() {
				cx.quit();
			}
		})
		.detach();
		cx.spawn(async move |cx| {
			let window = cx
				.open_window(options, |window, cx| {
					window.set_window_title(metadata::DISPLAY_NAME);
					cx.new(|cx| MainWindow::new(window, cx))
				})
				.await;
			cx.update(|cx| {
				if window.is_ok() {
					cx.activate(is_shown);
				} else {
					cx.quit();
				}
			});
		})
		.detach();
	});
}

fn window_options(is_shown: bool, cx: &App) -> WindowOptions {
	let visible_size =
		cx.primary_display().map(|display| display.visible_bounds().size);
	let text_scale = windows_text_scale();
	let wanted = WINDOW_SIZE.map(|length| length * text_scale);
	let min = MIN_WINDOW_SIZE.map(|length| length * text_scale);
	// A smaller window keeps its shape.
	let share = visible_size.map_or(1.0, |visible| {
		(visible.width / wanted.width).min(visible.height / wanted.height).min(1.0)
	});
	let min = visible_size.map_or(min, |visible| min.min(&visible));
	let window_size = wanted.map(|length| length * share).max(&min);
	WindowOptions {
		window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
			None,
			window_size,
			cx,
		))),
		window_min_size: Some(min),
		show: is_shown,
		focus: is_shown,
		titlebar: Some(TitlebarOptions {
			title: Some(metadata::DISPLAY_NAME.into()),
			appears_transparent: true,
			traffic_light_position: None,
		}),
		window_decorations: Some(WindowDecorations::Server),
		app_id: Some(metadata::IDENTIFIER.to_owned()),
		..WindowOptions::default()
	}
}

#[expect(clippy::cast_possible_truncation, reason = "The scale is from 1 to 2.25.")]
fn windows_text_scale() -> f32 {
	UISettings::new()
		.and_then(|settings| settings.TextScaleFactor())
		.map_or(1.0, |scale| scale as f32)
}

fn native_window(window: &Window) -> Option<NativeWindow> {
	match HasWindowHandle::window_handle(window).ok()?.as_raw() {
		RawWindowHandle::Win32(handle) => Some(NativeWindow(handle.hwnd.get())),
		_ => None,
	}
}

/// Digits of one width, so that a number does not move while it changes.
fn tabular_digits() -> FontFeatures {
	FontFeatures(Arc::new(vec![("tnum".to_owned(), 1)]))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SelectId {
	Input,
	Output,
	VirtualMicrophone,
	Monitor,
	AddEffect,
	CaptureMode,
	BlockSize,
	Freeze(Microphone),
	Preset(EffectKey),
	EffectActions(EffectKey),
}

/// What the refresh loop does outside the update of the main window.
struct Requests {
	is_menu_requested: bool,
	is_muted: bool,
}

/// The levels that the window shows as numbers.
#[derive(Default)]
struct ShownValues {
	taken: Option<Instant>,
	levels: [DisplayedLevel; 2],
	effects: HashMap<EffectKey, DisplayedEffect>,
}

struct MainWindow {
	controller: RouteController,
	displayed_levels: [DisplayedLevel; 2],
	displayed_effects: HashMap<EffectKey, DisplayedEffect>,
	shown_values: ShownValues,
	waveform: WaveformHistory,
	spectrum: DisplayedSpectrum,
	spectrogram: SpectrogramHistory,
	is_spectrum_analyzed: bool,
	plot_pointer: Option<Point<Pixels>>,
	plot_bounds: MeasuredBounds,
	usage: UsageReadout,
	still_parts: StillParts,
	last_frame: Option<Instant>,
	native_window: Option<NativeWindow>,
	open_menu: Option<(SelectId, OpenMenu)>,
	focus_before_menu: Option<FocusHandle>,
	profile_scroll: ScrollHandle,
	left_scroll: ScrollHandle,
	center_scroll: ScrollHandle,
	right_scroll: ScrollHandle,
	drop_gap: Option<DropGap>,
	/// The user expanded all effects, so the effects of another profile are too.
	are_effects_expanded: bool,
	/// The effects that the user expanded or collapsed against the others.
	flipped_effects: HashSet<EffectKey>,
	is_latency_expanded: bool,
	/// Waits until the layout gives the effect its place.
	effect_to_show: Option<EffectKey>,
	effect_bounds: HashMap<EffectKey, MeasuredBounds>,
	graph_bounds: HashMap<EffectKey, MeasuredBounds>,
	graph_ranges: HashMap<EffectKey, GraphRange>,
	selected_bands: HashMap<EffectKey, usize>,
	dragged_band: Option<BandId>,
	field_bounds: HashMap<ValueId, MeasuredBounds>,
	/// The number that the user changes now.
	active_value: Option<ValueId>,
	value_drag: Option<ValueDrag>,
	value_edit: Option<ValueEdit>,
	profile_form: Option<ProfileForm>,
	tray: Option<Tray>,
	shortcut_hook: Option<ShortcutHook>,
	shortcut_recorder: ShortcutRecorder,
	update_check: UpdateCheckState,
	_refresh: Task<()>,
	_tab_navigation: Subscription,
	_changes: Subscription,
}

impl MainWindow {
	fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
		let native_main_window = native_window(window);
		let tray = native_main_window.and_then(Tray::start);
		if tray.is_some()
			&& let Some(handle) = native_main_window
		{
			window.on_window_should_close(cx, move |_, _| {
				handle.hide();
				false
			});
		}
		window.set_rem_size(px(theme::BASE_TEXT_SIZE * windows_text_scale()));
		let scrolls: [ScrollHandle; 4] = std::array::from_fn(|_| ScrollHandle::new());
		cx.set_global(KeyboardNavigation::new(
			Window::window_handle(window),
			scrolls.to_vec(),
		));
		let [profile_scroll, left_scroll, center_scroll, right_scroll] = scrolls;
		let mut main_window = Self {
			controller: RouteController::new(),
			displayed_levels: [DisplayedLevel::default(); 2],
			displayed_effects: HashMap::new(),
			shown_values: ShownValues::default(),
			waveform: WaveformHistory::new(),
			spectrum: DisplayedSpectrum::new(),
			spectrogram: SpectrogramHistory::new(),
			is_spectrum_analyzed: false,
			plot_pointer: None,
			plot_bounds: MeasuredBounds::default(),
			usage: UsageReadout::new(),
			still_parts: StillParts::default(),
			last_frame: None,
			native_window: native_main_window,
			open_menu: None,
			focus_before_menu: None,
			profile_scroll,
			left_scroll,
			center_scroll,
			right_scroll,
			drop_gap: None,
			are_effects_expanded: false,
			flipped_effects: HashSet::new(),
			is_latency_expanded: false,
			effect_to_show: None,
			effect_bounds: HashMap::new(),
			graph_bounds: HashMap::new(),
			graph_ranges: HashMap::new(),
			selected_bands: HashMap::new(),
			dragged_band: None,
			field_bounds: HashMap::new(),
			active_value: None,
			value_drag: None,
			value_edit: None,
			profile_form: None,
			tray,
			shortcut_hook: ShortcutHook::start(),
			shortcut_recorder: ShortcutRecorder::new(cx.focus_handle()),
			update_check: UpdateCheckState::default(),
			_refresh: cx.spawn(Self::refresh),
			_tab_navigation: Self::follow_tab(cx),
			_changes: cx.observe_self(|main_window, _| {
				main_window.still_parts.follow_notification();
			}),
		};
		main_window.register_mute_shortcut();
		main_window
	}

	fn follow_tab(cx: &mut Context<Self>) -> Subscription {
		let this = cx.weak_entity();
		cx.intercept_keystrokes(move |event, window, cx| {
			let keystroke = &event.keystroke;
			// The recorder explains which keys cannot be a shortcut.
			let is_recording = this
				.read_with(cx, |main_window, _| main_window.is_recording_shortcut())
				.unwrap_or_default();
			if keystroke.key != "tab"
				|| keystroke.modifiers.control
				|| keystroke.modifiers.alt
				|| is_recording
			{
				cx.global_mut::<KeyboardNavigation>().show_focus();
				window.refresh();
				return;
			}
			cx.stop_propagation();
			if cx.global::<KeyboardNavigation>().main_window()
				== Window::window_handle(window)
			{
				// The main window may already be closed.
				let _ = this.update(cx, |main_window, cx| {
					main_window.close_menu(window, cx);
					main_window.commit_value_edit();
					cx.notify();
				});
			}
			if keystroke.modifiers.shift {
				window.focus_prev(cx);
			} else {
				window.focus_next(cx);
			}
			cx.global_mut::<KeyboardNavigation>().show_focus();
			KeyboardNavigation::explain_focus_later(window, cx);
		})
	}

	async fn refresh(this: WeakEntity<Self>, cx: &mut AsyncApp) {
		let mut tray_menu = None;
		let mut mute_overlay = None;
		let mut shown_mute = None;
		let mut badged_window = None;
		loop {
			cx.background_executor().timer(POLL_INTERVAL).await;
			let requests = this.update(cx, |main_window, cx| {
				main_window.follow_app(&mut badged_window, cx)
			});
			let Ok(Some(Requests { is_menu_requested, is_muted })) = requests else {
				break;
			};
			// The mute state at start is not a change.
			if shown_mute.replace(is_muted).is_some_and(|shown| shown != is_muted) {
				mute_overlay =
					mute_overlay::show(mute_overlay.take(), is_muted, cx).await;
			}
			// It reads the main window at once, so it opens outside its update.
			if is_menu_requested && let Some(main_window) = this.upgrade() {
				tray_menu = tray_menu::open(main_window, tray_menu.take(), cx).await;
			}
		}
	}

	/// Follows the tray, the shortcut, and the route. `None` after Exit.
	fn follow_app(
		&mut self,
		badged_window: &mut Option<(bool, bool)>,
		cx: &mut Context<Self>,
	) -> Option<Requests> {
		if self.tray.as_ref().is_some_and(Tray::is_exit_requested) {
			self.controller.shut_down();
			cx.quit();
			return None;
		}
		if self.tray.as_ref().is_some_and(Tray::take_resume) {
			self.controller.follow_resume();
		}
		let presses =
			self.shortcut_hook.as_ref().map_or(0, ShortcutHook::take_mute_presses);
		if presses % 2 == 1 {
			let is_muted = self.controller.is_output_muted();
			self.controller.set_output_muted(!is_muted);
			cx.notify();
		}
		self.usage.follow(self.controller.engine());
		let is_shown = self.is_shown();
		self.follow_signal_view(is_shown);
		if self.controller.poll() {
			self.take_waveform_spans();
			if is_shown && !self.is_drawing_frames() {
				cx.notify();
			}
		}
		let is_muted = self.controller.is_output_muted();
		let is_visible = self.native_window.is_some_and(NativeWindow::is_visible);
		if badged_window.replace((is_muted, is_visible)) != Some((is_muted, is_visible))
			&& let Some(tray) = &self.tray
		{
			tray.show_mute(is_muted);
		}
		Some(Requests {
			is_menu_requested: self.tray.as_ref().is_some_and(Tray::take_menu_request),
			is_muted,
		})
	}

	fn is_shown(&self) -> bool {
		self.native_window.is_none_or(NativeWindow::is_shown)
	}

	fn is_drawing_frames(&self) -> bool {
		self.last_frame.is_some_and(|last_frame| last_frame.elapsed() < FRAME_TIMEOUT)
	}

	fn draw_frame(&mut self, window: &mut Window, cx: &Context<Self>) {
		let now = Instant::now();
		let seconds = self
			.last_frame
			.map_or(0.0, |last_frame| now.duration_since(last_frame).as_secs_f32());
		self.last_frame = Some(now);
		self.update_signals(seconds);
		if self.controller.engine().is_some() && self.is_shown() {
			Self::request_frame(window, cx);
		}
	}

	fn request_frame(window: &mut Window, cx: &Context<Self>) {
		cx.on_next_frame(window, |main_window, window, cx| {
			let interval = if window.is_window_active() {
				FRAME_INTERVAL
			} else {
				BACKGROUND_FRAME_INTERVAL
			};
			if main_window.last_frame.is_some_and(|frame| frame.elapsed() < interval) {
				Self::request_frame(window, cx);
			} else {
				main_window.still_parts.request_level_frame(cx);
				cx.notify();
			}
		});
	}

	fn follow_signal_view(&mut self, is_shown: bool) {
		let is_analyzed =
			is_shown && self.controller.settings().signal_view != SignalView::Waveform;
		if is_analyzed && !self.is_spectrum_analyzed {
			self.spectrogram.clear();
		}
		self.is_spectrum_analyzed = is_analyzed;
		if let Some(spectra) = self.controller.spectra_mut() {
			spectra.set_enabled(is_analyzed);
		}
	}

	fn take_waveform_spans(&mut self) {
		while let Some(span) = self.controller.take_waveform_span() {
			self.waveform.push(span);
		}
	}

	fn follow_levels(&mut self, seconds: f32) {
		let measured = self
			.controller
			.engine()
			.map_or_default(|engine| engine.meters().take_levels());
		let [mixed_input, processed_output] = self.displayed_levels;
		self.displayed_levels = [
			mixed_input.follow(measured.mixed_input, seconds),
			processed_output.follow(measured.processed_output, seconds),
		];
	}

	fn follow_shown_values(&mut self) {
		let taken = self.shown_values.taken;
		if taken.is_none_or(|taken| taken.elapsed() >= SHOWN_VALUES_INTERVAL) {
			self.shown_values = ShownValues {
				taken: Some(Instant::now()),
				levels: self.displayed_levels,
				effects: self.displayed_effects.clone(),
			};
		}
	}

	fn update_signals(&mut self, seconds: f32) {
		self.follow_levels(seconds);
		self.displayed_effects = self
			.controller
			.effects()
			.iter()
			.filter_map(|effect| {
				let EffectSource::BuiltIn(state) = &effect.source else {
					return None;
				};
				let displayed = self
					.displayed_effects
					.get(&effect.key)
					.copied()
					.unwrap_or_default();
				Some((effect.key, displayed.follow(state.meters().take(), seconds)))
			})
			.collect();
		self.follow_shown_values();
		self.take_waveform_spans();
		let signal_view = self.controller.settings().signal_view;
		if signal_view != SignalView::Waveform {
			let measured =
				self.controller.spectra_mut().map_or_default(Spectra::take_spectra);
			self.spectrum.follow(&measured, seconds);
			for spectrum in &measured {
				self.spectrogram.push(spectrum);
			}
		}
		let block_size = self.controller.settings().block_size.sample_count();
		self.waveform.advance(f64::from(seconds), block_size);
		self.spectrogram.advance(f64::from(seconds), block_size);
		if signal_view == SignalView::Spectrogram {
			self.spectrogram.refresh_tiles(self.controller.settings().spectrogram_tap);
		}
	}

	fn copy_effect(&self, key: EffectKey, cx: &Context<Self>) {
		if let Some(text) = self.controller.export_effect(key) {
			cx.write_to_clipboard(ClipboardItem::new_string(text));
		}
	}

	fn forget_effect(&mut self, key: EffectKey) {
		self.still_parts.forget_effect(key);
		self.flipped_effects.remove(&key);
		self.effect_bounds.remove(&key);
		self.graph_bounds.remove(&key);
		self.graph_ranges.remove(&key);
		self.selected_bands.remove(&key);
		self.field_bounds.retain(|id, _| !id.belongs_to(key));
	}

	/// The effects of another profile have other keys.
	fn forget_sound(&mut self) {
		self.forget_values();
		self.profile_form = None;
		self.dragged_band = None;
		self.flipped_effects.clear();
		self.effect_to_show = None;
		self.still_parts.forget_effects();
		self.effect_bounds.clear();
		self.graph_bounds.clear();
		self.graph_ranges.clear();
		self.selected_bands.clear();
		self.center_scroll.set_offset(Point::default());
	}

	fn open_menu_of(&self, select: SelectId) -> Option<OpenMenu> {
		self.open_menu
			.as_ref()
			.filter(|(open_select, _)| *open_select == select)
			.map(|(_, menu)| menu.clone())
	}

	/// A trigger with a menu, which calls `on_select` with the index of the option that
	/// the user selects or switches.
	fn render_menu(
		select: SelectId,
		trigger: Control,
		setup: MenuSetup,
		on_select: impl Fn(&mut Self, usize, &mut Context<Self>) + 'static,
		window: &Window,
		cx: &Context<Self>,
	) -> Div {
		let on_event = move |main_window: &mut Self,
		                     event: SelectEvent,
		                     window: &mut Window,
		                     cx: &mut Context<Self>| {
			main_window.follow_menu(select, event, window, cx);
			if let SelectEvent::Choose(index) | SelectEvent::Switch(index) = event {
				on_select(main_window, index, cx);
			}
		};
		with_menu(trigger, setup, on_event, window, cx)
	}

	fn follow_menu(
		&mut self,
		select: SelectId,
		event: SelectEvent,
		window: &mut Window,
		cx: &mut Context<Self>,
	) {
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
				window.focus(&menu.focus, cx);
				self.open_menu = Some((select, menu));
			},
			SelectEvent::Highlight(index) => {
				if let Some((_, menu)) = &mut self.open_menu {
					menu.highlighted_index = index;
					menu.scroll.scroll_to_item(index);
				}
			},
			SelectEvent::Switch(_) => {},
			SelectEvent::Close | SelectEvent::Choose(_) => self.close_menu(window, cx),
		}
	}

	fn close_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
		self.open_menu = None;
		if let Some(focus) = self.focus_before_menu.take() {
			window.focus(&focus, cx);
		}
	}
}
