use std::rc::Rc;

use slint::winit_030::WinitWindowAccessor;
use slint::{ComponentHandle, Model, ModelRc, SharedString};

use crate::features::config::schema::{
    Accent, AppConfig, BarItem, BarStyle, CornerAction, DockStyle, IconStyle, IndicatorStyle,
    LocationConfig, ThemeMode,
};
use crate::features::config::{load_or_init_config_at, save_config_at};
use crate::features::launcher::LauncherEffect;
use crate::features::location::CITIES;
use crate::os::traits::PlatformServices;
use crate::os::windows::autostart;
use crate::os::windows::hotkey::parse_hotkey_str;
use crate::os::windows::hwnd::extract_hwnd;
use crate::os::windows::window_ops::{open_task_view, switch_language};
use crate::os::windows::window_style::{attach_brand_window_icon, use_dark_title_bar};
use crate::{
    BarItemKind, BarSampleData, DockSampleData, SettingsChoice, SettingsItemData, SettingsSize,
    SettingsToggle, SettingsToggleData, ThemeTokens,
};

use crate::ui_bridge::{icon_look, icon_model, physical_size, update_rows};

use super::updates::ABOUT_PAGE;
use super::AppController;

/// Item, label, and symbol.
pub(super) const ITEMS: [(BarItem, &str, &str); 14] = [
    (BarItem::System, "System menu", "\u{e700}"),
    (BarItem::Foreground, "Active app", "\u{ecaa}"),
    (BarItem::Activity, "Now playing and next event", "\u{e8d6}"),
    (BarItem::Launcher, "Search", "\u{e721}"),
    (BarItem::TaskView, "Task View", "\u{e7c4}"),
    (BarItem::Tray, "Tray icons", "\u{e70d}"),
    (BarItem::Shelf, "Shelf", "\u{e8b7}"),
    (BarItem::Sensors, "Microphone and camera in use", "\u{e720}"),
    (BarItem::Language, "Keyboard language", "\u{e765}"),
    (BarItem::Status, "Network, volume, battery", "\u{e701}"),
    (BarItem::Weather, "Weather", "\u{e753}"),
    (BarItem::Notifications, "Notifications", "\u{ea8f}"),
    (BarItem::Settings, "Quayra settings", "\u{e713}"),
    (BarItem::Clock, "Date and time", "\u{e823}"),
];

pub(super) fn item_kind(item: BarItem) -> BarItemKind {
    match item {
        BarItem::System => BarItemKind::System,
        BarItem::Foreground => BarItemKind::Foreground,
        BarItem::Activity => BarItemKind::Activity,
        BarItem::Shelf => BarItemKind::Shelf,
        BarItem::Weather => BarItemKind::Weather,
        BarItem::Launcher => BarItemKind::Launcher,
        BarItem::TaskView => BarItemKind::TaskView,
        BarItem::Tray => BarItemKind::Tray,
        BarItem::Sensors => BarItemKind::Sensors,
        BarItem::Language => BarItemKind::Language,
        BarItem::Status => BarItemKind::Status,
        BarItem::Notifications => BarItemKind::Notifications,
        BarItem::Settings => BarItemKind::Settings,
        BarItem::Clock => BarItemKind::Clock,
    }
}

const CORNER_ACTIONS: [(CornerAction, &str); 8] = [
    (CornerAction::None, "None"),
    (CornerAction::Launcher, "Open Start"),
    (CornerAction::TaskView, "Task View"),
    (CornerAction::ShowDesktop, "Show desktop"),
    (CornerAction::Notifications, "Notifications"),
    (CornerAction::Controls, "Quick controls"),
    (CornerAction::Lock, "Lock"),
    (CornerAction::Screenshot, "Take a screenshot"),
];

const GENERAL_TOGGLES: [SettingsToggle; 3] = [
    SettingsToggle::Autostart,
    SettingsToggle::ReplaceTaskbar,
    SettingsToggle::HideOnFullscreen,
];
const MOTION_TOGGLES: [SettingsToggle; 1] = [SettingsToggle::Animations];
const DOCK_TOGGLES: [SettingsToggle; 5] = [
    SettingsToggle::AutoHide,
    SettingsToggle::Magnification,
    SettingsToggle::LaunchBounce,
    SettingsToggle::Previews,
    SettingsToggle::Indicators,
];
const DOCK_CONTENTS: [SettingsToggle; 3] = [
    SettingsToggle::ShowStart,
    SettingsToggle::Downloads,
    SettingsToggle::RecycleBin,
];
const BAR_TOGGLES: [SettingsToggle; 2] = [SettingsToggle::TopBar, SettingsToggle::TopBarAutoHide];
const CLOCK_TOGGLES: [SettingsToggle; 2] = [SettingsToggle::Clock24h, SettingsToggle::ClockDate];
const LAUNCHER_TOGGLES: [SettingsToggle; 5] = [
    SettingsToggle::FullScreenStart,
    SettingsToggle::StartButton,
    SettingsToggle::WindowsKey,
    SettingsToggle::Clipboard,
    SettingsToggle::Files,
];
const CALENDAR_TOGGLES: [SettingsToggle; 5] = [
    SettingsToggle::PrayerTimes,
    SettingsToggle::PrayerReminders,
    SettingsToggle::Holidays,
    SettingsToggle::Weather,
    SettingsToggle::Agenda,
];
const SCREEN_TIME_TOGGLES: [SettingsToggle; 1] = [SettingsToggle::ScreenTime];
const UPDATE_TOGGLES: [SettingsToggle; 1] = [SettingsToggle::DailyCheck];
/// The page each group of switches is on.
pub(super) const TOGGLES: [(i32, &[SettingsToggle]); 10] = [
    (0, &GENERAL_TOGGLES),
    (1, &MOTION_TOGGLES),
    (3, &DOCK_TOGGLES),
    (3, &DOCK_CONTENTS),
    (4, &BAR_TOGGLES),
    (4, &CLOCK_TOGGLES),
    (5, &LAUNCHER_TOGGLES),
    (6, &CALENDAR_TOGGLES),
    (SCREEN_TIME_PAGE, &SCREEN_TIME_TOGGLES),
    (ABOUT_PAGE, &UPDATE_TOGGLES),
];

pub(super) const WALLPAPER_PAGE: i32 = 2;
const SCREEN_TIME_PAGE: i32 = 7;
const THEMES: [ThemeMode; 3] = [ThemeMode::Light, ThemeMode::Dark, ThemeMode::Auto];
const DOCK_SAMPLES: usize = 7;

/// "Alt+Space" as separate keys.
fn keys(shortcut: &str) -> ModelRc<SharedString> {
    let keys: Vec<SharedString> = shortcut.split('+').map(|key| key.trim().into()).collect();
    ModelRc::from(keys.as_slice())
}

fn position<T: PartialEq>(all: &[T], value: &T) -> i32 {
    all.iter().position(|known| known == value).unwrap_or(0) as i32
}

/// The pressed keys as they are written in the configuration file. `None` for keys Quayra
/// cannot use, and for keys that would no longer work in other apps.
fn shortcut_text(key: &str, held: [bool; 4]) -> Option<String> {
    use slint::platform::Key;
    let functions = [
        Key::F1,
        Key::F2,
        Key::F3,
        Key::F4,
        Key::F5,
        Key::F6,
        Key::F7,
        Key::F8,
        Key::F9,
        Key::F10,
        Key::F11,
        Key::F12,
    ];
    let is = |known: Key| SharedString::from(known).as_str() == key;
    let function = functions.into_iter().position(is);
    let name = match function {
        Some(index) => format!("F{}", index + 1),
        None if key == " " => "Space".to_string(),
        None if is(Key::Return) => "Enter".to_string(),
        None if is(Key::Tab) => "Tab".to_string(),
        None if is(Key::Backspace) => "Backspace".to_string(),
        None => key.to_uppercase(),
    };
    let names = ["Ctrl", "Alt", "Shift", "Win"];
    let [control, alt, _, windows] = held;
    if function.is_none() && !(control || alt || windows) {
        return None;
    }
    let text = names
        .into_iter()
        .zip(held)
        .filter_map(|(name, held)| held.then_some(name))
        .chain([name.as_str()])
        .collect::<Vec<_>>()
        .join("+");
    parse_hotkey_str(&text).is_ok().then_some(text)
}

impl AppController {
    /// Saves a new shortcut, or keeps the old one if another program has it.
    fn change_shortcut(self: &Rc<Self>, is_clipboard: bool, key: &str, held: [bool; 4]) {
        let Some(text) = shortcut_text(key, held) else {
            self.show_feedback(Err(
                "A shortcut needs Ctrl, Alt, or the Windows key and a letter, number, or function key."
                    .to_string(),
            ));
            return;
        };
        let place = move |config: &mut AppConfig, text: String| {
            if is_clipboard {
                config.clipboard.hotkey = text;
            } else {
                config.general.hotkey = text;
            }
        };
        let old = {
            let config = &self.domain.borrow().config;
            let (search, clipboard) = (&config.general.hotkey, &config.clipboard.hotkey);
            if is_clipboard { clipboard } else { search }.clone()
        };
        if self.update_settings(|config| place(config, text)).is_err() {
            return;
        }
        if let Some(error) = self.rebind_hotkeys() {
            let _ = self.update_settings(|config| place(config, old));
            self.show_feedback(Err(error));
        }
    }

    fn change_choice(self: &Rc<Self>, choice: SettingsChoice, index: usize) {
        if choice == SettingsChoice::WallpaperChange {
            self.change_wallpaper_every(index);
            return;
        }
        let _ = self.update_settings(|config| match choice {
            SettingsChoice::Theme => config.general.theme = THEMES[index % THEMES.len()],
            SettingsChoice::Accent => {
                config.general.accent = Accent::ALL[index % Accent::ALL.len()];
            }
            SettingsChoice::DockStyle => {
                config.dock.style = DockStyle::ALL[index % DockStyle::ALL.len()];
            }
            SettingsChoice::DockIndicator => {
                config.dock.indicator = IndicatorStyle::ALL[index % IndicatorStyle::ALL.len()];
            }
            SettingsChoice::DockIcons => {
                config.dock.icon_style = IconStyle::ALL[index % IconStyle::ALL.len()];
            }
            SettingsChoice::BarIcons => {
                config.top_bar.icon_style = IconStyle::ALL[index % IconStyle::ALL.len()];
            }
            SettingsChoice::BarStyle => {
                config.top_bar.style = BarStyle::ALL[index % BarStyle::ALL.len()];
            }
            SettingsChoice::WallpaperChange => {}
        });
    }

    fn wire_extra_settings(self: &Rc<Self>) {
        let window = &self.settings_window;
        let names = |names: &mut dyn Iterator<Item = &str>| -> ModelRc<SharedString> {
            let names: Vec<SharedString> = names.map(SharedString::from).collect();
            ModelRc::from(names.as_slice())
        };
        window.set_cities(names(&mut CITIES.iter().map(|(name, ..)| *name)));
        window.set_corner_actions(names(&mut CORNER_ACTIONS.iter().map(|(_, name)| *name)));

        let weak = Rc::downgrade(self);
        window.on_city_chosen(move |index| {
            if let (Some(ctrl), Some((city, ..))) = (weak.upgrade(), CITIES.get(index as usize)) {
                let _ = ctrl.update_settings(|config| {
                    config.location = LocationConfig {
                        city: city.to_string(),
                        latitude: None,
                        longitude: None,
                    };
                });
            }
        });
        let weak = Rc::downgrade(self);
        window.on_corner_chosen(move |corner, action| {
            let action = CORNER_ACTIONS.get(action as usize);
            if let (Some(ctrl), Some((action, _))) = (weak.upgrade(), action) {
                let _ = ctrl.update_settings(|config| {
                    let corners = &mut config.hot_corners;
                    *match corner {
                        0 => &mut corners.top_left,
                        1 => &mut corners.top_right,
                        2 => &mut corners.bottom_left,
                        _ => &mut corners.bottom_right,
                    } = *action;
                });
            }
        });
        let weak = Rc::downgrade(self);
        window.on_feed_saved(move |url| {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.settings_window.set_feed_busy(true);
                ctrl.save_calendar_feed(url.to_string());
            }
        });
        let weak = Rc::downgrade(self);
        window.on_page_opened(move |page| {
            let Some(ctrl) = weak.upgrade() else { return };
            if page == SCREEN_TIME_PAGE {
                ctrl.show_screen_time();
            }
            if page == WALLPAPER_PAGE {
                ctrl.show_wallpapers();
            } else {
                ctrl.forget_wallpapers();
            }
        });
        let weak = Rc::downgrade(self);
        window.on_chosen(move |choice, index| {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.change_choice(choice, index.max(0) as usize);
            }
        });
        let weak = Rc::downgrade(self);
        window.on_shortcut_recorded(move |which, key, control, alt, shift, windows| {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.change_shortcut(which == 1, &key, [control, alt, shift, windows]);
            }
        });
        let weak = Rc::downgrade(self);
        window.on_recording_changed(move |is_recording| {
            if let Some(ctrl) = weak.upgrade() {
                // A shortcut that is in use would act instead of being recorded.
                if is_recording {
                    ctrl.hotkey_guards.borrow_mut().clear();
                } else {
                    let _ = ctrl.rebind_hotkeys();
                }
            }
        });
        let weak = Rc::downgrade(self);
        window.window().on_close_requested(move || {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.forget_wallpapers();
                ctrl.forget_desktop_picture();
            }
            slint::CloseRequestResponse::HideWindow
        });
        let weak = Rc::downgrade(self);
        window.on_screen_time_cleared(move || {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.clear_screen_time();
            }
        });
    }

    /// Turns the agenda on with the first address, since that is why it was entered.
    pub(super) fn calendar_feed_saved(self: &Rc<Self>, result: Result<String, String>) {
        self.settings_window.set_feed_busy(false);
        let has_feed = self.has_calendar_feed();
        let is_on = self.domain.borrow().config.calendar.agenda;
        if result.is_ok() && has_feed != is_on {
            let _ = self.update_settings(|config| config.calendar.agenda = has_feed);
        }
        self.sync_settings_view();
        self.show_feedback(result);
    }

    pub(super) fn wire_settings_callbacks(self: &Rc<Self>) {
        self.wire_extra_settings();
        self.wire_settings_search();
        let weak = Rc::downgrade(self);
        self.settings_window.on_size_edited(move |slider, size| {
            if let Some(ctrl) = weak.upgrade() {
                let _ = ctrl.update_settings(|config| {
                    let pixels = size.max(0) as u32;
                    match slider {
                        SettingsSize::Icon => config.dock.icon_size_px = pixels,
                        SettingsSize::MagnifiedIcon => config.dock.magnified_size_px = pixels,
                        SettingsSize::DockMargin => config.dock.margin_bottom_px = size,
                        SettingsSize::BarHeight => config.top_bar.height_px = pixels,
                        SettingsSize::Results => config.launcher.max_results = pixels as usize,
                    }
                });
            }
        });
        let weak = Rc::downgrade(self);
        self.settings_window.on_edit_config(move || {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.handle_launcher_effect(LauncherEffect::EditConfig);
            }
        });
        let weak = Rc::downgrade(self);
        self.top_bar_window.on_action(move |item, center| {
            if let Some(ctrl) = weak.upgrade() {
                match item {
                    BarItemKind::Launcher => {
                        ctrl.close_flyout();
                        ctrl.toggle_launcher();
                    }
                    BarItemKind::Settings => ctrl.show_settings(),
                    BarItemKind::TaskView => open_task_view(),
                    BarItemKind::Language => switch_language(),
                    BarItemKind::Foreground | BarItemKind::Sensors => {}
                    // Without its own tray, Quayra can only show the one Windows has.
                    BarItemKind::Tray if ctrl.tray_host.borrow().is_none() => {
                        ctrl.toggle_taskbar_peek();
                    }
                    panel => ctrl.toggle_flyout(panel, center),
                }
            }
        });

        let weak = Rc::downgrade(self);
        self.settings_window.on_toggled(move |toggle, enabled| {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.apply_toggle(toggle, enabled);
            }
        });

        let weak = Rc::downgrade(self);
        self.settings_window.on_item_moved(move |index, position| {
            if let Some(ctrl) = weak.upgrade() {
                let Some(&(item, ..)) = ITEMS.get(index as usize) else {
                    return;
                };
                let _ = ctrl.update_settings(|config| {
                    let groups = [
                        &mut config.top_bar.left,
                        &mut config.top_bar.center,
                        &mut config.top_bar.right,
                    ];
                    for (index, group) in groups.into_iter().enumerate() {
                        let already_placed = group.contains(&item);
                        group.retain(|current| *current != item || index == position as usize);
                        if index == position as usize && !already_placed {
                            group.push(item);
                        }
                    }
                });
            }
        });
    }

    pub(super) fn sync_settings_view(&self) {
        let domain = self.domain.borrow();
        let bar = &domain.config.top_bar;
        let groups = [&bar.left, &bar.center, &bar.right];
        let model = |items: &[BarItem]| -> ModelRc<BarItemKind> {
            let items: Vec<_> = items.iter().map(|item| item_kind(*item)).collect();
            ModelRc::from(items.as_slice())
        };
        self.top_bar_window.set_left_items(model(groups[0]));
        self.top_bar_window.set_center_items(model(groups[1]));
        self.top_bar_window.set_right_items(model(groups[2]));

        let rows: Vec<_> = ITEMS
            .iter()
            .map(|(item, label, glyph)| SettingsItemData {
                kind: item_kind(*item),
                label: (*label).into(),
                glyph: (*glyph).into(),
                position: groups
                    .iter()
                    .position(|group| group.contains(item))
                    .unwrap_or(3) as i32,
            })
            .collect();
        self.settings_window
            .set_items(update_rows(self.settings_window.get_items(), rows));
        let window = &self.settings_window;
        let toggles = |current, ids: &[SettingsToggle]| -> ModelRc<SettingsToggleData> {
            let rows = ids
                .iter()
                .map(|id| {
                    let (label, hint) = toggle_text(*id);
                    let (glyph, hue) = toggle_symbol(*id);
                    SettingsToggleData {
                        id: *id,
                        label: label.into(),
                        hint: hint.into(),
                        glyph: glyph.into(),
                        hue,
                        checked: toggle_value(&domain.config, *id),
                    }
                })
                .collect();
            update_rows(current, rows)
        };
        window.set_general_toggles(toggles(window.get_general_toggles(), &GENERAL_TOGGLES));
        window.set_motion_toggles(toggles(window.get_motion_toggles(), &MOTION_TOGGLES));
        window.set_clock_toggles(toggles(window.get_clock_toggles(), &CLOCK_TOGGLES));
        let config = &domain.config;
        window.set_theme(position(&THEMES, &config.general.theme));
        window.set_dock_style(position(&DockStyle::ALL, &config.dock.style));
        window.set_dock_indicator(position(&IndicatorStyle::ALL, &config.dock.indicator));
        window.set_bar_style(position(&BarStyle::ALL, &config.top_bar.style));
        window.set_dock_icon_style(config.dock.icon_style as i32);
        window.set_bar_icon_style(config.top_bar.icon_style as i32);
        window.set_bar_height(config.top_bar.height() as i32);
        window.set_result_count(config.launcher.max_results as i32);
        window.set_bar_toggles(toggles(window.get_bar_toggles(), &BAR_TOGGLES));
        window.set_dock_toggles(toggles(window.get_dock_toggles(), &DOCK_TOGGLES));
        window.set_dock_contents(toggles(window.get_dock_contents(), &DOCK_CONTENTS));
        let samples = |items: &[BarItem]| -> ModelRc<BarSampleData> {
            let samples: Vec<_> = items.iter().map(|item| self.bar_sample(*item)).collect();
            ModelRc::from(samples.as_slice())
        };
        window.set_bar_left(samples(groups[0]));
        window.set_bar_center(samples(groups[1]));
        window.set_bar_right(samples(groups[2]));
        window.set_bar_shown(bar.enabled);
        window.set_magnifies(domain.config.dock.magnification);
        window.set_launcher_toggles(toggles(window.get_launcher_toggles(), &LAUNCHER_TOGGLES));
        window.set_calendar_toggles(toggles(window.get_calendar_toggles(), &CALENDAR_TOGGLES));
        window.set_screen_time_toggles(toggles(
            window.get_screen_time_toggles(),
            &SCREEN_TIME_TOGGLES,
        ));
        window.set_update_toggles(toggles(window.get_update_toggles(), &UPDATE_TOGGLES));
        let city = &domain.config.location.city;
        let city = CITIES
            .iter()
            .position(|(name, ..)| name.eq_ignore_ascii_case(city));
        self.settings_window
            .set_city(city.map_or(-1, |index| index as i32));
        self.settings_window.set_has_feed(self.has_calendar_feed());
        let corners = &domain.config.hot_corners;
        let corners = [
            corners.top_left,
            corners.top_right,
            corners.bottom_left,
            corners.bottom_right,
        ]
        .map(|action| {
            let index = CORNER_ACTIONS
                .iter()
                .position(|(known, _)| *known == action);
            index.unwrap_or(0) as i32
        });
        self.settings_window
            .set_corners(ModelRc::from(corners.as_slice()));
        window.set_launcher_keys(keys(&domain.config.general.hotkey));
        window.set_clipboard_keys(keys(&domain.config.clipboard.hotkey));
        self.settings_window
            .set_version(env!("CARGO_PKG_VERSION").into());
        self.settings_window
            .set_magnified_size(domain.config.dock.magnified_size_px.clamp(32, 96) as i32);
        self.settings_window
            .set_icon_size(domain.config.dock.icon_size() as i32);
        self.settings_window
            .set_edge_margin(domain.config.dock.margin_bottom() as i32);
        drop(domain);
        self.show_dock_samples();
    }

    fn bar_sample(&self, item: BarItem) -> BarSampleData {
        let symbol = ITEMS.iter().find(|(known, ..)| *known == item);
        let glyph = symbol.map_or("", |(.., glyph)| glyph);
        let (glyph, text) = match item {
            BarItem::System => ("", SharedString::default()),
            BarItem::Foreground => ("", "Active app".into()),
            BarItem::Status => ("\u{e701}\u{e995}\u{e856}", SharedString::default()),
            // The miniature is narrow, so it leaves out the date.
            BarItem::Clock => {
                let clock = self.top_bar_window.get_clock();
                ("", clock.rsplit("  ").next().unwrap_or_default().into())
            }
            _ => (glyph, SharedString::default()),
        };
        BarSampleData {
            kind: item_kind(item),
            glyph: glyph.into(),
            text,
        }
    }

    /// The first icons of the Dock, for its miniature.
    pub(super) fn show_dock_samples(&self) {
        let items = self.dock_window.get_items();
        let samples: Vec<_> = items
            .iter()
            .filter(|item| item.icons.row_count() > 0)
            .take(DOCK_SAMPLES)
            .map(|item| DockSampleData { icons: item.icons })
            .collect();
        self.settings_window
            .set_dock_samples(ModelRc::from(samples.as_slice()));
        if self.settings_window.window().is_visible() {
            self.show_icon_styles();
        }
    }

    /// A few icons in every style. The view needs the same number of them for each.
    fn show_icon_styles(&self) {
        let mut domain = self.domain.borrow_mut();
        let pins = domain.dock_model.pins().iter();
        let targets: Vec<String> = pins
            .filter(|pin| pin.items.is_empty())
            .map(|pin| pin.target.clone())
            .collect();
        let theme = self.settings_window.global::<ThemeTokens>();
        let looks = IconStyle::ALL.map(|style| icon_look(&theme, style));
        let scale = self.scale.get();
        // Most settings change none of this.
        let drawn_for = (targets.clone(), looks.to_vec(), scale);
        if *self.icon_styles_shown.borrow() == drawn_for {
            return;
        }
        *self.icon_styles_shown.borrow_mut() = drawn_for;
        let mut samples = |size: f64, count: usize| {
            let size = physical_size(size, scale);
            let sources = targets.iter().map(|target| {
                let platform = &mut domain.platform;
                looks.map(|look| {
                    look.draw(&[size], |sizes| platform.load_icon(target, sizes))
                        .pop()
                })
            });
            let complete: Vec<_> = sources
                .filter(|icons| icons.iter().all(Option::is_some))
                .take(count)
                .collect();
            let by_style = (0..IconStyle::ALL.len()).flat_map(|style| {
                complete
                    .iter()
                    .filter_map(move |icons| icons[style].clone())
            });
            icon_model(&by_style.collect::<Vec<_>>())
        };
        let window = &self.settings_window;
        window.set_dock_icon_samples(samples(36.0, 4));
        window.set_bar_icon_samples(samples(20.0, 1));
    }

    pub(super) fn show_feedback(&self, result: Result<String, String>) {
        self.settings_window.set_feedback_is_error(result.is_err());
        let text = result.unwrap_or_else(|error| error);
        self.settings_window.set_feedback(text.into());
    }

    pub(super) fn show_settings(self: &Rc<Self>) {
        self.sync_settings_view();
        self.show_icon_styles();
        self.show_desktop_picture();
        if self.settings_window.get_page() == WALLPAPER_PAGE {
            self.show_wallpapers();
        }
        let window = self.settings_window.window();
        if !window.has_winit_window() {
            let metrics = crate::os::windows::monitor::primary_monitor_metrics();
            let area = metrics.work_rect;
            let width = (980.0 * metrics.scale_factor).round() as i32;
            let height = (720.0 * metrics.scale_factor).round() as i32;
            window.set_position(slint::PhysicalPosition::new(
                area.x + (area.width - width).max(0) / 2,
                area.y + (area.height - height).max(0) / 2,
            ));
        }
        if self.settings_window.show().is_ok() {
            let weak = self.settings_window.as_weak();
            let dark = self.is_dark();
            let _ = slint::spawn_local(async move {
                if let Some(settings) = weak.upgrade() {
                    if let Ok(window) = settings.window().winit_window().await {
                        attach_brand_window_icon(settings.window(), dark);
                        if let Some(hwnd) = extract_hwnd(settings.window()) {
                            use_dark_title_bar(hwnd, dark);
                        }
                        window.focus_window();
                    }
                }
            });
        }
    }

    fn apply_toggle(self: &Rc<Self>, toggle: SettingsToggle, enabled: bool) {
        match toggle {
            SettingsToggle::Autostart => {
                let result = autostart::set_enabled(enabled);
                self.sync_settings_view();
                self.show_feedback(result.map(|()| "Changes saved".to_string()));
            }
            _ => {
                let _ = self.update_settings(|config| {
                    if let Some(value) = config_toggle(config, toggle) {
                        *value = enabled;
                    }
                });
            }
        }
    }

    /// Changes the configuration file and applies what changed. The settings window shows how
    /// it went; the result is for everybody else.
    pub(super) fn update_settings(
        self: &Rc<Self>,
        edit: impl FnOnce(&mut AppConfig),
    ) -> Result<(), String> {
        let path = self.domain.borrow().config_path.clone();
        let mut outcome = load_or_init_config_at(&path);
        let saved = match outcome.warning {
            Some(warning) => Err(warning),
            None => {
                edit(&mut outcome.config);
                save_config_at(&path, &outcome.config)
            }
        };

        match saved {
            Ok(()) => {
                let new = outcome.config;
                let old = {
                    let mut domain = self.domain.borrow_mut();
                    // Quicklinks and snippets are read again with "Reload configuration".
                    let new = AppConfig {
                        quicklinks: domain.config.quicklinks.clone(),
                        snippets: domain.config.snippets.clone(),
                        ..new.clone()
                    };
                    std::mem::replace(&mut domain.config, new)
                };
                if old.clipboard != new.clipboard {
                    self.apply_launcher_config();
                }
                if old.clipboard != new.clipboard || old.general.hotkey != new.general.hotkey {
                    let error = self.rebind_hotkeys();
                    self.domain.borrow_mut().launcher_state.set_banner(error);
                }
                if old.files != new.files || old.launcher.max_results != new.launcher.max_results {
                    self.rescan_index();
                }
                if old.updates != new.updates {
                    self.sync_updates();
                }
                if old.calendar != new.calendar || old.location != new.location {
                    self.restart_day_info();
                }
                let look = |config: &AppConfig| {
                    let general = &config.general;
                    (general.theme, general.accent, general.animations)
                };
                if look(&old) != look(&new) {
                    self.refresh_appearance();
                }
                if old.launcher.full_screen_start != new.launcher.full_screen_start {
                    self.read_wallpaper();
                    self.load_start_icons();
                }
                self.sync_screen_time();
                self.sync_corners();
                self.sync_windows_key();
                self.sync_windows_taskbar();
                self.update_top_bar_visibility();
                if old.top_bar != new.top_bar {
                    self.refresh_top_bar_clock();
                }
                let has_new_bar_icons = old.top_bar.icon_style != new.top_bar.icon_style;
                if old.dock.style != new.dock.style
                    || old.top_bar.style != new.top_bar.style
                    || has_new_bar_icons
                {
                    self.style_panels();
                }
                if has_new_bar_icons {
                    self.show_brand_images();
                    self.refresh_dock_tasks();
                }
                self.sync_settings_view();
                // Loading every icon again takes long enough to notice.
                if old.dock != new.dock {
                    if old.dock.icon_style != new.dock.icon_style {
                        self.forget_start_icons();
                        self.load_start_icons();
                    }
                    self.rebuild_dock();
                } else {
                    self.reposition_dock();
                }
                self.watch_foreground();
                self.show_feedback(Ok("Changes saved".to_string()));
                Ok(())
            }
            Err(error) => {
                self.sync_settings_view();
                self.show_feedback(Err(error.clone()));
                Err(error)
            }
        }
    }
}

/// Label and explanation.
pub(super) fn toggle_text(toggle: SettingsToggle) -> (&'static str, &'static str) {
    match toggle {
        SettingsToggle::Autostart => ("Start with Windows", "Quayra opens when you sign in."),
        SettingsToggle::HideOnFullscreen => (
            "Step aside for full screen apps",
            "Hides the Dock and the top bar during films and games.",
        ),
        SettingsToggle::Animations => (
            "Animate Quayra",
            "Quayra also stands still if you turn off animation effects in Windows.",
        ),
        SettingsToggle::Clock24h => ("Use a 24-hour clock", ""),
        SettingsToggle::ClockDate => ("Show the date", ""),
        SettingsToggle::FullScreenStart => (
            "Open Start on the whole screen",
            "Shows all apps. If this is off, the small search window opens instead.",
        ),
        SettingsToggle::LaunchBounce => ("Bounce icons while an app starts", ""),
        SettingsToggle::ReplaceTaskbar => (
            "Hide the Windows taskbar",
            "It comes back when you quit Quayra.",
        ),
        SettingsToggle::ShowStart => ("Start button", ""),
        SettingsToggle::StartButton => (
            "Open Quayra with the Start button",
            "The Windows logo in the Dock. If this is off, it opens the Start menu of Windows.",
        ),
        SettingsToggle::WindowsKey => (
            "Open Quayra with the Windows key",
            "Replaces the Start menu. Shortcuts such as Win+E still work.",
        ),
        SettingsToggle::TopBar => ("Show the top bar", ""),
        SettingsToggle::TopBarAutoHide => (
            "Hide the top bar when a window covers it",
            "Move the pointer to the top edge to bring it back.",
        ),
        SettingsToggle::AutoHide => (
            "Hide the Dock when a window covers it",
            "Move the pointer to the bottom edge to bring it back.",
        ),
        SettingsToggle::Magnification => ("Enlarge icons under the pointer", ""),
        SettingsToggle::Previews => ("Show window previews", ""),
        SettingsToggle::Indicators => ("Mark running apps", ""),
        SettingsToggle::Downloads => ("Downloads", ""),
        SettingsToggle::RecycleBin => ("Recycle Bin", ""),
        SettingsToggle::Clipboard => (
            "Keep clipboard history",
            "Encrypted on this PC. Skips what password managers mark as secret.",
        ),
        SettingsToggle::PrayerTimes => (
            "Prayer times",
            "Calculated offline with the Indonesian Kemenag method. Also shows the Islamic date.",
        ),
        SettingsToggle::PrayerReminders => (
            "Remind me of each prayer",
            "A notification when its time begins, and at imsak in Ramadan.",
        ),
        SettingsToggle::Holidays => (
            "Public holidays in Indonesia",
            "In red, with the joint leave days. Part of Quayra, so it works offline.",
        ),
        SettingsToggle::Weather => (
            "Weather",
            "Uses the internet. Sends a rounded location to open-meteo.com.",
        ),
        SettingsToggle::Agenda => (
            "Agenda",
            "Uses the internet. Reads the calendar address below.",
        ),
        SettingsToggle::DailyCheck => (
            "Look for a new version once a day",
            "Contacts api.github.com. If this is off, Quayra only looks when you ask.",
        ),
        SettingsToggle::ScreenTime => (
            "Record screen time",
            "App names and durations only, kept on this PC for 30 days.",
        ),
        SettingsToggle::Files => (
            "Search personal folders",
            "Desktop, Documents, Downloads, Pictures, Music, and Videos.",
        ),
    }
}

/// A symbol and the color of its tile, an index into `accents` in `tokens.slint`.
fn toggle_symbol(toggle: SettingsToggle) -> (&'static str, i32) {
    match toggle {
        SettingsToggle::Autostart => ("\u{e7e8}", 2),
        SettingsToggle::ReplaceTaskbar => ("\u{e8fc}", 4),
        SettingsToggle::HideOnFullscreen => ("\u{e740}", 5),
        SettingsToggle::Animations => ("\u{e768}", 6),
        SettingsToggle::Clock24h => ("\u{e823}", 4),
        SettingsToggle::ClockDate => ("\u{e787}", 1),
        SettingsToggle::FullScreenStart => ("\u{e740}", 0),
        SettingsToggle::StartButton | SettingsToggle::ShowStart => ("\u{e71d}", 4),
        SettingsToggle::WindowsKey => ("\u{e765}", 7),
        SettingsToggle::Clipboard => ("\u{e77f}", 3),
        SettingsToggle::Files => ("\u{e8b7}", 1),
        SettingsToggle::TopBar => ("\u{e90e}", 3),
        SettingsToggle::TopBarAutoHide => ("\u{e74a}", 5),
        SettingsToggle::AutoHide => ("\u{e74b}", 5),
        SettingsToggle::Magnification => ("\u{e8a3}", 4),
        SettingsToggle::LaunchBounce => ("\u{e74a}", 6),
        SettingsToggle::Previews => ("\u{e7c4}", 3),
        SettingsToggle::Indicators => ("\u{e7c1}", 0),
        SettingsToggle::Downloads => ("\u{e896}", 2),
        SettingsToggle::RecycleBin => ("\u{e74d}", 7),
        SettingsToggle::PrayerTimes => ("\u{e823}", 2),
        SettingsToggle::PrayerReminders => ("\u{ea8f}", 5),
        SettingsToggle::Holidays => ("\u{e787}", 6),
        SettingsToggle::Weather => ("\u{e753}", 3),
        SettingsToggle::Agenda => ("\u{e787}", 1),
        SettingsToggle::ScreenTime => ("\u{e916}", 2),
        SettingsToggle::DailyCheck => ("\u{e895}", 4),
    }
}

fn toggle_value(config: &AppConfig, toggle: SettingsToggle) -> bool {
    match toggle {
        SettingsToggle::Autostart => autostart::is_enabled(),
        _ => config_toggle(&mut config.clone(), toggle).is_some_and(|value| *value),
    }
}

/// The config field behind a toggle; `None` for the one that Windows keeps.
fn config_toggle(config: &mut AppConfig, toggle: SettingsToggle) -> Option<&mut bool> {
    Some(match toggle {
        SettingsToggle::Autostart => return None,
        SettingsToggle::HideOnFullscreen => &mut config.dock.hide_on_fullscreen,
        SettingsToggle::Animations => &mut config.general.animations,
        SettingsToggle::Clock24h => &mut config.top_bar.clock_24h,
        SettingsToggle::ClockDate => &mut config.top_bar.clock_date,
        SettingsToggle::FullScreenStart => &mut config.launcher.full_screen_start,
        SettingsToggle::LaunchBounce => &mut config.dock.launch_bounce,
        SettingsToggle::Clipboard => &mut config.clipboard.enabled,
        SettingsToggle::Files => &mut config.files.enabled,
        SettingsToggle::PrayerTimes => &mut config.calendar.prayer_times,
        SettingsToggle::PrayerReminders => &mut config.calendar.prayer_reminders,
        SettingsToggle::Holidays => &mut config.calendar.holidays,
        SettingsToggle::Weather => &mut config.calendar.weather,
        SettingsToggle::Agenda => &mut config.calendar.agenda,
        SettingsToggle::ScreenTime => &mut config.screen_time.enabled,
        SettingsToggle::DailyCheck => &mut config.updates.daily_check,
        SettingsToggle::ShowStart => &mut config.dock.show_start,
        SettingsToggle::StartButton => &mut config.launcher.start_button,
        SettingsToggle::WindowsKey => &mut config.launcher.windows_key,
        SettingsToggle::ReplaceTaskbar => &mut config.top_bar.hide_windows_taskbar,
        SettingsToggle::TopBar => &mut config.top_bar.enabled,
        SettingsToggle::TopBarAutoHide => &mut config.top_bar.auto_hide,
        SettingsToggle::AutoHide => &mut config.dock.auto_hide,
        SettingsToggle::Magnification => &mut config.dock.magnification,
        SettingsToggle::Previews => &mut config.dock.window_previews,
        SettingsToggle::Indicators => &mut config.dock.show_running_indicators,
        SettingsToggle::Downloads => &mut config.dock.show_downloads,
        SettingsToggle::RecycleBin => &mut config.dock.show_recycle_bin,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use slint::platform::Key;

    #[test]
    fn pressed_keys_become_shortcuts_that_can_be_registered() {
        let text = |key: &str, held| shortcut_text(key, held);
        let key = |key: Key| SharedString::from(key);
        assert_eq!(
            text(" ", [false, true, false, false]).as_deref(),
            Some("Alt+Space")
        );
        assert_eq!(
            text("v", [true, true, false, false]).as_deref(),
            Some("Ctrl+Alt+V")
        );
        assert_eq!(text(&key(Key::F9), [false; 4]).as_deref(), Some("F9"));
        assert_eq!(
            text(&key(Key::Return), [false, false, true, true]).as_deref(),
            Some("Shift+Win+Enter")
        );
        // These would take a letter away from every other app.
        assert_eq!(text("v", [false; 4]), None);
        assert_eq!(text("v", [false, false, true, false]), None);
        assert_eq!(text(&key(Key::Home), [true, false, false, false]), None);
    }
}
