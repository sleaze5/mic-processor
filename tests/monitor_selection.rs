use mic_processor::endpoints::{
	Endpoint, EndpointDirection, EndpointId, MonitorBlocker, select_monitor,
};

fn playback_endpoint(id: &str) -> Endpoint {
	Endpoint {
		id: EndpointId::new(id),
		name: id.to_owned(),
		interface_name: id.to_owned(),
		direction: EndpointDirection::Render,
		sample_rate: Some(48_000),
		channel_count: Some(2),
	}
}

#[test]
fn monitoring_follows_the_saved_device_or_the_default_and_never_the_output() {
	let endpoints = [
		playback_endpoint("cable-input"),
		playback_endpoint("speakers"),
		playback_endpoint("headphones"),
	];
	for (saved, default, expected) in [
		(None, Some("speakers"), Ok("speakers")),
		(Some("headphones"), Some("speakers"), Ok("headphones")),
		(None, None, Err(MonitorBlocker::NoDefaultDevice)),
		(None, Some("cable-input"), Err(MonitorBlocker::IsOutputDevice)),
		(Some("cable-input"), Some("speakers"), Err(MonitorBlocker::IsOutputDevice)),
		(Some("unplugged"), Some("speakers"), Err(MonitorBlocker::Unavailable)),
	] {
		let selected = select_monitor(
			saved.map(EndpointId::new).as_ref(),
			default.map(EndpointId::new).as_ref(),
			&EndpointId::new("cable-input"),
			&endpoints,
		);

		assert_eq!(selected, expected.map(EndpointId::new), "{saved:?} {default:?}");
	}
}
