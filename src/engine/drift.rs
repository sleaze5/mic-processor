use super::PROCESSING_SAMPLE_RATE;

/// The time constant of the averaged queue fill. Averaging hides the sawtooth
/// that block pushes and device pulls cause.
const SMOOTHING_SECONDS: f64 = 0.5;
/// The correction per second of averaged queue error. With the integral gain,
/// the loop settles in about 20 seconds without overshoot.
const PROPORTIONAL_GAIN: f64 = 0.1;
const INTEGRAL_GAIN: f64 = 0.004;
/// 2000 ppm changes the pitch by about 3.5 cents, and covers far more drift
/// than real device clocks have.
const MAX_CORRECTION: f64 = 0.002;

/// Keeps the processed audio queue near its target fill, so that the clocks of
/// the input and output devices can run at slightly different speeds without
/// emptying or filling the queue. Matching nominal sample rates do not prevent
/// this drift.
pub(crate) struct DriftController {
	target_frames: f64,
	smoothed_frames: f64,
	integral: f64,
}

impl DriftController {
	pub fn new(target_frames: usize) -> Self {
		Self {
			target_frames: target_frames as f64,
			smoothed_frames: target_frames as f64,
			integral: 0.0,
		}
	}

	/// Restarts the average at the target after the queue refilled. The integral
	/// keeps the measured drift.
	pub fn restart_average(&mut self) {
		self.smoothed_frames = self.target_frames;
	}

	/// Returns the speed at which to consume queued audio, relative to the
	/// processing sample rate. A speed above 1 drains the queue.
	pub fn update(&mut self, queued_frames: usize, elapsed_seconds: f64) -> f64 {
		let smoothing = 1.0 - (-elapsed_seconds / SMOOTHING_SECONDS).exp();
		self.smoothed_frames +=
			(queued_frames as f64 - self.smoothed_frames) * smoothing;
		let error_seconds = (self.smoothed_frames - self.target_frames)
			/ f64::from(PROCESSING_SAMPLE_RATE);
		self.integral = (self.integral
			+ INTEGRAL_GAIN * error_seconds * elapsed_seconds)
			.clamp(-MAX_CORRECTION, MAX_CORRECTION);
		let correction = (PROPORTIONAL_GAIN * error_seconds + self.integral)
			.clamp(-MAX_CORRECTION, MAX_CORRECTION);
		1.0 + correction
	}
}
