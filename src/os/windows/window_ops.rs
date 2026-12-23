//! Actions on other applications' windows and on the keyboard.

use std::mem::size_of;

use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP,
    VIRTUAL_KEY, VK_A, VK_LWIN, VK_N,
};
use windows::Win32::UI::Shell::SHEmptyRecycleBinW;

/// Presses the keys together, in order, and releases them in reverse.
fn press_keys(keys: &[VIRTUAL_KEY]) {
    let input = |key: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: key,
                dwFlags: flags,
                ..Default::default()
            },
        },
    };
    let inputs: Vec<INPUT> = keys
        .iter()
        .map(|key| input(*key, KEYBD_EVENT_FLAGS(0)))
        .chain(keys.iter().rev().map(|key| input(*key, KEYEVENTF_KEYUP)))
        .collect();
    unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
}

/// Shows the standard Windows confirmation first. Blocks until it is answered.
pub fn empty_recycle_bin() {
    let _com = super::shortcuts::ComGuard::init();
    unsafe {
        let _ = SHEmptyRecycleBinW(None, None, 0);
    }
}

pub fn open_quick_settings() {
    press_keys(&[VK_LWIN, VK_A]);
}

pub fn open_notification_center() {
    press_keys(&[VK_LWIN, VK_N]);
}
