//! Lets a tap on the Windows key open Quayra instead of the Start menu.

use std::mem::size_of;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

use windows::core::Result;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Threading::{
    GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{VIRTUAL_KEY, VK_LWIN, VK_RWIN};
use windows::Win32::UI::Input::{RegisterRawInputDevices, RAWINPUTDEVICE, RIDEV_REMOVE};
use windows::Win32::UI::Shell::{
    AppVisibility, IAppVisibility, IAppVisibilityEvents, IAppVisibilityEvents_Impl,
    MONITOR_APP_VISIBILITY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx,
    HC_ACTION, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG, WH_KEYBOARD_LL, WM_KEYDOWN, WM_QUIT,
    WM_SYSKEYDOWN,
};

use super::window_ops::press_keys;

/// Not assigned to any key. Windows opens Start when its key is released and no other key came
/// in between, so this one is sent just before the release arrives. Sent together with the press
/// it would overtake it, and Start would open.
const UNASSIGNED_KEY: VIRTUAL_KEY = VIRTUAL_KEY(0xe8);

/// No other key has come since the Windows key was pressed.
static ALONE: AtomicBool = AtomicBool::new(false);
static TAPPED: OnceLock<fn()> = OnceLock::new();

/// `winit` asks Windows for raw input from the mouse and the keyboard, which Slint ignores.
/// While a window of a program with raw input is active, Windows does not call the keyboard
/// hook of that program, and a tap that should close Quayra's Start would open the other one.
fn stop_raw_input() {
    const GENERIC_DESKTOP: u16 = 1;
    const MOUSE: u16 = 2;
    const KEYBOARD: u16 = 6;
    let devices = [MOUSE, KEYBOARD].map(|usage| RAWINPUTDEVICE {
        usUsagePage: GENERIC_DESKTOP,
        usUsage: usage,
        dwFlags: RIDEV_REMOVE,
        hwndTarget: HWND::default(),
    });
    unsafe {
        let _ = RegisterRawInputDevices(&devices, size_of::<RAWINPUTDEVICE>() as u32);
    }
}

#[windows_core::implement(IAppVisibilityEvents)]
struct StartEvents(fn());

impl IAppVisibilityEvents_Impl for StartEvents_Impl {
    fn AppVisibilityOnMonitorChanged(
        &self,
        _monitor: HMONITOR,
        _previous: MONITOR_APP_VISIBILITY,
        _current: MONITOR_APP_VISIBILITY,
    ) -> Result<()> {
        Ok(())
    }

    fn LauncherVisibilityChange(&self, visible: BOOL) -> Result<()> {
        if visible.as_bool() {
            (self.0)();
        }
        Ok(())
    }
}

/// Notices the Windows Start, which still opens where no hook hears the key: while a program
/// that runs as administrator is active, or when the computer was too busy to wait for the hook.
struct StartWatch {
    visibility: IAppVisibility,
    cookie: u32,
}

impl StartWatch {
    fn start(opened: fn()) -> Result<Self> {
        unsafe {
            // `winit` does the same later, when it creates the first window.
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let visibility: IAppVisibility = CoCreateInstance(&AppVisibility, None, CLSCTX_ALL)?;
            let events: IAppVisibilityEvents = StartEvents(opened).into();
            let cookie = visibility.Advise(&events)?;
            Ok(Self { visibility, cookie })
        }
    }
}

impl Drop for StartWatch {
    fn drop(&mut self) {
        unsafe {
            let _ = self.visibility.Unadvise(self.cookie);
        }
    }
}

/// Active until dropped.
pub struct WindowsKeyHook {
    thread_id: u32,
    start_watch: Option<StartWatch>,
}

impl WindowsKeyHook {
    /// Whether the Start of Windows is on the screen now.
    pub fn windows_start_is_open(&self) -> bool {
        let watch = self.start_watch.as_ref();
        let visible = watch.map(|watch| unsafe { watch.visibility.IsLauncherVisible() });
        visible.is_some_and(|visible| visible.is_ok_and(BOOL::as_bool))
    }

    /// Calls `tapped` from the hook's own thread, and `start_opened` when the Windows Start
    /// opened. Keys are only compared, never stored.
    pub fn start(tapped: fn(), start_opened: fn()) -> Option<Self> {
        let _ = TAPPED.set(tapped);
        stop_raw_input();
        let (sender, started) = std::sync::mpsc::channel();
        // A separate thread, because every key press on the computer waits for this hook.
        std::thread::spawn(move || {
            // Windows goes on without a hook that answers too late.
            unsafe {
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
            }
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
        Some(Self {
            thread_id,
            start_watch: StartWatch::start(start_opened).ok(),
        })
    }
}

impl Drop for WindowsKeyHook {
    fn drop(&mut self) {
        unsafe {
            let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}

/// Returns whether this key completes a tap. The release may never arrive, for example after
/// Win+L, so every press starts over.
fn completes_tap(is_windows_key: bool, down: bool) -> bool {
    if down {
        ALONE.store(is_windows_key, Ordering::Relaxed);
        return false;
    }
    is_windows_key && ALONE.swap(false, Ordering::Relaxed)
}

unsafe extern "system" fn on_key(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let key = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        // Keys sent by programs, such as Quayra's own Start button, keep their meaning.
        if key.flags.0 & LLKHF_INJECTED.0 == 0 {
            let down = matches!(wparam.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            let is_windows_key = [VK_LWIN.0, VK_RWIN.0].contains(&(key.vkCode as u16));
            if completes_tap(is_windows_key, down) {
                press_keys(&[UNASSIGNED_KEY]);
                if let Some(tapped) = TAPPED.get() {
                    tapped();
                }
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::Input::{GetRegisteredRawInputDevices, RAWINPUTDEVICE_FLAGS};

    #[test]
    fn raw_input_does_not_keep_the_hook_from_hearing_keys() {
        let size = size_of::<RAWINPUTDEVICE>() as u32;
        let registered = || unsafe {
            let mut count = 0;
            GetRegisteredRawInputDevices(None, &mut count, size);
            count
        };
        let keyboard = RAWINPUTDEVICE {
            usUsagePage: 1,
            usUsage: 6,
            dwFlags: RAWINPUTDEVICE_FLAGS(0),
            hwndTarget: HWND::default(),
        };
        unsafe { RegisterRawInputDevices(&[keyboard], size) }.unwrap();
        assert_eq!(registered(), 1);
        stop_raw_input();
        assert_eq!(registered(), 0);
    }

    #[test]
    fn only_the_windows_key_alone_is_a_tap() {
        let (windows, other) = (true, false);
        let (press, release) = (true, false);
        // Held down, the key repeats.
        assert!(!completes_tap(windows, press));
        assert!(!completes_tap(windows, press));
        assert!(completes_tap(windows, release));
        // Win+E
        assert!(!completes_tap(windows, press));
        assert!(!completes_tap(other, press));
        assert!(!completes_tap(other, release));
        assert!(!completes_tap(windows, release));
        // Win+L: the lock screen gets both releases, and the next tap still counts.
        assert!(!completes_tap(windows, press));
        assert!(!completes_tap(other, press));
        assert!(!completes_tap(windows, press));
        assert!(completes_tap(windows, release));
        assert!(!completes_tap(windows, release));
    }
}
