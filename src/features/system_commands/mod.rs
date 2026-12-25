use crate::features::config::schema::BarItem;
use crate::os::traits::WindowPlacement;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemCommandId {
    ClipboardHistory,
    SearchFiles,
    ArrangeWindow(WindowPlacement),
    LockScreen,
    Sleep,
    RestartWindows,
    ToggleTheme,
    ReloadConfig,
    EditConfig,
    ClearClipboardHistory,
    OpenSettings,
    /// The panel of an item in the top bar, which itself never takes the keyboard.
    OpenPanel(BarItem),
    QuitQuayra,
}

impl SystemCommandId {
    pub fn requires_confirmation(self) -> bool {
        matches!(
            self,
            Self::Sleep | Self::RestartWindows | Self::QuitQuayra | Self::ClearClipboardHistory
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemCommandDef {
    pub id: SystemCommandId,
    pub title: &'static str,
    pub subtitle: &'static str,
    pub keywords: &'static str,
}

const BUILTIN_COMMANDS: &[SystemCommandDef] = &[
    SystemCommandDef {
        id: SystemCommandId::ClipboardHistory,
        title: "Clipboard history",
        subtitle: "Find and paste something you copied",
        keywords: "copy paste",
    },
    SystemCommandDef {
        id: SystemCommandId::SearchFiles,
        title: "Search files",
        subtitle: "Find files and folders by name",
        keywords: "find file folder document",
    },
    SystemCommandDef {
        id: SystemCommandId::OpenSettings,
        title: "Quayra settings",
        subtitle: "Appearance, wallpaper, Dock, top bar, and Start",
        keywords: "preferences options configuration dock bar theme wallpaper startup",
    },
    SystemCommandDef {
        id: SystemCommandId::LockScreen,
        title: "Lock",
        subtitle: "Your apps keep running",
        keywords: "lock screen workstation",
    },
    SystemCommandDef {
        id: SystemCommandId::Sleep,
        title: "Sleep",
        subtitle: "Save power and keep apps open",
        keywords: "suspend standby",
    },
    SystemCommandDef {
        id: SystemCommandId::RestartWindows,
        title: "Restart Windows",
        subtitle: "Close all apps and restart the PC",
        keywords: "reboot",
    },
    SystemCommandDef {
        id: SystemCommandId::ToggleTheme,
        title: "Switch between light and dark mode",
        subtitle: "Change how Quayra looks",
        keywords: "theme appearance dark mode light mode",
    },
    SystemCommandDef {
        id: SystemCommandId::ReloadConfig,
        title: "Reload configuration",
        subtitle: "Read config.toml and the app list again",
        keywords: "refresh",
    },
    SystemCommandDef {
        id: SystemCommandId::QuitQuayra,
        title: "Quit Quayra",
        subtitle: "Brings the Windows taskbar back",
        keywords: "exit close quayra",
    },
    SystemCommandDef {
        id: SystemCommandId::ArrangeWindow(WindowPlacement::LeftHalf),
        title: "Move window to left half",
        subtitle: "Fill the left half of the screen with the active window",
        keywords: "left half snap left",
    },
    SystemCommandDef {
        id: SystemCommandId::ArrangeWindow(WindowPlacement::RightHalf),
        title: "Move window to right half",
        subtitle: "Fill the right half of the screen with the active window",
        keywords: "right half snap right",
    },
    SystemCommandDef {
        id: SystemCommandId::ArrangeWindow(WindowPlacement::TopHalf),
        title: "Move window to top half",
        subtitle: "Fill the top half of the screen with the active window",
        keywords: "top half snap top",
    },
    SystemCommandDef {
        id: SystemCommandId::ArrangeWindow(WindowPlacement::BottomHalf),
        title: "Move window to bottom half",
        subtitle: "Fill the bottom half of the screen with the active window",
        keywords: "bottom half snap bottom",
    },
    SystemCommandDef {
        id: SystemCommandId::ArrangeWindow(WindowPlacement::Maximize),
        title: "Maximize window",
        subtitle: "Fill the screen with the active window",
        keywords: "full screen",
    },
    SystemCommandDef {
        id: SystemCommandId::ArrangeWindow(WindowPlacement::Center),
        title: "Center window",
        subtitle: "Move the active window to the center of the screen",
        keywords: "middle",
    },
    SystemCommandDef {
        id: SystemCommandId::ArrangeWindow(WindowPlacement::Restore),
        title: "Restore window",
        subtitle: "Return to the size before maximizing",
        keywords: "unmaximize",
    },
    SystemCommandDef {
        id: SystemCommandId::EditConfig,
        title: "Open configuration file",
        subtitle: "For shortcuts, quicklinks, and snippets",
        keywords: "edit config toml quicklink snippet",
    },
    SystemCommandDef {
        id: SystemCommandId::ClearClipboardHistory,
        title: "Clear clipboard history",
        subtitle: "Delete all saved text, images, and file paths",
        keywords: "delete clipboard",
    },
    SystemCommandDef {
        id: SystemCommandId::OpenPanel(BarItem::Status),
        title: "Quick controls",
        subtitle: "Wi-Fi, Bluetooth, volume, brightness, and media",
        keywords: "wifi bluetooth volume brightness media",
    },
    SystemCommandDef {
        id: SystemCommandId::OpenPanel(BarItem::Notifications),
        title: "Notifications",
        subtitle: "Messages from your apps",
        keywords: "messages alerts",
    },
    SystemCommandDef {
        id: SystemCommandId::OpenPanel(BarItem::Clock),
        title: "Calendar",
        subtitle: "Weather, prayer times, and agenda",
        keywords: "weather prayer times agenda date",
    },
    SystemCommandDef {
        id: SystemCommandId::OpenPanel(BarItem::Tray),
        title: "Tray icons",
        subtitle: "Apps running in the background",
        keywords: "background apps",
    },
    SystemCommandDef {
        id: SystemCommandId::OpenPanel(BarItem::Shelf),
        title: "Shelf",
        subtitle: "Files you parked on the top bar",
        keywords: "files",
    },
    SystemCommandDef {
        id: SystemCommandId::OpenPanel(BarItem::System),
        title: "System menu",
        subtitle: "Lock, sleep, restart, shut down, and sign out",
        keywords: "power shut down sign out log off",
    },
];

pub fn builtin_system_commands() -> &'static [SystemCommandDef] {
    BUILTIN_COMMANDS
}
