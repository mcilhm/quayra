//! The keyboard layout of the active window.

use windows::Win32::Globalization::{GetLocaleInfoW, LOCALE_SISO639LANGNAME};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayout, GetKeyboardLayoutList};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

/// Two-letter language such as `ID`, or `None` with a single layout, where it never changes.
pub fn active_language() -> Option<String> {
    if unsafe { GetKeyboardLayoutList(None) } < 2 {
        return None;
    }
    let layout = unsafe {
        let thread = GetWindowThreadProcessId(GetForegroundWindow(), None);
        GetKeyboardLayout(thread)
    };
    let language = layout.0 as usize as u32 & 0xffff;
    let mut name = [0u16; 9];
    let length = unsafe { GetLocaleInfoW(language, LOCALE_SISO639LANGNAME, Some(&mut name)) };
    // The length includes the terminating zero.
    (length > 1).then(|| String::from_utf16_lossy(&name[..length as usize - 1]).to_uppercase())
}
