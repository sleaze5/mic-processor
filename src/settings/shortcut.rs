use std::fmt;

use serde::{Deserialize, Serialize};

const MOD_ALT: u32 = 0x1;
const MOD_CONTROL: u32 = 0x2;
const MOD_SHIFT: u32 = 0x4;
const MOD_WIN: u32 = 0x8;
const VK_F1: u16 = 0x70;
const FUNCTION_KEY_COUNT: u16 = 24;
// Windows reserves F12 for debuggers.
const RESERVED_FUNCTION_KEY: u16 = 12;

const NAMED_KEYS: [(&str, u16); 12] = [
	("Space", 0x20),
	("Page Up", 0x21),
	("Page Down", 0x22),
	("End", 0x23),
	("Home", 0x24),
	("Left", 0x25),
	("Up", 0x26),
	("Right", 0x27),
	("Down", 0x28),
	("Insert", 0x2D),
	("Delete", 0x2E),
	("Pause", 0x13),
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[expect(
	clippy::struct_excessive_bools,
	reason = "Each modifier key is held or not, apart from the others."
)]
pub struct ShortcutModifiers {
	pub control: bool,
	pub alt: bool,
	pub shift: bool,
	pub windows: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Shortcut {
	modifiers: ShortcutModifiers,
	key_name: String,
	virtual_key: u16,
}

impl Shortcut {
	/// Matches `key` without case and spaces, so that "pageup" names Page Up.
	pub fn new(modifiers: ShortcutModifiers, key: &str) -> Result<Self, ShortcutError> {
		let (key_name, virtual_key) = find_key(key).ok_or(ShortcutError::UnknownKey)?;
		let is_function_key =
			(VK_F1..VK_F1 + FUNCTION_KEY_COUNT).contains(&virtual_key);
		if virtual_key == VK_F1 + RESERVED_FUNCTION_KEY - 1 {
			return Err(ShortcutError::ReservedKey);
		}
		let has_command_modifier =
			modifiers.control || modifiers.alt || modifiers.windows;
		let is_free_alone = is_function_key || key_name == "Pause";
		if !has_command_modifier && !is_free_alone {
			return Err(ShortcutError::NeedsModifier);
		}
		Ok(Self { modifiers, key_name, virtual_key })
	}

	pub fn virtual_key(&self) -> u16 {
		self.virtual_key
	}

	/// The `MOD_` flags of `RegisterHotKey`.
	pub fn modifier_flags(&self) -> u32 {
		[
			(self.modifiers.alt, MOD_ALT),
			(self.modifiers.control, MOD_CONTROL),
			(self.modifiers.shift, MOD_SHIFT),
			(self.modifiers.windows, MOD_WIN),
		]
		.into_iter()
		.filter_map(|(is_held, flag)| is_held.then_some(flag))
		.sum()
	}
}

fn find_key(key: &str) -> Option<(String, u16)> {
	let normalized: String =
		key.chars().filter(|character| !character.is_whitespace()).collect();
	let normalized = normalized.to_ascii_uppercase();
	if let [character] = normalized.as_bytes()
		&& character.is_ascii_alphanumeric()
	{
		return Some((normalized.clone(), u16::from(*character)));
	}
	if let Some(number) =
		normalized.strip_prefix('F').and_then(|n| n.parse::<u16>().ok())
		&& (1..=FUNCTION_KEY_COUNT).contains(&number)
	{
		return Some((normalized, VK_F1 + number - 1));
	}
	NAMED_KEYS
		.iter()
		.find(|(name, _)| name.replace(' ', "").eq_ignore_ascii_case(&normalized))
		.map(|(name, virtual_key)| ((*name).to_owned(), *virtual_key))
}

impl fmt::Display for Shortcut {
	fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
		for (is_held, name) in [
			(self.modifiers.control, "Ctrl"),
			(self.modifiers.alt, "Alt"),
			(self.modifiers.shift, "Shift"),
			(self.modifiers.windows, "Win"),
		] {
			if is_held {
				write!(formatter, "{name}+")?;
			}
		}
		formatter.write_str(&self.key_name)
	}
}

impl From<Shortcut> for String {
	fn from(shortcut: Shortcut) -> Self {
		shortcut.to_string()
	}
}

impl TryFrom<String> for Shortcut {
	type Error = ShortcutError;

	fn try_from(text: String) -> Result<Self, Self::Error> {
		let mut parts: Vec<&str> = text.split('+').map(str::trim).collect();
		let key = parts.pop().ok_or(ShortcutError::UnknownKey)?;
		let mut modifiers = ShortcutModifiers::default();
		for part in parts {
			let modifier = match part.to_ascii_lowercase().as_str() {
				"ctrl" => &mut modifiers.control,
				"alt" => &mut modifiers.alt,
				"shift" => &mut modifiers.shift,
				"win" => &mut modifiers.windows,
				_ => return Err(ShortcutError::UnknownKey),
			};
			*modifier = true;
		}
		Self::new(modifiers, key)
	}
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShortcutError {
	UnknownKey,
	ReservedKey,
	NeedsModifier,
}

impl fmt::Display for ShortcutError {
	fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
		formatter.write_str(match self {
			Self::UnknownKey => {
				"Use a letter, a digit, F1 to F24, or a key such as Space, Home, or Pause."
			},
			Self::ReservedKey => "Windows reserves F12. Use another key.",
			Self::NeedsModifier => {
				"Add Ctrl, Alt, or Win, so that the key still types in other apps."
			},
		})
	}
}

impl std::error::Error for ShortcutError {}
