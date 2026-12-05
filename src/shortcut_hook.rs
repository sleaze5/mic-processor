use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::mpsc;
use std::thread;

use mic_processor::settings::{Shortcut, ShortcutModifiers};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
	GetAsyncKeyState, VIRTUAL_KEY, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
	CallNextHookEx, DispatchMessageW, GetMessageW, HC_ACTION, KBDLLHOOKSTRUCT, MSG,
	SetWindowsHookExW, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN,
	WM_SYSKEYUP,
};

const NO_SHORTCUT: u32 = 0;
const MODIFIERS_SHIFT: u32 = u16::BITS;
const VIRTUAL_KEY_MASK: u32 = u16::MAX as u32;
const KEY_DOWN_BIT: u16 = 0x8000;

// The hook callback has no user data, and the process has one hook.
static HOOK_STATE: HookState = HookState {
	mute_shortcut: AtomicU32::new(NO_SHORTCUT),
	mute_presses: AtomicU32::new(0),
	is_shortcut_key_down: AtomicBool::new(false),
};

struct HookState {
	/// The modifier flags in the high half, and the virtual key in the low half.
	mute_shortcut: AtomicU32,
	mute_presses: AtomicU32,
	is_shortcut_key_down: AtomicBool,
}

/// A low-level keyboard hook in user mode. Its callback only compares the key and
/// counts the press, so that it never delays the keyboard of the system, and it
/// passes every key on.
pub struct ShortcutHook(&'static HookState);

impl ShortcutHook {
	pub fn start() -> Option<Self> {
		let (started_sender, started) = mpsc::channel();
		thread::Builder::new()
			.name("shortcut".to_owned())
			.spawn(move || run_hook_thread(&started_sender))
			.ok()?;
		started.recv().ok()?.then_some(Self(&HOOK_STATE))
	}

	pub fn set_mute_shortcut(&self, shortcut: Option<&Shortcut>) {
		let packed = shortcut.map_or(NO_SHORTCUT, |shortcut| {
			(shortcut.modifiers().flags() << MODIFIERS_SHIFT)
				| u32::from(shortcut.virtual_key())
		});
		self.0.is_shortcut_key_down.store(false, Relaxed);
		self.0.mute_shortcut.store(packed, Relaxed);
	}

	pub fn take_mute_presses(&self) -> u32 {
		self.0.mute_presses.swap(0, Relaxed)
	}
}

fn run_hook_thread(started: &mpsc::Sender<bool>) {
	// SAFETY: The callback is a plain function that lives with the process.
	let hook = unsafe {
		GetModuleHandleW(None).and_then(|module| {
			SetWindowsHookExW(WH_KEYBOARD_LL, Some(follow_key), Some(module.into()), 0)
		})
	};
	// The waiting thread may already be gone.
	let _ = started.send(hook.is_ok());
	if hook.is_err() {
		return;
	}
	let mut message = MSG::default();
	// SAFETY: The message outlives each call. Windows calls the hook from this loop.
	unsafe {
		while GetMessageW(&raw mut message, None, 0, 0).as_bool() {
			DispatchMessageW(&raw const message);
		}
	}
}

extern "system" fn follow_key(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
	if code == HC_ACTION.cast_signed() {
		// SAFETY: For HC_ACTION, Windows passes a valid KBDLLHOOKSTRUCT for the call.
		let event = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
		follow_key_event(event.vkCode, u32::try_from(wparam.0).unwrap_or_default());
	}
	// SAFETY: The arguments are those that Windows passed.
	unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

fn follow_key_event(virtual_key: u32, message: u32) {
	let state = &HOOK_STATE;
	let shortcut = state.mute_shortcut.load(Relaxed);
	if shortcut == NO_SHORTCUT || virtual_key != shortcut & VIRTUAL_KEY_MASK {
		return;
	}
	match message {
		WM_KEYDOWN | WM_SYSKEYDOWN => {
			let is_repeat = state.is_shortcut_key_down.swap(true, Relaxed);
			if !is_repeat && held_modifiers() == shortcut >> MODIFIERS_SHIFT {
				state.mute_presses.fetch_add(1, Relaxed);
			}
		},
		WM_KEYUP | WM_SYSKEYUP => state.is_shortcut_key_down.store(false, Relaxed),
		_ => {},
	}
}

/// The modifier keys of earlier events are already in the key state of Windows.
fn held_modifiers() -> u32 {
	let is_held = |key: VIRTUAL_KEY| {
		// SAFETY: The call only reads the key state.
		unsafe { GetAsyncKeyState(i32::from(key.0)) }.cast_unsigned() & KEY_DOWN_BIT
			!= 0
	};
	ShortcutModifiers {
		control: is_held(VK_CONTROL),
		alt: is_held(VK_MENU),
		shift: is_held(VK_SHIFT),
		windows: is_held(VK_LWIN) || is_held(VK_RWIN),
	}
	.flags()
}
