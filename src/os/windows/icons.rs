use std::collections::VecDeque;
use std::ffi::c_void;
use std::mem::size_of;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
};
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL, FILE_FLAGS_AND_ATTRIBUTES,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Controls::{IImageList, ILD_TRANSPARENT};
use windows::Win32::UI::Shell::{
    SHGetFileInfoW, SHGetImageList, SHParseDisplayName, SHFILEINFOW, SHGFI_FLAGS, SHGFI_PIDL,
    SHGFI_SYSICONINDEX, SHGFI_USEFILEATTRIBUTES, SHIL_EXTRALARGE, SHIL_JUMBO,
};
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

pub(super) fn render_hicon_to_rgba(hicon: HICON, size_px: u32) -> Option<RgbaIcon> {
    let size = size_px.clamp(16, 256) as i32;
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

pub(super) fn window_icon(hwnd: HWND) -> Option<RgbaIcon> {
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
            if let Some(icon) = render_hicon_to_rgba(HICON(handle as *mut _), 32) {
                return Some(icon);
            }
        }
    }
    None
}

/// The sharpest version the shell has of an icon in its image lists.
fn best_icon(index: i32) -> Option<RgbaIcon> {
    let from_list = |list: u32, size: u32| {
        let images: IImageList = unsafe { SHGetImageList(list as i32) }.ok()?;
        let icon = IconHandleGuard(unsafe { images.GetIcon(index, ILD_TRANSPARENT.0) }.ok()?);
        render_hicon_to_rgba(icon.0, size)
    };
    // Icons without a large version sit in a corner of an otherwise empty 256 px canvas.
    from_list(SHIL_JUMBO, 256)
        .filter(|icon| visible_extent(icon) > 96)
        .or_else(|| from_list(SHIL_EXTRALARGE, 48))
}

/// Larger side of the box around all visible pixels.
fn visible_extent(icon: &RgbaIcon) -> u32 {
    let visible = |x: u32, y: u32| icon.data[((y * icon.width + x) * 4 + 3) as usize] > 8;
    let used = |outer: u32, inner: u32, at: &dyn Fn(u32, u32) -> bool| {
        let mut lines = (0..outer).filter(|line| (0..inner).any(|cell| at(*line, cell)));
        let first = lines.next();
        first.map_or(0, |first| lines.last().unwrap_or(first) - first + 1)
    };
    let columns = used(icon.width, icon.height, &visible);
    let rows = used(icon.height, icon.width, &|y, x| visible(x, y));
    columns.max(rows)
}

pub(super) fn packaged_icon(id: &str) -> Option<RgbaIcon> {
    shell_item_icon(&packaged_target(id))
}

fn shell_item_icon(target: &str) -> Option<RgbaIcon> {
    let _com = super::shortcuts::ComGuard::init();
    let name = windows::core::HSTRING::from(target);
    let mut pidl = std::ptr::null_mut();
    unsafe { SHParseDisplayName(&name, None, &mut pidl, 0, None) }.ok()?;
    let mut info = SHFILEINFOW::default();
    let found = unsafe {
        let found = SHGetFileInfoW(
            PCWSTR(pidl.cast()),
            FILE_ATTRIBUTE_NORMAL,
            Some(&mut info),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_PIDL | SHGFI_SYSICONINDEX,
        );
        CoTaskMemFree(Some(pidl.cast()));
        found
    };
    (found != 0).then(|| best_icon(info.iIcon)).flatten()
}

/// The icon registered for a file extension such as `.pdf`, or for `folder`.
fn type_icon(kind: &str) -> Option<RgbaIcon> {
    let attributes = if kind == "folder" {
        FILE_ATTRIBUTE_DIRECTORY
    } else {
        FILE_ATTRIBUTE_NORMAL
    };
    best_icon(icon_index(kind, attributes, SHGFI_USEFILEATTRIBUTES)?)
}

fn icon_index(
    path: &str,
    attributes: FILE_FLAGS_AND_ATTRIBUTES,
    flags: SHGFI_FLAGS,
) -> Option<i32> {
    let name = windows::core::HSTRING::from(path);
    let mut info = SHFILEINFOW::default();
    let found = unsafe {
        SHGetFileInfoW(
            &name,
            attributes,
            Some(&mut info),
            size_of::<SHFILEINFOW>() as u32,
            flags | SHGFI_SYSICONINDEX,
        )
    };
    (found != 0).then_some(info.iIcon)
}

/// The sharpest icon for a program, shortcut, `shell:` target, or `type:` name.
pub fn extract_icon(source_path: &str) -> Option<RgbaIcon> {
    if let Some(kind) = source_path.strip_prefix("type:") {
        return type_icon(kind);
    }
    let trimmed = source_path.trim().trim_matches('"');
    if trimmed.is_empty() {
        return None;
    }
    let expanded = expand_windows_env(trimmed);
    if is_shell_target(&expanded) {
        return shell_item_icon(&expanded);
    }
    if let Some(icon) = aliased_app_id(&expanded).and_then(packaged_icon) {
        return Some(icon);
    }
    let resolved = resolve_command_on_path(&expanded).unwrap_or(expanded);

    let _com = super::shortcuts::ComGuard::init();
    let index = icon_index(&resolved, FILE_ATTRIBUTE_NORMAL, SHGFI_FLAGS(0))?;
    // Shell aliases and resource-less executables get the stock program icon.
    let is_stock = resolved.to_ascii_lowercase().ends_with(".exe")
        && icon_index(
            "application.exe",
            FILE_ATTRIBUTE_NORMAL,
            SHGFI_USEFILEATTRIBUTES,
        ) == Some(index);
    if is_stock {
        return None;
    }
    best_icon(index)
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
    fn system_programs_have_large_icons_and_small_drawings_are_detected() {
        for program in ["%WINDIR%\\explorer.exe", "notepad.exe"] {
            let icon = extract_icon(program).expect("program icon");
            assert_eq!((icon.width, icon.height), (256, 256), "{program}");
        }
        let mut corner = RgbaIcon {
            width: 256,
            height: 256,
            data: vec![0; 256 * 256 * 4],
        };
        assert_eq!(visible_extent(&corner), 0);
        for y in 0..48 {
            for x in 0..40 {
                corner.data[(y * 256 + x) * 4 + 3] = 255;
            }
        }
        assert_eq!(visible_extent(&corner), 48);
    }
}
