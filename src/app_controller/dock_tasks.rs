use std::path::Path;
use std::rc::Rc;

use slint::{Model, ModelRc, SharedString};

use crate::features::config::schema::PinConfig;
use crate::features::dock::{ungroup, ResolvedPin};
use crate::os::traits::PlatformServices;
use crate::os::windows::process::{aliased_app_id, packaged_app_id};
use crate::os::windows::window_ops::empty_recycle_bin;
use crate::os::windows::window_tasks::list_window_tasks;
use crate::ui_bridge::dock_vm::{dock_extras, dock_icon_sizes, sync_dock_items};
use crate::ui_bridge::{extract_initial_glyph, icon_model};
use crate::{DockAction, DockItemData};

use super::{AppController, WindowTask, WindowTaskId};

impl AppController {
    pub(super) fn refresh_window_tasks(&self) {
        let mut previous = self.window_tasks.borrow_mut();
        let tasks = list_window_tasks(&previous);
        if *previous != tasks {
            *previous = tasks;
            drop(previous);
            self.refresh_dock_tasks();
        }
    }

    fn window_icons(&self, task: &WindowTask, sizes: &[u32]) -> ModelRc<slint::Image> {
        let icons: Vec<_> = task
            .icon()
            .map(|icon| sizes.iter().map(|size| icon.resized(*size)).collect())
            .unwrap_or_default();
        icon_model(&icons)
    }

    pub(super) fn refresh_dock_tasks(&self) {
        let mut domain = self.domain.borrow_mut();
        let sizes = dock_icon_sizes(&domain.config.dock, self.scale.get());
        let tasks = self.window_tasks.borrow();
        let pins = domain.dock_model.pins();
        let mut rows: Vec<_> = self
            .dock_window
            .get_items()
            .iter()
            .take(pins.len())
            .collect();
        let mut groups = vec![Vec::new(); rows.len()];
        let pin_keys: Vec<_> = pins.iter().map(pin_keys).collect();
        let mut running_keys = Vec::new();
        let mut foreground = String::from("Desktop");

        for task in tasks.iter() {
            let keys = task_keys(task);
            let matching_pin = pin_keys
                .iter()
                .position(|pin| pin.iter().any(|key| keys.contains(key)));
            let index = if let Some(index) = matching_pin {
                index
            } else {
                let identity = task
                    .launch_target()
                    .map(|target| target.to_lowercase())
                    .unwrap_or_else(|| task.id.process_id().to_string());
                let group = running_keys
                    .iter()
                    .position(|existing| existing == &identity);
                if let Some(group) = group {
                    pin_keys.len() + group
                } else {
                    running_keys.push(identity);
                    let old_groups = self.dock_task_groups.borrow();
                    let cached = old_groups
                        .iter()
                        .position(|group| group.contains(&task.id))
                        .and_then(|index| self.dock_window.get_items().row_data(index))
                        .map(|row| row.icons)
                        .filter(|icons| icons.row_count() > 0);
                    let icons = cached.unwrap_or_else(|| self.window_icons(task, &sizes));
                    let name = task
                        .app_id
                        .as_ref()
                        .and_then(|_| task.launch_target())
                        .and_then(|target| domain.launcher_state.app_name(&target))
                        .map_or_else(|| application_name(task), str::to_string);
                    let index = rows.len();
                    rows.push(DockItemData {
                        initial: extract_initial_glyph(&name).into(),
                        name: name.into(),
                        icons,
                        starts_group: rows.len() == pins.len() && !pins.is_empty(),
                        ..Default::default()
                    });
                    groups.push(Vec::new());
                    index
                }
            };

            if task.active {
                foreground = rows[index].name.to_string();
            }
            groups[index].push(task);
        }

        for (row, group) in rows.iter_mut().zip(&mut groups) {
            if row.icons.row_count() == 0 {
                if let Some(task) = group.first() {
                    row.icons = self.window_icons(task, &sizes);
                }
            }
            group.sort_by_key(|task| !task.active);
            row.running = domain.config.dock.show_running_indicators && !group.is_empty();
            row.active =
                domain.config.dock.show_running_indicators && group.iter().any(|task| task.active);
            let titles: Vec<SharedString> = group
                .iter()
                .map(|task| task.title.as_str().into())
                .collect();
            row.windows = ModelRc::from(titles.as_slice());
        }

        *self.dock_task_groups.borrow_mut() = groups
            .iter()
            .map(|group| group.iter().map(|task| task.id).collect())
            .collect::<Vec<Vec<WindowTaskId>>>();
        self.taskbar_window
            .set_foreground_app(foreground.as_str().into());
        let count_changed = rows.len() != domain.dock_item_count;
        domain.dock_item_count = rows.len();
        drop(domain);
        let app = if foreground == "Desktop" {
            ""
        } else {
            &foreground
        };
        self.count_screen_time(Some(app));
        sync_dock_items(&self.dock_window, rows);
        if count_changed {
            self.reposition_dock();
        }
    }

    pub(super) fn activate_running_dock_item(&self, index: usize) -> bool {
        self.close_previews();
        let task = self
            .dock_task_groups
            .borrow()
            .get(index)
            .and_then(|tasks| tasks.first())
            .copied();
        let Some(task) = task else {
            return false;
        };
        if task.is_foreground() {
            task.minimize();
        } else {
            task.activate();
        }
        true
    }

    pub(super) fn run_dock_action(self: &Rc<Self>, index: i32, action: DockAction) {
        match action {
            DockAction::OpenNew => self.launch_dock_item(index as usize),
            DockAction::TogglePin => self.toggle_pin(index as usize),
            DockAction::Ungroup => self.edit_pins(|pins| ungroup(pins, index as usize)),
            DockAction::CloseWindows => {
                let group = self.dock_task_groups.borrow().get(index as usize).cloned();
                for task in group.into_iter().flatten() {
                    task.close();
                }
            }
            DockAction::EmptyTrash => {
                // Windows asks for confirmation in its own dialog, which must not block the UI.
                std::thread::spawn(empty_recycle_bin);
            }
            DockAction::OpenSettings => self.show_settings(),
            DockAction::HideStart => self.update_settings(|config| config.dock.show_start = false),
            DockAction::Quit => {
                let _ = slint::quit_event_loop();
            }
        }
    }

    pub(super) fn launch_dock_item(self: &Rc<Self>, index: usize) {
        let result = {
            let domain = self.domain.borrow();
            if index < domain.dock_model.pins().len() {
                domain.dock_model.launch_pin(index, &domain.platform)
            } else if let Some((_, target)) = self.running_app(index) {
                domain.platform.launch_target(&target, "", "")
            } else {
                Ok(())
            }
        };
        self.report_launch(result);
    }

    pub(super) fn open_dock_extra(self: &Rc<Self>, index: usize) {
        let result = {
            let domain = self.domain.borrow();
            match dock_extras(&domain.config.dock).get(index) {
                Some(extra) => domain.platform.launch_target(extra.target(), "", ""),
                None => Ok(()),
            }
        };
        self.report_launch(result);
    }

    pub(super) fn report_launch(self: &Rc<Self>, result: Result<(), String>) {
        if let Err(error) = result {
            self.domain
                .borrow_mut()
                .launcher_state
                .set_banner(Some(error));
            self.show_launcher();
        }
    }

    /// Name and launch target of an unpinned running app shown at `index`.
    fn running_app(&self, index: usize) -> Option<(String, String)> {
        let name = self.dock_window.get_items().row_data(index)?.name;
        let groups = self.dock_task_groups.borrow();
        let id = groups.get(index)?.first()?;
        let tasks = self.window_tasks.borrow();
        let task = tasks.iter().find(|task| task.id == *id)?;
        Some((name.to_string(), task.launch_target()?))
    }

    fn toggle_pin(self: &Rc<Self>, index: usize) {
        let pinned = self.domain.borrow().config.dock.pins.get(index).cloned();
        if let Some(pin) = pinned {
            self.update_settings(|config| config.dock.pins.retain(|other| *other != pin));
        } else if let Some((name, target)) = self.running_app(index) {
            // Some installers put the version in the path, so keep the Start Menu entry as backup.
            let fallback_target = self
                .domain
                .borrow()
                .launcher_state
                .app_target(&name)
                .filter(|other| *other != target)
                .map(str::to_string);
            self.update_settings(|config| {
                config.dock.pins.push(PinConfig {
                    fallback_target,
                    ..PinConfig::new(&name, &target)
                })
            });
        }
    }

    /// Applies `edit` to the pins, unless the file changed since they were loaded and the
    /// positions may mean something else by now.
    pub(super) fn edit_pins(self: &Rc<Self>, edit: impl FnOnce(&mut Vec<PinConfig>)) {
        let shown = self.domain.borrow().config.dock.pins.clone();
        self.update_settings(|config| {
            if config.dock.pins == shown {
                edit(&mut config.dock.pins);
            }
        });
    }

    fn windows_of(&self, pin: &ResolvedPin) -> Vec<WindowTaskId> {
        let keys = pin_keys(pin);
        let tasks = self.window_tasks.borrow();
        let mut windows: Vec<_> = tasks
            .iter()
            .filter(|task| task_keys(task).iter().any(|key| keys.contains(key)))
            .collect();
        windows.sort_by_key(|task| !task.active);
        windows.iter().map(|task| task.id).collect()
    }

    pub(super) fn is_pin_running(&self, pin: &ResolvedPin) -> bool {
        !self.windows_of(pin).is_empty()
    }

    pub(super) fn activate_folder_item(self: &Rc<Self>, folder: usize, item: usize) {
        let pin = {
            let domain = self.domain.borrow();
            let folder = domain.dock_model.pins().get(folder);
            folder.and_then(|folder| folder.items.get(item)).cloned()
        };
        let Some(pin) = pin else { return };
        if let Some(window) = self.windows_of(&pin).first() {
            window.activate();
            return;
        }
        let result =
            self.domain
                .borrow()
                .platform
                .launch_target(&pin.target, &pin.args, &pin.working_dir);
        self.report_launch(result);
    }

    pub(super) fn move_pin(self: &Rc<Self>, from: usize, to: usize) {
        self.edit_pins(|pins| {
            if from < pins.len() {
                let pin = pins.remove(from);
                pins.insert(to.min(pins.len()), pin);
            }
        });
    }
}

/// A folder answers to all of its applications.
fn pin_keys(pin: &ResolvedPin) -> Vec<String> {
    if pin.items.is_empty() {
        target_keys(&pin.target)
    } else {
        pin.items.iter().flat_map(pin_keys).collect()
    }
}

/// Lowercase identities a pin answers to: its packaged app id and its executable name.
fn target_keys(target: &str) -> Vec<String> {
    if let Some(id) = packaged_app_id(target) {
        return vec![id.to_lowercase()];
    }
    aliased_app_id(target)
        .map(str::to_lowercase)
        .into_iter()
        .chain(executable_key(Path::new(target)))
        .collect()
}

fn task_keys(task: &WindowTask) -> Vec<String> {
    task.app_id
        .as_ref()
        .map(|id| id.to_lowercase())
        .into_iter()
        .chain(task.executable.as_deref().and_then(executable_key))
        .collect()
}

fn executable_key(path: &Path) -> Option<String> {
    Some(path.file_stem()?.to_str()?.to_lowercase())
}

fn application_name(task: &WindowTask) -> String {
    let Some(name) = task
        .executable
        .as_deref()
        .and_then(Path::file_stem)
        .and_then(|name| name.to_str())
    else {
        return task.title.clone();
    };
    if name.eq_ignore_ascii_case("taskmgr") {
        return "Task Manager".into();
    }
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return task.title.clone();
    };
    first.to_uppercase().chain(chars).collect()
}
