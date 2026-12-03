use super::PROCESSING_SAMPLE_RATE;

// Averaging hides the sawtooth of block pushes and device pulls.
const SMOOTHING_SECONDS: f64 = 0.5;
// With these gains the loop settles in about 20 s without overshoot.
const PROPORTIONAL_GAIN: f64 = 0.1;
const INTEGRAL_GAIN: f64 = 0.004;
// 2000 ppm is about 3.5 cents of pitch and far more than real clock drift.
const MAX_CORRECTION: f64 = 0.002;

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

	pub fn restart_average(&mut self) {
		self.smoothed_frames = self.target_frames;
	}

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
