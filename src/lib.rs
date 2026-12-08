#[cfg(not(all(windows, target_arch = "x86_64")))]
compile_error!("Sleaze's Mic Processor supports only Windows x64.");

pub mod dsp;
pub mod endpoints;
pub mod engine;
pub mod logging;
pub mod metadata;
pub mod plugins;
pub mod profiles;
pub mod settings;
mod storage;
pub mod updates;
