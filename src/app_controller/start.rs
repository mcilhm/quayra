//! Start: the day, places, and all apps on two panels of glass over the blurred wallpaper.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use slint::{ComponentHandle, Image, Model, ModelRc, Rgb8Pixel, SharedPixelBuffer, VecModel};

use crate::features::config::schema::PinConfig;
use crate::icon_look::IconLook;
use crate::os::traits::{IndexedApp, PlatformServices, PowerAction, RgbaIcon};
use crate::os::windows::icons::extract_icon;
use crate::os::windows::monitor::MonitorMetrics;
use crate::os::windows::process::rest_in_background;
use crate::os::windows::shortcuts::resolve_shortcut;
use crate::os::windows::wallpaper::{self, Blurred, Glass};
use crate::os::windows::window_tasks::{clock_until_next_minute, today};
use crate::ui_bridge::{extract_initial_glyph, icon_look, physical_size, rgba_icon_to_slint_image};
use crate::{BarItemKind, PlaceData, StartAppData, StartNoteData, ThemeTokens};

use super::{on_ui_thread, AppController};

/// Matches `app_grid.slint`.
const ICON_SIZE: f64 = 52.0;
/// Icons arrive on screen in groups, not one by one.
const ICON_BATCH: usize = 24;
/// `radius-start` in `tokens.slint`.
const RADIUS: f64 = 20.0;
/// As many as fit in one row on a wide screen.
const FAVORITES: usize = 9;

/// Name, symbol, color of its tile, and target.
const PLACES: [(&str, &str, i32, &str); 7] = [
    ("Documents", "\u{e8a5}", 4, "shell:Personal"),
    ("Downloads", "\u{e896}", 2, "shell:Downloads"),
    ("Pictures", "\u{e8b9}", 6, "shell:My Pictures"),
    ("Music", "\u{e8d6}", 0, "shell:My Music"),
    ("Videos", "\u{e8b2}", 5, "shell:My Video"),
    ("This PC", "\u{e977}", 3, "shell:MyComputerFolder"),
    ("Windows settings", "\u{e713}", 7, "ms-settings:"),
];

#[derive(Default)]
pub(super) struct StartState {
    apps: Rc<VecModel<StartAppData>>,
    favorites: Rc<VecModel<StartAppData>>,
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
        window.set_favorites(self.start.favorites.clone().into());
        let places = PLACES.map(|(name, glyph, hue, _)| PlaceData {
            name: name.into(),
            glyph: glyph.into(),
            hue,
        });
        window.set_places(ModelRc::from(places.as_slice()));
        let weak = Rc::downgrade(self);
        window.on_place_opened(move |index| {
            let place = PLACES.get(index as usize);
            if let (Some(ctrl), Some((.., target))) = (weak.upgrade(), place) {
                ctrl.hide_launcher();
                let result = ctrl.domain.borrow().platform.launch_target(target, "", "");
                ctrl.report_launch(result);
            }
        });
        let weak = Rc::downgrade(self);
        window.on_lock_requested(move || {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.hide_launcher();
                let platform = &ctrl.domain.borrow().platform;
                let _ = platform.execute_power(PowerAction::Lock);
            }
        });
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

    /// The Start button, the Windows key, and the hot corner. The shortcut opens the search.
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
        // The bar keeps this up to date, but it can be turned off.
        self.refresh_day_info();
        self.show_start_day();
        // The pins may have changed since the last time.
        self.sync_start_apps();
        window.invoke_reset_grid();
    }

    /// The clock, and what the day brings.
    pub(super) fn show_start_day(&self) {
        let window = &self.launcher_window;
        let is_24h = self.domain.borrow().config.top_bar.clock_24h;
        window.set_clock(clock_until_next_minute(is_24h, false).0.into());
        window.set_today(today().long_label().into());
        let day = &self.flyout_window;
        let has_prayers = day.get_prayers().row_count() > 0;
        let notes = [
            (day.get_weather_glyph(), 3, day.get_weather()),
            (
                "\u{e823}".into(),
                2,
                if has_prayers {
                    day.get_prayer_title()
                } else {
                    Default::default()
                },
            ),
            ("\u{e787}".into(), 1, self.next_event_label().into()),
        ];
        let notes: Vec<StartNoteData> = notes
            .into_iter()
            .filter(|(.., text)| !text.is_empty())
            .map(|(glyph, hue, text)| StartNoteData { glyph, hue, text })
            .collect();
        window.set_notes(ModelRc::from(notes.as_slice()));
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
        let px = |logical: f32| (f64::from(logical) * self.scale.get()).round() as usize;
        let glass: Vec<Glass> = self
            .launcher_window
            .get_glass()
            .iter()
            .map(|panel| Glass {
                left: px(panel.x),
                top: px(panel.y),
                width: px(panel.width),
                height: px(panel.height),
                radius: (RADIUS * self.scale.get()) as f32,
            })
            .collect();
        let mut buffer = SharedPixelBuffer::<Rgb8Pixel>::new(width, height);
        let bytes = buffer.make_mut_bytes();
        wallpaper.draw(base, width as usize, height as usize, &glass, bytes);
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
                .enumerate()
                .map(|(index, app)| {
                    let icon = icons.get(&app.icon_source).cloned().flatten();
                    StartAppData {
                        index: index as i32,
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
        self.sync_favorites();
    }

    /// What the user opens most, and then what is in the Dock.
    fn sync_favorites(&self) {
        let rows: Vec<StartAppData> = {
            let dom = self.domain.borrow();
            let used = dom.launcher_state.often_used();
            let apps = &self.start.apps;
            let pinned = apps.iter().filter(|app| app.pinned);
            let mut places: Vec<usize> = Vec::new();
            for place in used.into_iter().chain(pinned.map(|app| app.index as usize)) {
                if places.len() < FAVORITES && !places.contains(&place) {
                    places.push(place);
                }
            }
            places
                .into_iter()
                .filter_map(|place| apps.row_data(place))
                .collect()
        };
        if self.start.favorites.iter().ne(rows.iter().cloned()) {
            self.start.favorites.set_vec(rows);
        }
    }

    /// Reads the icons Start does not have yet, ahead of time and with the lowest priority.
    pub(super) fn load_start_icons(self: &Rc<Self>) {
        if !self.has_full_screen_start() {
            // Turned off, so give the memory back.
            self.forget_start_icons();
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
        // The same style as in the Dock.
        let style = self.domain.borrow().config.dock.icon_style;
        let look = icon_look(&self.dock_window.global::<ThemeTokens>(), style);
        std::thread::spawn(move || {
            rest_in_background();
            for sources in missing.chunks(ICON_BATCH) {
                let batch: Vec<(String, Option<RgbaIcon>)> = sources
                    .iter()
                    .map(|source| {
                        let icon = extract_icon(source).and_then(|icon| {
                            let resized = |sizes: &[u32]| {
                                sizes.iter().map(|size| icon.resized(*size)).collect()
                            };
                            look.draw(&[size], resized).pop()
                        });
                        (source.clone(), icon)
                    })
                    .collect();
                on_ui_thread(move |ctrl| ctrl.start_icons_arrived(batch, (scale, look)));
            }
            on_ui_thread(|ctrl| {
                ctrl.start.is_loading.set(false);
                // The apps or the scale may have changed in the meantime.
                ctrl.load_start_icons();
            });
        });
    }

    fn start_icons_arrived(
        &self,
        batch: Vec<(String, Option<RgbaIcon>)>,
        drawn_for: (f64, IconLook),
    ) {
        let style = self.domain.borrow().config.dock.icon_style;
        let look = icon_look(&self.dock_window.global::<ThemeTokens>(), style);
        if (self.scale.get(), look) != drawn_for || !self.has_full_screen_start() {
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
        drop(dom);
        self.sync_favorites();
    }

    /// Icons for another scale or in another style are other pictures.
    pub(super) fn forget_start_icons(&self) {
        self.start.icons.borrow_mut().clear();
        self.start.apps.clear();
        self.start.favorites.clear();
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
