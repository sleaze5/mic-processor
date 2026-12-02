use std::fmt;

/// How a device stream stores one sample. Every encoding is little-endian.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SampleEncoding {
	Float32,
	Int16,
	/// Signed 24-bit integers packed in 3 bytes.
	Int24,
	/// Signed 32-bit integers. Windows left-justifies 24 valid bits in a 32-bit
	/// container, so those formats also use this encoding.
	Int32,
}

impl SampleEncoding {
	pub fn bytes_per_sample(self) -> usize {
		match self {
			Self::Int16 => 2,
			Self::Int24 => 3,
			Self::Float32 | Self::Int32 => 4,
		}
	}

	/// Reads one sample from the first bytes of `source`, scaled so that integer
	/// full scale is 1.0.
	pub fn decode(self, source: &[u8]) -> f32 {
		match self {
			Self::Float32 => {
				f32::from_le_bytes([source[0], source[1], source[2], source[3]])
			},
			Self::Int16 => {
				f32::from(i16::from_le_bytes([source[0], source[1]])) / 32_768.0
			},
			Self::Int24 => {
				let left_justified =
					i32::from_le_bytes([0, source[0], source[1], source[2]]);
				left_justified as f32 / 2_147_483_648.0
			},
			Self::Int32 => {
				let sample =
					i32::from_le_bytes([source[0], source[1], source[2], source[3]]);
				sample as f32 / 2_147_483_648.0
			},
		}
	}

	/// Writes one sample to the first bytes of `destination`. Integer encodings
	/// clip at full scale. Float32 keeps values above full scale.
	#[expect(
		clippy::cast_possible_truncation,
		reason = "Each value is rounded and clamped to the integer range before the cast."
	)]
	pub fn encode(self, sample: f32, destination: &mut [u8]) {
		match self {
			Self::Float32 => destination[..4].copy_from_slice(&sample.to_le_bytes()),
			Self::Int16 => {
				let scaled = (sample * 32_768.0).round().clamp(-32_768.0, 32_767.0);
				destination[..2].copy_from_slice(&(scaled as i16).to_le_bytes());
			},
			Self::Int24 => {
				let scaled =
					(sample * 8_388_608.0).round().clamp(-8_388_608.0, 8_388_607.0);
				destination[..3].copy_from_slice(&(scaled as i32).to_le_bytes()[..3]);
			},
			Self::Int32 => {
				let scaled = (f64::from(sample) * 2_147_483_648.0)
					.round()
					.clamp(-2_147_483_648.0, 2_147_483_647.0);
				destination[..4].copy_from_slice(&(scaled as i32).to_le_bytes());
			},
		}
	}
}

/// The layout of the frames that one device stream reads or writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StreamFormat {
	pub sample_rate: u32,
	pub channel_count: usize,
	pub encoding: SampleEncoding,
}

impl StreamFormat {
	pub fn bytes_per_frame(&self) -> usize {
		self.channel_count * self.encoding.bytes_per_sample()
	}
}

impl fmt::Display for StreamFormat {
	fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
		let encoding = match self.encoding {
			SampleEncoding::Float32 => "32-bit float",
			SampleEncoding::Int16 => "16-bit",
			SampleEncoding::Int24 => "24-bit",
			SampleEncoding::Int32 => "32-bit",
		};
		let channels = if self.channel_count == 1 { "channel" } else { "channels" };
		write!(
			formatter,
			"{} Hz · {} {channels} · {encoding}",
			self.sample_rate, self.channel_count
		)
	}
}
