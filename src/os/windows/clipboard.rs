use std::mem::size_of;

use windows::core::w;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};

const CF_UNICODETEXT_ID: u32 = 13;

struct ClipboardSession;
impl Drop for ClipboardSession {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

/// The copied text, unless its owner asked clipboard managers to leave it alone.
/// Password managers mark passwords with these formats.
pub fn read_shareable_text() -> Option<String> {
    // The application that just copied may still hold the clipboard for a moment.
    let opened = (0..5).any(|attempt| {
        if attempt > 0 {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        unsafe { OpenClipboard(HWND::default()) }.is_ok()
    });
    if !opened {
        return None;
    }
    let _session = ClipboardSession;

    let has = |name| unsafe { IsClipboardFormatAvailable(RegisterClipboardFormatW(name)) }.is_ok();
    if has(w!("ExcludeClipboardContentFromMonitorProcessing")) || has(w!("Clipboard Viewer Ignore"))
    {
        return None;
    }
    let history_allowed = unsafe { RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory")) };
    if read_format(history_allowed, |bytes| bytes.iter().take(4).all(|byte| *byte == 0))
        .unwrap_or(false)
    {
        return None;
    }

    read_format(CF_UNICODETEXT_ID, |bytes| {
        let text: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .take_while(|unit| *unit != 0)
            .collect();
        String::from_utf16_lossy(&text)
    })
}

/// Requires an open clipboard.
fn read_format<T>(format: u32, read: impl FnOnce(&[u8]) -> T) -> Option<T> {
    let memory = HGLOBAL(unsafe { GetClipboardData(format) }.ok()?.0);
    unsafe {
        let data = GlobalLock(memory).cast::<u8>();
        if data.is_null() {
            return None;
        }
        let value = read(std::slice::from_raw_parts(data, GlobalSize(memory)));
        let _ = GlobalUnlock(memory);
        Some(value)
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
