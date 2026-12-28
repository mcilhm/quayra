//! The Wallpaper page of Quayra settings.

use std::path::PathBuf;
use std::rc::Rc;

use slint::{ComponentHandle, Image, ModelRc};

use crate::os::windows::wallpaper;
use crate::ui_bridge::{physical_size, rgba_icon_to_slint_image, update_rows};
use crate::{Desktop, WallpaperData};

use super::{on_ui_thread, AppController};

/// Matches the pictures in `settings_window.slint`.
const PICTURE_SIZE: (f64, f64) = (216.0, 122.0);
/// As wide as a page, and as wide as one of three tiles on it.
const DESKTOP_SIZES: [(f64, f64); 2] = [(760.0, 428.0), (240.0, 135.0)];
/// The choices after "Never", in minutes.
const CHANGE_EVERY: [u32; 3] = [30, 60, 24 * 60];

fn change_index(minutes: Option<u32>) -> i32 {
    // Another program may have chosen a time in between.
    minutes.map_or(0, |minutes| {
        let next = CHANGE_EVERY.iter().position(|known| minutes <= *known);
        next.unwrap_or(CHANGE_EVERY.len() - 1) as i32 + 1
    })
}

impl AppController {
    pub(super) fn wire_wallpaper_callbacks(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        self.settings_window.on_wallpaper_chosen(move |index| {
            let Some(ctrl) = weak.upgrade() else { return };
            let path = ctrl.wallpapers.borrow().get(index as usize).cloned();
            if let Some(path) = path {
                let file = ctrl.wallpaper_file();
                ctrl.change_wallpaper(move || wallpaper::set(&path, &file));
            }
        });
        let weak = Rc::downgrade(self);
        self.settings_window.on_wallpaper_folder_opened(move || {
            if let (Some(ctrl), Some(folder)) = (weak.upgrade(), wallpaper::folder()) {
                ctrl.open_from_flyout(&folder.to_string_lossy(), "");
            }
        });
    }

    fn wallpaper_file(&self) -> PathBuf {
        self.data_file("wallpaper.toml")
    }

    pub(super) fn follow_desktops(&self) {
        let file = self.wallpaper_file();
        std::thread::spawn(move || wallpaper::follow_desktops(file));
    }

    /// The wallpaper behind the miniatures in the settings. Only kept while they are open.
    pub(super) fn show_desktop_picture(&self) {
        let scale = self.scale.get();
        std::thread::spawn(move || {
            let path = wallpaper::current();
            let pictures = DESKTOP_SIZES.map(|(width, height)| {
                let size = (physical_size(width, scale), physical_size(height, scale));
                path.as_deref()
                    .and_then(|path| wallpaper::thumbnail(path, size.0, size.1))
            });
            on_ui_thread(move |ctrl| {
                let [wide, small] = pictures.map(|picture| {
                    let image = picture.as_ref().map(rgba_icon_to_slint_image);
                    image.unwrap_or_default()
                });
                let desktop = ctrl.settings_window.global::<Desktop>();
                desktop.set_wide(wide);
                desktop.set_small(small);
            });
        });
    }

    pub(super) fn forget_desktop_picture(&self) {
        let desktop = self.settings_window.global::<Desktop>();
        desktop.set_wide(Image::default());
        desktop.set_small(Image::default());
    }

    /// Reads the pictures in a thread. They only take memory while the page is open.
    pub(super) fn show_wallpapers(&self) {
        let scale = self.scale.get();
        std::thread::spawn(move || {
            let paths = wallpaper::list();
            let size = (
                physical_size(PICTURE_SIZE.0, scale),
                physical_size(PICTURE_SIZE.1, scale),
            );
            let current = wallpaper::current();
            let change = change_index(wallpaper::rotation());
            let list = paths.clone();
            on_ui_thread(move |ctrl| {
                ctrl.settings_window.set_wallpaper_change(change);
                *ctrl.wallpapers.borrow_mut() = list;
            });
            let mut pictures = Vec::with_capacity(paths.len());
            for path in &paths {
                pictures.push((
                    wallpaper::title(path),
                    wallpaper::thumbnail(path, size.0, size.1),
                    current.as_deref() == Some(path),
                ));
            }
            on_ui_thread(move |ctrl| {
                let rows: Vec<WallpaperData> = pictures
                    .into_iter()
                    .map(|(title, picture, current)| WallpaperData {
                        title: title.into(),
                        picture: picture
                            .as_ref()
                            .map(rgba_icon_to_slint_image)
                            .unwrap_or_default(),
                        current,
                    })
                    .collect();
                let window = &ctrl.settings_window;
                if window.get_page() == super::settings::WALLPAPER_PAGE {
                    window.set_wallpapers(update_rows(window.get_wallpapers(), rows));
                }
            });
        });
    }

    pub(super) fn forget_wallpapers(&self) {
        self.settings_window.set_wallpapers(ModelRc::default());
    }

    pub(super) fn change_wallpaper_every(self: &Rc<Self>, choice: usize) {
        let minutes = choice
            .checked_sub(1)
            .and_then(|index| CHANGE_EVERY.get(index).copied());
        let file = self.wallpaper_file();
        self.change_wallpaper(move || match minutes {
            Some(minutes) => wallpaper::rotate(minutes, &file),
            // A fixed picture ends the automatic change.
            None => wallpaper::current()
                .or_else(|| wallpaper::list().into_iter().next())
                .map_or(Ok(()), |path: PathBuf| wallpaper::set(&path, &file)),
        });
    }

    /// Windows takes a moment to fade to the new picture.
    fn change_wallpaper(
        self: &Rc<Self>,
        change: impl FnOnce() -> Result<(), String> + Send + 'static,
    ) {
        std::thread::spawn(move || {
            let result = change();
            on_ui_thread(move |ctrl| {
                ctrl.show_wallpapers();
                ctrl.show_desktop_picture();
                ctrl.read_wallpaper();
                ctrl.show_feedback(result.map(|()| "Wallpaper changed".to_string()));
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_between_pictures_finds_its_place_in_the_list() {
        assert_eq!(change_index(None), 0);
        assert_eq!(change_index(Some(30)), 1);
        assert_eq!(change_index(Some(45)), 2);
        assert_eq!(change_index(Some(1440)), 3);
        assert_eq!(change_index(Some(9999)), 3);
    }
}
