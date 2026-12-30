use serde::{Deserialize, Serialize};

use crate::features::location::coordinates;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    Light,
    Dark,
    /// Follows the app mode in Windows settings.
    #[default]
    Auto,
}

impl ThemeMode {
    pub fn is_dark(self, windows_is_dark: bool) -> bool {
        match self {
            Self::Light => false,
            Self::Dark => true,
            Self::Auto => windows_is_dark,
        }
    }
}

/// The colors are in `tokens.slint`, in the same order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Accent {
    #[default]
    Ember,
    Amber,
    Green,
    Teal,
    Blue,
    Violet,
    Rose,
    Graphite,
}

impl Accent {
    pub const ALL: [Self; 8] = [
        Self::Ember,
        Self::Amber,
        Self::Green,
        Self::Teal,
        Self::Blue,
        Self::Violet,
        Self::Rose,
        Self::Graphite,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum DockStyle {
    /// A blurred, rounded strip above the edge of the screen.
    #[default]
    Floating,
    /// The same with a lighter tint.
    Glass,
    Solid,
    /// Round ends, see-through without blur.
    Capsule,
    /// From one side of the screen to the other, without a margin.
    Panel,
    /// Only the icons.
    Clear,
}

impl DockStyle {
    pub const ALL: [Self; 6] = [
        Self::Floating,
        Self::Glass,
        Self::Solid,
        Self::Capsule,
        Self::Panel,
        Self::Clear,
    ];
}

/// How the Dock marks running apps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum IndicatorStyle {
    #[default]
    Dash,
    Dot,
    Tile,
}

impl IndicatorStyle {
    pub const ALL: [Self; 3] = [Self::Dash, Self::Dot, Self::Tile];
}

/// How icons are drawn, in the Dock and in the top bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum IconStyle {
    #[default]
    Original,
    /// On a tile with round corners, in a color that suits the icon.
    Rounded,
    /// The same as a circle.
    Circle,
    /// On a clear tile with light edges.
    Glass,
    /// Without colors.
    Monochrome,
    /// In shades of the accent color.
    Accent,
}

impl IconStyle {
    pub const ALL: [Self; 6] = [
        Self::Original,
        Self::Rounded,
        Self::Circle,
        Self::Glass,
        Self::Monochrome,
        Self::Accent,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum BarStyle {
    /// Blurred, from one side of the screen to the other.
    #[default]
    Full,
    /// The same with a lighter tint.
    Glass,
    Solid,
    /// Rounded, with a gap to the edges of the screen.
    Floating,
    /// One capsule for each group of items.
    Islands,
}

impl BarStyle {
    pub const ALL: [Self; 5] = [
        Self::Full,
        Self::Glass,
        Self::Solid,
        Self::Floating,
        Self::Islands,
    ];

    /// Space between the bar and the edges of the screen, in logical pixels.
    pub fn gap(self) -> u32 {
        match self {
            Self::Floating | Self::Islands => 8,
            Self::Full | Self::Glass | Self::Solid => 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneralConfig {
    pub hotkey: String,
    pub theme: ThemeMode,
    pub accent: Accent,
    /// Windows can turn animations off as well.
    pub animations: bool,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            hotkey: "Alt+Space".to_string(),
            theme: ThemeMode::Auto,
            accent: Accent::Ember,
            animations: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinConfig {
    pub name: String,
    /// Empty for a folder.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub target: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_target: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub args: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub working_dir: String,
    /// Applications in this folder.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<PinConfig>,
}

impl PinConfig {
    pub fn new(name: &str, target: &str) -> Self {
        Self {
            name: name.to_string(),
            target: target.to_string(),
            fallback_target: None,
            args: String::new(),
            working_dir: String::new(),
            items: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DockConfig {
    pub style: DockStyle,
    pub icon_style: IconStyle,
    pub indicator: IndicatorStyle,
    /// An icon jumps while its app starts.
    pub launch_bounce: bool,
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
    /// The Windows logo. `launcher.start_button` decides what it opens.
    pub show_start: bool,
    pub show_downloads: bool,
    pub show_recycle_bin: bool,
    pub pins: Vec<PinConfig>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TopBarConfig {
    pub enabled: bool,
    pub style: BarStyle,
    pub icon_style: IconStyle,
    pub height_px: u32,
    pub clock_24h: bool,
    pub clock_date: bool,
    /// Hide the Windows taskbar while Quayra runs.
    pub hide_windows_taskbar: bool,
    /// Slide away while the active window covers the bar. The bar then reserves no space.
    pub auto_hide: bool,
    /// Not used with `auto_hide`, which needs the edge of the screen.
    pub margin_top_px: u32,
    pub left: Vec<BarItem>,
    pub center: Vec<BarItem>,
    pub right: Vec<BarItem>,
    /// Items this file has been offered. New ones get their usual place once, so hidden
    /// items stay hidden after an update.
    #[serde(default)]
    pub known_items: Vec<BarItem>,
}

impl Default for TopBarConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            style: BarStyle::Full,
            icon_style: IconStyle::Original,
            height_px: 32,
            clock_24h: true,
            clock_date: true,
            hide_windows_taskbar: true,
            auto_hide: false,
            margin_top_px: 0,
            left: vec![BarItem::System, BarItem::Foreground],
            center: vec![BarItem::Activity],
            right: vec![
                BarItem::Sensors,
                BarItem::Shelf,
                BarItem::Launcher,
                BarItem::TaskView,
                BarItem::Tray,
                BarItem::Language,
                BarItem::Status,
                BarItem::Weather,
                BarItem::Notifications,
                BarItem::Clock,
            ],
            known_items: BarItem::ALL.to_vec(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BarItem {
    /// Menu with settings and power options.
    System,
    Foreground,
    /// What plays or comes up next.
    Activity,
    Launcher,
    TaskView,
    Tray,
    /// Shown while files are on the shelf.
    Shelf,
    /// Shown while an application uses the microphone or camera.
    Sensors,
    /// Shown with more than one keyboard layout.
    Language,
    /// Network, volume, and battery.
    Status,
    /// Shown while the weather is turned on.
    Weather,
    Notifications,
    Settings,
    Clock,
}

impl BarItem {
    pub const ALL: [Self; 14] = [
        Self::System,
        Self::Foreground,
        Self::Activity,
        Self::Launcher,
        Self::TaskView,
        Self::Tray,
        Self::Shelf,
        Self::Sensors,
        Self::Language,
        Self::Status,
        Self::Weather,
        Self::Notifications,
        Self::Settings,
        Self::Clock,
    ];
    /// Files without a `known` list were written before these existed.
    const ADDED_LATER: [Self; 3] = [Self::Activity, Self::Shelf, Self::Weather];
}

impl TopBarConfig {
    pub const MIN_HEIGHT_PX: u32 = 28;
    pub const MAX_HEIGHT_PX: u32 = 44;

    pub fn height(&self) -> u32 {
        self.height_px
            .clamp(Self::MIN_HEIGHT_PX, Self::MAX_HEIGHT_PX)
    }

    /// Places items that appeared in an update.
    pub fn add_new_items(&mut self) {
        let known: Vec<BarItem> = if self.known_items.is_empty() {
            let old = BarItem::ALL.into_iter();
            old.filter(|item| !BarItem::ADDED_LATER.contains(item))
                .collect()
        } else {
            self.known_items.clone()
        };
        let usual = Self::default();
        for item in BarItem::ALL {
            let placed = [&self.left, &self.center, &self.right]
                .iter()
                .any(|group| group.contains(&item));
            if placed || known.contains(&item) {
                continue;
            }
            if usual.center.contains(&item) {
                self.center.push(item);
            } else if usual.right.contains(&item) {
                // The clock keeps the corner.
                self.right.insert(self.right.len().saturating_sub(1), item);
            }
        }
        self.known_items = BarItem::ALL.to_vec();
    }
}

impl DockConfig {
    pub const MIN_ICON_PX: u32 = 24;
    pub const MAX_ICON_PX: u32 = 64;

    pub fn icon_size(&self) -> u32 {
        self.icon_size_px
            .clamp(Self::MIN_ICON_PX, Self::MAX_ICON_PX)
    }

    pub fn margin_bottom(&self) -> u32 {
        match self.style {
            DockStyle::Panel => 0,
            _ => self.margin_bottom_px.clamp(0, 100) as u32,
        }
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
            style: DockStyle::Floating,
            icon_style: IconStyle::Original,
            indicator: IndicatorStyle::Dash,
            launch_bounce: true,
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
                PinConfig::new("File Explorer", "%WINDIR%\\explorer.exe"),
                PinConfig {
                    fallback_target: Some(
                        "%SystemRoot%\\System32\\WindowsPowerShell\\v1.0\\powershell.exe"
                            .to_string(),
                    ),
                    ..PinConfig::new("Windows Terminal", "wt.exe")
                },
                PinConfig::new("Notepad", "%WINDIR%\\notepad.exe"),
                PinConfig::new("Calculator", "calc.exe"),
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
    /// The Start button in the Dock does the same.
    pub start_button: bool,
    /// The Start button and the Windows key show all apps on the whole screen. The shortcut
    /// always opens the small search window.
    pub full_screen_start: bool,
}

impl Default for LauncherConfig {
    fn default() -> Self {
        Self {
            max_results: 8,
            windows_key: false,
            start_button: true,
            full_screen_start: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClipboardConfig {
    /// Keep a local, encrypted history of copied text, images, and file paths.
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

/// Used for prayer times and the weather. Coordinates win over the city.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LocationConfig {
    pub city: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latitude: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub longitude: Option<f64>,
}

impl Default for LocationConfig {
    fn default() -> Self {
        Self {
            city: "Jakarta".to_string(),
            latitude: None,
            longitude: None,
        }
    }
}

impl LocationConfig {
    pub fn coordinates(&self) -> Option<(f64, f64)> {
        match (self.latitude, self.longitude) {
            (Some(latitude), Some(longitude))
                if latitude.abs() <= 90.0 && longitude.abs() <= 180.0 =>
            {
                Some((latitude, longitude))
            }
            _ => coordinates(&self.city),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CalendarConfig {
    pub prayer_times: bool,
    /// A notification at each prayer. Does not need `prayer_times`.
    pub prayer_reminders: bool,
    /// Days to add to the Islamic date, -1 to 1, if the government starts a month on another day
    /// than its calendar said.
    pub hijri_shift: i32,
    /// Public holidays in Indonesia.
    pub holidays: bool,
    /// Asks open-meteo.com about once every half hour.
    pub weather: bool,
    /// Reads the calendar address saved in Settings about once every quarter of an hour.
    pub agenda: bool,
}

/// Off unless the user wants it: Quayra promises to stay offline by itself.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdatesConfig {
    /// Asks api.github.com once a day whether there is a newer version.
    pub daily_check: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScreenTimeConfig {
    pub enabled: bool,
}

impl Default for ScreenTimeConfig {
    fn default() -> Self {
        Self { enabled: true }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CornerAction {
    #[default]
    None,
    Launcher,
    TaskView,
    ShowDesktop,
    Notifications,
    Controls,
    Lock,
    Screenshot,
}

/// What happens when the pointer rests in a corner of the screen.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HotCornersConfig {
    pub top_left: CornerAction,
    pub top_right: CornerAction,
    pub bottom_left: CornerAction,
    pub bottom_right: CornerAction,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub general: GeneralConfig,
    pub dock: DockConfig,
    /// Was called `taskbar` before the first release.
    #[serde(alias = "taskbar")]
    pub top_bar: TopBarConfig,
    pub launcher: LauncherConfig,
    pub clipboard: ClipboardConfig,
    pub files: FilesConfig,
    pub location: LocationConfig,
    pub calendar: CalendarConfig,
    pub screen_time: ScreenTimeConfig,
    pub updates: UpdatesConfig,
    pub hot_corners: HotCornersConfig,
    pub quicklinks: Vec<QuicklinkConfig>,
    pub snippets: Vec<SnippetConfig>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            general: GeneralConfig::default(),
            dock: DockConfig::default(),
            top_bar: TopBarConfig::default(),
            launcher: LauncherConfig::default(),
            clipboard: ClipboardConfig::default(),
            files: FilesConfig::default(),
            location: LocationConfig::default(),
            calendar: CalendarConfig::default(),
            screen_time: ScreenTimeConfig::default(),
            updates: UpdatesConfig::default(),
            hot_corners: HotCornersConfig::default(),
            quicklinks: default_quicklinks(),
            snippets: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_bar_items_appear_once_and_hidden_ones_stay_hidden() {
        let old =
            "[taskbar]\nleft = [\"foreground\"]\ncenter = []\nright = [\"launcher\", \"clock\"]";
        let mut config: AppConfig = toml::from_str(old).unwrap();
        assert!(config.top_bar.known_items.is_empty());
        config.top_bar.add_new_items();
        assert_eq!(config.top_bar.left, [BarItem::Foreground]);
        assert_eq!(config.top_bar.center, [BarItem::Activity]);
        assert_eq!(
            config.top_bar.right,
            [
                BarItem::Launcher,
                BarItem::Shelf,
                BarItem::Weather,
                BarItem::Clock
            ]
        );
        config.top_bar.center.clear();
        config.top_bar.add_new_items();
        assert!(config.top_bar.center.is_empty());
    }

    #[test]
    fn styles_are_optional_in_old_files_and_survive_a_roundtrip() {
        let old: AppConfig = toml::from_str("[general]\ntheme = \"dark\"\n[dock]\n").unwrap();
        assert_eq!(old.general.theme, ThemeMode::Dark);
        assert_eq!(old.general.accent, Accent::Ember);
        assert_eq!(old.dock.style, DockStyle::Floating);
        for style in DockStyle::ALL {
            for bar in BarStyle::ALL {
                let mut config = AppConfig::default();
                config.dock.style = style;
                config.top_bar.style = bar;
                let text = toml::to_string_pretty(&config).unwrap();
                assert_eq!(toml::from_str::<AppConfig>(&text).unwrap(), config);
            }
        }
        // A panel sits on the edge of the screen whatever margin is saved for other styles.
        let mut dock = DockConfig::default();
        assert_eq!(dock.margin_bottom(), 10);
        dock.style = DockStyle::Panel;
        assert_eq!(dock.margin_bottom(), 0);
    }

    #[test]
    fn the_theme_follows_windows_only_when_asked_to() {
        for windows in [false, true] {
            assert!(!ThemeMode::Light.is_dark(windows));
            assert!(ThemeMode::Dark.is_dark(windows));
            assert_eq!(ThemeMode::Auto.is_dark(windows), windows);
        }
    }

    #[test]
    fn folders_and_places_survive_a_roundtrip() {
        let mut config = AppConfig::default();
        config.dock.pins.push(PinConfig {
            items: vec![PinConfig::new("A", "a.exe"), PinConfig::new("B", "b.exe")],
            ..PinConfig::new("Work", "")
        });
        config.hot_corners.top_left = CornerAction::TaskView;
        let text = toml::to_string_pretty(&config).unwrap();
        assert_eq!(toml::from_str::<AppConfig>(&text).unwrap(), config);

        assert!(config.location.coordinates().is_some());
        config.location.city = "None".into();
        assert_eq!(config.location.coordinates(), None);
        config.location.latitude = Some(-6.9);
        config.location.longitude = Some(107.6);
        assert_eq!(config.location.coordinates(), Some((-6.9, 107.6)));
    }
}
