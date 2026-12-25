//! Start: all apps on the whole screen, over a blurred copy of the wallpaper.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use slint::{Image, Model, Rgb8Pixel, SharedPixelBuffer, VecModel};

use crate::features::config::schema::PinConfig;
use crate::os::traits::{IndexedApp, RgbaIcon};
use crate::os::windows::icons::extract_icon;
use crate::os::windows::monitor::MonitorMetrics;
use crate::os::windows::process::rest_in_background;
use crate::os::windows::shortcuts::resolve_shortcut;
use crate::os::windows::wallpaper::{self, Blurred};
use crate::ui_bridge::{extract_initial_glyph, physical_size, rgba_icon_to_slint_image};
use crate::{BarItemKind, StartAppData};

use super::{on_ui_thread, AppController};

/// Matches `app_grid.slint`.
const ICON_SIZE: f64 = 52.0;
/// Icons arrive on screen in groups, not one by one.
const ICON_BATCH: usize = 24;

#[derive(Default)]
pub(super) struct StartState {
    apps: Rc<VecModel<StartAppData>>,
    /// By icon source. Drawn once in the size of the grid, about 20 KB each.
    icons: RefCell<HashMap<String, Option<Image>>>,
    is_loading: Cell<bool>,
    wallpaper: RefCell<Option<Blurred>>,
}

/// Whether the Dock already holds this app.
fn is_pin_of(pin: &PinConfig, app: &IndexedApp) -> bool {
    pin.items.is_empty()
        && (pin.name.eq_ignore_ascii_case(&app.name)
            || pin.target.eq_ignore_ascii_case(&app.launch_path))
}

impl AppController {
    pub(super) fn wire_start_callbacks(self: &Rc<Self>) {
        let window = &self.launcher_window;
        window.set_apps(self.start.apps.clone().into());
        let weak = Rc::downgrade(self);
        window.on_app_activated(move |index| {
            let Some(ctrl) = weak.upgrade() else { return };
            let effect = {
                let mut dom = ctrl.domain.borrow_mut();
                let dom = &mut *dom;
                dom.launcher_state.launch_app(index as usize, &dom.platform)
            };
            ctrl.refresh_launcher_view();
            ctrl.handle_launcher_effect(effect);
        });
        let weak = Rc::downgrade(self);
        window.on_app_pin_toggled(move |index| {
            // The menu that was clicked belongs to a row that changes now.
            let weak = weak.clone();
            slint::Timer::single_shot(std::time::Duration::ZERO, move || {
                if let Some(ctrl) = weak.upgrade() {
                    ctrl.toggle_app_pin(index as usize);
                }
            });
        });
        let weak = Rc::downgrade(self);
        window.on_dismissed(move || {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.hide_launcher();
            }
        });
        let weak = Rc::downgrade(self);
        window.on_settings_requested(move || {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.hide_launcher();
                ctrl.show_settings();
            }
        });
        let weak = Rc::downgrade(self);
        window.on_power_requested(move || {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.open_page_of(BarItemKind::System);
            }
        });
    }

    fn has_full_screen_start(&self) -> bool {
        self.domain.borrow().config.launcher.full_screen_start
    }

    /// The Quayra button, the Windows key, and the hot corner. The shortcut opens the search.
    pub(super) fn toggle_start(self: &Rc<Self>) {
        let full_screen = self.has_full_screen_start();
        if self.launcher_visible.get() && self.start_is_open() == full_screen {
            self.hide_launcher();
        } else {
            self.open_launcher(full_screen);
        }
    }

    pub(super) fn start_is_open(&self) -> bool {
        self.launcher_visible.get() && self.launcher_window.get_is_start()
    }

    /// Everything Start shows, before its window appears.
    pub(super) fn prepare_start(&self, metrics: &MonitorMetrics) {
        let window = &self.launcher_window;
        let screen = metrics.monitor_rect;
        window.set_screen_width((f64::from(screen.width) / metrics.scale_factor) as f32);
        window.set_screen_height((f64::from(screen.height) / metrics.scale_factor) as f32);
        window.set_backdrop(self.backdrop_image(screen.width as u32, screen.height as u32));
        // The pins may have changed since the last time.
        self.sync_start_apps();
        window.invoke_reset_grid();
    }

    fn backdrop_image(&self, width: u32, height: u32) -> Image {
        // The colors of `surface` in `tokens.slint`.
        let base = if self.is_dark() {
            [0x1c, 0x1d, 0x20]
        } else {
            [0xf6, 0xf5, 0xf3]
        };
        let wallpaper = self.start.wallpaper.borrow();
        let Some(wallpaper) = wallpaper.as_ref() else {
            return Image::default();
        };
        let mut buffer = SharedPixelBuffer::<Rgb8Pixel>::new(width, height);
        let bytes = buffer.make_mut_bytes();
        wallpaper.draw(base, width as usize, height as usize, bytes);
        Image::from_rgb8(buffer)
    }

    /// Reads and blurs the wallpaper once; opening Start only has to enlarge the result.
    pub(super) fn read_wallpaper(&self) {
        if !self.has_full_screen_start() {
            *self.start.wallpaper.borrow_mut() = None;
            return;
        }
        std::thread::spawn(|| {
            let blurred = wallpaper::current().and_then(|path| Blurred::read(&path));
            on_ui_thread(|ctrl| *ctrl.start.wallpaper.borrow_mut() = blurred);
        });
    }

    /// Fills the grid from the index of apps and the pins of the Dock.
    pub(super) fn sync_start_apps(&self) {
        let rows: Vec<StartAppData> = {
            let dom = self.domain.borrow();
            let icons = self.start.icons.borrow();
            let pins = &dom.config.dock.pins;
            dom.launcher_state
                .apps()
                .iter()
                .map(|app| {
                    let icon = icons.get(&app.icon_source).cloned().flatten();
                    StartAppData {
                        name: app.name.as_str().into(),
                        initial: extract_initial_glyph(&app.name).into(),
                        has_icon: icon.is_some(),
                        icon: icon.unwrap_or_default(),
                        pinned: pins.iter().any(|pin| is_pin_of(pin, app)),
                    }
                })
                .collect()
        };
        if self.start.apps.iter().ne(rows.iter().cloned()) {
            self.start.apps.set_vec(rows);
        }
    }

    /// Reads the icons Start does not have yet, ahead of time and with the lowest priority.
    pub(super) fn load_start_icons(self: &Rc<Self>) {
        if !self.has_full_screen_start() {
            // Turned off, so give the memory back.
            self.start.icons.borrow_mut().clear();
            self.start.apps.clear();
            return;
        }
        self.sync_start_apps();
        let missing: Vec<String> = {
            let dom = self.domain.borrow();
            let icons = self.start.icons.borrow();
            let sources = dom.launcher_state.apps().iter();
            sources
                .map(|app| app.icon_source.clone())
                .filter(|source| !icons.contains_key(source))
                .collect()
        };
        if missing.is_empty() || self.start.is_loading.replace(true) {
            return;
        }
        let scale = self.scale.get();
        let size = physical_size(ICON_SIZE, scale);
        std::thread::spawn(move || {
            rest_in_background();
            for sources in missing.chunks(ICON_BATCH) {
                let batch: Vec<(String, Option<RgbaIcon>)> = sources
                    .iter()
                    .map(|source| {
                        let icon = extract_icon(source).map(|icon| icon.resized(size));
                        (source.clone(), icon)
                    })
                    .collect();
                on_ui_thread(move |ctrl| ctrl.start_icons_arrived(batch, scale));
            }
            on_ui_thread(|ctrl| {
                ctrl.start.is_loading.set(false);
                // The apps or the scale may have changed in the meantime.
                ctrl.load_start_icons();
            });
        });
    }

    fn start_icons_arrived(&self, batch: Vec<(String, Option<RgbaIcon>)>, scale: f64) {
        if self.scale.get() != scale || !self.has_full_screen_start() {
            return;
        }
        let mut icons = self.start.icons.borrow_mut();
        for (source, icon) in batch {
            icons.insert(source, icon.as_ref().map(rgba_icon_to_slint_image));
        }
        drop(icons);
        self.show_start_icons();
    }

    /// Changes only the rows that got an icon, so a menu that is open keeps its row.
    fn show_start_icons(&self) {
        let dom = self.domain.borrow();
        let icons = self.start.icons.borrow();
        let apps = &self.start.apps;
        for (index, app) in dom.launcher_state.apps().iter().enumerate() {
            let Some(mut row) = apps.row_data(index).filter(|row| !row.has_icon) else {
                continue;
            };
            if let Some(Some(icon)) = icons.get(&app.icon_source) {
                row.icon = icon.clone();
                row.has_icon = true;
                apps.set_row_data(index, row);
            }
        }
    }

    /// Icons for another scale have another size.
    pub(super) fn forget_start_icons(&self) {
        self.start.icons.borrow_mut().clear();
        self.start.apps.clear();
    }

    fn toggle_app_pin(self: &Rc<Self>, index: usize) {
        let app = self
            .domain
            .borrow()
            .launcher_state
            .apps()
            .get(index)
            .cloned();
        let Some(app) = app else { return };
        let _ = self.update_settings(|config| {
            let pins = &mut config.dock.pins;
            let count = pins.len();
            pins.retain(|pin| !is_pin_of(pin, &app));
            if pins.len() == count {
                pins.push(pin_for(&app));
            }
        });
        self.sync_start_apps();
    }
}

/// Windows of an app are recognized by its program, so the Dock needs that and not the entry
/// in the Start menu.
fn pin_for(app: &IndexedApp) -> PinConfig {
    match resolve_shortcut(&app.launch_path) {
        Some(shortcut) => PinConfig {
            args: shortcut.args,
            working_dir: shortcut.working_dir,
            fallback_target: Some(app.launch_path.clone()),
            ..PinConfig::new(&app.name, &shortcut.target)
        },
        None => PinConfig::new(&app.name, &app.launch_path),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_app_counts_as_pinned_by_its_name_or_target_but_not_as_a_folder() {
        let app = IndexedApp {
            name: "Notepad".into(),
            subtitle: String::new(),
            launch_path: "C:\\Start\\Notepad.lnk".into(),
            args: String::new(),
            working_dir: String::new(),
            icon_source: String::new(),
        };
        assert!(is_pin_of(&PinConfig::new("notepad", "notepad.exe"), &app));
        assert!(is_pin_of(
            &PinConfig::new("Editor", "c:\\start\\notepad.LNK"),
            &app
        ));
        assert!(!is_pin_of(&PinConfig::new("Paint", "mspaint.exe"), &app));
        let folder = PinConfig {
            items: vec![PinConfig::new("Notepad", "notepad.exe")],
            ..PinConfig::new("Notepad", "")
        };
        assert!(!is_pin_of(&folder, &app));
    }
}
