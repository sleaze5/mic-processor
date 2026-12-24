use std::time::Duration;

use mic_processor::endpoints::Endpoint;
use mic_processor::engine::{SampleEncoding, StreamFormat};

pub fn stream_format(format: StreamFormat) -> String {
	format!(
		"{} · {}",
		rate_and_channels(format.sample_rate, format.channel_count),
		encoding(format.encoding)
	)
}

pub fn endpoint_format(endpoint: &Endpoint) -> String {
	match (endpoint.sample_rate, endpoint.channel_count) {
		(Some(sample_rate), Some(channel_count)) => {
			rate_and_channels(sample_rate, channel_count)
		},
		_ => String::new(),
	}
}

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

pub fn period(frames: usize, sample_rate: u32) -> String {
	format!(
		"{frames} frames, {:.1} ms",
		frames as f64 * 1000.0 / f64::from(sample_rate)
	)
}

pub fn decibels(decibels: f32) -> String {
	format!("{decibels:.1} dB")
}

/// ITU-R BS.1770 gates everything below this loudness.
const SILENT_LOUDNESS: f32 = -70.0;

pub fn loudness(loudness: f32) -> String {
	if loudness <= SILENT_LOUDNESS {
		"-inf LUFS".to_owned()
	} else {
		format!("{loudness:.1} LUFS")
	}
}

pub fn percentage(share: f64) -> String {
	format!("{:.1}%", share * 100.0)
}
