//! A blurred plate behind the glass strip of the Dock, whose window is larger than the strip.

use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, SetWindowPos, ShowWindow,
    SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};

use super::monitor::PhysicalRect;
use super::window_style::apply_panel_window_style;

pub struct Backdrop(HWND);

impl Backdrop {
    /// `None` where Windows cannot blur, so the strip has to be opaque.
    pub fn new(dark: bool) -> Option<Self> {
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
        let backdrop = Self(hwnd);
        backdrop.set_dark(dark).then_some(backdrop)
    }

    pub fn set_dark(&self, dark: bool) -> bool {
        apply_panel_window_style(self.0, dark, false)
    }

    /// Shows the plate directly behind `front`.
    pub fn place(&self, front: HWND, area: PhysicalRect) {
        unsafe {
            let _ = SetWindowPos(
                self.0,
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
            let _ = ShowWindow(self.0, SW_HIDE);
        }
    }
}

impl Drop for Backdrop {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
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
