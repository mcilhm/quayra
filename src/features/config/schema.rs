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
    pub pins: Vec<PinConfig>,
}

impl Default for DockConfig {
    fn default() -> Self {
        Self {
            icon_size_px: 44,
            margin_bottom_px: 10,
            respect_taskbar_work_area: true,
            hide_on_fullscreen: true,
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
}

impl Default for LauncherConfig {
    fn default() -> Self {
        Self { max_results: 8 }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct AppConfig {
    pub general: GeneralConfig,
    pub dock: DockConfig,
    pub launcher: LauncherConfig,
}
