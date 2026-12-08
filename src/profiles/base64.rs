// The standard alphabet of RFC 4648, with padding.
const ALPHABET: &[u8; 64] =
	b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const PADDING: u8 = b'=';
const BITS_PER_CHARACTER: u32 = 6;
// Each character of a group of 4 holds 6 of its 24 bits, the first the highest.
const CHARACTER_SHIFTS: [u32; 4] = [18, 12, 6, 0];

pub(super) fn encode(bytes: &[u8]) -> String {
	let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
	for group in bytes.chunks(3) {
		let mut padded = [0; 4];
		padded[1..=group.len()].copy_from_slice(group);
		let packed = u32::from_be_bytes(padded);
		let character_count = group.len() + 1;
		for (index, shift) in CHARACTER_SHIFTS.into_iter().enumerate() {
			text.push(if index < character_count {
				char::from(ALPHABET[(packed >> shift & 0b11_1111) as usize])
			} else {
				char::from(PADDING)
			});
		}
	}
	text
}

/// Returns `None` for text that is not base64.
pub(super) fn decode(text: &str) -> Option<Vec<u8>> {
	let text = text.as_bytes();
	if !text.len().is_multiple_of(4) {
		return None;
	}
	let mut bytes = Vec::with_capacity(text.len() / 4 * 3);
	for (group_index, group) in text.chunks(4).enumerate() {
		let is_last = (group_index + 1) * 4 == text.len();
		let padding_count =
			group.iter().rev().take_while(|byte| **byte == PADDING).count();
		if padding_count > 2 || (padding_count > 0 && !is_last) {
			return None;
		}
		let mut packed = 0_u32;
		for character in &group[..4 - padding_count] {
			let value = ALPHABET.iter().position(|letter| letter == character)?;
			packed = packed << BITS_PER_CHARACTER | u32::try_from(value).ok()?;
		}
		packed <<= BITS_PER_CHARACTER * u32::try_from(padding_count).ok()?;
		let [_, first, second, third] = packed.to_be_bytes();
		bytes.extend_from_slice(&[first, second, third][..3 - padding_count]);
	}
	Some(bytes)
}
