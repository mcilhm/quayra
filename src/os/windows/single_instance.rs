use windows::core::PCWSTR;
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, LPARAM, WPARAM,
};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW};

use crate::os::windows::shell_events::{SHELL_RECEIVER_CLASS_NAME, WM_QUAYRA_ACTIVATE_IPC};

const MUTEX_NAME: &str = "Local\\QuayraSingleInstance_v1";

pub struct SingleInstanceGuard {
    mutex: HANDLE,
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.mutex.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.mutex);
            }
        }
    }
}

pub enum InstanceCheckResult {
    Primary(SingleInstanceGuard),
    SecondaryNotified,
}

pub fn acquire_single_instance_or_notify() -> InstanceCheckResult {
    let mutex_w: Vec<u16> = MUTEX_NAME
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    let handle = match unsafe { CreateMutexW(None, false, PCWSTR(mutex_w.as_ptr())) } {
        Ok(h) => h,
        Err(_) => {
            return InstanceCheckResult::Primary(SingleInstanceGuard {
                mutex: HANDLE::default(),
            });
        }
    };

    let last_err = unsafe { GetLastError() };
    if last_err == ERROR_ALREADY_EXISTS {
        unsafe {
            let _ = CloseHandle(handle);
        }
        let class_w: Vec<u16> = SHELL_RECEIVER_CLASS_NAME
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        if let Ok(existing_hwnd) =
            unsafe { FindWindowW(PCWSTR(class_w.as_ptr()), PCWSTR::null()) }
        {
            if !existing_hwnd.is_invalid() {
                unsafe {
                    let _ = PostMessageW(
                        existing_hwnd,
                        WM_QUAYRA_ACTIVATE_IPC,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
        }
        InstanceCheckResult::SecondaryNotified
    } else {
        InstanceCheckResult::Primary(SingleInstanceGuard { mutex: handle })
    }
}
