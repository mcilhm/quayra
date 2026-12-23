use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE, LUID};
use windows::Win32::Security::{
    AdjustTokenPrivileges, LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED, SE_SHUTDOWN_NAME,
    TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
};
use windows::Win32::System::Power::SetSuspendState;
use windows::Win32::System::Shutdown::{
    ExitWindowsEx, LockWorkStation, EWX_REBOOT, SHTDN_REASON_MAJOR_OTHER,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

use crate::os::traits::PowerAction;

struct HandleGuard(HANDLE);
impl Drop for HandleGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

fn enable_shutdown_privilege() -> Result<(), String> {
    let mut token = HANDLE::default();
    unsafe {
        OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
            &mut token,
        )
    }
    .map_err(|e| format!("Gagal membuka token proses: {e}"))?;
    let _guard = HandleGuard(token);

    let mut luid = LUID::default();
    unsafe { LookupPrivilegeValueW(PCWSTR::null(), SE_SHUTDOWN_NAME, &mut luid) }
        .map_err(|e| format!("Gagal mencari privilege shutdown: {e}"))?;

    let mut tp = TOKEN_PRIVILEGES {
        PrivilegeCount: 1,
        ..Default::default()
    };
    tp.Privileges[0].Luid = luid;
    tp.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;

    unsafe { AdjustTokenPrivileges(token, false, Some(&tp), 0, None, None) }
        .map_err(|e| format!("Gagal mengaktifkan privilege shutdown: {e}"))
}

pub fn execute_windows_power(action: PowerAction) -> Result<(), String> {
    match action {
        PowerAction::Lock => {
            unsafe { LockWorkStation() }.map_err(|e| format!("Gagal mengunci layar: {e}"))
        }
        PowerAction::Sleep => {
            let ok = unsafe { SetSuspendState(false, false, false) };
            if ok.as_bool() {
                Ok(())
            } else {
                Err("Gagal mengaktifkan mode Sleep Windows.".to_string())
            }
        }
        PowerAction::Restart => {
            enable_shutdown_privilege()?;
            unsafe { ExitWindowsEx(EWX_REBOOT, SHTDN_REASON_MAJOR_OTHER) }
                .map_err(|e| format!("Gagal me-restart Windows: {e}"))
        }
    }
}
