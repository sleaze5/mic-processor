use mic_processor::engine::SampleEncoding;

#[test]
fn int24_decodes_sign_and_full_scale() {
	for (bytes, expected) in [
		([0x00, 0x00, 0x80], -1.0),
		([0xFF, 0xFF, 0x7F], 8_388_607.0 / 8_388_608.0),
		([0x01, 0x00, 0x00], 1.0 / 8_388_608.0),
		([0xFF, 0xFF, 0xFF], -1.0 / 8_388_608.0),
	] {
		assert_eq!(SampleEncoding::Int24.decode(&bytes), expected, "{bytes:02X?}");
	}
}

#[test]
fn int24_encodes_little_endian() {
	let mut bytes = [0; 3];

	SampleEncoding::Int24.encode(0.5, &mut bytes);

	assert_eq!(bytes, [0x00, 0x00, 0x40]);
}

#[test]
fn int16_decodes_sign_and_half_scale() {
	for (bytes, expected) in [([0x00, 0x80], -1.0), ([0x00, 0x40], 0.5)] {
		assert_eq!(SampleEncoding::Int16.decode(&bytes), expected, "{bytes:02X?}");
	}
}

#[test]
fn int32_decodes_sign_and_half_scale() {
	for (bytes, expected) in [
		(i32::MIN.to_le_bytes(), -1.0),
		(0x4000_0000_i32.to_le_bytes(), 0.5),
		((-0x4000_0000_i32).to_le_bytes(), -0.5),
	] {
		assert_eq!(SampleEncoding::Int32.decode(&bytes), expected, "{bytes:02X?}");
	}
}

#[test]
fn int32_encodes_little_endian() {
	let mut bytes = [0; 4];

	SampleEncoding::Int32.encode(0.5, &mut bytes);

	assert_eq!(bytes, [0x00, 0x00, 0x00, 0x40]);
}

#[test]
fn every_int16_value_survives_decode_and_encode() {
	let mut encoded = [0; 2];
	for value in i16::MIN..=i16::MAX {
		let original = value.to_le_bytes();

		SampleEncoding::Int16
			.encode(SampleEncoding::Int16.decode(&original), &mut encoded);

		assert_eq!(encoded, original, "{value}");
	}
}

#[test]
fn integer_encodings_clip_at_full_scale() {
	let mut int16 = [0; 2];
	let mut int32 = [0; 4];

	SampleEncoding::Int16.encode(1.5, &mut int16);
	SampleEncoding::Int32.encode(-1.5, &mut int32);

	assert_eq!(i16::from_le_bytes(int16), i16::MAX);
	assert_eq!(i32::from_le_bytes(int32), i32::MIN);
}

#[test]
fn float32_keeps_values_above_full_scale() {
	let mut bytes = [0; 4];

	SampleEncoding::Float32.encode(1.5, &mut bytes);

	assert_eq!(f32::from_le_bytes(bytes), 1.5);
}
