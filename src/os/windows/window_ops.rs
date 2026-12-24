//! Actions on other applications' windows and on the keyboard.

use std::mem::size_of;

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP,
    VIRTUAL_KEY, VK_CONTROL, VK_D, VK_LWIN, VK_S, VK_SHIFT, VK_SPACE, VK_TAB, VK_V,
};
use windows::Win32::UI::Shell::SHEmptyRecycleBinW;
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsZoomed,
    SetForegroundWindow, SetWindowPos, ShowWindow, ShowWindowAsync, SWP_NOACTIVATE, SWP_NOZORDER,
    SW_MAXIMIZE, SW_RESTORE,
};

use super::monitor::{work_area_of, PhysicalRect};
use super::window_tasks::visible_bounds;
use crate::os::traits::WindowPlacement;

/// Presses the keys together, in order, and releases them in reverse.
pub(super) fn press_keys(keys: &[VIRTUAL_KEY]) {
    let input = |key: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: key,
                dwFlags: flags,
                ..Default::default()
            },
        },
    };
    let inputs: Vec<INPUT> = keys
        .iter()
        .map(|key| input(*key, KEYBD_EVENT_FLAGS(0)))
        .chain(keys.iter().rev().map(|key| input(*key, KEYEVENTF_KEYUP)))
        .collect();
    unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
}

/// The application window that was active before Quayra took the focus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActiveWindow(HWND);

impl ActiveWindow {
    /// `None` when Quayra itself or nothing is active.
    pub fn current() -> Option<Self> {
        let hwnd = unsafe { GetForegroundWindow() };
        let mut process_id = 0;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut process_id)) };
        (process_id != 0 && process_id != std::process::id()).then_some(Self(hwnd))
    }

    pub fn focus(self) {
        unsafe {
            let _ = SetForegroundWindow(self.0);
        }
    }

    /// Sends Ctrl+V if this window has the focus, so text never lands somewhere else.
    pub fn paste(self) -> Result<(), String> {
        if unsafe { GetForegroundWindow() } != self.0 {
            return Err(
                "The target window is not active. The text is on the clipboard.".to_string(),
            );
        }
        press_keys(&[VK_CONTROL, VK_V]);
        Ok(())
    }

    pub fn arrange(self, placement: WindowPlacement) -> Result<(), String> {
        let failed = |_| {
            "Windows did not allow moving this window. It may be running as administrator."
                .to_string()
        };
        match placement {
            WindowPlacement::Maximize => unsafe { ShowWindowAsync(self.0, SW_MAXIMIZE) }
                .ok()
                .map_err(failed),
            WindowPlacement::Restore => unsafe { ShowWindowAsync(self.0, SW_RESTORE) }
                .ok()
                .map_err(failed),
            _ => {
                if unsafe { IsZoomed(self.0) }.as_bool() || unsafe { IsIconic(self.0) }.as_bool() {
                    unsafe {
                        let _ = ShowWindow(self.0, SW_RESTORE);
                    }
                }
                let mut outer = RECT::default();
                unsafe { GetWindowRect(self.0, &mut outer) }.map_err(failed)?;
                let visible = visible_bounds(self.0)
                    .ok_or_else(|| "Could not read the window position.".to_string())?;
                let target = placed(placement, work_area_of(self.0), visible);
                // Windows positions the outer frame, which includes invisible resize borders.
                unsafe {
                    SetWindowPos(
                        self.0,
                        None,
                        target.x - (visible.x - outer.left),
                        target.y - (visible.y - outer.top),
                        target.width + (outer.right - outer.left - visible.width),
                        target.height + (outer.bottom - outer.top - visible.height),
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    )
                }
                .map_err(failed)
            }
        }
    }
}

fn placed(placement: WindowPlacement, area: PhysicalRect, current: PhysicalRect) -> PhysicalRect {
    let (half_width, half_height) = (area.width / 2, area.height / 2);
    match placement {
        WindowPlacement::LeftHalf => PhysicalRect {
            width: half_width,
            ..area
        },
        WindowPlacement::RightHalf => PhysicalRect {
            x: area.x + half_width,
            width: area.width - half_width,
            ..area
        },
        WindowPlacement::TopHalf => PhysicalRect {
            height: half_height,
            ..area
        },
        WindowPlacement::BottomHalf => PhysicalRect {
            y: area.y + half_height,
            height: area.height - half_height,
            ..area
        },
        WindowPlacement::Center => {
            let width = current.width.min(area.width);
            let height = current.height.min(area.height);
            PhysicalRect {
                x: area.x + (area.width - width) / 2,
                y: area.y + (area.height - height) / 2,
                width,
                height,
            }
        }
        WindowPlacement::Maximize | WindowPlacement::Restore => current,
    }
}

/// Shows the standard Windows confirmation first. Blocks until it is answered.
pub fn empty_recycle_bin() {
    let _com = super::shortcuts::ComGuard::init();
    unsafe {
        let _ = SHEmptyRecycleBinW(None, None, 0);
    }
}

pub fn open_start_menu() {
    press_keys(&[VK_LWIN]);
}

pub fn open_task_view() {
    press_keys(&[VK_LWIN, VK_TAB]);
}

pub fn show_desktop() {
    press_keys(&[VK_LWIN, VK_D]);
}

pub fn switch_language() {
    press_keys(&[VK_LWIN, VK_SPACE]);
}

/// The Windows snipping overlay.
pub fn take_screenshot() {
    press_keys(&[VK_LWIN, VK_SHIFT, VK_S]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halves_cover_the_work_area_without_gap_and_center_keeps_the_size() {
        let area = PhysicalRect {
            x: 100,
            y: 40,
            width: 1921,
            height: 1001,
        };
        let current = PhysicalRect {
            x: 0,
            y: 0,
            width: 800,
            height: 5000,
        };
        let left = placed(WindowPlacement::LeftHalf, area, current);
        let right = placed(WindowPlacement::RightHalf, area, current);
        assert_eq!(left.x + left.width, right.x);
        assert_eq!(right.x + right.width, area.x + area.width);
        let top = placed(WindowPlacement::TopHalf, area, current);
        let bottom = placed(WindowPlacement::BottomHalf, area, current);
        assert_eq!(top.y + top.height, bottom.y);
        assert_eq!(bottom.y + bottom.height, area.y + area.height);
        let center = placed(WindowPlacement::Center, area, current);
        assert_eq!((center.width, center.height), (800, 1001));
        assert_eq!(center.x, 100 + (1921 - 800) / 2);
    }
}
