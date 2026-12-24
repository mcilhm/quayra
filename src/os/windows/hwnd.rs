use std::ffi::c_void;

use slint::winit_030::{winit, WinitWindowAccessor};
use windows::Win32::Foundation::HWND;
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

pub fn extract_hwnd(window: &slint::Window) -> Option<HWND> {
    window
        .with_winit_window(|winit_win| {
            let handle = winit_win.window_handle().ok()?;
            match handle.as_raw() {
                RawWindowHandle::Win32(win32) => Some(HWND(win32.hwnd.get() as *mut c_void)),
                _ => None,
            }
        })
        .flatten()
}
