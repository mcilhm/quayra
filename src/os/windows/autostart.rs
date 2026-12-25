//! Starting Quayra when the user signs in.

use std::mem::size_of_val;

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ,
    RRF_RT_REG_BINARY, RRF_RT_REG_SZ,
};

const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
/// Where Task Manager and Windows settings note which startup entries the user switched off.
const APPROVED_KEY: PCWSTR =
    w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");
const VALUE_NAME: PCWSTR = w!("Quayra");

/// An odd first byte means switched off; a missing note means the entry runs.
fn is_switched_off(note: Option<&[u8]>) -> bool {
    note.and_then(<[u8]>::first)
        .is_some_and(|state| state & 1 == 1)
}

fn is_switched_off_in_windows() -> bool {
    let mut note = [0u8; 12];
    let mut size = note.len() as u32;
    let found = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            APPROVED_KEY,
            VALUE_NAME,
            RRF_RT_REG_BINARY,
            None,
            Some(note.as_mut_ptr().cast()),
            Some(&mut size),
        )
    }
    .is_ok();
    is_switched_off(found.then_some(&note[..size as usize]))
}

/// True only when Windows really starts this very executable, not a copy that was moved or
/// removed, nor an entry switched off in Task Manager.
pub fn is_enabled() -> bool {
    let mut buffer = [0u16; 1024];
    let mut size = size_of_val(&buffer) as u32;
    let found = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            VALUE_NAME,
            RRF_RT_REG_SZ,
            None,
            Some(buffer.as_mut_ptr().cast()),
            Some(&mut size),
        )
    }
    .is_ok();
    let text = String::from_utf16_lossy(&buffer[..size as usize / 2]);
    found
        && !is_switched_off_in_windows()
        && command().is_ok_and(|own| text.trim_end_matches('\0').eq_ignore_ascii_case(&own))
}

pub fn set_enabled(enabled: bool) -> Result<(), String> {
    let result = if enabled {
        let command = HSTRING::from(command()?);
        // The stored size includes the terminating zero.
        let bytes = (command.len() + 1) * 2;
        unsafe {
            // Otherwise an entry that was switched off in Task Manager would stay off.
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, APPROVED_KEY, VALUE_NAME);
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN_KEY,
                VALUE_NAME,
                REG_SZ.0,
                Some(command.as_ptr().cast()),
                bytes as u32,
            )
        }
    } else {
        let result = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, VALUE_NAME) };
        if result == ERROR_FILE_NOT_FOUND {
            return Ok(());
        }
        result
    };
    result
        .ok()
        .map_err(|e| format!("Could not change the Windows startup setting: {e}"))
}

fn command() -> Result<String, String> {
    std::env::current_exe()
        .map(|exe| format!("\"{}\"", exe.display()))
        .map_err(|e| format!("Could not find quayra.exe: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_switched_off_in_task_manager_are_recognized() {
        assert!(!is_switched_off(None));
        assert!(!is_switched_off(Some(&[2, 0, 0, 0])));
        assert!(!is_switched_off(Some(&[6, 0, 0, 0])));
        assert!(is_switched_off(Some(&[3, 0, 0, 0])));
        assert!(is_switched_off(Some(&[7, 0, 0, 0])));
    }
}
