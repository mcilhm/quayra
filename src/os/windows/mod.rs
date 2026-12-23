pub mod autostart;
pub mod clipboard;
pub mod hotkey;
pub mod hwnd;
pub mod icons;
pub mod monitor;
pub mod power;
pub mod process;
pub mod protect;
pub mod shell_events;
pub mod shortcuts;
pub mod single_instance;
pub mod status;
pub mod taskbar_host;
pub mod thumbnail;
pub mod window_ops;
pub mod window_style;
pub mod window_tasks;

use crate::os::traits::{PlatformServices, PowerAction, RgbaIcon};
use self::icons::{IconCache, LAUNCHER_ICON_CACHE_CAP};

pub struct WindowsPlatform {
    launcher_icon_cache: IconCache,
}

impl Default for WindowsPlatform {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowsPlatform {
    pub fn new() -> Self {
        Self {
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
        clipboard::set_clipboard_unicode_text(text)
    }

    fn load_icon(&mut self, source_path: &str, size_px: u32) -> Option<RgbaIcon> {
        if size_px <= 32 {
            let cache_key = format!("{size_px}:{source_path}");
            if let Some(hit) = self.launcher_icon_cache.get(&cache_key) {
                return Some(hit);
            }
            let extracted = icons::extract_file_rgba_icon(source_path, size_px)?;
            self.launcher_icon_cache.insert(cache_key, extracted.clone());
            Some(extracted)
        } else {
            icons::extract_file_rgba_icon(source_path, size_px)
        }
    }
}
