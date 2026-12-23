use std::rc::Rc;

use slint::winit_030::WinitWindowAccessor;
use slint::{ComponentHandle, ModelRc};

use crate::features::config::schema::{AppConfig, TaskbarItem};
use crate::features::config::{load_or_init_config_at, save_config_at};
use crate::os::windows::window_ops::{open_notification_center, open_quick_settings};
use crate::{SettingsItemData, TaskbarItemKind, ThemeTokens};

use super::AppController;

const ITEMS: [(TaskbarItem, &str); 6] = [
    (TaskbarItem::Foreground, "Nama aplikasi aktif"),
    (TaskbarItem::Launcher, "Pencarian"),
    (TaskbarItem::Tray, "Ikon tray Windows"),
    (TaskbarItem::Status, "Jaringan, volume, baterai"),
    (TaskbarItem::Settings, "Pengaturan"),
    (TaskbarItem::Clock, "Jam"),
];

impl AppController {
    pub(super) fn wire_settings_callbacks(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.settings_window.on_size_edited(move |size| {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.update_settings(|config| config.dock.icon_size_px = size.max(0) as u32);
            }
        });
        let weak = Rc::downgrade(self);
        self.settings_window.on_margin_edited(move |margin| {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.update_settings(|config| config.dock.margin_bottom_px = margin);
            }
        });
        let weak = Rc::downgrade(self);
        self.taskbar_window.on_action(move |item| {
            if let Some(ctrl) = weak.upgrade() {
                match item {
                    TaskbarItemKind::Launcher => ctrl.toggle_launcher(),
                    TaskbarItemKind::Settings => ctrl.show_settings(),
                    TaskbarItemKind::Tray => ctrl.toggle_taskbar_peek(),
                    TaskbarItemKind::Status => open_quick_settings(),
                    TaskbarItemKind::Clock => open_notification_center(),
                    TaskbarItemKind::Foreground => {}
                }
            }
        });

        let weak = Rc::downgrade(self);
        self.settings_window.on_taskbar_toggled(move |enabled| {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.update_settings(|config| config.taskbar.enabled = enabled);
            }
        });

        let weak = Rc::downgrade(self);
        self.settings_window.on_indicators_toggled(move |enabled| {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.update_settings(|config| config.dock.show_running_indicators = enabled);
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
            let items: Vec<_> = items
                .iter()
                .map(|item| match item {
                    TaskbarItem::Foreground => TaskbarItemKind::Foreground,
                    TaskbarItem::Launcher => TaskbarItemKind::Launcher,
                    TaskbarItem::Settings => TaskbarItemKind::Settings,
                    TaskbarItem::Tray => TaskbarItemKind::Tray,
                    TaskbarItem::Status => TaskbarItemKind::Status,
                    TaskbarItem::Clock => TaskbarItemKind::Clock,
                })
                .collect();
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
        self.settings_window.set_taskbar_enabled(bar.enabled);
        self.settings_window
            .set_icon_size(domain.config.dock.icon_size() as i32);
        self.settings_window
            .set_edge_margin(domain.config.dock.margin_bottom_px);
        self.settings_window
            .set_dock_indicators(domain.config.dock.show_running_indicators);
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
            let width = (600.0 * metrics.scale_factor).round() as i32;
            let height = (512.0 * metrics.scale_factor).round() as i32;
            window.set_position(slint::PhysicalPosition::new(
                area.x + (area.width - width).max(0) / 2,
                area.y + (area.height - height).max(0) / 2,
            ));
        }
        if self.settings_window.show().is_ok() {
            let weak = self.settings_window.as_weak();
            let _ = slint::spawn_local(async move {
                if let Some(settings) = weak.upgrade() {
                    if let Ok(window) = settings.window().winit_window().await {
                        window.focus_window();
                    }
                }
            });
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
                {
                    let mut domain = self.domain.borrow_mut();
                    domain.config.taskbar = outcome.config.taskbar;
                    domain.config.dock = outcome.config.dock;
                }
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
