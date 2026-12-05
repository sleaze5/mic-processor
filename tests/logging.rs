mod common;

use std::fs;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use mic_processor::logging::{FILE_LIMIT_BYTES, Log};

use common::TestDirectory;

#[test]
fn line_holds_the_time_in_utc_the_message_and_quoted_fields() {
	let directory = TestDirectory::new("log-line");
	let mut log = Log::in_directory(directory.path());

	for (milliseconds, message) in
		[(1_764_790_501_123, "route started"), (951_782_400_000, "leap day")]
	{
		log.write_at(
			UNIX_EPOCH + Duration::from_millis(milliseconds),
			message,
			&[("device", &"CABLE \"Input\""), ("block_size", &480)],
		);
	}

	assert_eq!(
		fs::read_to_string(directory.file("app.log")).unwrap(),
		concat!(
			"2025-12-03 19:35:01.123Z route started device=\"CABLE \\\"Input\\\"\" block_size=\"480\"\n",
			"2000-02-29 00:00:00.000Z leap day device=\"CABLE \\\"Input\\\"\" block_size=\"480\"\n",
		)
	);
}

#[test]
fn full_file_becomes_the_previous_file() {
	let directory = TestDirectory::new("log-rotation");
	let mut log = Log::in_directory(directory.path());
	let text = "x".repeat(1000);
	let line_bytes =
		("1970-01-01 00:00:00.000Z line text=\"\"\n".len() + text.len()) as u64;
	let lines_per_file = FILE_LIMIT_BYTES / line_bytes;

	for _ in 0..=lines_per_file {
		log.write_at(SystemTime::UNIX_EPOCH, "line", &[("text", &text)]);
	}

	let previous = fs::metadata(directory.file("app.log.1")).unwrap().len();
	let current = fs::metadata(directory.file("app.log")).unwrap().len();
	assert_eq!(previous, lines_per_file * line_bytes);
	assert_eq!(current, line_bytes);
}
