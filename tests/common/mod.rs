//! Helpers that several test crates share.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// A directory for one test that is deleted when the test ends.
pub struct TestDirectory(PathBuf);

impl TestDirectory {
	pub fn new(test_name: &str) -> Self {
		let path = std::env::temp_dir()
			.join(format!("mic-processor-test-{}-{test_name}", std::process::id()));
		if let Err(error) = fs::remove_dir_all(&path)
			&& error.kind() != io::ErrorKind::NotFound
		{
			panic!("the stale directory {} cannot be removed: {error}", path.display());
		}
		fs::create_dir_all(&path).expect("the temporary directory is writable");
		Self(path)
	}

	pub fn file(&self, name: &str) -> PathBuf {
		self.0.join(name)
	}

	pub fn path(&self) -> &Path {
		&self.0
	}
}

impl Drop for TestDirectory {
	fn drop(&mut self) {
		// A leftover directory affects no other test, because each name holds the
		// process ID and the test name.
		let _ = fs::remove_dir_all(&self.0);
	}
}
