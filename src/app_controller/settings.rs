use std::rc::Rc;

use slint::winit_030::WinitWindowAccessor;
use slint::{ComponentHandle, ModelRc, SharedString};

use crate::features::config::schema::{AppConfig, CornerAction, LocationConfig, TaskbarItem};
use crate::features::config::{load_or_init_config_at, save_config_at};
use crate::features::launcher::LauncherEffect;
use crate::features::location::CITIES;
use crate::os::windows::autostart;
use crate::os::windows::hwnd::extract_hwnd;
use crate::os::windows::window_ops::{open_task_view, switch_language};
use crate::os::windows::window_style::{attach_brand_window_icon, use_dark_title_bar};
use crate::{SettingsItemData, SettingsToggle, SettingsToggleData, TaskbarItemKind, ThemeTokens};

use super::AppController;

const ITEMS: [(TaskbarItem, &str); 14] = [
    (TaskbarItem::System, "Menu sistem"),
    (TaskbarItem::Foreground, "Nama aplikasi aktif"),
    (TaskbarItem::Activity, "Musik dan yang akan datang"),
    (TaskbarItem::Launcher, "Cari"),
    (TaskbarItem::TaskView, "Tampilan tugas"),
    (TaskbarItem::Tray, "Ikon tray"),
    (TaskbarItem::Shelf, "Rak file"),
    (TaskbarItem::Sensors, "Mikrofon dan kamera dipakai"),
    (TaskbarItem::Language, "Bahasa keyboard"),
    (TaskbarItem::Status, "Jaringan, volume, baterai"),
    (TaskbarItem::Weather, "Cuaca"),
    (TaskbarItem::Notifications, "Notifikasi"),
    (TaskbarItem::Settings, "Pengaturan Quayra"),
    (TaskbarItem::Clock, "Tanggal dan jam"),
];

fn item_kind(item: TaskbarItem) -> TaskbarItemKind {
    match item {
        TaskbarItem::System => TaskbarItemKind::System,
        TaskbarItem::Foreground => TaskbarItemKind::Foreground,
        TaskbarItem::Activity => TaskbarItemKind::Activity,
        TaskbarItem::Shelf => TaskbarItemKind::Shelf,
        TaskbarItem::Weather => TaskbarItemKind::Weather,
        TaskbarItem::Launcher => TaskbarItemKind::Launcher,
        TaskbarItem::TaskView => TaskbarItemKind::TaskView,
        TaskbarItem::Tray => TaskbarItemKind::Tray,
        TaskbarItem::Sensors => TaskbarItemKind::Sensors,
        TaskbarItem::Language => TaskbarItemKind::Language,
        TaskbarItem::Status => TaskbarItemKind::Status,
        TaskbarItem::Notifications => TaskbarItemKind::Notifications,
        TaskbarItem::Settings => TaskbarItemKind::Settings,
        TaskbarItem::Clock => TaskbarItemKind::Clock,
    }
}

const CORNER_ACTIONS: [(CornerAction, &str); 8] = [
    (CornerAction::None, "Tidak ada"),
    (CornerAction::Launcher, "Buka launcher"),
    (CornerAction::TaskView, "Tampilan tugas"),
    (CornerAction::ShowDesktop, "Tampilkan desktop"),
    (CornerAction::Notifications, "Notifikasi"),
    (CornerAction::Controls, "Kontrol cepat"),
    (CornerAction::Lock, "Kunci layar"),
    (CornerAction::Screenshot, "Cuplikan layar"),
];

const USAGE_PAGE: i32 = 5;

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
                    let corners = &mut config.corners;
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
            if let Some(ctrl) = weak.upgrade().filter(|_| page == USAGE_PAGE) {
                ctrl.show_screen_time();
            }
        });
        let weak = Rc::downgrade(self);
        window.on_usage_cleared(move || {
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
        let message = result.unwrap_or_else(|error| error);
        self.settings_window.set_feedback(message.into());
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
        self.taskbar_window.on_action(move |item, center| {
            if let Some(ctrl) = weak.upgrade() {
                match item {
                    TaskbarItemKind::Launcher => {
                        ctrl.close_flyout();
                        ctrl.toggle_launcher();
                    }
                    TaskbarItemKind::Settings => ctrl.show_settings(),
                    TaskbarItemKind::TaskView => open_task_view(),
                    TaskbarItemKind::Language => switch_language(),
                    TaskbarItemKind::Foreground | TaskbarItemKind::Sensors => {}
                    // Without its own tray, Quayra can only show the one Windows has.
                    TaskbarItemKind::Tray if ctrl.tray_host.borrow().is_none() => {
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
                let Some(&(item, _)) = ITEMS.get(index as usize) else {
                    return;
                };
                ctrl.update_settings(|config| {
                    let groups = [
                        &mut config.taskbar.left,
                        &mut config.taskbar.center,
                        &mut config.taskbar.right,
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
        let bar = &domain.config.taskbar;
        let groups = [&bar.left, &bar.center, &bar.right];
        let model = |items: &[TaskbarItem]| -> ModelRc<TaskbarItemKind> {
            let items: Vec<_> = items.iter().map(|item| item_kind(*item)).collect();
            ModelRc::from(items.as_slice())
        };
        self.taskbar_window.set_left_items(model(groups[0]));
        self.taskbar_window.set_center_items(model(groups[1]));
        self.taskbar_window.set_right_items(model(groups[2]));

        let rows: Vec<_> = ITEMS
            .iter()
            .map(|(item, label)| SettingsItemData {
                label: (*label).into(),
                position: groups
                    .iter()
                    .position(|group| group.contains(item))
                    .unwrap_or(3) as i32,
            })
            .collect();
        self.settings_window
            .set_items(ModelRc::from(rows.as_slice()));
        let toggles = |ids: &[SettingsToggle]| -> ModelRc<SettingsToggleData> {
            let rows: Vec<_> = ids
                .iter()
                .map(|id| SettingsToggleData {
                    id: *id,
                    label: toggle_text(*id).0.into(),
                    hint: toggle_text(*id).1.into(),
                    checked: toggle_value(&domain.config, *id),
                })
                .collect();
            ModelRc::from(rows.as_slice())
        };
        self.settings_window.set_general_toggles(toggles(&[
            SettingsToggle::Autostart,
            SettingsToggle::DarkMode,
            SettingsToggle::ReplaceTaskbar,
        ]));
        self.settings_window.set_start_toggles(toggles(&[
            SettingsToggle::ShowStart,
            SettingsToggle::WindowsKey,
        ]));
        self.settings_window
            .set_bar_toggles(toggles(&[SettingsToggle::TopBar]));
        self.settings_window.set_dock_toggles(toggles(&[
            SettingsToggle::AutoHide,
            SettingsToggle::Magnification,
            SettingsToggle::Previews,
            SettingsToggle::Indicators,
            SettingsToggle::Downloads,
            SettingsToggle::RecycleBin,
        ]));
        self.settings_window
            .set_launcher_toggles(toggles(&[SettingsToggle::Clipboard, SettingsToggle::Files]));
        self.settings_window.set_calendar_toggles(toggles(&[
            SettingsToggle::PrayerTimes,
            SettingsToggle::Weather,
            SettingsToggle::Agenda,
        ]));
        self.settings_window
            .set_usage_toggles(toggles(&[SettingsToggle::ScreenTime]));
        let city = &domain.config.location.city;
        let city = CITIES
            .iter()
            .position(|(name, ..)| name.eq_ignore_ascii_case(city));
        self.settings_window
            .set_city(city.map_or(-1, |index| index as i32));
        self.settings_window.set_has_feed(self.has_calendar_feed());
        let corners = &domain.config.corners;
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
        self.settings_window
            .set_launcher_hotkey(domain.config.general.hotkey.as_str().into());
        self.settings_window
            .set_clipboard_hotkey(domain.config.clipboard.hotkey.as_str().into());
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
    }

    pub(super) fn show_settings(self: &Rc<Self>) {
        self.sync_settings_view();
        let window = self.settings_window.window();
        if !window.has_winit_window() {
            let metrics = crate::os::windows::monitor::primary_monitor_metrics();
            let area = metrics.work_rect;
            let width = (820.0 * metrics.scale_factor).round() as i32;
            let height = (600.0 * metrics.scale_factor).round() as i32;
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
                let feedback = match autostart::set_enabled(enabled) {
                    Ok(()) => "Perubahan tersimpan".to_string(),
                    Err(error) => error,
                };
                self.sync_settings_view();
                self.settings_window.set_feedback(feedback.into());
            }
            SettingsToggle::DarkMode => {
                self.handle_launcher_effect(LauncherEffect::ToggleTheme);
                self.sync_settings_view();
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
                let (clipboard_changed, files_changed, day_changed) = {
                    let mut domain = self.domain.borrow_mut();
                    let changed = (
                        domain.config.clipboard != outcome.config.clipboard,
                        domain.config.files != outcome.config.files,
                        domain.config.calendar != outcome.config.calendar
                            || domain.config.location != outcome.config.location,
                    );
                    domain.config.calendar = outcome.config.calendar;
                    domain.config.location = outcome.config.location;
                    domain.config.screen_time = outcome.config.screen_time;
                    domain.config.corners = outcome.config.corners;
                    domain.config.taskbar = outcome.config.taskbar;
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
                self.update_taskbar_visibility();
                self.rebuild_dock();
                self.watch_foreground();
                self.settings_window
                    .set_feedback("Perubahan tersimpan".into());
            }
            Err(error) => {
                self.sync_settings_view();
                self.settings_window.set_feedback(error.into());
            }
        }
    }
}

/// Label and explanation.
fn toggle_text(toggle: SettingsToggle) -> (&'static str, &'static str) {
    match toggle {
        SettingsToggle::Autostart => ("Jalankan saat Windows menyala", ""),
        SettingsToggle::DarkMode => ("Mode gelap", ""),
        SettingsToggle::ReplaceTaskbar => (
            "Sembunyikan taskbar Windows",
            "Taskbar kembali saat Quayra ditutup.",
        ),
        SettingsToggle::ShowStart => ("Tampilkan tombol Start di Dock", ""),
        SettingsToggle::WindowsKey => (
            "Tombol Windows membuka Quayra",
            "Start Windows tidak muncul lagi. Kombinasi seperti Win+E tetap berfungsi.",
        ),
        SettingsToggle::TopBar => ("Tampilkan bar atas", ""),
        SettingsToggle::AutoHide => (
            "Sembunyikan Dock saat tertutup jendela",
            "Muncul lagi saat kursor menyentuh tepi bawah layar.",
        ),
        SettingsToggle::Magnification => ("Perbesar ikon di bawah kursor", ""),
        SettingsToggle::Previews => ("Pratinjau jendela", ""),
        SettingsToggle::Indicators => ("Indikator aplikasi terbuka", ""),
        SettingsToggle::Downloads => ("Tampilkan Downloads", ""),
        SettingsToggle::RecycleBin => ("Tampilkan Recycle Bin", ""),
        SettingsToggle::Clipboard => (
            "Simpan riwayat clipboard",
            "Hanya teks, terenkripsi di komputer ini. Teks rahasia dari password manager dilewati.",
        ),
        SettingsToggle::PrayerTimes => (
            "Jadwal sholat",
            "Dihitung di komputer ini dengan metode Kemenag, tanpa internet.",
        ),
        SettingsToggle::Weather => (
            "Cuaca",
            "Memakai internet: meminta cuaca ke open-meteo.com dengan lokasi yang dibulatkan.",
        ),
        SettingsToggle::Agenda => (
            "Agenda",
            "Memakai internet: membaca kalender dari alamat di bawah.",
        ),
        SettingsToggle::ScreenTime => (
            "Catat waktu layar",
            "Hanya nama aplikasi dan lamanya, di komputer ini, selama 30 hari.",
        ),
        SettingsToggle::Files => (
            "Cari file di folder pribadi",
            "Desktop, Documents, Downloads, Pictures, Music, dan Videos.",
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
        SettingsToggle::ReplaceTaskbar => &mut config.taskbar.hide_windows_taskbar,
        SettingsToggle::TopBar => &mut config.taskbar.enabled,
        SettingsToggle::AutoHide => &mut config.dock.auto_hide,
        SettingsToggle::Magnification => &mut config.dock.magnification,
        SettingsToggle::Previews => &mut config.dock.window_previews,
        SettingsToggle::Indicators => &mut config.dock.show_running_indicators,
        SettingsToggle::Downloads => &mut config.dock.show_downloads,
        SettingsToggle::RecycleBin => &mut config.dock.show_recycle_bin,
    })
}
