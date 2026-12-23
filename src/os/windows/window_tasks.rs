use std::ffi::OsString;
use std::mem::size_of;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::time::Duration;

use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetForegroundWindow, GetShellWindow, GetWindow, GetWindowLongPtrW,
    GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
    SetForegroundWindow, ShowWindowAsync, GWL_EXSTYLE, GW_OWNER, SW_RESTORE, WS_EX_APPWINDOW,
    WS_EX_TOOLWINDOW,
};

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
    pub executable: Option<PathBuf>,
}

impl WindowTaskId {
    pub fn icon(self) -> Option<crate::os::traits::RgbaIcon> {
        use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
        let mut id = [0u16; 256];
        let mut len = id.len() as u32;
        if let Ok(process) =
            unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, self.process_id) }
        {
            let result = unsafe {
                let result = GetApplicationUserModelId(process, &mut len, PWSTR(id.as_mut_ptr()));
                let _ = CloseHandle(process);
                result
            };
            if result.is_ok() && len > 1 {
                let name = String::from_utf16_lossy(&id[..len as usize - 1]);
                if let Some(icon) = super::icons::packaged_icon(&name, 48) {
                    return Some(icon);
                }
            }
        }
        super::icons::window_icon(self.hwnd, 48)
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

    pub fn executable(self) -> Option<PathBuf> {
        let process =
            unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, self.process_id) }
                .ok()?;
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
    }
    windows.sort_by_key(|task| {
        previous
            .iter()
            .position(|old| old.id == task.id)
            .unwrap_or(usize::MAX)
    });
    windows
}

pub fn clock_until_next_minute() -> (String, Duration) {
    let now = unsafe { GetLocalTime() };
    let elapsed_ms = u64::from(now.wSecond) * 1_000 + u64::from(now.wMilliseconds);
    let day = ["Min", "Sen", "Sel", "Rab", "Kam", "Jum", "Sab"][now.wDayOfWeek as usize];
    let month = [
        "Jan", "Feb", "Mar", "Apr", "Mei", "Jun", "Jul", "Agu", "Sep", "Okt", "Nov", "Des",
    ][now.wMonth as usize - 1];
    (
        format!(
            "{day}, {} {month}  {:02}:{:02}",
            now.wDay, now.wHour, now.wMinute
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
        executable: None,
    })
}
