//! Short descriptions of formats and durations for the UI.

use std::time::Duration;

use mic_processor::endpoints::Endpoint;
use mic_processor::engine::{SampleEncoding, StreamFormat};

/// Such as "48 kHz · 2 ch · 32-bit float".
pub fn stream_format(format: StreamFormat) -> String {
	format!(
		"{} · {}",
		rate_and_channels(format.sample_rate, format.channel_count),
		encoding(format.encoding)
	)
}

/// The default format in Windows Sound settings, such as "48 kHz · 2 ch".
pub fn endpoint_format(endpoint: &Endpoint) -> String {
	match (endpoint.sample_rate, endpoint.channel_count) {
		(Some(sample_rate), Some(channel_count)) => {
			rate_and_channels(sample_rate, channel_count)
		},
		_ => String::new(),
	}
}

/// Such as "48 kHz · 2 ch".
pub fn rate_and_channels(sample_rate: u32, channel_count: usize) -> String {
	format!("{} kHz · {channel_count} ch", f64::from(sample_rate) / 1000.0)
}

fn encoding(encoding: SampleEncoding) -> &'static str {
	match encoding {
		SampleEncoding::Float32 => "32-bit float",
		SampleEncoding::Int16 => "16-bit",
		SampleEncoding::Int24 => "24-bit",
		SampleEncoding::Int32 => "32-bit",
	}
}

pub fn milliseconds(duration: Duration) -> String {
	format!("{:.1} ms", duration.as_secs_f64() * 1000.0)
}

/// A period of a device, such as "10.0 ms · 480 frames".
pub fn period(frames: usize, sample_rate: u32) -> String {
	format!(
		"{:.1} ms · {frames} frames",
		frames as f64 * 1000.0 / f64::from(sample_rate)
	)
}

/// A share as a percentage, with one decimal below 10%, such as "0.7%" or "23%".
pub fn percentage(share: f64) -> String {
	let percent = share * 100.0;
	if percent < 10.0 { format!("{percent:.1}%") } else { format!("{percent:.0}%") }
}
