use std::cell::RefCell;
use std::mem::size_of;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    SHAppBarMessage, ABM_NEW, ABM_REMOVE, ABN_FULLSCREENAPP, APPBARDATA,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassExW, WM_APP, WNDCLASSEXW,
    WS_EX_TOOLWINDOW, WS_POPUP,
};

pub const SHELL_RECEIVER_CLASS_NAME: &str = "QuayraShellEventReceiver";
pub const WM_QUAYRA_APPBAR: u32 = WM_APP + 1;
pub const WM_QUAYRA_ACTIVATE_IPC: u32 = WM_APP + 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShellEvent {
    FullscreenChanged(bool),
    ActivateLauncherIpc,
}

type ShellCallbackSlot = Option<Box<dyn Fn(ShellEvent)>>;

thread_local! {
    static SHELL_EVENT_CALLBACK: RefCell<ShellCallbackSlot> = const { RefCell::new(None) };
}

unsafe extern "system" fn shell_receiver_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_QUAYRA_APPBAR && (wparam.0 as u32) == ABN_FULLSCREENAPP {
        let is_fullscreen = lparam.0 != 0;
        SHELL_EVENT_CALLBACK.with(|slot| {
            if let Some(cb) = slot.borrow().as_ref() {
                cb(ShellEvent::FullscreenChanged(is_fullscreen));
            }
        });
        return LRESULT(0);
    }

    if msg == WM_QUAYRA_ACTIVATE_IPC {
        SHELL_EVENT_CALLBACK.with(|slot| {
            if let Some(cb) = slot.borrow().as_ref() {
                cb(ShellEvent::ActivateLauncherIpc);
            }
        });
        return LRESULT(0);
    }

    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

pub struct ShellEventReceiver {
    hwnd: HWND,
    appbar_registered: bool,
}

impl ShellEventReceiver {
    pub fn start<F>(callback: F) -> Result<Self, String>
    where
        F: Fn(ShellEvent) + 'static,
    {
        SHELL_EVENT_CALLBACK.with(|slot| {
            *slot.borrow_mut() = Some(Box::new(callback));
        });

        let class_w: Vec<u16> = SHELL_RECEIVER_CLASS_NAME
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let hmodule = unsafe { GetModuleHandleW(PCWSTR::null()) }
            .map_err(|e| format!("GetModuleHandleW gagal: {e}"))?;
        let hinstance = HINSTANCE(hmodule.0);

        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(shell_receiver_wnd_proc),
            hInstance: hinstance,
            lpszClassName: PCWSTR(class_w.as_ptr()),
            ..Default::default()
        };
        // Ignore error if already registered in this process
        unsafe {
            let _ = RegisterClassExW(&wc);
        }

        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                PCWSTR(class_w.as_ptr()),
                PCWSTR(class_w.as_ptr()),
                WS_POPUP,
                0,
                0,
                0,
                0,
                HWND::default(),
                None,
                hinstance,
                None,
            )
        }
        .map_err(|e| format!("CreateWindowExW helper gagal: {e}"))?;

        let mut abd = APPBARDATA {
            cbSize: size_of::<APPBARDATA>() as u32,
            hWnd: hwnd,
            uCallbackMessage: WM_QUAYRA_APPBAR,
            ..Default::default()
        };
        let registered = unsafe { SHAppBarMessage(ABM_NEW, &mut abd) } != 0;

        Ok(Self {
            hwnd,
            appbar_registered: registered,
        })
    }
}

impl Drop for ShellEventReceiver {
    fn drop(&mut self) {
        if self.appbar_registered && !self.hwnd.is_invalid() {
            let mut abd = APPBARDATA {
                cbSize: size_of::<APPBARDATA>() as u32,
                hWnd: self.hwnd,
                uCallbackMessage: WM_QUAYRA_APPBAR,
                ..Default::default()
            };
            unsafe {
                let _ = SHAppBarMessage(ABM_REMOVE, &mut abd);
            }
        }
        if !self.hwnd.is_invalid() {
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
        }
        SHELL_EVENT_CALLBACK.with(|slot| {
            *slot.borrow_mut() = None;
        });
    }
}
