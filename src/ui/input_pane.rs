use gpui::{Context, Div, SharedString, Window, prelude::*};
use mic_processor::endpoints::{Endpoint, EndpointDirection, EndpointId};
use mic_processor::engine::CaptureMode;

use super::controls::{
	MenuSetup, SelectOption, Tone, labeled, muted_text, option_button, options_row,
	section, select_field, toned_text,
};
use super::help::Help;
use super::{MainWindow, SelectId, formats};
use crate::app::Microphone;

const CAPTURE_MODES: [(CaptureMode, &str, &str); 3] = [
	(
		CaptureMode::SharedRaw,
		"Shared Raw",
		"Skips Windows processing and APOs where the device allows it.",
	),
	(
		CaptureMode::Shared,
		"Shared",
		"Applies Windows processing and APOs, such as Equalizer APO.",
	),
	(
		CaptureMode::Exclusive,
		"Exclusive",
		"Takes the device for this app alone, without APOs. Other apps cannot record it.",
	),
];

/// The select of a device of the route.
pub(super) struct EndpointPicker {
	pub select_id: SelectId,
	pub id: &'static str,
	pub label: &'static str,
	pub help: &'static str,
	pub direction: EndpointDirection,
	pub selected: Option<EndpointId>,
	/// The first option of a device that Windows can choose.
	pub default_label: Option<SharedString>,
	pub excluded: Option<EndpointId>,
	pub placeholder: &'static str,
	pub empty_text: &'static str,
}

impl MainWindow {
	pub(super) fn render_input(
		&mut self,
		window: &Window,
		cx: &mut Context<Self>,
	) -> Div {
		let format =
			self.controller.engine().map(|engine| engine.details().input_format);
		let picker = EndpointPicker {
			select_id: SelectId::Input,
			id: "input-select",
			label: "Input device",
			help: "The microphone that the app processes.",
			direction: EndpointDirection::Capture,
			selected: self.controller.settings().input.clone(),
			default_label: None,
			excluded: None,
			placeholder: "Select an input device",
			empty_text: "No input devices. Connect a microphone.",
		};
		let input = self.render_endpoint_picker(
			picker,
			|main_window, input| {
				if let Some(input) = input {
					main_window.controller.select_input(input);
				}
			},
			window,
			cx,
		);
		section("Input", muted_text(format.map_or_default(formats::stream_format)))
			.child(labeled("Input device", input))
			.child(self.render_capture_mode(cx))
			.children(self.render_windows_microphone(Microphone::Input, cx))
	}

	fn render_capture_mode(&self, cx: &Context<Self>) -> Div {
		let requested_mode = self.controller.settings().capture_mode;
		let has_fallen_back = self.controller.engine().is_some_and(|engine| {
			engine.details().active_capture_mode != requested_mode
		});
		let modes = CAPTURE_MODES.map(|(mode, label, description)| {
			option_button(label, label, mode == requested_mode)
				.help(Help::new(format!("Capture mode: {label}"), description))
				.on_click(cx.listener(move |main_window, _, _, cx| {
					main_window.controller.select_capture_mode(mode);
					cx.notify();
				}))
		});
		labeled("Capture mode", options_row().children(modes)).when(
			has_fallen_back,
			|group| {
				group.child(toned_text(
					"This device allows no raw capture, so its APOs still apply. Select Exclusive, or remove the APO.",
					Tone::Warning,
				))
			},
		)
	}

	/// Calls `on_select` with `None` for the default option.
	pub(super) fn render_endpoint_picker(
		&self,
		picker: EndpointPicker,
		on_select: impl Fn(&mut Self, Option<EndpointId>) + 'static,
		window: &Window,
		cx: &Context<Self>,
	) -> Div {
		let endpoints: Vec<Endpoint> = self
			.controller
			.endpoints_in(picker.direction)
			.filter(|endpoint| picker.excluded.as_ref() != Some(&endpoint.id))
			.cloned()
			.collect();
		let selected = picker.selected.as_ref();
		let selected_label = match (&picker.default_label, selected) {
			(Some(default_label), None) => default_label.clone(),
			_ => self.endpoint_label(selected, picker.placeholder),
		};
		let default_count = usize::from(picker.default_label.is_some());
		let selected_index = match selected {
			Some(selected) => endpoints
				.iter()
				.position(|endpoint| endpoint.id == *selected)
				.map(|index| index + default_count),
			None => picker.default_label.as_ref().map(|_| 0),
		};
		let default_option = picker
			.default_label
			.map(|label| SelectOption { label, ..SelectOption::default() });
		let mut options: Vec<SelectOption> = default_option
			.into_iter()
			.chain(endpoints.iter().map(endpoint_option))
			.collect();
		if options.is_empty() {
			options.push(SelectOption {
				label: picker.empty_text.into(),
				is_disabled: true,
				..SelectOption::default()
			});
		}
		let open_menu = self.open_menu_of(picker.select_id);
		let endpoint_text = selected.map_or_default(|selected| {
			format!("{selected_label}\nEndpoint ID {}", selected.as_str())
		});
		let help = Help::new(picker.label, picker.help)
			.with_facts(move || endpoint_text.clone());
		let trigger = select_field(
			picker.id.into(),
			picker.label,
			selected_label,
			open_menu.is_some(),
		)
		.help(help);
		let setup =
			MenuSetup { id: picker.id.into(), selected_index, options, open_menu };
		Self::render_menu(
			picker.select_id,
			trigger,
			setup,
			move |main_window, index, _| {
				let endpoint = index
					.checked_sub(default_count)
					.and_then(|index| endpoints.get(index))
					.map(|endpoint| endpoint.id.clone());
				on_select(main_window, endpoint);
			},
			window,
			cx,
		)
	}

	pub(super) fn endpoint_label(
		&self,
		id: Option<&EndpointId>,
		placeholder: &'static str,
	) -> SharedString {
		match (id, self.controller.endpoint(id)) {
			(_, Some(endpoint)) => endpoint.name.clone().into(),
			(Some(_), None) => "Not connected".into(),
			(None, None) => placeholder.into(),
		}
	}
}

fn endpoint_option(endpoint: &Endpoint) -> SelectOption {
	SelectOption {
		label: endpoint.name.clone().into(),
		detail: formats::endpoint_format(endpoint).into(),
		..SelectOption::default()
	}
}
