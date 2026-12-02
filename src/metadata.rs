pub struct Author {
	pub display_name: &'static str,
	pub username: &'static str,
	pub url: &'static str,
}

pub const DISPLAY_NAME: &str = "Sleaze's Mic Processor";
pub const NAME: &str = "MicProcessor";
pub const IDENTIFIER: &str = "com.github.sleaze5.micprocessor";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const DESCRIPTION: &str = env!("CARGO_PKG_DESCRIPTION");
pub const URL: &str = env!("CARGO_PKG_REPOSITORY");
pub const LICENSE: &str = env!("CARGO_PKG_LICENSE");
pub const COPYRIGHT: &str = concat!("Copyright (c) 2026 ", env!("CARGO_PKG_AUTHORS"));
pub const DATA_DIRECTORY: &str = "MicProcessor";

pub const AUTHOR: Author = Author {
	display_name: env!("CARGO_PKG_AUTHORS"),
	username: "sleaze5",
	url: "https://github.com/sleaze5",
};
