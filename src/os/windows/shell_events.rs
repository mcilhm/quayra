use std::cell::{Cell, RefCell};
use std::mem::size_of;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, RemoveClipboardFormatListener,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::RemoteDesktop::{
    WTSRegisterSessionNotification, WTSUnRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION,
};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Shell::{
    FOLDERID_RecycleBinFolder, SHCNRF_InterruptLevel, SHCNRF_ShellLevel, SHChangeNotifyDeregister,
    SHChangeNotifyEntry, SHChangeNotifyRegister, SHGetKnownFolderIDList, ABM_NEW, ABM_REMOVE,
    ABN_FULLSCREENAPP, ABN_POSCHANGED, ABN_STATECHANGE, APPBARDATA, SHCNE_ALLEVENTS,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DeregisterShellHookWindow, DestroyWindow, GetForegroundWindow,
    GetWindowThreadProcessId, RegisterClassExW, RegisterShellHookWindow, RegisterWindowMessageW,
    EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_SHOW, EVENT_SYSTEM_FOREGROUND, HSHELL_HIGHBIT,
    HSHELL_LANGUAGE, HSHELL_REDRAW, HSHELL_WINDOWACTIVATED, HSHELL_WINDOWCREATED,
    HSHELL_WINDOWDESTROYED, HSHELL_WINDOWREPLACED, OBJID_WINDOW, PBT_APMPOWERSTATUSCHANGE,
    SPI_SETCLIENTAREAANIMATION, SPI_SETDESKWALLPAPER, WINEVENT_OUTOFCONTEXT,
    WINEVENT_SKIPOWNPROCESS, WM_APP, WM_CLIPBOARDUPDATE, WM_DISPLAYCHANGE, WM_ENDSESSION,
    WM_POWERBROADCAST, WM_QUERYENDSESSION, WM_SETTINGCHANGE, WM_WTSSESSION_CHANGE, WNDCLASSEXW,
    WS_EX_TOOLWINDOW, WS_POPUP, WTS_CONSOLE_CONNECT, WTS_CONSOLE_DISCONNECT, WTS_SESSION_LOCK,
    WTS_SESSION_UNLOCK,
};

use super::hot_corners::Corner;
use super::taskbar_host;

pub const SHELL_RECEIVER_CLASS_NAME: &str = "QuayraShellEventReceiver";
pub const WM_QUAYRA_APPBAR: u32 = WM_APP + 1;
pub const WM_QUAYRA_ACTIVATE_IPC: u32 = WM_APP + 2;
const WM_QUAYRA_RECYCLE_BIN: u32 = WM_APP + 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShellEvent {
    FullscreenChanged(bool),
    ActivateLauncherIpc,
    WorkAreaChanged,
    WindowTasksChanged,
    /// This window flashes. A plain number, because `HWND` cannot go through the event queue.
    AttentionWanted(isize),
    ForegroundChanged,
    /// The active window moved or resized; only sent while watched.
    ForegroundMoved,
    /// The Windows taskbar became visible or changed its auto-hide setting.
    TaskbarShown,
    /// Explorer restarted, which forgets every registered bar.
    TaskbarCreated,
    PowerChanged,
    RecycleBinChanged,
    ClipboardChanged,
    TrayChanged,
    LanguageChanged,
    /// Light or dark apps, or animations, were switched in Windows settings.
    AppearanceChanged,
    WallpaperChanged,
    /// The user locked or unlocked the computer, or switched to another account.
    SessionActive(bool),
    /// Windows asks whether it may shut down or sign out.
    SessionEnding,
    CornerReached(Corner),
}

type ShellCallbackSlot = Option<Box<dyn Fn(ShellEvent)>>;

thread_local! {
    static SHELL_EVENT_CALLBACK: RefCell<ShellCallbackSlot> = const { RefCell::new(None) };
    static SHELL_HOOK_MESSAGE: Cell<u32> = const { Cell::new(0) };
    static TASKBAR_CREATED_MESSAGE: Cell<u32> = const { Cell::new(0) };
}

pub(super) fn emit(event: ShellEvent) {
    SHELL_EVENT_CALLBACK.with(|slot| {
        if let Some(callback) = slot.borrow().as_ref() {
            callback(event);
        }
    });
}

unsafe extern "system" fn shell_receiver_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_QUAYRA_APPBAR && (wparam.0 as u32) == ABN_FULLSCREENAPP {
        emit(ShellEvent::FullscreenChanged(lparam.0 != 0));
        return LRESULT(0);
    }

    if msg == WM_QUAYRA_APPBAR && wparam.0 as u32 == ABN_STATECHANGE {
        emit(ShellEvent::TaskbarShown);
        return LRESULT(0);
    }

    if msg == WM_QUAYRA_RECYCLE_BIN {
        emit(ShellEvent::RecycleBinChanged);
        return LRESULT(0);
    }

    if msg == WM_WTSSESSION_CHANGE {
        match wparam.0 as u32 {
            WTS_SESSION_LOCK | WTS_CONSOLE_DISCONNECT => emit(ShellEvent::SessionActive(false)),
            WTS_SESSION_UNLOCK | WTS_CONSOLE_CONNECT => emit(ShellEvent::SessionActive(true)),
            _ => {}
        }
    }

    if msg == WM_CLIPBOARDUPDATE {
        emit(ShellEvent::ClipboardChanged);
        return LRESULT(0);
    }

    if msg == WM_POWERBROADCAST && wparam.0 as u32 == PBT_APMPOWERSTATUSCHANGE {
        emit(ShellEvent::PowerChanged);
    }

    if msg == WM_SETTINGCHANGE {
        let what = wparam.0 as u32;
        if what == SPI_SETDESKWALLPAPER.0 {
            emit(ShellEvent::WallpaperChanged);
        } else if what == SPI_SETCLIENTAREAANIMATION.0 || changes_colors(lparam) {
            emit(ShellEvent::AppearanceChanged);
        }
    }

    // Signing out ends the process without returning from the event loop.
    if msg == WM_QUERYENDSESSION {
        emit(ShellEvent::SessionEnding);
    }
    if msg == WM_ENDSESSION && wparam.0 != 0 {
        taskbar_host::restore();
    }

    if msg != 0 && TASKBAR_CREATED_MESSAGE.get() == msg {
        emit(ShellEvent::TaskbarCreated);
        return LRESULT(0);
    }

    if msg == WM_QUAYRA_ACTIVATE_IPC {
        emit(ShellEvent::ActivateLauncherIpc);
        return LRESULT(0);
    }

    if msg == WM_DISPLAYCHANGE || (msg == WM_QUAYRA_APPBAR && wparam.0 as u32 == ABN_POSCHANGED) {
        emit(ShellEvent::WorkAreaChanged);
    }

    if msg != 0 && SHELL_HOOK_MESSAGE.get() == msg {
        if let Some(event) = shell_hook_event(wparam.0 as u32, lparam.0) {
            emit(event);
        }
        return LRESULT(0);
    }

    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn shell_hook_event(code: u32, window: isize) -> Option<ShellEvent> {
    // Windows calls this HSHELL_FLASH. Without the high bit it only means a new title or icon.
    if code == HSHELL_REDRAW | HSHELL_HIGHBIT {
        return Some(ShellEvent::AttentionWanted(window));
    }
    match code & !HSHELL_HIGHBIT {
        HSHELL_WINDOWCREATED
        | HSHELL_WINDOWDESTROYED
        | HSHELL_WINDOWACTIVATED
        | HSHELL_REDRAW
        | HSHELL_WINDOWREPLACED => Some(ShellEvent::WindowTasksChanged),
        HSHELL_LANGUAGE => Some(ShellEvent::LanguageChanged),
        _ => None,
    }
}

/// Windows names the changed settings in the message.
fn changes_colors(name: LPARAM) -> bool {
    let name = PCWSTR(name.0 as *const u16);
    // SAFETY: with `WM_SETTINGCHANGE` this is null or a string that ends with zero.
    !name.is_null() && unsafe { name.to_string() }.is_ok_and(|name| name == "ImmersiveColorSet")
}

struct WinEventHook(HWINEVENTHOOK);

impl WinEventHook {
    fn new(event: u32, thread_id: u32) -> Self {
        Self(unsafe {
            SetWinEventHook(
                event,
                event,
                None,
                Some(win_event_proc),
                0,
                thread_id,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            )
        })
    }
}

impl Drop for WinEventHook {
    fn drop(&mut self) {
        unsafe {
            let _ = UnhookWinEvent(self.0);
        }
    }
}

unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    if object != OBJID_WINDOW.0 {
        return;
    }
    match event {
        EVENT_SYSTEM_FOREGROUND => emit(ShellEvent::ForegroundChanged),
        EVENT_OBJECT_LOCATIONCHANGE if hwnd == unsafe { GetForegroundWindow() } => {
            emit(ShellEvent::ForegroundMoved);
        }
        EVENT_OBJECT_SHOW if taskbar_host::is_taskbar(hwnd) => emit(ShellEvent::TaskbarShown),
        _ => {}
    }
}

fn window_thread(hwnd: HWND) -> u32 {
    unsafe { GetWindowThreadProcessId(hwnd, None) }
}

pub struct ShellEventReceiver {
    hwnd: HWND,
    shell_hook_registered: bool,
    recycle_bin_registration: u32,
    _foreground_hook: WinEventHook,
    move_hook: Option<WinEventHook>,
    taskbar_hook: Option<WinEventHook>,
}

impl ShellEventReceiver {
    pub fn start<F>(callback: F) -> Result<Self, String>
    where
        F: Fn(ShellEvent) + 'static,
    {
        let class_w: Vec<u16> = SHELL_RECEIVER_CLASS_NAME
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let hmodule = unsafe { GetModuleHandleW(PCWSTR::null()) }
            .map_err(|e| format!("GetModuleHandleW failed: {e}"))?;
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
        .map_err(|e| format!("CreateWindowExW failed: {e}"))?;

        SHELL_EVENT_CALLBACK.with(|slot| {
            *slot.borrow_mut() = Some(Box::new(callback));
        });
        let shell_message = unsafe { RegisterWindowMessageW(w!("SHELLHOOK")) };
        SHELL_HOOK_MESSAGE.set(shell_message);
        let shell_hook_registered =
            shell_message != 0 && unsafe { RegisterShellHookWindow(hwnd) }.as_bool();

        TASKBAR_CREATED_MESSAGE.set(unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) });

        let receiver = Self {
            hwnd,
            shell_hook_registered,
            recycle_bin_registration: watch_recycle_bin(hwnd),
            _foreground_hook: WinEventHook::new(EVENT_SYSTEM_FOREGROUND, 0),
            move_hook: None,
            taskbar_hook: None,
        };
        receiver.register_appbar();
        unsafe {
            let _ = WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION);
        }
        Ok(receiver)
    }

    /// Asks Explorer for fullscreen notifications. Reserves no space.
    pub fn register_appbar(&self) {
        taskbar_host::appbar_message(ABM_NEW, &mut self.appbar_data());
    }

    fn appbar_data(&self) -> APPBARDATA {
        APPBARDATA {
            cbSize: size_of::<APPBARDATA>() as u32,
            hWnd: self.hwnd,
            uCallbackMessage: WM_QUAYRA_APPBAR,
            ..Default::default()
        }
    }

    /// Follows the window that is active now; call again after `ForegroundChanged`.
    pub fn watch_foreground_moves(&mut self, enabled: bool) {
        self.move_hook = enabled.then(|| {
            let thread = window_thread(unsafe { GetForegroundWindow() });
            WinEventHook::new(EVENT_OBJECT_LOCATIONCHANGE, thread)
        });
    }

    pub fn watch_clipboard(&self, enabled: bool) {
        unsafe {
            // Registering twice would deliver every change twice.
            let _ = RemoveClipboardFormatListener(self.hwnd);
            if enabled {
                let _ = AddClipboardFormatListener(self.hwnd);
            }
        }
    }

    pub fn watch_taskbar(&mut self, enabled: bool) {
        self.taskbar_hook = taskbar_host::main_taskbar()
            .filter(|_| enabled)
            .map(|bar| WinEventHook::new(EVENT_OBJECT_SHOW, window_thread(bar)));
    }
}

fn watch_recycle_bin(hwnd: HWND) -> u32 {
    let Ok(folder) = (unsafe { SHGetKnownFolderIDList(&FOLDERID_RecycleBinFolder, 0, None) })
    else {
        return 0;
    };
    let entry = SHChangeNotifyEntry {
        pidl: folder,
        fRecursive: true.into(),
    };
    unsafe {
        let id = SHChangeNotifyRegister(
            hwnd,
            SHCNRF_ShellLevel | SHCNRF_InterruptLevel,
            SHCNE_ALLEVENTS.0 as i32,
            WM_QUAYRA_RECYCLE_BIN,
            1,
            &entry,
        );
        CoTaskMemFree(Some(folder.cast()));
        id
    }
}

impl Drop for ShellEventReceiver {
    fn drop(&mut self) {
        self.watch_clipboard(false);
        SHELL_EVENT_CALLBACK.with(|slot| {
            *slot.borrow_mut() = None;
        });
        if self.shell_hook_registered {
            unsafe {
                let _ = DeregisterShellHookWindow(self.hwnd);
            }
        }
        unsafe {
            let _ = SHChangeNotifyDeregister(self.recycle_bin_registration);
            let _ = WTSUnRegisterSessionNotification(self.hwnd);
        }
        taskbar_host::appbar_message(ABM_REMOVE, &mut self.appbar_data());
        if !self.hwnd.is_invalid() {
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flashing_window_is_not_mistaken_for_a_new_title() {
        let event = |code| shell_hook_event(code, 7);
        assert_eq!(event(0x8006), Some(ShellEvent::AttentionWanted(7)));
        assert_eq!(event(HSHELL_REDRAW), Some(ShellEvent::WindowTasksChanged));
        // HSHELL_RUDEAPPACTIVATED, sent for full screen apps.
        assert_eq!(event(0x8004), Some(ShellEvent::WindowTasksChanged));
        assert_eq!(event(HSHELL_LANGUAGE), Some(ShellEvent::LanguageChanged));
        assert_eq!(event(0), None);
    }
}
