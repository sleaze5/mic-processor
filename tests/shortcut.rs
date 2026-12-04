use mic_processor::settings::{Shortcut, ShortcutError, ShortcutModifiers};

const CONTROL_SHIFT: ShortcutModifiers =
	ShortcutModifiers { control: true, alt: false, shift: true, windows: false };

#[test]
fn shortcut_reads_the_keys_of_the_ui_and_of_its_text() {
	for (modifiers, key, text, virtual_key) in [
		(CONTROL_SHIFT, "m", "Ctrl+Shift+M", 0x4D),
		(
			ShortcutModifiers { alt: true, ..ShortcutModifiers::default() },
			"7",
			"Alt+7",
			0x37,
		),
		(ShortcutModifiers::default(), "f13", "F13", 0x7C),
		(
			ShortcutModifiers { windows: true, ..ShortcutModifiers::default() },
			"pageup",
			"Win+Page Up",
			0x21,
		),
		(ShortcutModifiers::default(), "Pause", "Pause", 0x13),
	] {
		let shortcut = Shortcut::new(modifiers, key).unwrap();

		assert_eq!(shortcut.to_string(), text);
		assert_eq!(shortcut.virtual_key(), virtual_key, "{text}");
		assert_eq!(Shortcut::try_from(text.to_owned()), Ok(shortcut), "{text}");
	}
}

#[test]
fn modifier_flags_match_register_hot_key() {
	let all =
		ShortcutModifiers { control: true, alt: true, shift: true, windows: true };

	assert_eq!(Shortcut::new(all, "a").unwrap().modifier_flags(), 0xF);
	assert_eq!(Shortcut::new(CONTROL_SHIFT, "a").unwrap().modifier_flags(), 0x6);
}

#[test]
fn shortcut_refuses_keys_that_other_apps_need() {
	let shift = ShortcutModifiers { shift: true, ..ShortcutModifiers::default() };
	for (modifiers, key, error) in [
		(ShortcutModifiers::default(), "m", ShortcutError::NeedsModifier),
		(shift, "space", ShortcutError::NeedsModifier),
		(CONTROL_SHIFT, "f12", ShortcutError::ReservedKey),
		(CONTROL_SHIFT, "comma", ShortcutError::UnknownKey),
		(CONTROL_SHIFT, "f25", ShortcutError::UnknownKey),
	] {
		assert_eq!(Shortcut::new(modifiers, key), Err(error), "{key}");
	}
	assert!(Shortcut::try_from("Hyper+M".to_owned()).is_err());
}
