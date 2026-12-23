use std::mem::size_of;

use windows::Win32::Foundation::{GlobalFree, HANDLE, HWND};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};

const CF_UNICODETEXT_ID: u32 = 13;

struct ClipboardSession;
impl Drop for ClipboardSession {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

pub fn set_clipboard_unicode_text(text: &str) -> Result<(), String> {
    let utf16: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let byte_len = utf16.len() * size_of::<u16>();

    unsafe { OpenClipboard(HWND::default()) }
        .map_err(|e| format!("Gagal membuka Clipboard Windows: {e}"))?;
    let _session = ClipboardSession;

    unsafe { EmptyClipboard() }
        .map_err(|e| format!("Gagal mengosongkan Clipboard Windows: {e}"))?;

    let hmem = unsafe { GlobalAlloc(GMEM_MOVEABLE, byte_len) }
        .map_err(|e| format!("Gagal mengalokasikan memori Clipboard: {e}"))?;

    let locked = unsafe { GlobalLock(hmem) };
    if locked.is_null() {
        unsafe {
            let _ = GlobalFree(hmem);
        }
        return Err("Gagal mengunci memori Clipboard.".to_string());
    }

    unsafe {
        std::ptr::copy_nonoverlapping(utf16.as_ptr(), locked as *mut u16, utf16.len());
        let _ = GlobalUnlock(hmem);
    }

    if let Err(err) = unsafe { SetClipboardData(CF_UNICODETEXT_ID, HANDLE(hmem.0)) } {
        unsafe {
            let _ = GlobalFree(hmem);
        }
        return Err(format!("Gagal menyalin teks ke Clipboard: {err}"));
    }

    Ok(())
}
