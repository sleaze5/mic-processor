use mic_processor::endpoints::{
	Adapter, Cable, Endpoint, EndpointDirection, EndpointId, RouteBlocker,
	RouteSelection, SavedRoute, adapter_instance_id, find_vb_audio_cable, select_route,
};

fn endpoint(
	id: &str,
	name: &str,
	adapter: Option<(&str, &str)>,
	direction: EndpointDirection,
) -> Endpoint {
	Endpoint {
		id: EndpointId::new(id),
		name: name.to_owned(),
		adapter: adapter.map(|(instance_id, hardware_id)| Adapter {
			instance_id: instance_id.to_owned(),
			hardware_ids: vec![hardware_id.to_owned()],
		}),
		direction,
		sample_rate: Some(48_000),
		channel_count: Some(2),
	}
}

const HEADSET: (&str, &str) = (r"USB\VID_041E&PID_3264\0001", r"USB\VID_041E&PID_3264");
const VB_CABLE: (&str, &str) = (r"ROOT\MEDIA\0000", "VBAudioVACWDM");

fn headset_and_vb_cable() -> Vec<Endpoint> {
	use EndpointDirection::{Capture, Render};
	vec![
		endpoint(
			"headset-speakers",
			"Speakers (Sound Blaster G3)",
			Some(HEADSET),
			Render,
		),
		endpoint(
			"headset-microphone",
			"Microphone (Sound Blaster G3)",
			Some(HEADSET),
			Capture,
		),
		endpoint(
			"cable-input",
			"CABLE Input (VB-Audio Virtual Cable)",
			Some(VB_CABLE),
			Render,
		),
		endpoint(
			"cable-output",
			"CABLE Output (VB-Audio Virtual Cable)",
			Some(VB_CABLE),
			Capture,
		),
	]
}

fn saved<'a>(
	input: Option<&'a EndpointId>,
	output: Option<&'a EndpointId>,
	virtual_microphone: Option<&'a EndpointId>,
) -> SavedRoute<'a> {
	SavedRoute { input, output, virtual_microphone }
}

#[test]
fn adapter_instance_id_comes_from_the_connected_device_interface() {
	for (device_id, expected) in [
		(
			r"{2}.\\?\root#media#0000#{6994ad04-93ef-11d0-a3cc-00a0c9223196}\wave",
			Some(r"ROOT\MEDIA\0000"),
		),
		(
			r"\\?\usb#vid_041e&pid_3264&mi_00#7&2a7c1b8&0&0000#{6994ad04-93ef-11d0-a3cc-00a0c9223196}\global",
			Some(r"USB\VID_041E&PID_3264&MI_00\7&2A7C1B8&0&0000"),
		),
		("{0.0.0.00000000}.{cable-input}", None),
	] {
		assert_eq!(adapter_instance_id(device_id).as_deref(), expected, "{device_id}");
	}
}

#[test]
fn vb_cable_pairs_by_hardware_even_when_renamed() {
	use EndpointDirection::{Capture, Render};
	let endpoints = vec![
		endpoint("cable-output", "Processed microphone", Some(VB_CABLE), Capture),
		endpoint("cable-input", "Stream mix", Some(VB_CABLE), Render),
	];

	assert_eq!(
		find_vb_audio_cable(&endpoints),
		Some(Cable {
			output: EndpointId::new("cable-input"),
			virtual_microphone: EndpointId::new("cable-output"),
		})
	);
}

#[test]
fn headsets_voicemeeter_and_lookalike_names_are_no_vb_cable() {
	use EndpointDirection::{Capture, Render};
	let voicemeeter = (r"ROOT\MEDIA\0001", "VBAudioVMVAIOMME");
	let endpoints = vec![
		endpoint(
			"headset-speakers",
			"Speakers (Sound Blaster G3)",
			Some(HEADSET),
			Render,
		),
		endpoint(
			"headset-microphone",
			"Microphone (Sound Blaster G3)",
			Some(HEADSET),
			Capture,
		),
		endpoint("vaio-input", "VoiceMeeter Input", Some(voicemeeter), Render),
		endpoint("vaio-output", "VoiceMeeter Output", Some(voicemeeter), Capture),
		endpoint("renamed-input", "CABLE Input (VB-Audio Virtual Cable)", None, Render),
		endpoint(
			"renamed-output",
			"CABLE Output (VB-Audio Virtual Cable)",
			None,
			Capture,
		),
	];

	assert_eq!(find_vb_audio_cable(&endpoints), None);
}

#[test]
fn first_launch_uses_the_default_microphone_and_vb_cable() {
	let route = select_route(
		SavedRoute::default(),
		&headset_and_vb_cable(),
		Some(&EndpointId::new("headset-microphone")),
	);

	assert_eq!(
		route,
		Ok(RouteSelection {
			input: EndpointId::new("headset-microphone"),
			output: EndpointId::new("cable-input"),
			virtual_microphone: Some(EndpointId::new("cable-output")),
		})
	);
}

#[test]
fn saved_output_and_virtual_microphone_are_never_replaced_by_vb_cable() {
	let input = EndpointId::new("headset-microphone");
	let output = EndpointId::new("headset-speakers");
	let virtual_microphone = EndpointId::new("headset-microphone-2");

	let route = select_route(
		saved(Some(&input), Some(&output), Some(&virtual_microphone)),
		&headset_and_vb_cable(),
		None,
	);

	assert_eq!(
		route,
		Ok(RouteSelection {
			input,
			output,
			virtual_microphone: Some(virtual_microphone)
		})
	);
}

#[test]
fn missing_virtual_microphone_comes_from_vb_cable() {
	let input = EndpointId::new("headset-microphone");
	let output = EndpointId::new("cable-input");

	let route = select_route(
		saved(Some(&input), Some(&output), None),
		&headset_and_vb_cable(),
		None,
	);

	assert_eq!(
		route.map(|route| route.virtual_microphone),
		Ok(Some(EndpointId::new("cable-output")))
	);
}

#[test]
fn first_launch_never_captures_a_virtual_microphone_that_is_the_default() {
	let route = select_route(
		SavedRoute::default(),
		&headset_and_vb_cable(),
		Some(&EndpointId::new("cable-output")),
	);

	assert_eq!(route, Err(RouteBlocker::InputNotSelected));
}

#[test]
fn first_launch_never_captures_the_saved_virtual_microphone_that_is_the_default() {
	let virtual_microphone = EndpointId::new("headset-microphone");

	let route = select_route(
		saved(None, None, Some(&virtual_microphone)),
		&headset_and_vb_cable(),
		Some(&virtual_microphone),
	);

	assert_eq!(route, Err(RouteBlocker::InputNotSelected));
}

#[test]
fn saved_input_that_is_unavailable_is_never_replaced() {
	let saved_input = EndpointId::new("disconnected-microphone");

	let route = select_route(
		saved(Some(&saved_input), Some(&EndpointId::new("cable-input")), None),
		&headset_and_vb_cable(),
		Some(&EndpointId::new("headset-microphone")),
	);

	assert_eq!(route, Err(RouteBlocker::InputUnavailable));
}

#[test]
fn saved_output_that_is_unavailable_is_never_replaced() {
	let route = select_route(
		saved(
			Some(&EndpointId::new("headset-microphone")),
			Some(&EndpointId::new("disconnected-cable-input")),
			None,
		),
		&headset_and_vb_cable(),
		None,
	);

	assert_eq!(route, Err(RouteBlocker::OutputUnavailable));
}

#[test]
fn capturing_the_virtual_microphone_is_rejected() {
	let virtual_microphone = EndpointId::new("cable-output");

	let route = select_route(
		saved(
			Some(&virtual_microphone),
			Some(&EndpointId::new("cable-input")),
			Some(&virtual_microphone),
		),
		&headset_and_vb_cable(),
		None,
	);

	assert_eq!(route, Err(RouteBlocker::InputIsVirtualMicrophone));
}

#[test]
fn no_vb_cable_requires_an_output_device() {
	let endpoints: Vec<Endpoint> = headset_and_vb_cable()
		.into_iter()
		.filter(|endpoint| {
			endpoint.adapter.as_ref().map(|adapter| adapter.instance_id.as_str())
				!= Some(VB_CABLE.0)
		})
		.collect();

	let route = select_route(
		SavedRoute::default(),
		&endpoints,
		Some(&EndpointId::new("headset-microphone")),
	);

	assert_eq!(route, Err(RouteBlocker::OutputNotSelected));
}
