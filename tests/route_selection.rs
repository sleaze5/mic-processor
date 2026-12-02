use mic_processor::endpoints::{
	Cable, Endpoint, EndpointDirection, EndpointId, RouteBlocker, RouteSelection,
	find_vb_audio_cables, select_route,
};

fn endpoint(
	id: &str,
	name: &str,
	interface_name: &str,
	direction: EndpointDirection,
) -> Endpoint {
	Endpoint {
		id: EndpointId::new(id),
		name: name.to_owned(),
		interface_name: interface_name.to_owned(),
		direction,
		sample_rate: Some(48_000),
		channel_count: Some(2),
	}
}

/// The endpoints of a computer with a USB headset and VB-CABLE, named as Windows
/// names them.
fn headset_and_vb_cable() -> Vec<Endpoint> {
	use EndpointDirection::{Capture, Render};
	vec![
		endpoint(
			"headset-speakers",
			"Speakers (Sound Blaster G3)",
			"Sound Blaster G3",
			Render,
		),
		endpoint(
			"headset-microphone",
			"Microphone (Sound Blaster G3)",
			"Sound Blaster G3",
			Capture,
		),
		endpoint(
			"cable-input",
			"CABLE Input (VB-Audio Virtual Cable)",
			"VB-Audio Virtual Cable",
			Render,
		),
		endpoint(
			"cable-output",
			"CABLE Output (VB-Audio Virtual Cable)",
			"VB-Audio Virtual Cable",
			Capture,
		),
	]
}

fn vb_cable() -> Cable {
	Cable {
		output: EndpointId::new("cable-input"),
		virtual_microphone: Some(EndpointId::new("cable-output")),
	}
}

#[test]
fn vb_audio_cables_pair_by_interface_even_when_renamed() {
	use EndpointDirection::{Capture, Render};
	let endpoints = vec![
		endpoint("a-input", "Stream mix", "VB-Audio Cable A", Render),
		endpoint("a-output", "Processed microphone", "VB-Audio Cable A", Capture),
		endpoint(
			"b-input",
			"CABLE-B Input (VB-Audio Cable B)",
			"VB-Audio Cable B",
			Render,
		),
		endpoint(
			"b-output",
			"CABLE-B Output (VB-Audio Cable B)",
			"VB-Audio Cable B",
			Capture,
		),
	];

	let cables = find_vb_audio_cables(&endpoints);

	assert_eq!(
		cables,
		[
			Cable {
				output: EndpointId::new("a-input"),
				virtual_microphone: Some(EndpointId::new("a-output"))
			},
			Cable {
				output: EndpointId::new("b-input"),
				virtual_microphone: Some(EndpointId::new("b-output"))
			},
		]
	);
}

#[test]
fn headsets_and_voicemeeter_are_no_cables() {
	use EndpointDirection::{Capture, Render};
	let endpoints = vec![
		endpoint(
			"headset-speakers",
			"Speakers (Sound Blaster G3)",
			"Sound Blaster G3",
			Render,
		),
		endpoint(
			"headset-microphone",
			"Microphone (Sound Blaster G3)",
			"Sound Blaster G3",
			Capture,
		),
		endpoint(
			"vaio-input",
			"VoiceMeeter Input (VB-Audio VoiceMeeter VAIO)",
			"VB-Audio VoiceMeeter VAIO",
			Render,
		),
		endpoint(
			"vaio-output",
			"VoiceMeeter Output (VB-Audio VoiceMeeter VAIO)",
			"VB-Audio VoiceMeeter VAIO",
			Capture,
		),
	];

	assert_eq!(find_vb_audio_cables(&endpoints), []);
}

#[test]
fn first_launch_uses_the_default_microphone_and_vb_cable() {
	let route = select_route(
		None,
		None,
		&headset_and_vb_cable(),
		Some(&EndpointId::new("headset-microphone")),
	);

	assert_eq!(
		route,
		Ok(RouteSelection {
			input: EndpointId::new("headset-microphone"),
			cable: vb_cable()
		})
	);
}

#[test]
fn first_launch_never_captures_a_virtual_microphone_that_is_the_default() {
	let route = select_route(
		None,
		None,
		&headset_and_vb_cable(),
		Some(&EndpointId::new("cable-output")),
	);

	assert_eq!(route, Err(RouteBlocker::InputNotSelected));
}

#[test]
fn saved_input_that_is_unavailable_is_never_replaced() {
	let saved_input = EndpointId::new("disconnected-microphone");

	let route = select_route(
		Some(&saved_input),
		Some(&vb_cable()),
		&headset_and_vb_cable(),
		Some(&EndpointId::new("headset-microphone")),
	);

	assert_eq!(route, Err(RouteBlocker::InputUnavailable));
}

#[test]
fn saved_output_that_is_unavailable_is_never_replaced() {
	let disconnected_cable = Cable {
		output: EndpointId::new("disconnected-cable-input"),
		virtual_microphone: Some(EndpointId::new("disconnected-cable-output")),
	};

	let route = select_route(
		Some(&EndpointId::new("headset-microphone")),
		Some(&disconnected_cable),
		&headset_and_vb_cable(),
		None,
	);

	assert_eq!(route, Err(RouteBlocker::OutputUnavailable));
}

#[test]
fn capturing_the_virtual_microphone_of_the_cable_is_rejected() {
	let route = select_route(
		Some(&EndpointId::new("cable-output")),
		Some(&vb_cable()),
		&headset_and_vb_cable(),
		None,
	);

	assert_eq!(route, Err(RouteBlocker::InputIsVirtualMicrophone));
}

#[test]
fn no_cable_requires_setup() {
	let endpoints: Vec<Endpoint> = headset_and_vb_cable()
		.into_iter()
		.filter(|endpoint| !endpoint.interface_name.starts_with("VB-Audio"))
		.collect();

	let route = select_route(
		None,
		None,
		&endpoints,
		Some(&EndpointId::new("headset-microphone")),
	);

	assert_eq!(route, Err(RouteBlocker::CableNotSelected));
}
