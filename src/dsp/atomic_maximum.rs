use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// Holds the largest positive value since the last take.
#[derive(Default)]
pub(crate) struct AtomicMaximum(AtomicU32);

impl AtomicMaximum {
	pub(crate) fn record(&self, value: f32) {
		// The bits of a positive `f32` order like its value.
		if value.is_finite() && value > 0.0 {
			self.0.fetch_max(value.to_bits(), Relaxed);
		}
	}

	pub(crate) fn take(&self) -> f32 {
		f32::from_bits(self.0.swap(0, Relaxed))
	}
}
