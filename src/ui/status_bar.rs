use std::time::{Duration, Instant};

use gpui::{Context, Div, SharedString, Stateful, div, prelude::*};
use mic_processor::engine::{Engine, ProcessorUsage};

use super::controls::{button, notice};
use super::help::{Explained, Help};
use super::{MainWindow, formats, theme};
use crate::app::RouteStatus;

const USAGE_INTERVAL: Duration = Duration::from_millis(500);

pub(super) struct UsageReadout {
	processor_usage: ProcessorUsage,
	last_reading: Instant,
	app_share: Option<f64>,
	processing_share: Option<f64>,
	largest_packet_share: f32,
}

impl UsageReadout {
	pub fn new() -> Self {
		Self {
			processor_usage: ProcessorUsage::default(),
			last_reading: Instant::now(),
			app_share: None,
			processing_share: None,
			largest_packet_share: 0.0,
		}
	}

	pub fn follow(&mut self, engine: Option<&Engine>) {
		let elapsed = self.last_reading.elapsed();
		if elapsed < USAGE_INTERVAL {
			return;
		}
		self.last_reading = Instant::now();
		self.app_share = self.processor_usage.take();
		let load = engine.map(|engine| engine.meters().processing_load().take());
		self.processing_share =
			load.map(|load| load.busy.as_secs_f64() / elapsed.as_secs_f64());
		self.largest_packet_share = load.map_or(0.0, |load| load.largest_share);
	}
}

impl MainWindow {
	/// The state of the route, its dropouts, and the processor time that it takes.
	pub(super) fn render_status_bar(&self) -> Div {
		let engine = self.controller.engine();
		let mut facts = vec![self.render_route_state()];
		if let Some(engine) = engine {
			facts.extend(render_dropouts(engine));
		}
		facts.extend(self.render_usage());
		div()
			.flex()
			.flex_none()
			.flex_wrap()
			.items_center()
			.justify_between()
			.gap_x_4()
			.min_h(theme::STATUS_BAR_HEIGHT)
			.px(theme::PANE_PADDING)
			.py_1()
			.border_t_1()
			.border_color(theme::separator())
			.text_size(theme::TEXT_SMALL)
			.child(
				div()
					.flex()
					.flex_wrap()
					.items_center()
					.gap_x(theme::STATUS_GAP)
					.children(facts),
			)
			.children(engine.map(render_periods))
	}

	fn render_route_state(&self) -> Explained {
		let (text, color) = match self.controller.status() {
			RouteStatus::Running if self.controller.is_output_muted() => {
				("Muted", theme::danger())
			},
			RouteStatus::Running if !self.controller.is_processing() => {
				("Processing off", theme::warning())
			},
			RouteStatus::Running => ("Running", theme::accent()),
			RouteStatus::Blocked(_) | RouteStatus::Failed(_) => {
				("Stopped", theme::warning())
			},
		};
		let help = Help::new(
			text,
			"Whether the app takes audio from the input device and plays it to the output device.",
		);
		Explained::new("route-state", help, |state| {
			state
				.flex()
				.items_center()
				.gap_2()
				.child(div().size(theme::STATUS_MARK_SIZE).bg(color))
				.child(text)
		})
	}

	fn render_usage(&self) -> Vec<Explained> {
		let usage = &self.usage;
		let mut facts = Vec::new();
		if let Some(share) = usage.processing_share {
			facts.push(fact(
				"Processing",
				formats::percentage(share),
				"The time that the audio threads take to mix, resample, and process the audio, as a share of the time that the audio lasts. Near 100%, the device drops audio.",
			));
			facts.push(fact(
				"Peak",
				formats::percentage(f64::from(usage.largest_packet_share)),
				"The slowest device period in the last half second, as a share of the time that its audio lasts. Near 100%, the device drops audio.",
			));
		}
		if let Some(share) = usage.app_share {
			facts.push(fact(
				"CPU",
				formats::percentage(share),
				"The processor time of the whole app, with this window, as a share of all logical processors, as Task Manager shows it.",
			));
		}
		facts
	}

	/// The reason why the route does not run, with an action that can fix it.
	pub(super) fn render_route_notice(
		&self,
		cx: &Context<Self>,
	) -> Option<Stateful<Div>> {
		let (text, action, help): (SharedString, _, _) = match self.controller.status()
		{
			RouteStatus::Running => return None,
			RouteStatus::Blocked(blocker) => (
				blocker.to_string().into(),
				"Refresh devices",
				"Looks for the devices of Windows again and starts the route.",
			),
			RouteStatus::Failed(error) => {
				(error.clone().into(), "Try again", "Starts the route again.")
			},
		};
		let action = button("restart-route", action)
			.help(Help::new(action, help))
			.on_click(cx.listener(|main_window, _, _, cx| {
				main_window.controller.refresh_endpoints();
				cx.notify();
			}));
		Some(notice("route-notice", text).child(action))
	}

	/// The problem of the last action.
	pub(super) fn render_action_notice(
		&self,
		cx: &Context<Self>,
	) -> Option<Stateful<Div>> {
		let text = self.controller.notice()?.to_owned();
		let dismiss = button("dismiss-notice", "Dismiss").on_click(cx.listener(
			|main_window, _, _, cx| {
				main_window.controller.dismiss_notice();
				cx.notify();
			},
		));
		Some(notice("action-notice", text).child(dismiss))
	}
}

fn render_dropouts(engine: &Engine) -> [Explained; 2] {
	let meters = engine.meters();
	[
		fact(
			"Underruns",
			meters.output().underrun_count().to_string(),
			"How often the output device found no samples in the queue, which you hear as a gap. A larger block size prevents it.",
		),
		fact(
			"Overruns",
			meters.overrun_count().to_string(),
			"How often the queue was full, so that samples of the input device were lost. A larger block size prevents it.",
		),
	]
}

/// How many frames each device takes at once.
fn render_periods(engine: &Engine) -> Explained {
	let details = engine.details();
	let input = formats::period(
		details.capture_period_frames,
		details.input_format.sample_rate,
	);
	let output = formats::period(
		details.render_period_frames,
		details.output_format.sample_rate,
	);
	let help = Help::new(
		"Device periods",
		"How many frames each device gives or takes at once. The driver of the device decides it.",
	);
	Explained::new("device-periods", help, |periods| {
		periods
			.text_color(theme::text_muted())
			.child(format!("Input {input} · Output {output}"))
	})
}

fn fact(name: &'static str, value: String, help: &'static str) -> Explained {
	Explained::new(name, Help::new(name, help), |fact| {
		fact.flex()
			.gap_1p5()
			.child(div().text_color(theme::text_muted()).child(name))
			.child(value)
	})
}
