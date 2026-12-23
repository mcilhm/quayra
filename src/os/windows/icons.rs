use std::collections::VecDeque;
use std::ffi::c_void;
use std::mem::size_of;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
};
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Controls::{IImageList, ILD_TRANSPARENT};
use windows::Win32::UI::Shell::{
    SHGetFileInfoW, SHParseDisplayName, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_PIDL,
    SHGFI_SMALLICON, SHGFI_USEFILEATTRIBUTES,
};
use windows::Win32::UI::Shell::{SHGetImageList, SHGFI_SYSICONINDEX, SHIL_EXTRALARGE};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, DrawIconEx, DI_NORMAL, HICON};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassLongPtrW, SendMessageTimeoutW, GCLP_HICON, GCLP_HICONSM, ICON_BIG, ICON_SMALL2,
    SMTO_ABORTIFHUNG, WM_GETICON,
};

use crate::os::traits::RgbaIcon;
use crate::os::windows::process::{
    aliased_app_id, expand_windows_env, is_shell_target, packaged_target, resolve_command_on_path,
};

pub const LAUNCHER_ICON_CACHE_CAP: usize = 64;

pub fn bgra_to_rgba_in_place(pixels: &mut [u8]) {
    let has_any_alpha = pixels.chunks_exact(4).any(|px| px[3] != 0);
    for px in pixels.chunks_exact_mut(4) {
        px.swap(0, 2);
        if !has_any_alpha && (px[0] != 0 || px[1] != 0 || px[2] != 0) {
            px[3] = 255;
        }
    }
}

pub struct IconCache {
    capacity: usize,
    entries: VecDeque<(String, RgbaIcon)>,
}

impl IconCache {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            entries: VecDeque::with_capacity(capacity.max(1)),
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn get(&mut self, key: &str) -> Option<RgbaIcon> {
        let pos = self.entries.iter().position(|(k, _)| k == key)?;
        let (k, icon) = self.entries.remove(pos)?;
        let cloned = icon.clone();
        self.entries.push_back((k, icon));
        Some(cloned)
    }

    pub fn insert(&mut self, key: String, icon: RgbaIcon) {
        if let Some(pos) = self.entries.iter().position(|(k, _)| k == &key) {
            self.entries.remove(pos);
        } else if self.entries.len() >= self.capacity {
            self.entries.pop_front();
        }
        self.entries.push_back((key, icon));
    }
}

struct IconHandleGuard(HICON);
impl Drop for IconHandleGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = DestroyIcon(self.0);
            }
        }
    }
}

struct DcGuard(HDC);
impl Drop for DcGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = DeleteDC(self.0);
            }
        }
    }
}

struct BitmapGuard(HBITMAP);
impl Drop for BitmapGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = DeleteObject(HGDIOBJ(self.0 .0));
            }
        }
    }
}

fn render_hicon_to_rgba(hicon: HICON, size_px: u32) -> Option<RgbaIcon> {
    let size = size_px.clamp(16, 128) as i32;
    let hdc = unsafe { CreateCompatibleDC(HDC::default()) };
    if hdc.is_invalid() {
        return None;
    }
    let _dc_guard = DcGuard(hdc);

    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size,
            biHeight: -size, // top-down DIB
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    let mut bits_ptr: *mut c_void = std::ptr::null_mut();
    let hbitmap =
        unsafe { CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut bits_ptr, None, 0) }.ok()?;
    if hbitmap.is_invalid() || bits_ptr.is_null() {
        return None;
    }
    let _bmp_guard = BitmapGuard(hbitmap);

    let old_obj = unsafe { SelectObject(hdc, HGDIOBJ(hbitmap.0)) };
    let byte_len = (size as usize) * (size as usize) * 4;
    unsafe {
        std::ptr::write_bytes(bits_ptr as *mut u8, 0, byte_len);
    }

    let drawn = unsafe { DrawIconEx(hdc, 0, 0, hicon, size, size, 0, None, DI_NORMAL) };
    unsafe {
        let _ = SelectObject(hdc, old_obj);
    }
    drawn.ok()?;

    let mut data = unsafe { std::slice::from_raw_parts(bits_ptr as *const u8, byte_len) }.to_vec();
    bgra_to_rgba_in_place(&mut data);

    if data.chunks_exact(4).all(|px| px[3] == 0) {
        return None;
    }

    Some(RgbaIcon {
        width: size as u32,
        height: size as u32,
        data,
    })
}

pub(super) fn window_icon(hwnd: HWND, size: u32) -> Option<RgbaIcon> {
    // Window and class icons are borrowed from the application.
    for (kind, class) in [(ICON_BIG, GCLP_HICON), (ICON_SMALL2, GCLP_HICONSM)] {
        let mut handle = 0;
        unsafe {
            SendMessageTimeoutW(
                hwnd,
                WM_GETICON,
                WPARAM(kind as usize),
                LPARAM(0),
                SMTO_ABORTIFHUNG,
                30,
                Some(&mut handle),
            );
            if handle == 0 {
                handle = GetClassLongPtrW(hwnd, class);
            }
        }
        if handle != 0 {
            if let Some(icon) = render_hicon_to_rgba(HICON(handle as *mut _), size) {
                return Some(icon);
            }
        }
    }
    None
}

fn large_icon(index: i32, size: u32) -> Option<RgbaIcon> {
    if size <= 32 {
        return None;
    }
    let images: IImageList = unsafe { SHGetImageList(SHIL_EXTRALARGE as i32) }.ok()?;
    let icon = IconHandleGuard(unsafe { images.GetIcon(index, ILD_TRANSPARENT.0) }.ok()?);
    render_hicon_to_rgba(icon.0, size)
}

pub(super) fn packaged_icon(id: &str, size: u32) -> Option<RgbaIcon> {
    shell_item_icon(&packaged_target(id), size)
}

fn shell_item_icon(target: &str, size: u32) -> Option<RgbaIcon> {
    let _com = super::shortcuts::ComGuard::init();
    let name = windows::core::HSTRING::from(target);
    let mut pidl = std::ptr::null_mut();
    unsafe { SHParseDisplayName(&name, None, &mut pidl, 0, None) }.ok()?;
    let mut info = SHFILEINFOW::default();
    let result = unsafe {
        let result = SHGetFileInfoW(
            PCWSTR(pidl.cast()),
            FILE_ATTRIBUTE_NORMAL,
            Some(&mut info),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_PIDL | SHGFI_SYSICONINDEX | SHGFI_ICON | SHGFI_LARGEICON,
        );
        CoTaskMemFree(Some(pidl.cast()));
        result
    };
    let icon = IconHandleGuard(info.hIcon);
    if result == 0 || icon.0.is_invalid() {
        return None;
    }
    large_icon(info.iIcon, size).or_else(|| render_hicon_to_rgba(icon.0, size))
}

/// The icon registered for a file extension such as `.pdf`, or for `folder`.
fn type_icon(kind: &str, size: u32) -> Option<RgbaIcon> {
    let attributes = if kind == "folder" {
        FILE_ATTRIBUTE_DIRECTORY
    } else {
        FILE_ATTRIBUTE_NORMAL
    };
    let name = windows::core::HSTRING::from(kind);
    let mut info = SHFILEINFOW::default();
    unsafe {
        SHGetFileInfoW(
            &name,
            attributes,
            Some(&mut info),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_USEFILEATTRIBUTES | SHGFI_ICON | SHGFI_LARGEICON,
        );
    }
    let icon = IconHandleGuard(info.hIcon);
    render_hicon_to_rgba(icon.0, size)
}

pub fn extract_file_rgba_icon(source_path: &str, size_px: u32) -> Option<RgbaIcon> {
    if let Some(kind) = source_path.strip_prefix("type:") {
        return type_icon(kind, size_px);
    }
    let trimmed = source_path.trim().trim_matches('"');
    if trimmed.is_empty() {
        return None;
    }
    let expanded = expand_windows_env(trimmed);
    if is_shell_target(&expanded) {
        return shell_item_icon(&expanded, size_px);
    }
    if let Some(icon) = aliased_app_id(&expanded).and_then(|id| packaged_icon(id, size_px)) {
        return Some(icon);
    }
    let resolved = resolve_command_on_path(&expanded).unwrap_or(expanded);

    let _com = super::shortcuts::ComGuard::init();
    let wide: Vec<u16> = resolved.encode_utf16().chain(std::iter::once(0)).collect();
    let mut shfi = SHFILEINFOW::default();
    let size_flag = if size_px <= 24 {
        SHGFI_SMALLICON
    } else {
        SHGFI_LARGEICON
    };

    let res = unsafe {
        SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            FILE_ATTRIBUTE_NORMAL,
            Some(&mut shfi),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_SYSICONINDEX | SHGFI_ICON | size_flag,
        )
    };
    if res == 0 || shfi.hIcon.is_invalid() {
        return None;
    }
    let _icon_guard = IconHandleGuard(shfi.hIcon);
    let icon = render_hicon_to_rgba(shfi.hIcon, size_px)?;
    // Shell aliases and resource-less executables often return the same stock window.
    if resolved.to_ascii_lowercase().ends_with(".exe") {
        let mut stock = SHFILEINFOW::default();
        unsafe {
            SHGetFileInfoW(
                windows::core::w!("application.exe"),
                FILE_ATTRIBUTE_NORMAL,
                Some(&mut stock),
                size_of::<SHFILEINFOW>() as u32,
                SHGFI_USEFILEATTRIBUTES | SHGFI_ICON | size_flag,
            );
        }
        let guard = IconHandleGuard(stock.hIcon);
        if !guard.0.is_invalid()
            && render_hicon_to_rgba(guard.0, size_px)
                .is_some_and(|generic| generic.data == icon.data)
        {
            return None;
        }
    }
    large_icon(shfi.iIcon, size_px).or(Some(icon))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bgra_to_rgba_swaps_channels_and_preserves_alpha_when_present() {
        let mut buf = vec![10, 20, 30, 200, 0, 0, 0, 0];
        bgra_to_rgba_in_place(&mut buf);
        assert_eq!(buf, vec![30, 20, 10, 200, 0, 0, 0, 0]);
    }

    #[test]
    fn bgra_to_rgba_restores_opaque_alpha_for_legacy_zero_alpha_gdi_icons() {
        let mut buf = vec![40, 80, 120, 0, 0, 0, 0, 0];
        bgra_to_rgba_in_place(&mut buf);
        assert_eq!(buf, vec![120, 80, 40, 255, 0, 0, 0, 0]);
    }

    #[test]
    fn lru_icon_cache_never_exceeds_32_entries_and_retains_recently_used() {
        let mut cache = IconCache::new(32);
        let dummy = RgbaIcon {
            width: 32,
            height: 32,
            data: vec![255; 32 * 32 * 4],
        };

        for i in 0..32 {
            cache.insert(format!("app_{i}"), dummy.clone());
        }
        assert_eq!(cache.len(), 32);

        assert!(cache.get("app_0").is_some());

        cache.insert("app_32".to_string(), dummy);
        assert_eq!(cache.len(), 32);
        assert!(cache.get("app_0").is_some());
        assert!(cache.get("app_1").is_none());
        assert!(cache.get("app_32").is_some());
    }

    #[test]
    fn extract_explorer_icon_returns_valid_48x48_and_32x32_rgba() {
        let icon48 = extract_file_rgba_icon("%WINDIR%\\explorer.exe", 48)
            .expect("explorer.exe should yield 48x48 icon");
        assert_eq!(icon48.width, 48);
        assert_eq!(icon48.height, 48);
        assert_eq!(icon48.data.len(), 48 * 48 * 4);

        let icon32 =
            extract_file_rgba_icon("notepad.exe", 32).expect("notepad.exe should yield 32x32 icon");
        assert_eq!(icon32.width, 32);
        assert_eq!(icon32.height, 32);
    }
}
