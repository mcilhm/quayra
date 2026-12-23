//! Starting Quayra when the user signs in.

use std::mem::size_of_val;

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Registry::{
    RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ,
};

const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const VALUE_NAME: PCWSTR = w!("Quayra");

/// True only when the entry starts this very executable, not a copy that was moved or removed.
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
    found && command().is_ok_and(|own| text.trim_end_matches('\0').eq_ignore_ascii_case(&own))
}

pub fn set_enabled(enabled: bool) -> Result<(), String> {
    let result = if enabled {
        let command = HSTRING::from(command()?);
        // The stored size includes the terminating zero.
        let bytes = (command.len() + 1) * 2;
        unsafe {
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
        .map_err(|e| format!("Gagal mengubah pengaturan startup Windows: {e}"))
}

fn command() -> Result<String, String> {
    std::env::current_exe()
        .map(|exe| format!("\"{}\"", exe.display()))
        .map_err(|e| format!("Lokasi quayra.exe tidak diketahui: {e}"))
}
