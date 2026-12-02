//! The GPUI window: the title bar, the cards of the route, the diagnostics, and
//! the signal dock at the bottom.

mod cable_panel;
mod chain_panel;
mod channel_mix_panel;
mod controls;
mod diagnostics_panel;
mod formats;
mod icons;
mod input_panel;
mod signal_dock;
mod theme;
mod title_bar;

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
	App, Application, Bounds, Context, Pixels, SharedString, Task, TitlebarOptions,
	Window, WindowBounds, WindowOptions, div, point, prelude::*, px, size,
};
use mic_processor::engine::SignalLevel;

use crate::app::{RouteController, RouteStatus};
use title_bar::{TitleBarStatus, title_bar};

/// About 30 updates per second keep the meters smooth without wasted redraws.
const REFRESH_INTERVAL: Duration = Duration::from_millis(33);
/// A displayed peak falls by this factor per refresh, about 20 dB per second.
const PEAK_FALL_PER_REFRESH: f32 = 0.927;
/// The share of a new RMS value in the displayed RMS per refresh, for a time
/// constant of about 100 ms.
const RMS_SMOOTHING_PER_REFRESH: f32 = 0.3;
/// The clip light stays on for 2 seconds after the peak reached full scale.
const CLIP_HOLD_REFRESHES: u32 = 60;

pub fn run() {
	Application::new().run(|cx: &mut App| {
		let bounds = Bounds::centered(None, size(px(760.0), px(720.0)), cx);
		let options = WindowOptions {
			window_bounds: Some(WindowBounds::Windowed(bounds)),
			window_min_size: Some(size(px(560.0), px(480.0))),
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
		cx.activate(true);
	});
}

/// The select that shows its menu. At most one is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SelectId {
	Input,
	Output,
	VirtualMicrophone,
	BlockSize,
}

/// The level that a meter shows, with the ballistics of the meter.
#[derive(Clone, Copy, Debug, Default)]
struct DisplayedLevel {
	peak: f32,
	rms: f32,
	clip_refreshes_left: u32,
}

impl DisplayedLevel {
	fn follow(self, measured: SignalLevel) -> Self {
		Self {
			peak: measured.peak.max(self.peak * PEAK_FALL_PER_REFRESH),
			rms: self.rms + (measured.rms - self.rms) * RMS_SMOOTHING_PER_REFRESH,
			clip_refreshes_left: if measured.peak >= 1.0 {
				CLIP_HOLD_REFRESHES
			} else {
				self.clip_refreshes_left.saturating_sub(1)
			},
		}
	}

	fn is_clipping(self) -> bool {
		self.clip_refreshes_left > 0
	}
}

struct MainWindow {
	controller: RouteController,
	/// The unmixed input, the mixed input, and the processed output.
	displayed_levels: [DisplayedLevel; 3],
	open_select: Option<SelectId>,
	/// The input channel whose mix slider the user drags.
	dragged_channel: Option<usize>,
	channel_track_bounds: Vec<Rc<Cell<Bounds<Pixels>>>>,
	is_diagnostics_open: bool,
	icon_font: SharedString,
	_refresh: Task<()>,
}

impl MainWindow {
	fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
		let refresh = cx.spawn(async move |this, cx| {
			loop {
				cx.background_executor().timer(REFRESH_INTERVAL).await;
				let update = this.update(cx, |main_window, cx| {
					main_window.controller.poll();
					main_window.update_levels();
					cx.notify();
				});
				if update.is_err() {
					break;
				}
			}
		});
		let installed_fonts = window.text_system().all_font_names();
		let icon_font = icons::FONTS
			.into_iter()
			.find(|font| installed_fonts.iter().any(|installed| installed == font))
			.unwrap_or(icons::FONTS[0]);
		Self {
			controller: RouteController::new(),
			displayed_levels: [DisplayedLevel::default(); 3],
			open_select: None,
			dragged_channel: None,
			channel_track_bounds: Vec::new(),
			is_diagnostics_open: false,
			icon_font: icon_font.into(),
			_refresh: refresh,
		}
	}

	fn update_levels(&mut self) {
		let measured = self
			.controller
			.engine()
			.map(|engine| engine.meters().take_levels())
			.unwrap_or_default();
		let [unmixed_input, mixed_input, processed_output] = self.displayed_levels;
		self.displayed_levels = [
			unmixed_input.follow(measured.unmixed_input),
			mixed_input.follow(measured.mixed_input),
			processed_output.follow(measured.processed_output),
		];
	}

	fn toggle_select(&mut self, select: SelectId) {
		self.open_select =
			if self.open_select == Some(select) { None } else { Some(select) };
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
			RouteStatus::Blocked(blocker) => TitleBarStatus {
				text: blocker.to_string().into(),
				color: theme::warning(),
			},
			RouteStatus::Failed(error) => {
				TitleBarStatus { text: error.clone().into(), color: theme::warning() }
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
		let notice = self.controller.notice().map(ToOwned::to_owned);
		div()
			.size_full()
			.flex()
			.flex_col()
			.bg(theme::window_background())
			.text_color(theme::text())
			.child(title_bar(self.title_bar_status(), &self.icon_font, window))
			.child(
				div().id("content").flex_1().min_h_0().overflow_y_scroll().child(
					div()
						.w_full()
						.max_w(theme::CONTENT_MAX_WIDTH)
						.mx_auto()
						.flex()
						.flex_col()
						.gap_3()
						.p_4()
						.children(
							notice.map(|notice| {
								controls::notice(&self.icon_font, notice)
							}),
						)
						.child(
							div()
								.flex()
								.flex_wrap()
								.gap_3()
								.child(
									div()
										.flex_grow()
										.flex_basis(theme::COLUMN_MIN_WIDTH)
										.child(self.render_input(window, cx)),
								)
								.child(
									div()
										.flex_grow()
										.flex_basis(theme::COLUMN_MIN_WIDTH)
										.child(self.render_channel_mix(window, cx)),
								),
						)
						.child(self.render_cable(window, cx))
						.child(self.render_chain(cx))
						.child(self.render_diagnostics(cx)),
				),
			)
			.child(self.render_signal_dock())
	}
}
