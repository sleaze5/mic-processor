//! Checks the route on real devices. It needs a microphone and VB-CABLE, and no
//! other app may play into the cable. Run it with `cargo xtask test --hardware`,
//! and speak into the microphone while it runs: some devices, such as the Sound
//! Blaster G3, send exact zeros while the room is quiet.
//! Set `MIC_PROCESSOR_TEST_INPUT` to part of the microphone name to select it.
//! Otherwise, the test uses the default microphone of Windows.

use std::thread;
use std::time::Duration;

use mic_processor::endpoints::{
	Endpoint, EndpointDirection, EndpointId, find_default_capture_endpoint,
	find_vb_audio_cables, list_endpoints,
};
use mic_processor::engine::{BlockSize, CaptureMode, Engine, EngineRoute};
use wasapi::{DeviceEnumerator, Direction, SampleType, StreamMode};

/// The route needs a moment to fill its queue before audio reaches the cable.
const START_DELAY: Duration = Duration::from_secs(1);
/// Long enough for the tester to start speaking after the test starts.
const SPEECH_RECORDING_MILLISECONDS: usize = 10_000;
const SILENCE_RECORDING_MILLISECONDS: usize = 2000;

fn find_test_input(endpoints: &[Endpoint]) -> EndpointId {
	let is_capture =
		|endpoint: &&Endpoint| endpoint.direction == EndpointDirection::Capture;
	if let Ok(name_part) = std::env::var("MIC_PROCESSOR_TEST_INPUT") {
		return endpoints
			.iter()
			.filter(is_capture)
			.find(|endpoint| endpoint.name.contains(&name_part))
			.map(|endpoint| endpoint.id.clone())
			.expect("an active capture device matches MIC_PROCESSOR_TEST_INPUT");
	}
	find_default_capture_endpoint()
		.expect("Windows lists the default microphone")
		.expect("Windows has a default microphone")
}

/// Records the first channel of a capture endpoint in shared mode.
fn record_first_channel(endpoint: &EndpointId, milliseconds: usize) -> Vec<f32> {
	wasapi::initialize_mta().ok().expect("COM initializes");
	let device =
		DeviceEnumerator::new().unwrap().get_device(endpoint.as_str()).unwrap();
	let mut client = device.get_iaudioclient().unwrap();
	let format = client.get_mixformat().unwrap();
	assert_eq!(
		format.get_subformat().unwrap(),
		SampleType::Float,
		"shared mode mixes in float"
	);
	let mode = StreamMode::EventsShared { autoconvert: false, buffer_duration_hns: 0 };
	client.initialize_client(&format, Direction::Capture, mode, None).unwrap();
	let event = client.set_get_eventhandle().unwrap();
	let capture_client = client.get_audiocaptureclient().unwrap();
	let frame_bytes = format.get_blockalign() as usize;
	let wanted_frames = format.get_samplespersec() as usize * milliseconds / 1000;
	let mut packet = vec![0; client.get_buffer_size().unwrap() as usize * frame_bytes];
	let mut first_channel = Vec::with_capacity(wanted_frames);

	client.start_stream().unwrap();
	while first_channel.len() < wanted_frames {
		event.wait_for_event(1000).expect("the capture device sends events");
		loop {
			let (frame_count, _) =
				capture_client.read_from_device(&mut packet).unwrap();
			if frame_count == 0 {
				break;
			}
			let packet_bytes = &packet[..frame_count as usize * frame_bytes];
			for frame in packet_bytes.chunks_exact(frame_bytes) {
				first_channel
					.push(f32::from_le_bytes([frame[0], frame[1], frame[2], frame[3]]));
			}
		}
	}
	client.stop_stream().unwrap();
	first_channel
}

#[test]
#[ignore = "needs a microphone, speech, and VB-CABLE, with no other app playing into the cable"]
fn microphone_reaches_the_virtual_microphone_only_while_the_route_runs() {
	let endpoints = list_endpoints().unwrap();
	let cable = find_vb_audio_cables(&endpoints)
		.into_iter()
		.next()
		.expect("VB-CABLE is installed");
	let input = find_test_input(&endpoints);
	let virtual_microphone =
		cable.virtual_microphone.clone().expect("VB-CABLE has a virtual microphone");
	assert_ne!(input, virtual_microphone, "select a physical microphone");

	let engine = Engine::start(&EngineRoute {
		input,
		capture_mode: CaptureMode::SharedRaw,
		output: cable.output.clone(),
		block_size: BlockSize::default(),
		channel_mix: None,
	})
	.unwrap();
	thread::sleep(START_DELAY);
	let while_running =
		record_first_channel(&virtual_microphone, SPEECH_RECORDING_MILLISECONDS);
	let processed_peak = engine.meters().take_levels().processed_output.peak;
	assert_eq!(engine.failure(), None);
	assert_eq!(engine.meters().output().underrun_count(), 0);
	drop(engine);
	let after_stop =
		record_first_channel(&virtual_microphone, SILENCE_RECORDING_MILLISECONDS);

	assert!(
		processed_peak > 0.0,
		"the microphone sent only zeros. Speak while the test runs."
	);
	assert!(
		while_running.iter().any(|sample| *sample != 0.0),
		"the virtual microphone stayed silent while the route ran"
	);
	assert!(
		after_stop.iter().all(|sample| *sample == 0.0),
		"another app plays into the cable"
	);
}
