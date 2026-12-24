use gpui::{Context, Div, Rgba, Window, div, prelude::*, relative};
use mic_processor::dsp::noise_suppression::{
	FRAME_MILLISECONDS, FRAME_SAMPLES, allows_low_latency,
};
use mic_processor::endpoints::{EndpointDirection, is_vb_audio_cable};
use mic_processor::engine::BlockSize;

use super::controls::{
	Tone, labeled, measurement, muted_text, option_button, property_row, section,
	switch, toned_text,
};
use super::help::{Explained, Help};
use super::input_pane::EndpointPicker;
use super::value_field::{NumberField, ValueId};
use super::{MainWindow, SelectId, formats, theme};
use crate::app::Microphone;

/// The smaller block sizes share the first row.
const BLOCK_SIZES_PER_ROW: usize = 5;

const BLOCK_SIZE_HELP: &str = "The samples that the effects process at once. A small block has less latency, and a large block needs less processor time.";

impl MainWindow {
	pub(super) fn render_output(
		&mut self,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Div {
		let format =
			self.controller.engine().map(|engine| engine.details().output_format);
		let settings = self.controller.settings();
		let is_cable = self
			.controller
			.endpoint(settings.output.as_ref())
			.is_none_or(is_vb_audio_cable);
		let has_virtual_microphone = settings.virtual_microphone.is_some();
		let output = EndpointPicker {
			select_id: SelectId::Output,
			id: "output-select",
			label: "Output device",
			help: "The input end of the virtual audio cable, to which the app plays the processed signal.",
			direction: EndpointDirection::Render,
			selected: settings.output.clone(),
			default_label: None,
			excluded: None,
			placeholder: "Select an output device",
			empty_text: "No output devices. Install VB-CABLE.",
		};
		let virtual_microphone = EndpointPicker {
			select_id: SelectId::VirtualMicrophone,
			id: "virtual-microphone-select",
			label: "Virtual microphone",
			help: "The other end of the cable. Select this device in the apps that record you.",
			direction: EndpointDirection::Capture,
			selected: settings.virtual_microphone.clone(),
			default_label: None,
			excluded: None,
			placeholder: "Select the virtual microphone",
			empty_text: "No virtual microphones. Install VB-CABLE.",
		};
		let output = self.render_endpoint_picker(
			output,
			|main_window, output| {
				if let Some(output) = output {
					main_window.controller.select_output(output);
				}
			},
			window,
			cx,
		);
		let virtual_microphone = self.render_endpoint_picker(
			virtual_microphone,
			|main_window, microphone| {
				if let Some(microphone) = microphone {
					main_window.controller.select_virtual_microphone(microphone);
				}
			},
			window,
			cx,
		);
		section("Output", muted_text(format.map_or_default(formats::stream_format)))
			.child(labeled("Output device", output))
			.when(!is_cable, |section| {
				section.child(toned_text(
					"This is not a VB-Audio cable. If it plays through speakers, the microphone can pick it up and feed back.",
					Tone::Warning,
				))
			})
			.child(labeled("Virtual microphone", virtual_microphone))
			.children(self.render_windows_microphone(Microphone::Virtual, cx))
			.when(has_virtual_microphone, |section| {
				section.child(self.render_default_role(cx))
			})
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
		let problem = self
			.controller
			.monitor_problem()
			.map(|problem| toned_text(problem.to_owned(), Tone::Warning));
		let id = ValueId::MonitorVolume;
		let label = "Volume of monitoring";
		let field = NumberField::new(id, label, self.help_of_value(id, label));
		let name = div()
			.flex()
			.items_center()
			.justify_between()
			.child("Volume")
			.children(self.render_value_reset(id, label, cx));
		section(TITLE, turn_on)
			.child(monitor)
			.child(property_row(
				name,
				theme::LABEL_WIDTH,
				self.render_number(field, cx),
			))
			.children(problem)
	}

	pub(super) fn render_block_size(&self, cx: &Context<Self>) -> Div {
		let selected = self.controller.settings().block_size;
		let option = |block_size: BlockSize| {
			let samples = block_size.sample_count();
			let duration = block_size.duration_milliseconds();
			let low_latency = if allows_low_latency(samples) {
				format!(
					" It is a multiple of the {FRAME_SAMPLES} samples of RNNoise, so Low latency saves {FRAME_MILLISECONDS:.0} ms."
				)
			} else {
				String::new()
			};
			let help = Help::new(
				format!("Block size: {samples} samples · {duration:.2} ms"),
				format!("{BLOCK_SIZE_HELP}{low_latency}"),
			);
			option_button(
				("block-size", samples),
				samples.to_string(),
				block_size == selected,
			)
			.help(help)
			.on_click(cx.listener(move |main_window, _, _, cx| {
				main_window.controller.select_block_size(block_size);
				cx.notify();
			}))
		};
		let rows = BlockSize::OPTIONS.chunks(BLOCK_SIZES_PER_ROW).map(|sizes| {
			div().flex().gap_1().children(sizes.iter().copied().map(option))
		});
		let duration = format!(
			"{} samples · {:.2} ms",
			selected.sample_count(),
			selected.duration_milliseconds()
		);
		section("Block size", muted_text(duration)).children(rows)
	}

	/// The delay from the input device to the output device, and its parts.
	pub(super) fn render_latency(&self) -> Div {
		const TITLE: &str = "Latency";
		let Some(engine) = self.controller.engine() else {
			return section(TITLE, div())
				.child(muted_text("The route is not running."));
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
		let rows = parts.into_iter().zip(colors).map(|((name, part, help), color)| {
			latency_row(name, &formats::milliseconds(part), help, Some(color))
		});
		let drift = engine.meters().output().drift_correction_ppm();
		section(TITLE, measurement(&formats::milliseconds(total)))
			.child(Explained::new(
				"latency-bar",
				Help::new(
					TITLE,
					"The delay from the input device to the output device. The cable and the recording app add their own buffers.",
				),
				|area| area.py_1().child(bar),
			))
			.child(div().children(rows).child(latency_row(
				"Clock drift",
				&format!("{drift:+.1} ppm"),
				"How much the app stretches the signal, because the clocks of the two devices never run at exactly the same speed.",
				None,
			)))
	}
}

fn latency_row(
	name: &'static str,
	value: &str,
	help: &'static str,
	color: Option<Rgba>,
) -> Explained {
	Explained::new(name, Help::new(name, help), |row| {
		row.flex()
			.items_center()
			.gap_2p5()
			.h(theme::FACT_HEIGHT)
			.child(
				div()
					.flex_none()
					.size(theme::STATUS_MARK_SIZE)
					.when_some(color, Styled::bg),
			)
			.child(div().flex_1().text_color(theme::text_muted()).child(name))
			.child(measurement(value))
	})
}
