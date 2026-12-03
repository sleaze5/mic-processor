use std::fs;
use std::io;
use std::path::{Path, PathBuf};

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
		// A leftover directory has a unique name, so it affects no other test.
		let _ = fs::remove_dir_all(&self.0);
	}
}
