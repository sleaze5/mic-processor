pub struct Author {
	pub display_name: &'static str,
}

pub struct GitHub {
	/// The user or organization that owns the repository.
	pub owner: &'static str,
	pub repository: &'static str,
}

impl GitHub {
	pub fn repository_url(&self) -> String {
		format!("https://github.com/{}/{}", self.owner, self.repository)
	}

	pub fn release_url(&self, tag: &str) -> String {
		format!("{}/releases/tag/{tag}", self.repository_url())
	}

	pub fn releases_api_path(&self) -> String {
		format!("/repos/{}/{}/releases", self.owner, self.repository)
	}
}

pub const DISPLAY_NAME: &str = "Sleaze's Mic Processor";
pub const NAME: &str = "MicProcessor";
pub const IDENTIFIER: &str = "com.github.sleaze5.micprocessor";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const DESCRIPTION: &str = env!("CARGO_PKG_DESCRIPTION");
pub const LICENSE: &str = env!("CARGO_PKG_LICENSE");
pub const COPYRIGHT: &str = concat!("Copyright (c) 2026 ", env!("CARGO_PKG_AUTHORS"));
pub const DATA_DIRECTORY: &str = "MicProcessor";

pub const AUTHOR: Author = Author { display_name: env!("CARGO_PKG_AUTHORS") };

pub const GITHUB: GitHub = GitHub { owner: "sleaze5", repository: "mic-processor" };
