use std::path::Path;

use slint::{Model, ModelRc, SharedString};

use crate::os::traits::PlatformServices;
use crate::os::windows::window_tasks::list_window_tasks;
use crate::ui_bridge::dock_vm::compute_dock_logical_width;
use crate::ui_bridge::{extract_initial_glyph, rgba_icon_to_slint_image};
use crate::DockItemData;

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

    pub(super) fn refresh_dock_tasks(&self) {
        let mut domain = self.domain.borrow_mut();
        let tasks = self.window_tasks.borrow();
        let pins = domain.dock_model.pins();
        let mut rows: Vec<_> = self
            .dock_window
            .get_items()
            .iter()
            .take(pins.len())
            .collect();
        let mut groups = vec![Vec::new(); rows.len()];
        let pin_keys: Vec<_> = pins
            .iter()
            .map(|pin| app_key(Path::new(&pin.target)))
            .collect();
        let mut running_keys = Vec::new();
        let mut foreground = String::from("Desktop");

        for task in tasks.iter() {
            let key = task.executable.as_deref().and_then(app_key);
            let matching_pin = key
                .as_ref()
                .and_then(|key| pin_keys.iter().position(|pin| pin.as_ref() == Some(key)));
            let index = if let Some(index) = matching_pin {
                index
            } else {
                let identity = task
                    .executable
                    .as_deref()
                    .map(|path| path.to_string_lossy().to_lowercase())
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
                        .filter(|row| row.has_icon)
                        .map(|row| row.icon);
                    let icon = cached.or_else(|| {
                        let file = task.executable.as_deref().and_then(Path::to_str);
                        let icon = task
                            .id
                            .icon()
                            .or_else(|| file.and_then(|path| domain.platform.load_icon(path, 48)));
                        icon.map(|icon| rgba_icon_to_slint_image(&icon))
                    });
                    let name = application_name(task);
                    let index = rows.len();
                    rows.push(DockItemData {
                        initial: extract_initial_glyph(&name).into(),
                        name: name.into(),
                        has_icon: icon.is_some(),
                        icon: icon.unwrap_or_default(),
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
            if !row.has_icon {
                if let Some(icon) = group.iter().find_map(|task| task.id.icon()) {
                    row.icon = rgba_icon_to_slint_image(&icon);
                    row.has_icon = true;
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
        self.taskbar_window.set_foreground_app(foreground.into());
        let width = compute_dock_logical_width(rows.len(), domain.config.dock.icon_size_px);
        let width_changed = width != domain.dock_logical_width;
        domain.dock_logical_width = width;
        drop(domain);
        self.dock_window.set_items(ModelRc::from(rows.as_slice()));
        if width_changed {
            self.reposition_dock();
        }
    }

    pub(super) fn activate_running_dock_item(&self, index: usize) -> bool {
        let task = self
            .dock_task_groups
            .borrow()
            .get(index)
            .and_then(|tasks| tasks.first())
            .copied();
        if let Some(task) = task {
            task.activate();
            true
        } else {
            false
        }
    }
}

fn app_key(path: &Path) -> Option<String> {
    let name = path.file_stem()?.to_str()?.to_lowercase();
    Some(match name.as_str() {
        "wt" => "windowsterminal".to_string(),
        "calc" => "calculatorapp".to_string(),
        _ => name,
    })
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
    match name.to_ascii_lowercase().as_str() {
        "whatsapp.root" => return "WhatsApp".into(),
        "taskmgr" => return "Task Manager".into(),
        "windowsterminal" => return "Windows Terminal".into(),
        _ => {}
    }
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return task.title.clone();
    };
    first.to_uppercase().chain(chars).collect()
}
