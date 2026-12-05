use std::rc::Rc;

use gpui::{AnyElement, Context, Div, Window, div, prelude::*};
use mic_processor::endpoints::{Endpoint, EndpointDirection};
use mic_processor::engine::MonitorVolume;

use super::controls::{
	SelectOption, SelectSetup, SliderSetup, icon, muted_text, select, slider, switch,
	text_tooltip,
};
use super::device_panel::endpoint_option;
use super::{MainWindow, SelectId, icons, theme};

impl MainWindow {
	pub(super) fn render_monitoring(
		&self,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Div {
		let is_monitoring = self.controller.is_monitoring();
		let monitor_endpoint = self
			.controller
			.engine()
			.and_then(|engine| engine.monitor_endpoint())
			.map(|endpoint| format!(". Endpoint ID {}", endpoint.as_str()));
		let status = match self.controller.monitor_problem() {
			Some(problem) => {
				muted_text(problem.to_owned()).text_color(theme::warning())
			},
			None => muted_text("Use headphones to prevent feedback."),
		};
		div()
			.flex()
			.flex_col()
			.gap_2()
			.child(
				div()
					.flex()
					.items_center()
					.gap_2()
					.id("monitoring-header")
					.tooltip(text_tooltip(format!(
						"Plays the processed output on another device, so that you can listen to it{}",
						monitor_endpoint.unwrap_or_default()
					)))
					.child(icon(
						&self.icon_font,
						icons::HEADPHONES,
						theme::text_muted(),
					))
					.child(
						switch("monitoring-switch", "Monitoring", is_monitoring)
							.on_click(cx.listener(move |main_window, _, _, cx| {
								main_window.controller.set_monitoring(!is_monitoring);
								cx.notify();
							})),
					),
			)
			.child(self.render_monitor_select(window, cx))
			.child(self.render_monitor_volume(window, cx))
			.child(status)
	}

	fn render_monitor_volume(
		&self,
		window: &Window,
		cx: &mut Context<Self>,
	) -> impl IntoElement + use<> {
		let span = MonitorVolume::HIGHEST_DECIBELS - MonitorVolume::LOWEST_DECIBELS;
		let volume = self.controller.settings().monitor_volume;
		let setup = SliderSetup {
			id: "monitor-volume".into(),
			fraction: (volume.decibels() - MonitorVolume::LOWEST_DECIBELS) / span,
			track_bounds: Rc::clone(&self.monitor_volume_track_bounds),
			is_dragging: self.is_dragging_monitor_volume,
		};
		let volume_slider = slider(
			setup,
			|main_window: &mut Self, _| main_window.is_dragging_monitor_volume = true,
			move |main_window, fraction, is_final, cx| {
				let decibels =
					(MonitorVolume::LOWEST_DECIBELS + fraction * span).round();
				main_window
					.controller
					.set_monitor_volume(MonitorVolume::nearest(decibels), is_final);
				if is_final {
					main_window.is_dragging_monitor_volume = false;
				}
				cx.notify();
			},
			window,
			cx,
		);
		div()
			.id("monitor-volume-row")
			.flex()
			.items_center()
			.gap_3()
			.tooltip(text_tooltip(format!(
				"The volume of monitoring, from {} dB to {} dB. It never changes the output device",
				MonitorVolume::LOWEST_DECIBELS,
				MonitorVolume::HIGHEST_DECIBELS
			)))
			.child(div().flex_none().text_xs().child("Volume"))
			.child(volume_slider)
			.child(
				div()
					.w(theme::MONITOR_VOLUME_WIDTH)
					.flex_none()
					.flex()
					.justify_end()
					.text_xs()
					.font_family(theme::MONOSPACE_FONT)
					.text_color(theme::text_muted())
					.child(format!("{:.0} dB", volume.decibels())),
			)
	}

	fn render_monitor_select(
		&self,
		window: &Window,
		cx: &mut Context<Self>,
	) -> AnyElement {
		let settings = self.controller.settings();
		let output = settings.cable.as_ref().map(|cable| &cable.output);
		let devices: Vec<Endpoint> = self
			.controller
			.endpoints_in(EndpointDirection::Render)
			.filter(|endpoint| Some(&endpoint.id) != output)
			.cloned()
			.collect();
		let default_name =
			self.endpoint_label(self.controller.default_playback(), "None");
		let default_option = SelectOption {
			label: format!("Default · {default_name}").into(),
			..SelectOption::default()
		};
		let setup = SelectSetup {
			id: "monitor-select".into(),
			selected_label: match &settings.monitor {
				Some(monitor) => self.endpoint_label(Some(monitor), "Not connected"),
				None => default_option.label.clone(),
			},
			selected_detail: None,
			selected_index: match &settings.monitor {
				Some(monitor) => devices
					.iter()
					.position(|device| device.id == *monitor)
					.map(|index| index + 1),
				None => Some(0),
			},
			options: std::iter::once(default_option)
				.chain(devices.iter().map(endpoint_option))
				.collect(),
			empty_text: "No playback devices.",
			open_menu: self.open_menu_of(SelectId::Monitor),
			should_open_upward: true,
			icon_font: self.icon_font.clone(),
		};
		select(
			setup,
			move |main_window: &mut Self, event, window, cx| {
				if let Some(index) = main_window.follow_select_event(
					SelectId::Monitor,
					event,
					window,
					cx,
				) {
					let monitor =
						index.checked_sub(1).map(|index| devices[index].id.clone());
					main_window.controller.select_monitor(monitor);
				}
			},
			window,
			cx,
		)
	}
}
