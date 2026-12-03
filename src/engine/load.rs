//! How much processor time the route and the whole app take.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

/// The time that the audio threads spend processing. Each thread adds to it
/// without a lock, and the UI takes it.
#[derive(Default)]
pub struct ProcessingLoad {
	busy_nanoseconds: AtomicU64,
	/// The bits of the largest share of its own duration that one packet took.
	/// The share is positive, so its bits order like its values.
	largest_share_bits: AtomicU32,
}

/// The processing since the UI took it last.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LoadSample {
	pub busy: Duration,
	/// The largest share of its own duration that one packet took. At 1, the
	/// thread was as slow as the audio, and the device drops audio.
	pub largest_share: f32,
}

impl ProcessingLoad {
	/// Records that the processing of `audio` took `busy`.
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

	/// Returns the processing since the last call, and starts new measurements.
	pub fn take(&self) -> LoadSample {
		LoadSample {
			busy: Duration::from_nanos(self.busy_nanoseconds.swap(0, Relaxed)),
			largest_share: f32::from_bits(self.largest_share_bits.swap(0, Relaxed)),
		}
	}
}

/// The processor time of the whole app as a share of all logical processors, as
/// Task Manager shows it.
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
	/// The share of all logical processors that the app used since the last
	/// call, or `None` when Windows gave no process time.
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

/// The kernel and user time of every thread of the process so far.
fn process_time() -> Option<Duration> {
	let mut creation = FILETIME::default();
	let mut exit = FILETIME::default();
	let mut kernel = FILETIME::default();
	let mut user = FILETIME::default();
	// SAFETY: The pseudo handle of the current process is always valid, and each
	// pointer points to a FILETIME that lives during the call.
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

/// A FILETIME duration counts units of 100 ns.
fn from_file_time(time: FILETIME) -> Duration {
	let units = (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime);
	Duration::from_nanos(units * 100)
}
