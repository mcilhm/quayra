//! Lets a tap on the Windows key open Quayra instead of the Start menu.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{VIRTUAL_KEY, VK_LWIN, VK_RWIN};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx,
    HC_ACTION, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG, WH_KEYBOARD_LL, WM_KEYDOWN, WM_QUIT,
    WM_SYSKEYDOWN,
};

use super::window_ops::press_keys;

/// Not assigned to any key. Pressed together with the Windows key, it stops Start from
/// opening while shortcuts such as Win+E keep working.
const UNASSIGNED_KEY: VIRTUAL_KEY = VIRTUAL_KEY(0xe8);

static HELD: AtomicBool = AtomicBool::new(false);
static ALONE: AtomicBool = AtomicBool::new(false);
static TAPPED: OnceLock<fn()> = OnceLock::new();

/// Active until dropped.
pub struct WindowsKeyHook {
    thread_id: u32,
}

impl WindowsKeyHook {
    /// Calls `tapped` from the hook's own thread. Keys are only compared, never stored.
    pub fn start(tapped: fn()) -> Option<Self> {
        let _ = TAPPED.set(tapped);
        let (sender, started) = std::sync::mpsc::channel();
        // A separate thread, because every key press on the computer waits for this hook.
        std::thread::spawn(move || {
            let hook = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), None, 0) };
            let _ = sender.send(hook.is_ok().then(|| unsafe { GetCurrentThreadId() }));
            let Ok(hook) = hook else { return };
            let mut message = MSG::default();
            while unsafe { GetMessageW(&mut message, None, 0, 0) }.as_bool() {}
            unsafe {
                let _ = UnhookWindowsHookEx(hook);
            }
        });
        let thread_id = started.recv().ok()??;
        Some(Self { thread_id })
    }
}

impl Drop for WindowsKeyHook {
    fn drop(&mut self) {
        unsafe {
            let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}

unsafe extern "system" fn on_key(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let key = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        // Keys sent by programs, such as Quayra's own Start button, keep their meaning.
        if key.flags.0 & LLKHF_INJECTED.0 == 0 {
            let down = matches!(wparam.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            let is_windows_key = [VK_LWIN.0, VK_RWIN.0].contains(&(key.vkCode as u16));
            match (is_windows_key, down) {
                (true, true) => {
                    if !HELD.swap(true, Ordering::Relaxed) {
                        ALONE.store(true, Ordering::Relaxed);
                        press_keys(&[UNASSIGNED_KEY]);
                    }
                }
                (true, false) => {
                    HELD.store(false, Ordering::Relaxed);
                    if ALONE.swap(false, Ordering::Relaxed) {
                        if let Some(tapped) = TAPPED.get() {
                            tapped();
                        }
                    }
                }
                (false, true) => ALONE.store(false, Ordering::Relaxed),
                (false, false) => {}
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}
