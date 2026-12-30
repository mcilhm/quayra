pub mod app_volume;
pub mod appearance;
pub mod autostart;
pub mod backdrop;
pub mod bluetooth;
pub mod clip_images;
pub mod clipboard;
pub mod device_lists;
pub mod drag_drop;
pub mod hot_corners;
pub mod hotkey;
pub mod hwnd;
pub mod icons;
pub mod images;
pub mod keyboard;
pub mod monitor;
pub mod notifications;
pub mod online;
pub mod power;
pub mod privacy;
pub mod process;
pub mod protect;
pub mod quick_controls;
pub mod setup;
pub mod shell_events;
pub mod shortcuts;
pub mod single_instance;
pub mod status;
pub mod system_load;
pub mod taskbar_host;
pub mod taskbar_pins;
pub mod thumbnail;
pub mod toast;
pub mod tray_host;
pub mod wallpaper;
pub mod window_ops;
pub mod window_style;
pub mod window_tasks;
pub mod windows_key;

use std::path::Path;

use self::clip_images::ClipImageStore;
use self::icons::{IconCache, LAUNCHER_ICON_CACHE_CAP};
use crate::features::clipboard_history::Clip;
use crate::os::traits::{PlatformServices, PowerAction, RgbaIcon};

pub struct WindowsPlatform {
    launcher_icon_cache: IconCache,
    /// Images from the clipboard history.
    pub clip_images: ClipImageStore,
}

impl WindowsPlatform {
    /// `data_folder` is where Quayra keeps its own files.
    pub fn new(data_folder: &Path) -> Self {
        Self {
            clip_images: ClipImageStore::new(data_folder.join("clips")),
            launcher_icon_cache: IconCache::new(LAUNCHER_ICON_CACHE_CAP),
        }
    }
}

impl PlatformServices for WindowsPlatform {
    fn expand_env(&self, input: &str) -> String {
        process::expand_windows_env(input)
    }

    fn executable_exists(&self, target: &str) -> bool {
        process::check_executable_exists(target)
    }

    fn launch_target(&self, target: &str, args: &str, working_dir: &str) -> Result<(), String> {
        process::shell_execute_detached(target, args, working_dir)
    }

    fn reveal_file(&self, path: &str) -> Result<(), String> {
        process::shell_execute_detached("explorer.exe", &format!("/select,\"{path}\""), "")
    }

    fn execute_power(&self, action: PowerAction) -> Result<(), String> {
        power::execute_windows_power(action)
    }

    fn copy_clipboard_text(&self, text: &str) -> Result<(), String> {
        clipboard::set_text(text)
    }

    fn copy_clip(&self, clip: &Clip) -> Result<(), String> {
        match clip {
            Clip::Text(text) => clipboard::set_text(text),
            Clip::Files(paths) => clipboard::set_files(paths),
            Clip::Image(image) => clipboard::set_png(
                &self
                    .clip_images
                    .load(&image.id)
                    .ok_or("This image is no longer saved.")?,
            ),
        }
    }

    fn load_icon(&mut self, source_path: &str, sizes: &[u32]) -> Vec<RgbaIcon> {
        // Only the Launcher asks for one size, and for the same icons again and again.
        let cache_key = match sizes {
            [size] => Some(format!("{size}:{source_path}")),
            _ => None,
        };
        if let Some(hit) = cache_key
            .as_deref()
            .and_then(|key| self.launcher_icon_cache.get(key))
        {
            return vec![hit];
        }
        let icons: Vec<RgbaIcon> = icons::extract_icon(source_path)
            .map(|icon| sizes.iter().map(|size| icon.resized(*size)).collect())
            .unwrap_or_default();
        if let (Some(key), [icon]) = (cache_key, icons.as_slice()) {
            self.launcher_icon_cache.insert(key, icon.clone());
        }
        icons
    }
}
