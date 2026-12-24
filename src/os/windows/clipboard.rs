use std::mem::size_of;

use windows::core::w;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::Win32::Graphics::Gdi::{DeleteObject, BITMAPINFOHEADER, BI_RGB, HBITMAP};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows::Win32::UI::Shell::{DragQueryFileW, DROPFILES, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{CopyImage, IMAGE_BITMAP, LR_CREATEDIBSECTION};

use super::images::bitmap_rows;
use crate::features::clipboard_history::Clip;

const CF_BITMAP_ID: u32 = 2;
const CF_DIB_ID: u32 = 8;
const CF_UNICODETEXT_ID: u32 = 13;
const CF_HDROP_ID: u32 = 15;

struct ClipboardSession;
impl Drop for ClipboardSession {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

/// Something that was copied. A picture still has to be encoded, which takes too long for the
/// UI thread.
pub enum Copied {
    Clip(Clip),
    Png(Vec<u8>),
    Bitmap(OwnedBitmap),
}

/// A bitmap handle that may move to another thread.
pub struct OwnedBitmap(pub HBITMAP);

// SAFETY: GDI bitmaps are not tied to a thread as long as only one uses them at a time.
unsafe impl Send for OwnedBitmap {}

impl Drop for OwnedBitmap {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteObject(self.0);
        }
    }
}

/// What was copied, unless its owner asked clipboard managers to leave it alone.
/// Password managers mark passwords with these formats.
pub fn read_shareable() -> Option<Copied> {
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
    if read_format(history_allowed, |bytes| {
        bytes.iter().take(4).all(|byte| *byte == 0)
    })
    .unwrap_or(false)
    {
        return None;
    }

    if let Some(paths) = read_files() {
        return Some(Copied::Clip(Clip::Files(paths)));
    }
    // Spreadsheets offer their cells as text and as a picture; the text is more useful.
    let text = read_format(CF_UNICODETEXT_ID, |bytes| {
        let text: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .take_while(|unit| *unit != 0)
            .collect();
        String::from_utf16_lossy(&text)
    });
    if let Some(text) = text {
        return Some(Copied::Clip(Clip::Text(text)));
    }
    let png = unsafe { RegisterClipboardFormatW(w!("PNG")) };
    if let Some(png) = read_format(png, |bytes| bytes.to_vec()) {
        return Some(Copied::Png(png));
    }
    unsafe {
        let bitmap = GetClipboardData(CF_BITMAP_ID).ok()?;
        let copy = CopyImage(bitmap, IMAGE_BITMAP, 0, 0, LR_CREATEDIBSECTION).ok()?;
        Some(Copied::Bitmap(OwnedBitmap(HBITMAP(copy.0))))
    }
}

/// Requires an open clipboard.
fn read_files() -> Option<Vec<String>> {
    let drop = HDROP(unsafe { GetClipboardData(CF_HDROP_ID) }.ok()?.0);
    let count = unsafe { DragQueryFileW(drop, u32::MAX, None) };
    let paths = (0..count)
        .map(|index| {
            let length = unsafe { DragQueryFileW(drop, index, None) } as usize;
            let mut path = vec![0; length + 1];
            unsafe { DragQueryFileW(drop, index, Some(&mut path)) };
            String::from_utf16_lossy(&path[..length])
        })
        .collect();
    Some(paths)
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

pub fn set_text(text: &str) -> Result<(), String> {
    let text: Vec<u8> = text
        .encode_utf16()
        .chain(std::iter::once(0))
        .flat_map(u16::to_le_bytes)
        .collect();
    replace(&[(CF_UNICODETEXT_ID, &text)])
}

pub fn set_files(paths: &[String]) -> Result<(), String> {
    let header = DROPFILES {
        pFiles: size_of::<DROPFILES>() as u32,
        fWide: true.into(),
        ..Default::default()
    };
    // SAFETY: DROPFILES is plain data without padding that matters to the receiver.
    let mut data = unsafe {
        std::slice::from_raw_parts(
            (&header as *const DROPFILES).cast::<u8>(),
            size_of::<DROPFILES>(),
        )
    }
    .to_vec();
    // Each path ends with a zero, and an empty one ends the list.
    for path in paths {
        data.extend(path.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
    }
    data.extend([0, 0]);
    replace(&[(CF_HDROP_ID, &data)])
}

pub fn set_png(png: &[u8]) -> Result<(), String> {
    let (rows, width, height) =
        bitmap_rows(png).ok_or_else(|| "Gambar tidak bisa dibaca.".to_string())?;
    let header = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: width as i32,
        biHeight: height as i32,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB.0,
        biSizeImage: rows.len() as u32,
        ..Default::default()
    };
    // SAFETY: BITMAPINFOHEADER is plain data without padding.
    let mut bitmap = unsafe {
        std::slice::from_raw_parts(
            (&header as *const BITMAPINFOHEADER).cast::<u8>(),
            size_of::<BITMAPINFOHEADER>(),
        )
    }
    .to_vec();
    bitmap.extend(rows);
    // Programs that know PNG keep the transparency.
    let png_format = unsafe { RegisterClipboardFormatW(w!("PNG")) };
    replace(&[(CF_DIB_ID, &bitmap), (png_format, png)])
}

/// Replaces the clipboard with the same content in one or more formats.
fn replace(formats: &[(u32, &[u8])]) -> Result<(), String> {
    unsafe { OpenClipboard(HWND::default()) }
        .map_err(|e| format!("Gagal membuka Clipboard Windows: {e}"))?;
    let _session = ClipboardSession;
    unsafe { EmptyClipboard() }
        .map_err(|e| format!("Gagal mengosongkan Clipboard Windows: {e}"))?;

    for (format, data) in formats {
        let memory = unsafe { GlobalAlloc(GMEM_MOVEABLE, data.len()) }
            .map_err(|e| format!("Gagal mengalokasikan memori Clipboard: {e}"))?;
        let locked = unsafe { GlobalLock(memory) };
        let stored = if locked.is_null() {
            Err("Gagal mengunci memori Clipboard.".to_string())
        } else {
            unsafe {
                std::ptr::copy_nonoverlapping(data.as_ptr(), locked.cast::<u8>(), data.len());
                let _ = GlobalUnlock(memory);
                // Windows owns the memory once this succeeds.
                SetClipboardData(*format, HANDLE(memory.0))
                    .map(|_| ())
                    .map_err(|e| format!("Gagal menyalin ke Clipboard: {e}"))
            }
        };
        if let Err(error) = stored {
            unsafe {
                let _ = GlobalFree(memory);
            }
            return Err(error);
        }
    }
    Ok(())
}
