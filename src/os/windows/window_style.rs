use std::ffi::c_void;
use std::mem::size_of;

use slint::winit_030::{winit, WinitWindowAccessor};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
    DWM_WINDOW_CORNER_PREFERENCE,
};
use windows::Win32::Graphics::Gdi::{CreateRectRgn, DeleteObject, SetWindowRgn, HRGN};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowLongPtrW, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    GWL_EXSTYLE, HWND_TOPMOST, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_SHOW,
    WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};

use crate::brand_icon::{brand_rgba_icon_dark, brand_rgba_icon_light};
use crate::os::windows::monitor::PhysicalRect;

fn disable_dwm_outer_frame(hwnd: HWND) {
    let pref: DWM_WINDOW_CORNER_PREFERENCE = DWMWCP_DONOTROUND;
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
    disable_dwm_outer_frame(hwnd);
}

pub fn apply_launcher_window_style(hwnd: HWND) {
    let ex = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) };
    let updated = (ex | (WS_EX_TOOLWINDOW.0 as isize))
        & !(WS_EX_APPWINDOW.0 as isize)
        & !(WS_EX_NOACTIVATE.0 as isize);
    unsafe {
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, updated);
    }
    disable_dwm_outer_frame(hwnd);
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

pub fn attach_brand_window_icon(window: &slint::Window, dark_mode: bool) {
    let rgba = if dark_mode {
        brand_rgba_icon_dark()
    } else {
        brand_rgba_icon_light()
    };
    if let Ok(icon) = winit::window::Icon::from_rgba(rgba.data, rgba.width, rgba.height) {
        window.with_winit_window(|w| {
            w.set_window_icon(Some(icon));
        });
    }
}
