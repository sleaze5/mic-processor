//! The real-time audio of one route: WASAPI streams, channel mixing,
//! resampling, blocks, clock drift, and format conversion.

mod block_size;
mod capture_mode;
mod chain;
mod channel_mix;
mod drift;
mod format;
mod load;
mod loudness;
mod monitor_volume;
mod route;
mod spectrum;
mod streams;
mod waveform;

pub use block_size::BlockSize;
pub use capture_mode::CaptureMode;
pub use chain::{
	ChainController, ChainEntry, ChainError, ChainProcessor, EffectId,
	MAX_CHAIN_LATENCY_SAMPLES, MAX_EFFECTS, create_chain,
};
pub use channel_mix::{ChannelMix, InvalidChannelWeight};
pub use format::{SampleEncoding, StreamFormat};
pub use load::{LoadSample, ProcessingLoad, ProcessorUsage};
pub use loudness::Loudness;
pub use monitor_volume::MonitorVolume;
pub use route::{
	CaptureProcessor, OutputMeters, RenderProcessor, Route, RouteControls, RouteError,
	RouteMeters, RouteParameters, SignalLevel, SignalLevels, create_route,
};
pub use streams::{
	Engine, EngineError, EngineRoute, LatencyParts, RouteDetails, StreamRole,
};
pub use spectrum::{
	SPECTRUM_BINS, SPECTRUM_FLOOR_DECIBELS, Spectrum, Spectra, bin_frequency,
};
pub use waveform::{SampleRange, WAVEFORM_SPAN_SAMPLES, WaveformSpan};

/// The sample rate of all processing. Every input is resampled to it, and every
/// output is resampled from it.
pub const PROCESSING_SAMPLE_RATE: u32 = crate::dsp::SAMPLE_RATE_HERTZ;
