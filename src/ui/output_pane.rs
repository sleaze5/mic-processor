use gpui::{Context, Div, Rgba, Window, div, prelude::*, relative};
use mic_processor::dsp::noise_suppression::{
	FRAME_MILLISECONDS, FRAME_SAMPLES, allows_low_latency,
};
use mic_processor::endpoints::{EndpointDirection, is_vb_audio_cable};
use mic_processor::engine::BlockSize;

use super::assets::Icon;
use super::controls::{
	MenuSetup, SelectOption, disabled_icon_button, expander, icon_button, measurement,
	muted_text, pane_row, row_icon, section, select_field, switch, warning_row,
};
use super::help::{Explained, Help};
use super::input_pane::EndpointPicker;
use super::value_field::{NumberField, ValueId};
use super::{MainWindow, SelectId, formats, theme};
use crate::app::Microphone;

const BLOCK_SIZE_HELP: &str = "The samples that the effects process at once. A small block has less latency, and a large block needs less processor time.";

impl MainWindow {
	pub(super) fn render_output(&self, window: &Window, cx: &Context<Self>) -> Div {
		let settings = self.controller.settings();
		let is_cable = self
			.controller
			.endpoint(settings.output.as_ref())
			.is_none_or(is_vb_audio_cable);
		let picker = EndpointPicker {
			select_id: SelectId::Output,
			id: "output-select",
			label: "Output device",
			help: "The input end of the virtual audio cable, to which the app plays the processed signal.",
			direction: EndpointDirection::Render,
			selected: settings.output.clone(),
			format: self
				.controller
				.engine()
				.map(|engine| engine.details().output_format),
			default_label: None,
			excluded: None,
			placeholder: "Select an output device",
			empty_text: "No output devices. Install VB-CABLE.",
		};
		let output = self.render_endpoint_picker(
			picker,
			|main_window, output| {
				if let Some(output) = output {
					main_window.controller.select_output(output);
				}
			},
			window,
			cx,
		);
		section("Output", div())
			.child(pane_row(row_icon("Output device", Icon::Speaker), output))
			.when(!is_cable, |section| {
				let help = Help::new(
					"Not a VB-Audio cable",
					"If this device plays through speakers, the microphone can pick it up and feed back.",
				);
				section.child(Explained::new("not-a-cable", help, |warning| {
					warning.child(warning_row("This is not a VB-Audio cable."))
				}))
			})
	}

	pub(super) fn render_virtual_microphone(
		&mut self,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Div {
		const TITLE: &str = "Virtual microphone";
		let selected = self.controller.settings().virtual_microphone.clone();
		let is_selected = selected.is_some();
		let picker = EndpointPicker {
			select_id: SelectId::VirtualMicrophone,
			id: "virtual-microphone-select",
			label: TITLE,
			help: "The other end of the cable. Select this device in the apps that record you.",
			direction: EndpointDirection::Capture,
			selected,
			format: None,
			default_label: None,
			excluded: None,
			placeholder: "Select the virtual microphone",
			empty_text: "No virtual microphones. Install VB-CABLE.",
		};
		let microphone = self.render_endpoint_picker(
			picker,
			|main_window, microphone| {
				if let Some(microphone) = microphone {
					main_window.controller.select_virtual_microphone(microphone);
				}
			},
			window,
			cx,
		);
		let volume = self.render_windows_microphone(Microphone::Virtual, window, cx);
		let mark = is_selected.then(|| self.render_default_mark()).flatten();
		section(TITLE, div().children(mark))
			.child(pane_row(
				row_icon("Virtual microphone device", Icon::Microphone),
				microphone,
			))
			.children(volume)
			.when(is_selected, |section| section.children(self.render_default_role(cx)))
	}

	pub(super) fn render_monitoring(
		&mut self,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Div {
		const TITLE: &str = "Monitoring";
		let is_monitoring = self.controller.is_monitoring();
		let turn_on = switch("monitoring-switch", TITLE, is_monitoring)
			.help(Help::new(
				TITLE,
				"Plays the processed output on another device, so that you can hear yourself. Use headphones to prevent feedback.",
			))
			.on_click(cx.listener(move |main_window, _, _, cx| {
				main_window.controller.set_monitoring(!is_monitoring);
				cx.notify();
			}));
		let default_name =
			self.endpoint_label(self.controller.default_playback(), "None");
		let settings = self.controller.settings();
		let picker = EndpointPicker {
			select_id: SelectId::Monitor,
			id: "monitor-select",
			label: "Monitoring device",
			help: "The device that plays the processed output for you.",
			direction: EndpointDirection::Render,
			selected: settings.monitor.clone(),
			format: None,
			default_label: Some(format!("Default · {default_name}").into()),
			excluded: settings.output.clone(),
			placeholder: "Not connected",
			empty_text: "No playback devices.",
		};
		let monitor = self.render_endpoint_picker(
			picker,
			|main_window, monitor| main_window.controller.select_monitor(monitor),
			window,
			cx,
		);
		let volume = self.render_monitor_volume(cx);
		let problem = self.controller.monitor_problem().map(str::to_owned);
		section(TITLE, turn_on)
			.child(pane_row(row_icon("Monitoring device", Icon::Headphones), monitor))
			.child(volume)
			.children(problem.map(warning_row))
	}

	fn render_monitor_volume(&mut self, cx: &mut Context<Self>) -> Div {
		const NAME: &str = "Volume of monitoring";
		const RESET: &str = "Reset Volume of monitoring";
		let id = ValueId::MonitorVolume;
		let reset = if self.is_at_default(id) {
			disabled_icon_button(
				"monitor-volume-reset",
				Icon::Reset,
				RESET,
				"The volume is at its default.",
			)
			.into_any_element()
		} else {
			icon_button("monitor-volume-reset", Icon::Reset, RESET)
				.help(Help::new(RESET, "Sets the volume back to its default."))
				.on_click(cx.listener(move |main_window, _, _, cx| {
					main_window.reset_value(id);
					cx.notify();
				}))
				.into_any_element()
		};
		let field = NumberField::new(id, NAME, self.help_of_value(id, NAME));
		pane_row(row_icon(NAME, Icon::Volume), self.render_number(field, cx))
			.child(reset)
	}

	fn render_block_size(&self, window: &Window, cx: &Context<Self>) -> Div {
		const LABEL: &str = "Block size";
		let selected = self.controller.settings().block_size;
		let samples = |size: BlockSize| format!("{} samples", size.sample_count());
		let duration =
			|size: BlockSize| format!("{:.2} ms", size.duration_milliseconds());
		let open_menu = self.open_menu_of(SelectId::BlockSize);
		let low_latency = if allows_low_latency(selected.sample_count()) {
			format!(
				" This size is a multiple of the {FRAME_SAMPLES} samples of RNNoise, so Low latency saves {FRAME_MILLISECONDS:.0} ms."
			)
		} else {
			String::new()
		};
		let trigger = select_field(
			"block-size".into(),
			LABEL,
			format!("{} · {}", samples(selected), duration(selected)).into(),
			open_menu.is_some(),
		)
		.help(Help::new(LABEL, format!("{BLOCK_SIZE_HELP}{low_latency}")));
		let setup = MenuSetup {
			id: "block-size".into(),
			selected_index: BlockSize::OPTIONS
				.iter()
				.position(|size| *size == selected),
			options: BlockSize::OPTIONS
				.iter()
				.map(|size| SelectOption {
					label: samples(*size).into(),
					detail: duration(*size).into(),
					..SelectOption::default()
				})
				.collect(),
			open_menu,
		};
		let sizes = Self::render_menu(
			SelectId::BlockSize,
			trigger,
			setup,
			|main_window, index, _| {
				if let Some(size) = BlockSize::OPTIONS.get(index) {
					main_window.controller.select_block_size(*size);
				}
			},
			window,
			cx,
		);
		pane_row(row_icon(LABEL, Icon::BlockSize), sizes.flex_1())
	}

	/// The delay from the input device to the output device with its parts, and the
	/// block size, which sets most of it.
	pub(super) fn render_latency(&self, window: &Window, cx: &Context<Self>) -> Div {
		const TITLE: &str = "Latency";
		const DETAILS: &str = "Parts of the latency";
		let block_size = self.render_block_size(window, cx);
		let Some(engine) = self.controller.engine() else {
			return section(TITLE, muted_text("Not running")).child(block_size);
		};
		let latency = engine.latency_parts();
		let total = latency.total();
		let parts = [
			("Block", latency.block, "The time to fill one block with samples."),
			(
				"Effects",
				latency.effects,
				"The time that the effects look ahead or collect samples.",
			),
			(
				"Queue",
				latency.queue,
				"The samples that wait between the input device and the output device.",
			),
			(
				"Resampling",
				latency.resampling,
				"The time to convert the sample rates of the devices.",
			),
			(
				"Devices",
				latency.device_periods,
				"The periods of the input device and the output device.",
			),
		];
		let colors = theme::latency_parts();
		let bar =
			div().flex().h(theme::LATENCY_BAR_HEIGHT).gap(theme::LINE_WIDTH).children(
				parts
					.iter()
					.zip(colors)
					.filter(|((_, part, _), _)| !part.is_zero())
					.map(|((_, part, _), color)| {
						let share = part.as_secs_f32() / total.as_secs_f32();
						div().h_full().w(relative(share)).bg(color)
					}),
			);
		let bar = Explained::new(
			"latency-bar",
			Help::new(
				TITLE,
				"The delay from the input device to the output device. The cable and the recording app add their own buffers.",
			),
			|area| area.flex_1().min_w_0().py_1().child(bar),
		);
		let is_expanded = self.is_latency_expanded;
		let expander = expander("latency-details", DETAILS, is_expanded)
			.help(Help::new(DETAILS, "Shows or hides each part and the clock drift."))
			.on_click(cx.listener(move |main_window, _, _, cx| {
				main_window.is_latency_expanded = !is_expanded;
				cx.notify();
			}));
		let bar_row = pane_row(row_icon(TITLE, Icon::Latency), bar).child(expander);
		let details = is_expanded.then(|| {
			let drift = engine.meters().output().drift_correction_ppm();
			let rows = parts.into_iter().zip(colors).map(|((name, part, help), color)| {
				latency_row(name, &formats::milliseconds(part), help, Some(color))
			});
			div().children(rows).child(latency_row(
				"Clock drift",
				&format!("{drift:+.1} ppm"),
				"How much the app stretches the signal, because the clocks of the two devices never run at exactly the same speed.",
				None,
			))
		});
		section(TITLE, measurement(&formats::milliseconds(total)))
			.child(block_size)
			.child(bar_row)
			.children(details)
	}
}

fn latency_row(
	name: &'static str,
	value: &str,
	help: &'static str,
	color: Option<Rgba>,
) -> Explained {
	let mark = div().size(theme::STATUS_MARK_SIZE).when_some(color, Styled::bg);
	Explained::new(name, Help::new(name, help), |row| {
		row.child(
			pane_row(mark, div().flex_1().text_color(theme::text_muted()).child(name))
				.child(measurement(value))
				.min_h(theme::FACT_HEIGHT),
		)
	})
}
