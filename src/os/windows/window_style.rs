use std::ffi::c_void;
use std::mem::size_of;
use std::path::Path;

use slint::winit_030::{winit, WinitWindowAccessor};
use windows::core::{s, w};
use windows::Win32::Foundation::{BOOL, HWND};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_DONOTROUND, DWMWCP_ROUND, DWM_WINDOW_CORNER_PREFERENCE,
};
use windows::Win32::Graphics::Gdi::{CreateRectRgn, DeleteObject, SetWindowRgn, HRGN};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowLongPtrW, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    GWL_EXSTYLE, HWND_TOPMOST, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_SHOW,
    WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};

use crate::brand_icon::brand_icon;
use crate::os::windows::monitor::PhysicalRect;

pub(super) fn set_corners(hwnd: HWND, pref: DWM_WINDOW_CORNER_PREFERENCE) {
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &pref as *const _ as *const c_void,
            size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
        );
    }
}

pub fn apply_dock_window_style(hwnd: HWND) {
    let ex = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) };
    let updated = (ex | (WS_EX_TOOLWINDOW.0 as isize) | (WS_EX_NOACTIVATE.0 as isize))
        & !(WS_EX_APPWINDOW.0 as isize);
    unsafe {
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, updated);
    }
    set_corners(hwnd, DWMWCP_DONOTROUND);
}

pub fn apply_launcher_window_style(hwnd: HWND) {
    let ex = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) };
    let updated = (ex | (WS_EX_TOOLWINDOW.0 as isize))
        & !(WS_EX_APPWINDOW.0 as isize)
        & !(WS_EX_NOACTIVATE.0 as isize);
    unsafe {
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, updated);
    }
    set_corners(hwnd, DWMWCP_DONOTROUND);
}

/// For ordinary windows with a title bar drawn by Windows.
pub fn use_dark_title_bar(hwnd: HWND, dark: bool) {
    let dark = BOOL::from(dark);
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&dark as *const BOOL).cast(),
            size_of::<BOOL>() as u32,
        );
    }
}

/// A window that is one panel from edge to edge: Windows rounds it and draws its shadow.
pub fn apply_panel_window_style(hwnd: HWND, dark: bool, takes_focus: bool) -> bool {
    if takes_focus {
        apply_launcher_window_style(hwnd);
    } else {
        apply_dock_window_style(hwnd);
    }
    set_corners(hwnd, DWMWCP_ROUND);
    apply_acrylic(hwnd, dark)
}

#[repr(C)]
struct AccentPolicy {
    state: u32,
    flags: u32,
    /// `0xAABBGGRR`
    tint: u32,
    animation: u32,
}

#[repr(C)]
struct CompositionAttribute {
    attribute: u32,
    data: *mut c_void,
    size: usize,
}

/// Blurs what is behind the window. Returns `false` where Windows does not offer it, so the
/// panel has to paint an opaque background instead.
///
/// `SetWindowCompositionAttribute` is undocumented but stable since Windows 10 1803. The
/// documented backdrops turn plain when a window is not active, which these never are.
pub fn apply_acrylic(hwnd: HWND, dark: bool) -> bool {
    type SetAttribute = unsafe extern "system" fn(HWND, *mut CompositionAttribute) -> BOOL;
    const ACCENT_POLICY: u32 = 19;
    const ACRYLIC_BLUR: u32 = 4;
    let Some(function) = (unsafe {
        GetModuleHandleW(w!("user32.dll"))
            .ok()
            .and_then(|user32| GetProcAddress(user32, s!("SetWindowCompositionAttribute")))
    }) else {
        return false;
    };
    // SAFETY: the signature has been the same in every Windows version that has the function.
    let set_attribute: SetAttribute = unsafe { std::mem::transmute(function) };
    let mut policy = AccentPolicy {
        state: ACRYLIC_BLUR,
        flags: 0,
        // Opaque enough to read secondary text over a white or black window.
        tint: if dark { 0xe020_1d1c } else { 0xdef3_f5f6 },
        animation: 0,
    };
    let mut attribute = CompositionAttribute {
        attribute: ACCENT_POLICY,
        data: (&mut policy as *mut AccentPolicy).cast(),
        size: size_of::<AccentPolicy>(),
    };
    unsafe { set_attribute(hwnd, &mut attribute) }.as_bool()
}

pub fn set_window_bounds_topmost(hwnd: HWND, bounds: PhysicalRect, no_activate: bool) {
    let mut flags = SWP_FRAMECHANGED;
    if no_activate {
        flags |= SWP_NOACTIVATE;
    }
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            bounds.x,
            bounds.y,
            bounds.width,
            bounds.height,
            flags,
        );
    }
}

/// Limits where the window receives the mouse; `None` restores the whole window.
pub fn set_window_hit_region(hwnd: HWND, region: Option<PhysicalRect>) {
    unsafe {
        let region = region.map_or(HRGN::default(), |r| {
            CreateRectRgn(r.x, r.y, r.x + r.width, r.y + r.height)
        });
        // The system owns the region after a successful call.
        if SetWindowRgn(hwnd, region, true) == 0 && !region.is_invalid() {
            let _ = DeleteObject(region);
        }
    }
}

pub fn focus_launcher_window(hwnd: HWND, bounds: PhysicalRect) {
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            bounds.x,
            bounds.y,
            bounds.width,
            bounds.height,
            SWP_SHOWWINDOW | SWP_FRAMECHANGED,
        );
        let _ = SetForegroundWindow(hwnd);
    }
}

/// Windows 11 ships newer versions of the icon and text fonts.
pub fn has_fluent_fonts() -> bool {
    let fonts = std::env::var_os("WINDIR").map(|windir| Path::new(&windir).join("Fonts"));
    fonts.is_some_and(|fonts| {
        fonts.join("SegoeIcons.ttf").exists() && fonts.join("SegUIVar.ttf").exists()
    })
}

pub fn attach_brand_window_icon(window: &slint::Window, dark_mode: bool) {
    let rgba = brand_icon(dark_mode, 64);
    if let Ok(icon) = winit::window::Icon::from_rgba(rgba.data, rgba.width, rgba.height) {
        window.with_winit_window(|w| {
            w.set_window_icon(Some(icon));
        });
    }
}
