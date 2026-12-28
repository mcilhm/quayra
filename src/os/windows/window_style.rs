use std::ffi::c_void;
use std::mem::size_of;
use std::path::Path;

use slint::winit_030::{winit, WinitWindowAccessor};
use windows::core::{s, w};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_DONOTROUND, DWMWCP_ROUND, DWM_WINDOW_CORNER_PREFERENCE,
};
use windows::Win32::Graphics::Gdi::{CreateRectRgn, DeleteObject, SetWindowRgn, HRGN};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GetWindowLongPtrW, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, GWL_EXSTYLE, GWL_STYLE, HWND_TOPMOST, STYLESTRUCT, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_SHOW, WM_NCCALCSIZE,
    WM_STYLECHANGING, WS_CAPTION, WS_EX_APPWINDOW, WS_EX_CLIENTEDGE, WS_EX_NOACTIVATE,
    WS_EX_STATICEDGE, WS_EX_TOOLWINDOW, WS_EX_WINDOWEDGE, WS_SYSMENU, WS_THICKFRAME,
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

/// For windows that never take the focus.
pub fn apply_dock_window_style(hwnd: HWND) {
    apply_frameless_style(hwnd, false);
}

/// For panels that take the focus while they are open.
pub fn apply_launcher_window_style(hwnd: HWND) {
    apply_frameless_style(hwnd, true);
}

fn apply_frameless_style(hwnd: HWND, takes_focus: bool) {
    unsafe {
        let _ = SetWindowSubclass(hwnd, Some(keep_frameless), 1, usize::from(takes_focus));
        for index in [GWL_STYLE, GWL_EXSTYLE] {
            SetWindowLongPtrW(hwnd, index, GetWindowLongPtrW(hwnd, index));
        }
        // Lets Windows measure the frame again.
        let same = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
        let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, same | SWP_FRAMECHANGED);
    }
    set_corners(hwnd, DWMWCP_DONOTROUND);
}

/// `winit` writes its own styles again whenever a window is hidden or shown, for example around a
/// full screen app. So they are corrected each time they are about to change.
///
/// `winit` also creates every window with a title bar and hides it by answering `WM_NCCALCSIZE`
/// itself. Windows then never learns that the title bar is gone, and at times paints its old light
/// blue one over the content. Asking Windows instead makes it forget the title bar.
unsafe extern "system" fn keep_frameless(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    takes_focus: usize,
) -> LRESULT {
    match message {
        WM_NCCALCSIZE => return unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
        WM_STYLECHANGING => {
            // SAFETY: Windows passes a `STYLESTRUCT` with this message and reads it back.
            let style = unsafe { &mut (*(lparam.0 as *mut STYLESTRUCT)).styleNew };
            if wparam.0 as i32 == GWL_STYLE.0 {
                *style &= !(WS_CAPTION.0 | WS_SYSMENU.0 | WS_THICKFRAME.0);
            } else {
                // Each of these edges would take space from the content.
                let edges = WS_EX_WINDOWEDGE.0 | WS_EX_CLIENTEDGE.0 | WS_EX_STATICEDGE.0;
                *style = (*style | WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0)
                    & !(WS_EX_APPWINDOW.0 | edges);
                if takes_focus != 0 {
                    *style &= !WS_EX_NOACTIVATE.0;
                }
            }
        }
        _ => {}
    }
    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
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

/// What Windows puts behind a panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Material {
    /// Opaque enough to read secondary text over a white or black window.
    Frosted,
    /// Lighter; only primary text and icons stay readable everywhere.
    Glass,
    Nothing,
}

impl Material {
    /// `0xAABBGGRR`
    fn tint(self, dark: bool) -> u32 {
        match (self, dark) {
            (Self::Frosted, true) => 0xe020_1d1c,
            (Self::Frosted, false) => 0xdef3_f5f6,
            (Self::Glass, true) => 0xa820_1d1c,
            (Self::Glass, false) => 0xa8f3_f5f6,
            (Self::Nothing, _) => 0,
        }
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
    apply_material(hwnd, dark, Material::Frosted)
}

/// Start covers the whole screen and is opaque, so blurring behind it would be wasted.
pub fn apply_full_screen_style(hwnd: HWND) {
    apply_launcher_window_style(hwnd);
    apply_material(hwnd, false, Material::Nothing);
}

#[repr(C)]
struct AccentPolicy {
    state: u32,
    flags: u32,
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
pub fn apply_material(hwnd: HWND, dark: bool, material: Material) -> bool {
    type SetAttribute = unsafe extern "system" fn(HWND, *mut CompositionAttribute) -> BOOL;
    const ACCENT_POLICY: u32 = 19;
    const DISABLED: u32 = 0;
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
        state: if material == Material::Nothing {
            DISABLED
        } else {
            ACRYLIC_BLUR
        },
        flags: 0,
        tint: material.tint(dark),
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

/// Moves a window without giving it the focus or changing its size.
pub fn move_window(hwnd: HWND, x: i32, y: i32) {
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            None,
            x,
            y,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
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

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::RECT;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, GetClientRect, GetWindowRect, WS_OVERLAPPEDWINDOW,
    };

    #[test]
    fn panels_keep_their_style_and_never_get_a_title_bar() {
        for takes_focus in [false, true] {
            unsafe {
                let (caption, listed) = (WS_OVERLAPPEDWINDOW, WS_EX_APPWINDOW);
                let window = CreateWindowExW(
                    listed,
                    w!("STATIC"),
                    None,
                    caption,
                    0,
                    0,
                    300,
                    200,
                    None,
                    None,
                    None,
                    None,
                )
                .unwrap();
                apply_frameless_style(window, takes_focus);
                // As `winit` does when the window is shown again.
                SetWindowLongPtrW(window, GWL_STYLE, caption.0 as isize);
                SetWindowLongPtrW(window, GWL_EXSTYLE, listed.0 as isize);

                let (mut content, mut whole) = (RECT::default(), RECT::default());
                let _ = GetClientRect(window, &mut content);
                let _ = GetWindowRect(window, &mut whole);
                let style = GetWindowLongPtrW(window, GWL_STYLE) as u32;
                let ex = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32;
                let _ = DestroyWindow(window);
                assert_eq!(style & (WS_CAPTION.0 | WS_SYSMENU.0), 0);
                assert_eq!(
                    ex & (WS_EX_APPWINDOW.0 | WS_EX_TOOLWINDOW.0),
                    WS_EX_TOOLWINDOW.0
                );
                assert_eq!(ex & WS_EX_NOACTIVATE.0 == 0, takes_focus);
                assert_eq!(content.right, whole.right - whole.left);
                assert_eq!(content.bottom, whole.bottom - whole.top);
            }
        }
    }
}
