use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    Light,
    Dark,
}

impl ThemeMode {
    pub fn toggled(self) -> Self {
        match self {
            Self::Light => Self::Dark,
            Self::Dark => Self::Light,
        }
    }

    pub fn is_dark(self) -> bool {
        matches!(self, Self::Dark)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneralConfig {
    pub hotkey: String,
    pub theme: ThemeMode,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            hotkey: "Alt+Space".to_string(),
            theme: ThemeMode::Light,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinConfig {
    pub name: String,
    pub target: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_target: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub args: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub working_dir: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DockConfig {
    pub icon_size_px: u32,
    pub margin_bottom_px: i32,
    pub respect_taskbar_work_area: bool,
    pub hide_on_fullscreen: bool,
    pub show_running_indicators: bool,
    pub magnification: bool,
    pub magnified_size_px: u32,
    /// Slide away while the active window covers the Dock.
    pub auto_hide: bool,
    pub window_previews: bool,
    /// A button for the Windows Start menu.
    pub show_start: bool,
    pub show_downloads: bool,
    pub show_recycle_bin: bool,
    pub pins: Vec<PinConfig>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TaskbarConfig {
    pub enabled: bool,
    /// Hide the Windows taskbar while Quayra runs.
    pub hide_windows_taskbar: bool,
    pub margin_top_px: u32,
    pub left: Vec<TaskbarItem>,
    pub center: Vec<TaskbarItem>,
    pub right: Vec<TaskbarItem>,
}

impl Default for TaskbarConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            hide_windows_taskbar: true,
            margin_top_px: 0,
            left: vec![TaskbarItem::System, TaskbarItem::Foreground],
            center: Vec::new(),
            right: vec![
                TaskbarItem::Sensors,
                TaskbarItem::Launcher,
                TaskbarItem::TaskView,
                TaskbarItem::Tray,
                TaskbarItem::Language,
                TaskbarItem::Status,
                TaskbarItem::Notifications,
                TaskbarItem::Clock,
            ],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskbarItem {
    /// Menu with settings and power options.
    System,
    Foreground,
    Launcher,
    TaskView,
    Tray,
    /// Shown while an application uses the microphone or camera.
    Sensors,
    /// Shown with more than one keyboard layout.
    Language,
    /// Network, volume, and battery.
    Status,
    Notifications,
    Settings,
    Clock,
}

impl DockConfig {
    pub const MIN_ICON_PX: u32 = 24;
    pub const MAX_ICON_PX: u32 = 64;

    pub fn icon_size(&self) -> u32 {
        self.icon_size_px
            .clamp(Self::MIN_ICON_PX, Self::MAX_ICON_PX)
    }

    pub fn margin_bottom(&self) -> u32 {
        self.margin_bottom_px.clamp(0, 100) as u32
    }

    /// Icon size under the pointer; equals `icon_size` when magnification is off.
    pub fn magnified_size(&self) -> u32 {
        if self.magnification {
            self.magnified_size_px.clamp(self.icon_size(), 96)
        } else {
            self.icon_size()
        }
    }
}

impl Default for DockConfig {
    fn default() -> Self {
        Self {
            icon_size_px: 44,
            margin_bottom_px: 10,
            respect_taskbar_work_area: true,
            hide_on_fullscreen: true,
            show_running_indicators: true,
            magnification: true,
            magnified_size_px: 60,
            auto_hide: false,
            window_previews: true,
            show_start: true,
            show_downloads: true,
            show_recycle_bin: true,
            pins: vec![
                PinConfig {
                    name: "File Explorer".to_string(),
                    target: "%WINDIR%\\explorer.exe".to_string(),
                    fallback_target: None,
                    args: String::new(),
                    working_dir: String::new(),
                },
                PinConfig {
                    name: "Windows Terminal".to_string(),
                    target: "wt.exe".to_string(),
                    fallback_target: Some(
                        "%SystemRoot%\\System32\\WindowsPowerShell\\v1.0\\powershell.exe"
                            .to_string(),
                    ),
                    args: String::new(),
                    working_dir: String::new(),
                },
                PinConfig {
                    name: "Notepad".to_string(),
                    target: "%WINDIR%\\notepad.exe".to_string(),
                    fallback_target: None,
                    args: String::new(),
                    working_dir: String::new(),
                },
                PinConfig {
                    name: "Calculator".to_string(),
                    target: "calc.exe".to_string(),
                    fallback_target: None,
                    args: String::new(),
                    working_dir: String::new(),
                },
            ],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LauncherConfig {
    pub max_results: usize,
    /// Tapping the Windows key opens Quayra instead of the Start menu.
    pub windows_key: bool,
}

impl Default for LauncherConfig {
    fn default() -> Self {
        Self {
            max_results: 8,
            windows_key: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClipboardConfig {
    /// Keep a local, encrypted history of copied text.
    pub enabled: bool,
    pub hotkey: String,
    pub max_items: usize,
}

impl Default for ClipboardConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            hotkey: "Ctrl+Alt+V".to_string(),
            max_items: 200,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FilesConfig {
    pub enabled: bool,
    /// Searched in addition to Desktop, Documents, Downloads, Pictures, Music, and Videos.
    pub folders: Vec<String>,
}

impl Default for FilesConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            folders: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuicklinkConfig {
    pub name: String,
    #[serde(default)]
    pub keyword: String,
    /// A URL or folder; `{query}` is replaced by the text typed after the keyword.
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnippetConfig {
    pub name: String,
    #[serde(default)]
    pub keyword: String,
    pub text: String,
}

fn default_quicklinks() -> Vec<QuicklinkConfig> {
    [
        ("Google", "g", "https://www.google.com/search?q={query}"),
        (
            "YouTube",
            "yt",
            "https://www.youtube.com/results?search_query={query}",
        ),
    ]
    .map(|(name, keyword, url)| QuicklinkConfig {
        name: name.to_string(),
        keyword: keyword.to_string(),
        url: url.to_string(),
    })
    .into()
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub general: GeneralConfig,
    pub dock: DockConfig,
    pub taskbar: TaskbarConfig,
    pub launcher: LauncherConfig,
    pub clipboard: ClipboardConfig,
    pub files: FilesConfig,
    pub quicklinks: Vec<QuicklinkConfig>,
    pub snippets: Vec<SnippetConfig>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            general: GeneralConfig::default(),
            dock: DockConfig::default(),
            taskbar: TaskbarConfig::default(),
            launcher: LauncherConfig::default(),
            clipboard: ClipboardConfig::default(),
            files: FilesConfig::default(),
            quicklinks: default_quicklinks(),
            snippets: Vec::new(),
        }
    }
}
