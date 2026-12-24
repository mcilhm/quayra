//! A blurred plate behind the Dock and the top bar, whose windows stay in place while their
//! contents move.

use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Dwm::DWMWCP_DONOTROUND;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, SetWindowPos, ShowWindow,
    SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};

use super::monitor::PhysicalRect;
use super::window_style::{apply_panel_window_style, set_corners};

pub struct Backdrop {
    hwnd: HWND,
    is_rounded: bool,
}

impl Backdrop {
    /// `None` where Windows cannot blur, so the strip has to be opaque.
    pub fn new(dark: bool, is_rounded: bool) -> Option<Self> {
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
        let backdrop = Self { hwnd, is_rounded };
        backdrop.set_dark(dark).then_some(backdrop)
    }

    pub fn set_dark(&self, dark: bool) -> bool {
        let is_blurred = apply_panel_window_style(self.hwnd, dark, false);
        if !self.is_rounded {
            set_corners(self.hwnd, DWMWCP_DONOTROUND);
        }
        is_blurred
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
