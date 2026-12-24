//! Tiny invisible windows in the corners of the screen that notice the pointer.

use std::cell::Cell;

use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{WM_MOUSEHOVER, WM_MOUSELEAVE};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    TrackMouseEvent, TME_HOVER, TME_LEAVE, TRACKMOUSEEVENT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowLongPtrW, RegisterClassW,
    SetLayeredWindowAttributes, SetWindowLongPtrW, ShowWindow, GWLP_USERDATA, LWA_ALPHA,
    SW_SHOWNOACTIVATE, WM_MOUSEMOVE, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};

use super::monitor::PhysicalRect;
use super::shell_events::{emit, ShellEvent};

const SIZE: i32 = 3;
/// Long enough to ignore a pointer that only passes through on its way to a close button.
const HOVER_MILLISECONDS: u32 = 180;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Corner {
    pub const ALL: [Self; 4] = [
        Self::TopLeft,
        Self::TopRight,
        Self::BottomLeft,
        Self::BottomRight,
    ];
}

thread_local! {
    static WAITING: Cell<bool> = const { Cell::new(false) };
}

/// Watches one corner until dropped.
pub struct CornerWatch(HWND);

impl CornerWatch {
    pub fn start(corner: Corner, screen: PhysicalRect) -> Option<Self> {
        let module = unsafe { GetModuleHandleW(None) }.ok()?;
        let class = w!("QuayraCorner");
        let (left, top) = (screen.x, screen.y);
        let (right, bottom) = (left + screen.width - SIZE, top + screen.height - SIZE);
        let (x, y) = match corner {
            Corner::TopLeft => (left, top),
            Corner::TopRight => (right, top),
            Corner::BottomLeft => (left, bottom),
            Corner::BottomRight => (right, bottom),
        };
        let hwnd = unsafe {
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(corner_wnd_proc),
                hInstance: module.into(),
                lpszClassName: class,
                ..Default::default()
            });
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED,
                class,
                None,
                WS_POPUP,
                x,
                y,
                SIZE,
                SIZE,
                None,
                None,
                module,
                None,
            )
        }
        .ok()?;
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, corner as isize);
            // Completely transparent windows do not receive the mouse.
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 1, LWA_ALPHA);
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        Some(Self(hwnd))
    }
}

impl Drop for CornerWatch {
    fn drop(&mut self) {
        // A window that goes away under the pointer never hears that the pointer left.
        WAITING.set(false);
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

unsafe extern "system" fn corner_wnd_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        // The corner fires once and then waits until the pointer has left.
        WM_MOUSEMOVE if !WAITING.replace(true) => unsafe {
            let _ = TrackMouseEvent(&mut TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_HOVER | TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: HOVER_MILLISECONDS,
            });
        },
        WM_MOUSEHOVER => {
            let index = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as usize;
            if let Some(corner) = Corner::ALL.get(index) {
                emit(ShellEvent::CornerReached(*corner));
            }
        }
        WM_MOUSELEAVE => WAITING.set(false),
        _ => {}
    }
    unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
}
