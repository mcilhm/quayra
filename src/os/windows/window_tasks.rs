use std::ffi::OsString;
use std::mem::size_of;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use windows::core::{HSTRING, PWSTR};
use windows::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
};
use windows::Win32::Storage::EnhancedStorage::{
    PKEY_AppUserModel_ID, PKEY_FileDescription, PKEY_Link_TargetParsingPath,
};
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::SystemInformation::{GetLocalTime, GetTickCount};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::Shell::PropertiesSystem::{
    IPropertyStore, SHGetPropertyStoreForWindow, PROPERTYKEY,
};
use windows::Win32::UI::Shell::{IShellItem2, SHCreateItemFromParsingName};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetForegroundWindow, GetShellWindow, GetWindow, GetWindowLongPtrW,
    GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
    PostMessageW, SetForegroundWindow, ShowWindowAsync, GWL_EXSTYLE, GW_OWNER, SW_MINIMIZE,
    SW_RESTORE, WM_CLOSE, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
};

use super::monitor::PhysicalRect;
use crate::features::calendar::{bar_label, Date};

/// Result of `GetTimeZoneInformation` during daylight saving time.
const TIME_ZONE_ID_DAYLIGHT: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowTaskId {
    hwnd: HWND,
    process_id: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub struct WindowTask {
    pub id: WindowTaskId,
    pub title: String,
    pub active: bool,
    /// It flashed, and the user has not looked at it since.
    pub attention: bool,
    pub executable: Option<PathBuf>,
    /// Set for packaged apps only (`Package_hash!App`).
    pub app_id: Option<String>,
}

impl WindowTask {
    pub fn icon(&self) -> Option<crate::os::traits::RgbaIcon> {
        let program = || super::icons::extract_icon(self.executable.as_deref()?.to_str()?);
        self.app_id
            .as_deref()
            .and_then(super::icons::packaged_icon)
            .or_else(program)
            // Windows only offer their own icon in small sizes.
            .or_else(|| super::icons::window_icon(self.id.hwnd))
    }

    /// What to launch or pin to open this application again.
    pub fn launch_target(&self) -> Option<String> {
        match &self.app_id {
            Some(id) => Some(super::process::packaged_target(id)),
            None => Some(self.executable.as_deref()?.to_str()?.to_string()),
        }
    }
}

impl WindowTaskId {
    pub fn hwnd(self) -> HWND {
        self.hwnd
    }

    pub fn process_id(self) -> u32 {
        self.process_id
    }

    pub fn activate(self) {
        if window_process_id(self.hwnd) != self.process_id {
            return;
        }
        unsafe {
            if IsIconic(self.hwnd).as_bool() {
                let _ = ShowWindowAsync(self.hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(self.hwnd);
        }
    }

    /// The window as a plain number, for places that cannot hold an `HWND`.
    pub fn number(self) -> isize {
        self.hwnd.0 as isize
    }

    pub fn is_foreground(self) -> bool {
        unsafe { GetForegroundWindow() == self.hwnd }
    }

    pub fn minimize(self) {
        if window_process_id(self.hwnd) == self.process_id {
            unsafe {
                let _ = ShowWindowAsync(self.hwnd, SW_MINIMIZE);
            }
        }
    }

    pub fn close(self) {
        if window_process_id(self.hwnd) == self.process_id {
            unsafe {
                let _ = PostMessageW(self.hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        }
    }

    fn packaged_app_id(self) -> Option<String> {
        let from_window = unsafe { SHGetPropertyStoreForWindow::<_, IPropertyStore>(self.hwnd) }
            .and_then(|store| unsafe { store.GetValue(&PKEY_AppUserModel_ID) })
            .map(|value| value.to_string())
            .ok();
        from_window
            .filter(|id| id.contains('!'))
            .or_else(|| self.process_app_id())
    }

    fn process_app_id(self) -> Option<String> {
        let process =
            unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, self.process_id) }
                .ok()?;
        let mut id = [0u16; 256];
        let mut len = id.len() as u32;
        let result = unsafe {
            let result = GetApplicationUserModelId(process, &mut len, PWSTR(id.as_mut_ptr()));
            let _ = CloseHandle(process);
            result
        };
        (result.is_ok() && len > 1).then(|| String::from_utf16_lossy(&id[..len as usize - 1]))
    }

    pub fn executable(self) -> Option<PathBuf> {
        executable_of(self.process_id)
    }
}

pub(super) fn executable_of(process_id: u32) -> Option<PathBuf> {
    let process =
        unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process_id) }.ok()?;
    let mut path = vec![0; 32_768];
    let mut len = path.len() as u32;
    let result = unsafe {
        let result = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(process);
        result
    };
    result.ok()?;
    Some(PathBuf::from(OsString::from_wide(&path[..len as usize])))
}

/// The name a program gives itself, as Task Manager shows it.
pub fn program_description(executable: &Path) -> Option<String> {
    shell_text(
        &HSTRING::from(executable.as_os_str()),
        &PKEY_FileDescription,
    )
}

/// The program that an entry in the Start menu opens, found by the id of the app. `None` for
/// Store apps.
pub(super) fn program_of_app(app_id: &str) -> Option<PathBuf> {
    let entry = HSTRING::from(super::process::packaged_target(app_id));
    shell_text(&entry, &PKEY_Link_TargetParsingPath).map(PathBuf::from)
}

/// A property of a file or an app, as text.
pub(super) fn shell_text(path: &HSTRING, key: &PROPERTYKEY) -> Option<String> {
    let text = unsafe {
        let item: IShellItem2 = SHCreateItemFromParsingName(path, None).ok()?;
        let raw = item.GetString(key).ok()?;
        let text = raw.to_string();
        CoTaskMemFree(Some(raw.0.cast()));
        text.ok()?
    };
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// File name of the program that owns `hwnd`, without its extension.
pub(super) fn program_name(hwnd: HWND) -> Option<String> {
    let owner = WindowTaskId {
        hwnd,
        process_id: window_process_id(hwnd),
    };
    Some(owner.executable()?.file_stem()?.to_str()?.to_string())
}

pub fn list_window_tasks(previous: &[WindowTask]) -> Vec<WindowTask> {
    let mut windows: Vec<WindowTask> = Vec::new();
    unsafe {
        let _ = EnumWindows(
            Some(collect_window),
            LPARAM(&mut windows as *mut Vec<WindowTask> as isize),
        );
    }
    let foreground = unsafe { GetForegroundWindow() };
    for task in &mut windows {
        task.active = task.id.hwnd == foreground;
        task.executable = previous
            .iter()
            .find(|existing| existing.id.process_id == task.id.process_id)
            .map(|existing| existing.executable.clone())
            .unwrap_or_else(|| task.id.executable());
        // Several packaged apps share one ApplicationFrameHost process, so cache per window.
        let existing = previous.iter().find(|existing| existing.id == task.id);
        task.app_id = existing
            .map(|existing| existing.app_id.clone())
            .unwrap_or_else(|| task.id.packaged_app_id());
        task.attention = !task.active && existing.is_some_and(|existing| existing.attention);
    }
    windows.sort_by_key(|task| {
        previous
            .iter()
            .position(|old| old.id == task.id)
            .unwrap_or(usize::MAX)
    });
    windows
}

/// Whether the active application window overlaps `area`. `None` while Quayra itself or the
/// shell is active, which says nothing about the application behind it.
pub fn foreground_covers(area: PhysicalRect) -> Option<bool> {
    let hwnd = unsafe { GetForegroundWindow() };
    if window_process_id(hwnd) == std::process::id() {
        return None;
    }
    if window_task(hwnd).is_none() || unsafe { IsIconic(hwnd) }.as_bool() {
        return Some(false);
    }
    let rect = visible_bounds(hwnd)?;
    Some(
        rect.x < area.x + area.width
            && rect.x + rect.width > area.x
            && rect.y < area.y + area.height
            && rect.y + rect.height > area.y,
    )
}

/// Window bounds without the invisible resize borders.
pub(super) fn visible_bounds(hwnd: HWND) -> Option<PhysicalRect> {
    let mut rect = RECT::default();
    unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&mut rect as *mut RECT).cast(),
            size_of::<RECT>() as u32,
        )
    }
    .ok()?;
    Some(PhysicalRect {
        x: rect.left,
        y: rect.top,
        width: rect.right - rect.left,
        height: rect.bottom - rect.top,
    })
}

pub fn today() -> Date {
    let now = unsafe { GetLocalTime() };
    Date {
        year: i32::from(now.wYear),
        month: u32::from(now.wMonth),
        day: u32::from(now.wDay),
    }
}

pub fn minutes_since_midnight() -> i32 {
    let now = unsafe { GetLocalTime() };
    i32::from(now.wHour) * 60 + i32::from(now.wMinute)
}

pub fn utc_offset_minutes() -> i32 {
    let mut zone = TIME_ZONE_INFORMATION::default();
    let season = unsafe { GetTimeZoneInformation(&mut zone) };
    let extra = if season == TIME_ZONE_ID_DAYLIGHT {
        zone.DaylightBias
    } else {
        zone.StandardBias
    };
    -(zone.Bias + extra)
}

/// Time since the last key press or mouse movement.
pub fn idle_time() -> Duration {
    let mut last = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        let _ = GetLastInputInfo(&mut last);
        // Both counters wrap around after 49 days, and so does their difference.
        Duration::from_millis(u64::from(GetTickCount().wrapping_sub(last.dwTime)))
    }
}

pub fn clock_until_next_minute(is_24h: bool, with_date: bool) -> (String, Duration) {
    let now = unsafe { GetLocalTime() };
    let elapsed_ms = u64::from(now.wSecond) * 1_000 + u64::from(now.wMilliseconds);
    (
        bar_label(
            with_date.then(today),
            now.wHour.into(),
            now.wMinute.into(),
            is_24h,
        ),
        Duration::from_millis(60_000 - elapsed_ms),
    )
}

unsafe extern "system" fn collect_window(hwnd: HWND, data: LPARAM) -> BOOL {
    if let Some(task) = window_task(hwnd) {
        unsafe { &mut *(data.0 as *mut Vec<WindowTask>) }.push(task);
    }
    true.into()
}

fn window_process_id(hwnd: HWND) -> u32 {
    let mut process_id = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut process_id)) };
    process_id
}

fn window_task(hwnd: HWND) -> Option<WindowTask> {
    let process_id = window_process_id(hwnd);
    if process_id == 0
        || process_id == std::process::id()
        || hwnd == unsafe { GetShellWindow() }
        || !unsafe { IsWindowVisible(hwnd) }.as_bool()
    {
        return None;
    }

    let style = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
    if style & WS_EX_TOOLWINDOW.0 != 0
        || (style & WS_EX_APPWINDOW.0 == 0 && unsafe { GetWindow(hwnd, GW_OWNER) }.is_ok())
    {
        return None;
    }

    let mut cloak = 0u32;
    unsafe {
        let _ = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&mut cloak as *mut u32).cast(),
            size_of::<u32>() as u32,
        );
    }
    if cloak != 0 {
        return None;
    }

    let len = unsafe { GetWindowTextLengthW(hwnd) } as usize;
    if len == 0 {
        return None;
    }
    let mut title = vec![0; len + 1];
    let len = unsafe { GetWindowTextW(hwnd, &mut title) } as usize;
    let title = String::from_utf16_lossy(&title[..len]);
    if title.trim().is_empty() {
        return None;
    }

    Some(WindowTask {
        id: WindowTaskId { hwnd, process_id },
        title,
        active: false,
        attention: false,
        executable: None,
        app_id: None,
    })
}
