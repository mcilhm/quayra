//! Hides the Windows taskbar while Quayra stands in for it, and makes sure it comes back.

use std::cell::Cell;
use std::fs;
use std::mem::size_of;
use std::path::PathBuf;

use windows::core::w;
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT};
use windows::Win32::System::Threading::{
    OpenProcess, WaitForSingleObject, INFINITE, PROCESS_SYNCHRONIZE,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_B, VK_LWIN};
use windows::Win32::UI::Shell::{
    SHAppBarMessage, ABE_BOTTOM, ABE_TOP, ABM_GETSTATE, ABM_GETTASKBARPOS, ABM_NEW, ABM_QUERYPOS,
    ABM_REMOVE, ABM_SETPOS, ABM_SETSTATE, ABS_AUTOHIDE, APPBARDATA,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GetClassNameW, GetForegroundWindow, GetWindowThreadProcessId, IsWindowVisible,
    SetForegroundWindow, SetWindowPos, ShowWindow, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE,
};

use super::monitor::PhysicalRect;
use super::shell_events::WM_QUAYRA_APPBAR;
use super::tray_host::with_real_taskbar;
use super::window_ops::press_keys;

fn appbar_data(hwnd: HWND) -> APPBARDATA {
    APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        hWnd: hwnd,
        uCallbackMessage: WM_QUAYRA_APPBAR,
        ..Default::default()
    }
}

/// Sends an app bar request to Explorer's taskbar.
pub fn appbar_message(message: u32, data: &mut APPBARDATA) -> usize {
    let mut send = || unsafe { SHAppBarMessage(message, data) };
    // The others reach Explorer through `TrayHost`, which passes them on. Changing places
    // would lose tray icons that arrive in that moment.
    if matches!(message, ABM_QUERYPOS | ABM_SETPOS | ABM_GETTASKBARPOS) {
        with_real_taskbar(send)
    } else {
        send()
    }
}

/// Explorer's own taskbar, not the stand-in from `tray_host`.
pub fn main_taskbar() -> Option<HWND> {
    let mut previous = HWND::default();
    loop {
        previous = unsafe { FindWindowExW(None, previous, w!("Shell_TrayWnd"), None) }.ok()?;
        let mut process_id = 0;
        unsafe { GetWindowThreadProcessId(previous, Some(&mut process_id)) };
        if process_id != std::process::id() {
            return Some(previous);
        }
    }
}

fn all_taskbars() -> Vec<HWND> {
    let mut bars: Vec<HWND> = main_taskbar().into_iter().collect();
    let mut previous = HWND::default();
    while let Ok(next) =
        unsafe { FindWindowExW(None, previous, w!("Shell_SecondaryTrayWnd"), None) }
    {
        bars.push(next);
        previous = next;
    }
    bars
}

fn auto_hide_state() -> u32 {
    appbar_message(ABM_GETSTATE, &mut appbar_data(HWND::default())) as u32
}

fn set_auto_hide_state(state: u32) {
    if auto_hide_state() == state {
        return;
    }
    let mut data = appbar_data(main_taskbar().unwrap_or_default());
    data.lParam = LPARAM(state as isize);
    appbar_message(ABM_SETSTATE, &mut data);
}

/// Holds the user's own auto-hide setting while the taskbar is hidden. Its presence means
/// the taskbar still has to be restored, even if Quayra was killed in the meantime.
fn state_file() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Quayra/taskbar-state"))
}

/// Safe to call repeatedly; Explorer may show the taskbar again on its own.
pub fn hide() -> Result<(), String> {
    let file = state_file().ok_or("LOCALAPPDATA is not set.")?;
    let state = auto_hide_state();
    // Quayra turns auto-hide on. If it is off again, the user or another program changed it, and
    // that is what has to come back later.
    if !file.exists() || state & ABS_AUTOHIDE == 0 {
        let saved = file
            .parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| fs::write(&file, state.to_string()));
        // Without a record there is no way back after a crash, so leave the taskbar alone.
        saved.map_err(|e| {
            format!("The Windows taskbar stays visible because its state could not be saved: {e}")
        })?;
    }
    start_watchdog().map_err(|e| {
        format!("The Windows taskbar stays visible because the watchdog could not start: {e}")
    })?;
    // Auto-hide releases the space the taskbar reserves; hiding the window alone does not.
    set_auto_hide_state(ABS_AUTOHIDE);
    for bar in all_taskbars() {
        if unsafe { IsWindowVisible(bar) }.as_bool() {
            unsafe {
                let _ = ShowWindow(bar, SW_HIDE);
            }
        }
    }
    Ok(())
}

/// Brings the hidden taskbar up until another window takes the focus.
pub fn peek() {
    show_all();
    if let Some(bar) = main_taskbar() {
        unsafe {
            let _ = SetForegroundWindow(bar);
        }
        // Win+B slides an auto-hidden taskbar in and selects its tray icons.
        press_keys(&[VK_LWIN, VK_B]);
    }
}

/// False once the focus has left the taskbar and its flyouts, such as the tray overflow.
pub fn is_in_use() -> bool {
    let Some(bar) = main_taskbar() else {
        return false;
    };
    let foreground = unsafe { GetForegroundWindow() };
    let (mut taskbar_process, mut foreground_process) = (0, 0);
    unsafe {
        GetWindowThreadProcessId(bar, Some(&mut taskbar_process));
        GetWindowThreadProcessId(foreground, Some(&mut foreground_process));
    }
    // Explorer also owns the desktop and its folder windows; those end the visit.
    let mut class = [0u16; 32];
    let len = unsafe { GetClassNameW(foreground, &mut class) } as usize;
    let class = String::from_utf16_lossy(&class[..len]);
    taskbar_process == foreground_process
        && !matches!(class.as_str(), "Progman" | "WorkerW" | "CabinetWClass")
}

pub fn is_taskbar(hwnd: HWND) -> bool {
    all_taskbars().contains(&hwnd)
}

pub fn restore() {
    let Some(file) = state_file() else { return };
    let Ok(saved) = fs::read_to_string(&file) else {
        return;
    };
    set_auto_hide_state(saved.trim().parse().unwrap_or_default());
    show_all();
    let _ = fs::remove_file(file);
}

/// For `quayra --restore`: shows the taskbar even when no state was recorded.
pub fn force_restore() {
    restore();
    show_all();
}

fn show_all() {
    for bar in all_taskbars() {
        unsafe {
            // `TrayHost` moves the taskbar behind everything else.
            let _ = SetWindowPos(
                bar,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }
}

thread_local! {
    static WATCHDOG_STARTED: Cell<bool> = const { Cell::new(false) };
}

/// Release builds abort on panic and can be killed at any time, so a second tiny process
/// waits for this one to end.
fn start_watchdog() -> std::io::Result<()> {
    if !WATCHDOG_STARTED.get() {
        std::process::Command::new(std::env::current_exe()?)
            .args(["--watch", &std::process::id().to_string()])
            .spawn()?;
        WATCHDOG_STARTED.set(true);
    }
    Ok(())
}

/// Body of the `quayra --watch <pid>` process.
pub fn restore_after_exit(process_id: u32) {
    if let Ok(process) = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, process_id) } {
        unsafe {
            WaitForSingleObject(process, INFINITE);
            let _ = CloseHandle(process);
        }
    }
    restore();
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenEdge {
    Top,
    Bottom,
}

/// Screen space kept free of maximized windows for as long as this value lives.
pub struct EdgeReservation {
    hwnd: HWND,
    edge: ScreenEdge,
    granted: Cell<RECT>,
    /// Monitor and thickness that `granted` answers.
    request: Cell<Option<(PhysicalRect, i32)>>,
}

impl EdgeReservation {
    pub fn new(hwnd: HWND, edge: ScreenEdge) -> Self {
        appbar_message(ABM_NEW, &mut appbar_data(hwnd));
        Self {
            hwnd,
            edge,
            granted: Cell::default(),
            request: Cell::default(),
        }
    }

    /// Reserves `thickness` pixels and returns the strip Windows granted, which moves inward
    /// when another bar already occupies the edge.
    pub fn reserve(&self, monitor: PhysicalRect, thickness: i32) -> PhysicalRect {
        if self.request.replace(Some((monitor, thickness))) == Some((monitor, thickness)) {
            return physical(self.granted.get());
        }
        let (left, right) = (monitor.x, monitor.x + monitor.width);
        let (top, bottom) = (monitor.y, monitor.y + monitor.height);
        let mut data = appbar_data(self.hwnd);
        (data.uEdge, data.rc) = match self.edge {
            ScreenEdge::Top => (
                ABE_TOP,
                RECT {
                    left,
                    right,
                    top,
                    bottom: top + thickness,
                },
            ),
            ScreenEdge::Bottom => (
                ABE_BOTTOM,
                RECT {
                    left,
                    right,
                    top: bottom - thickness,
                    bottom,
                },
            ),
        };
        appbar_message(ABM_QUERYPOS, &mut data);
        match self.edge {
            ScreenEdge::Top => data.rc.bottom = data.rc.top + thickness,
            ScreenEdge::Bottom => data.rc.top = data.rc.bottom - thickness,
        }
        // Setting a position notifies every bar, this process included; repeating it would loop.
        if self.granted.get() != data.rc {
            self.granted.set(data.rc);
            appbar_message(ABM_SETPOS, &mut data);
        }
        physical(data.rc)
    }

    /// Asks Windows again next time, because another bar appeared or left.
    pub fn refresh(&self) {
        self.request.set(None);
    }
}

fn physical(rect: RECT) -> PhysicalRect {
    PhysicalRect {
        x: rect.left,
        y: rect.top,
        width: rect.right - rect.left,
        height: rect.bottom - rect.top,
    }
}

impl Drop for EdgeReservation {
    fn drop(&mut self) {
        appbar_message(ABM_REMOVE, &mut appbar_data(self.hwnd));
    }
}
