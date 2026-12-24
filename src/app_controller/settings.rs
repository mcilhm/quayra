use std::rc::Rc;

use slint::winit_030::WinitWindowAccessor;
use slint::{ComponentHandle, Model, ModelRc, SharedString};

use crate::features::config::schema::{AppConfig, BarItem, CornerAction, LocationConfig};
use crate::features::config::{load_or_init_config_at, save_config_at};
use crate::features::launcher::LauncherEffect;
use crate::features::location::CITIES;
use crate::os::windows::autostart;
use crate::os::windows::hwnd::extract_hwnd;
use crate::os::windows::window_ops::{open_task_view, switch_language};
use crate::os::windows::window_style::{attach_brand_window_icon, use_dark_title_bar};
use crate::{
    BarItemKind, BarSampleData, DockSampleData, SettingsItemData, SettingsToggle,
    SettingsToggleData, ThemeTokens,
};

use crate::ui_bridge::update_rows;

use super::AppController;

/// Item, label, and symbol.
const ITEMS: [(BarItem, &str, &str); 14] = [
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
    (CornerAction::Launcher, "Open launcher"),
    (CornerAction::TaskView, "Task View"),
    (CornerAction::ShowDesktop, "Show desktop"),
    (CornerAction::Notifications, "Notifications"),
    (CornerAction::Controls, "Quick controls"),
    (CornerAction::Lock, "Lock"),
    (CornerAction::Screenshot, "Take a screenshot"),
];

const SCREEN_TIME_PAGE: i32 = 5;
const DOCK_SAMPLES: usize = 7;

/// "Alt+Space" as separate keys.
fn keys(shortcut: &str) -> ModelRc<SharedString> {
    let keys: Vec<SharedString> = shortcut.split('+').map(|key| key.trim().into()).collect();
    ModelRc::from(keys.as_slice())
}

impl AppController {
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
                ctrl.update_settings(|config| {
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
                ctrl.update_settings(|config| {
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
            if let Some(ctrl) = weak.upgrade().filter(|_| page == SCREEN_TIME_PAGE) {
                ctrl.show_screen_time();
            }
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
            self.update_settings(|config| config.calendar.agenda = has_feed);
        }
        self.sync_settings_view();
        self.show_feedback(result);
    }

    pub(super) fn wire_settings_callbacks(self: &Rc<Self>) {
        self.wire_extra_settings();
        let weak = Rc::downgrade(self);
        self.settings_window.on_size_edited(move |slider, size| {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.update_settings(|config| {
                    let dock = &mut config.dock;
                    match slider {
                        0 => dock.icon_size_px = size.max(0) as u32,
                        1 => dock.magnified_size_px = size.max(0) as u32,
                        _ => dock.margin_bottom_px = size,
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
                ctrl.update_settings(|config| {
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
                .map(|id| SettingsToggleData {
                    id: *id,
                    label: toggle_text(*id).0.into(),
                    hint: toggle_text(*id).1.into(),
                    checked: toggle_value(&domain.config, *id),
                })
                .collect();
            update_rows(current, rows)
        };
        window.set_general_toggles(toggles(
            window.get_general_toggles(),
            &[
                SettingsToggle::Autostart,
                SettingsToggle::ReplaceTaskbar,
                SettingsToggle::WindowsKey,
            ],
        ));
        window.set_bar_toggles(toggles(
            window.get_bar_toggles(),
            &[SettingsToggle::TopBar, SettingsToggle::TopBarAutoHide],
        ));
        window.set_dock_toggles(toggles(
            window.get_dock_toggles(),
            &[
                SettingsToggle::AutoHide,
                SettingsToggle::Magnification,
                SettingsToggle::Previews,
                SettingsToggle::Indicators,
            ],
        ));
        window.set_dock_contents(toggles(
            window.get_dock_contents(),
            &[
                SettingsToggle::ShowStart,
                SettingsToggle::Downloads,
                SettingsToggle::RecycleBin,
            ],
        ));
        let samples = |items: &[BarItem]| -> ModelRc<BarSampleData> {
            let samples: Vec<_> = items.iter().map(|item| self.bar_sample(*item)).collect();
            ModelRc::from(samples.as_slice())
        };
        window.set_bar_left(samples(groups[0]));
        window.set_bar_center(samples(groups[1]));
        window.set_bar_right(samples(groups[2]));
        window.set_bar_shown(bar.enabled);
        window.set_magnifies(domain.config.dock.magnification);
        window.set_launcher_toggles(toggles(
            window.get_launcher_toggles(),
            &[SettingsToggle::Clipboard, SettingsToggle::Files],
        ));
        window.set_calendar_toggles(toggles(
            window.get_calendar_toggles(),
            &[
                SettingsToggle::PrayerTimes,
                SettingsToggle::Weather,
                SettingsToggle::Agenda,
            ],
        ));
        window.set_screen_time_toggles(toggles(
            window.get_screen_time_toggles(),
            &[SettingsToggle::ScreenTime],
        ));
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
        self.settings_window
            .global::<ThemeTokens>()
            .set_dark_mode(domain.config.general.theme.is_dark());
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
                ("", clock.rsplit(' ').next().unwrap_or_default().into())
            }
            _ => (glyph, SharedString::default()),
        };
        BarSampleData {
            glyph: glyph.into(),
            text,
            is_logo: item == BarItem::System,
            is_strong: item == BarItem::Foreground,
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
    }

    fn show_feedback(&self, result: Result<String, String>) {
        self.settings_window.set_feedback_is_error(result.is_err());
        let text = result.unwrap_or_else(|error| error);
        self.settings_window.set_feedback(text.into());
    }

    pub(super) fn show_settings(self: &Rc<Self>) {
        self.sync_settings_view();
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
            let dark = self.domain.borrow().config.general.theme.is_dark();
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
            SettingsToggle::DarkMode => {
                let is_dark = self.domain.borrow().config.general.theme.is_dark();
                if enabled != is_dark {
                    self.handle_launcher_effect(LauncherEffect::ToggleTheme);
                    self.sync_settings_view();
                }
            }
            _ => self.update_settings(|config| {
                if let Some(value) = config_toggle(config, toggle) {
                    *value = enabled;
                }
            }),
        }
    }

    pub(super) fn update_settings(self: &Rc<Self>, edit: impl FnOnce(&mut AppConfig)) {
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
                let (clipboard_changed, files_changed, dock_changed, day_changed) = {
                    let mut domain = self.domain.borrow_mut();
                    let changed = (
                        domain.config.clipboard != outcome.config.clipboard,
                        domain.config.files != outcome.config.files,
                        domain.config.dock != outcome.config.dock,
                        domain.config.calendar != outcome.config.calendar
                            || domain.config.location != outcome.config.location,
                    );
                    domain.config.calendar = outcome.config.calendar;
                    domain.config.location = outcome.config.location;
                    domain.config.screen_time = outcome.config.screen_time;
                    domain.config.hot_corners = outcome.config.hot_corners;
                    domain.config.top_bar = outcome.config.top_bar;
                    domain.config.dock = outcome.config.dock;
                    domain.config.clipboard = outcome.config.clipboard;
                    domain.config.files = outcome.config.files;
                    domain.config.launcher = outcome.config.launcher;
                    changed
                };
                if clipboard_changed {
                    self.apply_launcher_config();
                    let error = self.rebind_hotkeys();
                    self.domain.borrow_mut().launcher_state.set_banner(error);
                }
                if files_changed {
                    self.rescan_index();
                }
                if day_changed {
                    self.restart_day_info();
                }
                self.sync_screen_time();
                self.sync_corners();
                self.sync_windows_key();
                self.sync_settings_view();
                self.sync_windows_taskbar();
                self.update_top_bar_visibility();
                // Loading every icon again takes long enough to notice.
                if dock_changed {
                    self.rebuild_dock();
                } else {
                    self.reposition_dock();
                }
                self.watch_foreground();
                self.show_feedback(Ok("Changes saved".to_string()));
            }
            Err(error) => {
                self.sync_settings_view();
                self.show_feedback(Err(error));
            }
        }
    }
}

/// Label and explanation.
fn toggle_text(toggle: SettingsToggle) -> (&'static str, &'static str) {
    match toggle {
        SettingsToggle::Autostart => ("Start with Windows", ""),
        SettingsToggle::DarkMode => ("Dark mode", ""),
        SettingsToggle::ReplaceTaskbar => (
            "Hide the Windows taskbar",
            "It comes back when you quit Quayra.",
        ),
        SettingsToggle::ShowStart => ("Start button", ""),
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
            "Calculated offline with the Indonesian Kemenag method.",
        ),
        SettingsToggle::Weather => (
            "Weather",
            "Uses the internet. Sends a rounded location to open-meteo.com.",
        ),
        SettingsToggle::Agenda => (
            "Agenda",
            "Uses the internet. Reads the calendar address below.",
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

fn toggle_value(config: &AppConfig, toggle: SettingsToggle) -> bool {
    match toggle {
        SettingsToggle::Autostart => autostart::is_enabled(),
        SettingsToggle::DarkMode => config.general.theme.is_dark(),
        _ => config_toggle(&mut config.clone(), toggle).is_some_and(|value| *value),
    }
}

/// The config field behind a toggle; `None` for the ones stored elsewhere.
fn config_toggle(config: &mut AppConfig, toggle: SettingsToggle) -> Option<&mut bool> {
    Some(match toggle {
        SettingsToggle::Autostart | SettingsToggle::DarkMode => return None,
        SettingsToggle::Clipboard => &mut config.clipboard.enabled,
        SettingsToggle::Files => &mut config.files.enabled,
        SettingsToggle::PrayerTimes => &mut config.calendar.prayer_times,
        SettingsToggle::Weather => &mut config.calendar.weather,
        SettingsToggle::Agenda => &mut config.calendar.agenda,
        SettingsToggle::ScreenTime => &mut config.screen_time.enabled,
        SettingsToggle::ShowStart => &mut config.dock.show_start,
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
