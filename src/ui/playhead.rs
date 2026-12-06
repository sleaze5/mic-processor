// Keeps the playhead from waiting for the next block.
const LAG_MARGIN_SECONDS: f64 = 0.015;
const SNAP_SECONDS: f64 = 0.1;
// Absorbs the drift between the device clock and the window clock.
const CORRECTION_PER_SECOND: f64 = 2.0;

/// The scrolling position, in received columns, of a plot over time.
pub struct Playhead {
	columns_per_second: f64,
	received_count: u64,
	position: f64,
}

impl Playhead {
	pub fn new(columns_per_second: f64) -> Self {
		Self { columns_per_second, received_count: 0, position: 0.0 }
	}

	pub fn receive_column(&mut self) {
		self.received_count += 1;
	}

	pub fn received_count(&self) -> u64 {
		self.received_count
	}

	pub fn position(&self) -> f64 {
		self.position
	}

	/// `lag_seconds` is the longest wait for the next column, so that the playhead
	/// never passes the newest column.
	pub fn advance(&mut self, seconds: f64, lag_seconds: f64) {
		let target = self.received_count as f64
			- (lag_seconds + LAG_MARGIN_SECONDS) * self.columns_per_second;
		let moved = self.position + seconds * self.columns_per_second;
		self.position =
			if (moved - target).abs() > SNAP_SECONDS * self.columns_per_second {
				target
			} else {
				moved + (target - moved) * (seconds * CORRECTION_PER_SECOND).min(1.0)
			};
	}
}
