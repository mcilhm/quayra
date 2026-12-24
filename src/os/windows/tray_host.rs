//! Receives tray icons the way the taskbar does, so they can be shown without it.
//!
//! `Shell_NotifyIcon` sends every icon to the topmost window of class `Shell_TrayWnd`. A
//! hidden window with that name in front of Explorer's own sees them all and passes each
//! message on, so Explorer stays up to date and takes over again when Quayra ends.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::mem::{size_of, zeroed};

use windows::core::{w, GUID, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{DeleteObject, GetObjectW, BITMAP};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    SHLockShared, SHUnlockShared, ABM_GETTASKBARPOS, ABM_QUERYPOS, ABM_SETPOS, APPBARDATA,
    NIF_GUID, NIF_ICON, NIF_MESSAGE, NIF_STATE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NIM_SETVERSION, NIN_SELECT, NIS_HIDDEN, NOTIFY_ICON_DATA_FLAGS, NOTIFY_ICON_MESSAGE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, ChangeWindowMessageFilterEx, CreateWindowExW, DefWindowProcW,
    DestroyWindow, GetCursorPos, GetIconInfo, GetWindowThreadProcessId, IsWindow, RegisterClassW,
    RegisterWindowMessageW, SendMessageTimeoutW, SendNotifyMessageW, SetWindowPos, HICON,
    HWND_BOTTOM, HWND_BROADCAST, HWND_TOPMOST, ICONINFO, MSGFLT_ALLOW, SMTO_ABORTIFHUNG,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, WM_ACTIVATEAPP, WM_COMMAND,
    WM_CONTEXTMENU, WM_COPYDATA, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_RBUTTONDOWN,
    WM_RBUTTONUP, WM_USER, WNDCLASSW, WS_CHILD, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_POPUP,
};

use super::icons::render_hicon_to_rgba;
use super::monitor::PhysicalRect;
use super::shell_events::{emit, ShellEvent};
use super::taskbar_host::{appbar_message, main_taskbar};
use super::window_tasks::program_name;
use crate::os::traits::RgbaIcon;

/// `NOTIFYICONDATAW` as shell32 sends it: handles are always 32 bits wide.
#[repr(C)]
#[derive(Clone, Copy)]
struct IconData {
    size: u32,
    hwnd: u32,
    id: u32,
    flags: u32,
    callback: u32,
    icon: u32,
    tip: [u16; 128],
    state: u32,
    state_mask: u32,
    info: [u16; 256],
    version: u32,
    info_title: [u16; 64],
    info_flags: u32,
    guid: GUID,
    balloon_icon: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct TrayMessage {
    signature: u32,
    action: u32,
    icon: IconData,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct AppBarData32 {
    size: u32,
    hwnd: u32,
    callback: u32,
    edge: u32,
    rect: RECT,
    lparam: i64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct AppBarMessage {
    data: AppBarData32,
    message: u32,
    _padding: u32,
    shared_memory: i64,
    source_process: u32,
    _padding_end: u32,
}

struct Icon {
    hwnd: HWND,
    id: u32,
    guid: GUID,
    callback: u32,
    version: u32,
    tip: String,
    hidden: bool,
    image: Option<RgbaIcon>,
}

impl Icon {
    fn is_shown(&self) -> bool {
        !self.hidden && self.image.is_some() && !SHOWN_AS_STATUS.contains(&self.guid)
    }
}

/// Explorer's own volume, network, and power icons. The bar has its own.
const SHOWN_AS_STATUS: [GUID; 3] = [
    GUID::from_u128(0x7820ae73_23e3_4229_82c1_e41cb67d5b9c),
    GUID::from_u128(0x7820ae74_23e3_4229_82c1_e41cb67d5b9c),
    GUID::from_u128(0x7820ae75_23e3_4229_82c1_e41cb67d5b9c),
];

#[derive(Clone, Debug)]
pub struct TrayIconView {
    pub tip: String,
    pub image: RgbaIcon,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayClick {
    Left,
    Double,
    Right,
}

thread_local! {
    static HOST: Cell<HWND> = const { Cell::new(HWND(std::ptr::null_mut())) };
    static ICONS: RefCell<Vec<Icon>> = const { RefCell::new(Vec::new()) };
}

pub struct TrayHost(HWND);

impl TrayHost {
    /// Call `request_icons` once the reserved screen space has settled.
    pub fn start(area: PhysicalRect) -> Option<Self> {
        let module = unsafe { GetModuleHandleW(None) }.ok()?;
        let create = |class: PCWSTR, style, extended, parent: HWND| unsafe {
            // Fails harmlessly when the class exists from an earlier start.
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(tray_wnd_proc),
                hInstance: module.into(),
                lpszClassName: class,
                ..Default::default()
            });
            CreateWindowExW(
                extended,
                class,
                None,
                style,
                area.x,
                area.y,
                area.width,
                area.height,
                parent,
                None,
                module,
                None,
            )
            .ok()
        };
        let hwnd = create(
            w!("Shell_TrayWnd"),
            WS_POPUP,
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            HWND::default(),
        )?;
        // Applications look for this child to place popups next to the tray.
        create(w!("TrayNotifyWnd"), WS_CHILD, Default::default(), hwnd);
        unsafe {
            let _ = ChangeWindowMessageFilterEx(hwnd, WM_COPYDATA, MSGFLT_ALLOW, None);
        }
        HOST.set(hwnd);
        let host = Self(hwnd);
        host.raise();
        Some(host)
    }

    /// Applications add their icons again when they hear that a taskbar was created.
    pub fn request_icons(&self) {
        unsafe {
            let message = RegisterWindowMessageW(w!("TaskbarCreated"));
            let _ = SendNotifyMessageW(HWND_BROADCAST, message, WPARAM(0), LPARAM(0));
        }
    }

    /// Explorer moves its own taskbar forward now and then; the front one gets the icons.
    pub fn raise(&self) {
        if let Some(real) = main_taskbar() {
            order(real, HWND_BOTTOM);
        }
        order(self.0, HWND_TOPMOST);
    }

    /// Where applications believe the tray is, so their popups open near Quayra's bar.
    pub fn place(&self, area: PhysicalRect) {
        unsafe {
            let _ = SetWindowPos(
                self.0,
                None,
                area.x,
                area.y,
                area.width,
                area.height,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
        }
    }
}

impl Drop for TrayHost {
    fn drop(&mut self) {
        HOST.set(HWND::default());
        ICONS.take();
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

fn order(hwnd: HWND, after: HWND) {
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            after,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

/// Runs `action` while Explorer's taskbar is in front. App bar requests share memory with the
/// front taskbar's process, so only the real one can answer them.
pub fn with_real_taskbar<T>(action: impl FnOnce() -> T) -> T {
    let host = HOST.get();
    if host.is_invalid() {
        return action();
    }
    order(host, HWND_BOTTOM);
    let result = action();
    order(host, HWND_TOPMOST);
    result
}

/// Visible icons in the order they arrived, without those whose application is gone.
pub fn icons() -> Vec<TrayIconView> {
    ICONS.with_borrow_mut(|icons| {
        icons.retain(|icon| unsafe { IsWindow(icon.hwnd) }.as_bool());
        icons
            .iter()
            .filter(|icon| icon.is_shown())
            .filter_map(|icon| {
                let tip = if icon.tip.trim().is_empty() {
                    program_name(icon.hwnd).unwrap_or_default()
                } else {
                    icon.tip.clone()
                };
                Some(TrayIconView {
                    tip,
                    image: icon.image.clone()?,
                })
            })
            .collect()
    })
}

/// Sends the messages a click on the icon would cause. `index` refers to `icons()`.
pub fn click(index: usize, click: TrayClick) {
    ICONS.with_borrow(|icons| {
        let icon = icons.iter().filter(|icon| icon.is_shown()).nth(index);
        let Some(icon) = icon else { return };
        let mut cursor = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut cursor);
            let mut process_id = 0;
            GetWindowThreadProcessId(icon.hwnd, Some(&mut process_id));
            // The application may now bring its window or menu to the front.
            let _ = AllowSetForegroundWindow(process_id);
        }
        let messages: &[u32] = match click {
            TrayClick::Left => &[WM_LBUTTONDOWN, WM_LBUTTONUP, NIN_SELECT],
            TrayClick::Double => &[WM_LBUTTONDBLCLK, WM_LBUTTONUP],
            TrayClick::Right => &[WM_RBUTTONDOWN, WM_RBUTTONUP, WM_CONTEXTMENU],
        };
        for message in messages {
            if icon.version < 3 && matches!(*message, NIN_SELECT | WM_CONTEXTMENU) {
                continue;
            }
            let (wparam, lparam) = callback_arguments(icon.version, icon.id, *message, cursor);
            unsafe {
                let _ = SendNotifyMessageW(icon.hwnd, icon.callback, wparam, lparam);
            }
        }
    });
}

/// Version 4 icons receive the position and pack their id next to the message.
fn callback_arguments(version: u32, id: u32, message: u32, cursor: POINT) -> (WPARAM, LPARAM) {
    if version >= 4 {
        let position = (cursor.x as u16 as u32) | ((cursor.y as u16 as u32) << 16);
        let packed = (message & 0xffff) | (id << 16);
        (WPARAM(position as usize), LPARAM(packed as i32 as isize))
    } else {
        (WPARAM(id as usize), LPARAM(message as isize))
    }
}

unsafe extern "system" fn tray_wnd_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_COPYDATA && lparam.0 != 0 {
        // SAFETY: Windows keeps the structure and its data valid during WM_COPYDATA.
        let copied = unsafe { &*(lparam.0 as *const COPYDATASTRUCT) };
        match copied.dwData {
            0 => {
                if let Some(request) = unsafe { read_copied::<AppBarMessage>(copied) } {
                    if matches!(
                        request.message,
                        ABM_QUERYPOS | ABM_SETPOS | ABM_GETTASKBARPOS
                    ) {
                        return LRESULT(answer_app_bar(&request) as isize);
                    }
                }
            }
            1 => {
                if let Some(request) = unsafe { read_copied::<TrayMessage>(copied) } {
                    if update_icons(NOTIFY_ICON_MESSAGE(request.action), &request.icon) {
                        emit(ShellEvent::TrayChanged);
                    }
                }
            }
            _ => {}
        }
    }
    let is_for_taskbar =
        matches!(message, WM_COPYDATA | WM_ACTIVATEAPP | WM_COMMAND) || message >= WM_USER;
    match main_taskbar().filter(|_| is_for_taskbar) {
        Some(real) => {
            let mut result = 0;
            unsafe {
                SendMessageTimeoutW(
                    real,
                    message,
                    wparam,
                    lparam,
                    SMTO_ABORTIFHUNG,
                    2_000,
                    Some(&mut result),
                );
            }
            LRESULT(result as isize)
        }
        None => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

/// Copies what was sent into `T`; missing fields at the end stay zero.
///
/// # Safety
/// `T` must be valid for every bit pattern, and `copied` must come from `WM_COPYDATA`.
unsafe fn read_copied<T: Copy>(copied: &COPYDATASTRUCT) -> Option<T> {
    if copied.lpData.is_null() {
        return None;
    }
    let mut value: T = unsafe { zeroed() };
    let length = (copied.cbData as usize).min(size_of::<T>());
    unsafe {
        std::ptr::copy_nonoverlapping(
            copied.lpData.cast::<u8>(),
            (&mut value as *mut T).cast::<u8>(),
            length,
        );
    }
    Some(value)
}

fn handle(value: u32) -> *mut c_void {
    value as i32 as isize as *mut c_void
}

/// The caller's result lives in memory shared with this process, so ask Explorer on its
/// behalf and copy the answer.
fn answer_app_bar(request: &AppBarMessage) -> usize {
    let memory = windows::Win32::Foundation::HANDLE(request.shared_memory as *mut c_void);
    let shared = unsafe { SHLockShared(memory, request.source_process) }.cast::<AppBarData32>();
    if shared.is_null() {
        return 0;
    }
    let mut data = APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        hWnd: HWND(handle(request.data.hwnd)),
        uCallbackMessage: request.data.callback,
        uEdge: request.data.edge,
        rc: request.data.rect,
        lParam: LPARAM(request.data.lparam as isize),
    };
    let result = appbar_message(request.message, &mut data);
    unsafe {
        (*shared).edge = data.uEdge;
        (*shared).rect = data.rc;
        let _ = SHUnlockShared(shared.cast());
    }
    result
}

/// Returns whether anything visible changed.
fn update_icons(action: NOTIFY_ICON_MESSAGE, data: &IconData) -> bool {
    let flags = NOTIFY_ICON_DATA_FLAGS(data.flags);
    let has = |flag: NOTIFY_ICON_DATA_FLAGS| flags.0 & flag.0 != 0;
    let hwnd = HWND(handle(data.hwnd));
    let guid = if has(NIF_GUID) {
        data.guid
    } else {
        GUID::zeroed()
    };
    ICONS.with_borrow_mut(|icons| {
        let position = icons.iter().position(|icon| {
            (icon.hwnd == hwnd && icon.id == data.id)
                || (guid != GUID::zeroed() && icon.guid == guid)
        });
        match (action, position) {
            (NIM_DELETE, Some(index)) => {
                icons.remove(index);
                return true;
            }
            (NIM_SETVERSION, Some(index)) => {
                icons[index].version = data.version;
                return false;
            }
            (NIM_ADD | NIM_MODIFY, _) => {}
            _ => return false,
        }
        let index = match position {
            Some(index) => index,
            // An application that ignored the request to add its icon again shows up with its
            // next complete update.
            None if action == NIM_ADD || (has(NIF_MESSAGE) && has(NIF_ICON)) => {
                icons.push(Icon {
                    hwnd,
                    id: data.id,
                    guid,
                    callback: 0,
                    version: 0,
                    tip: String::new(),
                    hidden: false,
                    image: None,
                });
                icons.len() - 1
            }
            None => return false,
        };
        let icon = &mut icons[index];
        icon.hwnd = hwnd;
        icon.id = data.id;
        if has(NIF_MESSAGE) {
            icon.callback = data.callback;
        }
        if has(NIF_TIP) {
            let end = data.tip.iter().position(|unit| *unit == 0).unwrap_or(128);
            icon.tip = String::from_utf16_lossy(&data.tip[..end]);
        }
        if has(NIF_ICON) {
            icon.image = copy_icon(HICON(handle(data.icon)));
        }
        if has(NIF_STATE) && data.state_mask & NIS_HIDDEN.0 != 0 {
            icon.hidden = data.state & NIS_HIDDEN.0 != 0;
        }
        true
    })
}

fn copy_icon(icon: HICON) -> Option<RgbaIcon> {
    if icon.is_invalid() {
        return None;
    }
    let mut info = ICONINFO::default();
    unsafe { GetIconInfo(icon, &mut info) }.ok()?;
    let mut bitmap = BITMAP::default();
    unsafe {
        let source = if info.hbmColor.is_invalid() {
            info.hbmMask
        } else {
            info.hbmColor
        };
        GetObjectW(
            source,
            size_of::<BITMAP>() as i32,
            Some((&mut bitmap as *mut BITMAP).cast()),
        );
        let _ = DeleteObject(info.hbmColor);
        let _ = DeleteObject(info.hbmMask);
    }
    render_hicon_to_rgba(icon, bitmap.bmWidth.clamp(16, 64) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(hwnd: u32, id: u32, flags: NOTIFY_ICON_DATA_FLAGS) -> IconData {
        let mut data: IconData = unsafe { zeroed() };
        (data.hwnd, data.id, data.flags, data.callback) = (hwnd, id, flags.0, 0x8001);
        for (unit, target) in "Test".encode_utf16().zip(&mut data.tip) {
            *target = unit;
        }
        data
    }

    #[test]
    fn wire_structures_have_the_layout_shell32_uses() {
        assert_eq!(size_of::<IconData>(), 956);
        assert_eq!(size_of::<TrayMessage>(), 964);
        assert_eq!(size_of::<AppBarData32>(), 40);
        assert_eq!(size_of::<AppBarMessage>(), 64);
    }

    #[test]
    fn icons_are_added_updated_and_removed_by_window_and_id() {
        assert!(!update_icons(NIM_MODIFY, &data(10, 1, NIF_TIP)));
        assert!(update_icons(NIM_ADD, &data(10, 1, NIF_MESSAGE | NIF_TIP)));
        assert!(update_icons(NIM_ADD, &data(10, 2, NIF_MESSAGE)));
        let mut version = data(10, 1, NOTIFY_ICON_DATA_FLAGS(0));
        version.version = 4;
        assert!(!update_icons(NIM_SETVERSION, &version));
        ICONS.with_borrow(|icons| {
            assert_eq!(icons.len(), 2);
            assert_eq!((icons[0].tip.as_str(), icons[0].version), ("Test", 4));
        });
        assert!(update_icons(
            NIM_DELETE,
            &data(10, 1, NOTIFY_ICON_DATA_FLAGS(0))
        ));
        assert!(!update_icons(
            NIM_DELETE,
            &data(10, 1, NOTIFY_ICON_DATA_FLAGS(0))
        ));
    }

    #[test]
    fn callbacks_follow_the_version_the_icon_asked_for() {
        let cursor = POINT { x: -5, y: 700 };
        let (wparam, lparam) = callback_arguments(0, 7, WM_LBUTTONUP, cursor);
        assert_eq!((wparam.0, lparam.0), (7, WM_LBUTTONUP as isize));
        let (wparam, lparam) = callback_arguments(4, 7, WM_LBUTTONUP, cursor);
        assert_eq!(wparam.0 as u32, 0xfffb | (700 << 16));
        assert_eq!(lparam.0 as u32, WM_LBUTTONUP | (7 << 16));
    }
}
