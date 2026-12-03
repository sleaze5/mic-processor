use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

#[derive(Default)]
pub struct ProcessingLoad {
	busy_nanoseconds: AtomicU64,
	// A positive `f32` orders like its bits, so `fetch_max` works on them.
	largest_share_bits: AtomicU32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LoadSample {
	pub busy: Duration,
	pub largest_share: f32,
}

impl ProcessingLoad {
	pub(crate) fn record(&self, busy: Duration, audio: Duration) {
		#[expect(
			clippy::cast_possible_truncation,
			reason = "A packet takes far less than 584 years."
		)]
		self.busy_nanoseconds.fetch_add(busy.as_nanos() as u64, Relaxed);
		if !audio.is_zero() {
			#[expect(clippy::cast_possible_truncation, reason = "A share fits in f32.")]
			let share = (busy.as_secs_f64() / audio.as_secs_f64()) as f32;
			self.largest_share_bits.fetch_max(share.to_bits(), Relaxed);
		}
	}

	pub fn take(&self) -> LoadSample {
		LoadSample {
			busy: Duration::from_nanos(self.busy_nanoseconds.swap(0, Relaxed)),
			largest_share: f32::from_bits(self.largest_share_bits.swap(0, Relaxed)),
		}
	}
}

pub struct ProcessorUsage {
	last_reading: Option<(Instant, Duration)>,
	logical_processor_count: f64,
}

impl Default for ProcessorUsage {
	fn default() -> Self {
		let logical_processor_count =
			std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
		Self {
			last_reading: process_time().map(|time| (Instant::now(), time)),
			#[expect(
				clippy::cast_precision_loss,
				reason = "A processor count is a small integer."
			)]
			logical_processor_count: logical_processor_count as f64,
		}
	}
}

impl ProcessorUsage {
	pub fn take(&mut self) -> Option<f64> {
		let now = Instant::now();
		let time = process_time()?;
		let (last_now, last_time) = self.last_reading.replace((now, time))?;
		let wall_seconds = now.duration_since(last_now).as_secs_f64();
		if wall_seconds <= 0.0 {
			return None;
		}
		let busy_seconds = time.saturating_sub(last_time).as_secs_f64();
		Some(busy_seconds / wall_seconds / self.logical_processor_count)
	}
}

fn process_time() -> Option<Duration> {
	let mut creation = FILETIME::default();
	let mut exit = FILETIME::default();
	let mut kernel = FILETIME::default();
	let mut user = FILETIME::default();
	// SAFETY: The current process pseudo handle is always valid, and each pointer
	// outlives the call.
	unsafe {
		GetProcessTimes(
			GetCurrentProcess(),
			&raw mut creation,
			&raw mut exit,
			&raw mut kernel,
			&raw mut user,
		)
	}
	.ok()?;
	Some(from_file_time(kernel) + from_file_time(user))
}

const NANOSECONDS_PER_FILE_TIME_UNIT: u64 = 100;

fn from_file_time(time: FILETIME) -> Duration {
	let units = (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime);
	Duration::from_nanos(units * NANOSECONDS_PER_FILE_TIME_UNIT)
}
