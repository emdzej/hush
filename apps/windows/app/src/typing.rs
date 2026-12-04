//! Putting input into the app that has focus: Ctrl+V for clips, typed key events for passwords. Everything
//! sent here carries [`MAGIC`](crate::input::MAGIC) so our own keyboard hook lets it through.

use crate::input::MAGIC;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

fn key(vk: u16, scan: u16, flags: u32, extra: usize) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: extra } },
    }
}

fn send(inputs: &[INPUT]) {
    unsafe { SendInput(inputs.len() as u32, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32) };
}

/// Type text as Unicode key events. Never touches the clipboard, so it never shows up in clipboard history.
pub fn type_text(text: &str) {
    for unit in text.encode_utf16() {
        send(&[key(0, unit, KEYEVENTF_UNICODE, MAGIC), key(0, unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP, MAGIC)]);
        std::thread::sleep(std::time::Duration::from_millis(4));
    }
}

pub fn tap(vk: u16) {
    send(&[key(vk, 0, 0, MAGIC), key(vk, 0, KEYEVENTF_KEYUP, MAGIC)]);
}

/// Hold `modifiers` while tapping `vk` (e.g. Ctrl+V).
pub fn chord(modifiers: &[u16], vk: u16) {
    paced(modifiers, vk, MAGIC);
}

/// Like [`chord`] but marked as ordinary input, i.e. what a real user's keyboard would produce. The
/// self-test uses this to drive the real hotkeys and the real keyboard hook.
pub fn chord_as_user(modifiers: &[u16], vk: u16) {
    paced(modifiers, vk, 0);
}

fn paced(modifiers: &[u16], vk: u16, extra: usize) {
    let mut seq: Vec<INPUT> = modifiers.iter().map(|m| key(*m, 0, 0, extra)).collect();
    seq.push(key(vk, 0, 0, extra));
    seq.push(key(vk, 0, KEYEVENTF_KEYUP, extra));
    seq.extend(modifiers.iter().rev().map(|m| key(*m, 0, KEYEVENTF_KEYUP, extra)));
    // One call per event with a short gap: some apps (and the hook) need the modifier state to settle.
    for i in seq {
        send(&[i]);
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
}

pub const VK_CTRL: u16 = VK_CONTROL;
pub const VK_ALT: u16 = VK_MENU;
pub const VK_SHIFT_KEY: u16 = VK_SHIFT;
