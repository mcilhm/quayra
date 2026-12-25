//! A blurred plate behind the Dock and the top bar, whose windows stay in place while their
//! contents move.

use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWCP_DONOTROUND, DWMWCP_ROUND};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, SetWindowPos, ShowWindow,
    SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};

use super::monitor::PhysicalRect;
use super::window_style::{apply_dock_window_style, apply_material, set_corners, Material};

pub struct Backdrop {
    hwnd: HWND,
}

impl Backdrop {
    pub fn new() -> Option<Self> {
        let module = unsafe { GetModuleHandleW(None) }.ok()?;
        let class = w!("QuayraBackdrop");
        let hwnd = unsafe {
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(backdrop_wnd_proc),
                hInstance: module.into(),
                lpszClassName: class,
                ..Default::default()
            });
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class,
                None,
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                module,
                None,
            )
        }
        .ok()?;
        apply_dock_window_style(hwnd);
        Some(Self { hwnd })
    }

    /// Returns `false` where Windows cannot blur, so the strip has to be opaque.
    pub fn style(&self, dark: bool, material: Material, is_rounded: bool) -> bool {
        let corners = if is_rounded {
            DWMWCP_ROUND
        } else {
            DWMWCP_DONOTROUND
        };
        set_corners(self.hwnd, corners);
        apply_material(self.hwnd, dark, material)
    }

    /// Shows the plate directly behind `front`.
    pub fn place(&self, front: HWND, area: PhysicalRect) {
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                front,
                area.x,
                area.y,
                area.width,
                area.height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }

    pub fn hide(&self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }
}

impl Drop for Backdrop {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

unsafe extern "system" fn backdrop_wnd_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}
