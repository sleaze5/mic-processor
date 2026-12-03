//! Log files in the data directory for developers and advanced users. The log
//! holds `app.log` and the previous file, `app.log.1`, so that it never grows
//! beyond 2 MiB.

use std::fmt::{self, Display, Write as _};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::panic;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::storage::find_data_directory;

const FILE_NAME: &str = "app.log";
const PREVIOUS_FILE_NAME: &str = "app.log.1";
/// A file that would grow beyond this size becomes the previous file.
pub const FILE_LIMIT_BYTES: u64 = 1024 * 1024;

/// The log of the app. Only the UI thread writes it, except the panic hook.
pub struct Log {
	directory: PathBuf,
	file: Option<File>,
	size_bytes: u64,
}

impl Log {
	pub fn in_directory(directory: impl Into<PathBuf>) -> Self {
		Self { directory: directory.into(), file: None, size_bytes: 0 }
	}

	pub fn in_app_data() -> Option<Self> {
		Some(Self::in_directory(find_data_directory()?))
	}

	/// Writes one line with the current time. `message` is a short lowercase
	/// text, and each field holds a detail.
	pub fn write(&mut self, message: &str, fields: &[(&str, &dyn Display)]) {
		self.write_at(SystemTime::now(), message, fields);
	}

	/// Writes one line, such as
	/// `2026-12-03 20:15:01.123Z route started block_size="480"`.
	pub fn write_at(
		&mut self,
		time: SystemTime,
		message: &str,
		fields: &[(&str, &dyn Display)],
	) {
		let mut line = format!("{} {message}", Timestamp(time));
		for (name, value) in fields {
			// Writing to a string cannot fail.
			let _ = write!(line, " {name}={:?}", value.to_string());
		}
		line.push('\n');
		// A log that cannot be written loses the line. The app works without it.
		let _ = self.append(line.as_bytes());
	}

	fn append(&mut self, line: &[u8]) -> std::io::Result<()> {
		let line_bytes = line.len() as u64;
		if self.file.is_some() && self.size_bytes + line_bytes > FILE_LIMIT_BYTES {
			self.file = None;
			fs::rename(
				self.directory.join(FILE_NAME),
				self.directory.join(PREVIOUS_FILE_NAME),
			)?;
		}
		if self.file.is_none() {
			fs::create_dir_all(&self.directory)?;
			let file = OpenOptions::new()
				.create(true)
				.append(true)
				.open(self.directory.join(FILE_NAME))?;
			self.size_bytes = file.metadata()?.len();
			self.file = Some(file);
		}
		if let Some(file) = &mut self.file {
			file.write_all(line)?;
		}
		self.size_bytes += line_bytes;
		Ok(())
	}
}

/// Writes each panic to the log, after the previous hook. It also runs on audio
/// threads, because a panic already ends their real-time work.
pub fn log_panics() {
	let Some(directory) = find_data_directory() else {
		return;
	};
	let previous_hook = panic::take_hook();
	panic::set_hook(Box::new(move |information| {
		previous_hook(information);
		let thread = std::thread::current();
		let message =
			information.payload_as_str().unwrap_or("a panic without a message");
		let location =
			information.location().map_or_else(String::new, ToString::to_string);
		Log::in_directory(directory.clone()).write(
			"panicked",
			&[
				("thread", &thread.name().unwrap_or("unnamed")),
				("message", &message),
				("location", &location),
			],
		);
	}));
}

/// A time in UTC with milliseconds.
struct Timestamp(SystemTime);

impl Display for Timestamp {
	fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
		let since_epoch = self.0.duration_since(UNIX_EPOCH).unwrap_or_default();
		let seconds = since_epoch.as_secs();
		let (year, month, day) = civil_date(seconds / 86_400);
		let second_of_day = seconds % 86_400;
		write!(
			formatter,
			"{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}.{:03}Z",
			second_of_day / 3600,
			second_of_day / 60 % 60,
			second_of_day % 60,
			since_epoch.subsec_millis()
		)
	}
}

/// The year, month, and day of a day count since 1970-01-01, after the
/// algorithm of Howard Hinnant for the proleptic Gregorian calendar.
fn civil_date(days_since_epoch: u64) -> (u64, u64, u64) {
	let days = days_since_epoch + 719_468;
	let era = days / 146_097;
	let day_of_era = days % 146_097;
	let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524
		- day_of_era / 146_096)
		/ 365;
	let day_of_year =
		day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
	// The year starts in March, so that the leap day is the last day.
	let month_from_march = (5 * day_of_year + 2) / 153;
	let day = day_of_year - (153 * month_from_march + 2) / 5 + 1;
	let month =
		if month_from_march < 10 { month_from_march + 3 } else { month_from_march - 9 };
	let year = year_of_era + era * 400 + u64::from(month <= 2);
	(year, month, day)
}
