//! What the Launcher remembers and acts on: search index, usage, clipboard history, and the
//! window it was opened from.

use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use slint::{Timer, TimerMode};

use crate::features::clipboard_history::{Clip, ClipboardHistory, ImageClip};
use crate::features::config::replace_file;
use crate::features::files::FileIndex;
use crate::features::launcher::LauncherMode;
use crate::os::traits::{IndexedApp, WindowPlacement};
use crate::os::windows::clipboard::{read_shareable, Copied};
use crate::os::windows::images::{encode_png, png_size};
use crate::os::windows::process::{expand_windows_env, personal_folders};
use crate::os::windows::protect::{protect, unprotect};
use crate::os::windows::shortcuts::scan_default_start_menus;

use super::{on_ui_thread, AppController};

/// Newly installed apps and new files show up the next time the Launcher opens after this long.
const INDEX_MAX_AGE: Duration = Duration::from_secs(300);
const HISTORY_SAVE_DELAY: Duration = Duration::from_secs(2);
/// Time for the previous window to take the focus back before Ctrl+V is sent.
const PASTE_DELAY: Duration = Duration::from_millis(90);

impl AppController {
    pub(super) fn data_file(&self, name: &str) -> PathBuf {
        self.domain.borrow().config_path.with_file_name(name)
    }

    pub(super) fn load_launcher_data(&self) {
        let usage = fs::read_to_string(self.data_file("usage.toml"))
            .ok()
            .and_then(|text| toml::from_str(&text).ok())
            .unwrap_or_default();
        let history = fs::read(self.data_file("clipboard.bin"))
            .ok()
            .and_then(|data| unprotect(&data))
            .and_then(|data| String::from_utf8(data).ok())
            .and_then(|text| toml::from_str::<ClipboardHistory>(&text).ok())
            .unwrap_or_default();
        let mut dom = self.domain.borrow_mut();
        dom.launcher_state.set_usage(usage);
        dom.launcher_state.set_history(history);
    }

    /// Applies the config sections that belong to the Launcher.
    pub(super) fn apply_launcher_config(&self) {
        let mut dom = self.domain.borrow_mut();
        let quicklinks = dom.config.quicklinks.clone();
        let snippets = dom.config.snippets.clone();
        dom.launcher_state.set_shortcuts(quicklinks, snippets);
        if let Some(receiver) = self.shell_receiver.borrow().as_ref() {
            receiver.watch_clipboard(dom.config.clipboard.enabled);
        }
    }

    pub(super) fn save_usage_if_changed(&self) {
        let path = self.data_file("usage.toml");
        let mut dom = self.domain.borrow_mut();
        let text = dom
            .launcher_state
            .take_changed_usage()
            .and_then(|usage| toml::to_string(usage).ok());
        drop(dom);
        // Losing a ranking hint is harmless, so a failed write is not worth a message.
        if let Some(text) = text {
            let _ = replace_file(&path, text.as_bytes());
        }
    }

    pub(super) fn clipboard_changed(self: &Rc<Self>) {
        let png = match read_shareable() {
            None => return,
            Some(Copied::Clip(clip)) => {
                self.remember_copy(clip);
                return;
            }
            Some(image) => image,
        };
        // Encoding a screenshot takes long enough to notice.
        let images = self.domain.borrow().platform.clip_images.clone();
        std::thread::spawn(move || {
            let png = match png {
                Copied::Png(png) => Some(png),
                Copied::Bitmap(bitmap) => encode_png(bitmap.0).map(|(png, ..)| png),
                Copied::Clip(_) => None,
            };
            let clip = png.and_then(|png| {
                let (width, height) = png_size(&png)?;
                let id = images.save(&png)?;
                Some(Clip::Image(ImageClip { id, width, height }))
            });
            if let Some(clip) = clip {
                on_ui_thread(|ctrl| ctrl.remember_copy(clip));
            }
        });
    }

    fn remember_copy(self: &Rc<Self>, clip: Clip) {
        let changed = {
            let mut dom = self.domain.borrow_mut();
            let max_items = dom.config.clipboard.max_items;
            dom.launcher_state.remember_copy(clip, max_items)
        };
        if changed {
            self.refresh_launcher_view();
            let weak = Rc::downgrade(self);
            self.history_timer
                .start(TimerMode::SingleShot, HISTORY_SAVE_DELAY, move || {
                    if let Some(ctrl) = weak.upgrade() {
                        ctrl.save_clipboard_history();
                    }
                });
        }
    }

    /// Writes the history right away and cancels a pending delayed write.
    pub(super) fn save_clipboard_history(&self) {
        self.history_timer.stop();
        let path = self.data_file("clipboard.bin");
        let result = toml::to_string(self.domain.borrow().launcher_state.history())
            .map_err(|e| e.to_string())
            .and_then(|text| protect(text.as_bytes()))
            .and_then(|data| replace_file(&path, &data));
        let mut dom = self.domain.borrow_mut();
        match result {
            Ok(()) => {
                let history = dom.launcher_state.history();
                dom.platform
                    .clip_images
                    .remove_unused(|id| history.has_image(id));
            }
            Err(error) => dom
                .launcher_state
                .set_banner(Some(format!("Could not save clipboard history: {error}"))),
        }
    }

    pub(super) fn flush_launcher_data(&self) {
        self.save_usage_if_changed();
        self.pause_screen_time();
        if self.history_timer.running() {
            self.save_clipboard_history();
        }
    }

    pub(super) fn refresh_index_if_stale(&self) {
        if self.last_index_scan.get().elapsed() > INDEX_MAX_AGE {
            self.rescan_index();
        }
    }

    /// Reads apps and files on a worker thread: resolving shortcuts can take seconds.
    pub(super) fn rescan_index(&self) {
        self.last_index_scan.set(Instant::now());
        let folders: Option<Vec<PathBuf>> = {
            let dom = self.domain.borrow();
            let files = &dom.config.files;
            files.enabled.then(|| {
                files
                    .folders
                    .iter()
                    .map(|folder| PathBuf::from(expand_windows_env(folder)))
                    .collect()
            })
        };
        std::thread::spawn(move || {
            let apps = scan_default_start_menus();
            let files = folders.map_or_else(FileIndex::default, |extra| {
                let mut roots = personal_folders();
                roots.extend(extra);
                FileIndex::build(&roots)
            });
            on_ui_thread(move |ctrl| {
                *ctrl.pending_index.borrow_mut() = Some((apps, files));
                // Swapping the list under the user's selection could launch the wrong entry.
                let is_first = ctrl.domain.borrow().launcher_state.is_index_empty();
                if is_first || !ctrl.launcher_visible.get() {
                    ctrl.install_pending_index();
                }
            });
        });
    }

    pub(super) fn install_pending_index(self: &Rc<Self>) {
        let pending: Option<(Vec<IndexedApp>, FileIndex)> = self.pending_index.take();
        if let Some((apps, files)) = pending {
            {
                let mut dom = self.domain.borrow_mut();
                let max_results = dom.config.launcher.max_results;
                dom.launcher_state.replace_index(apps, files, max_results);
            }
            self.refresh_launcher_view();
            self.refresh_dock_tasks();
            self.load_start_icons();
        }
    }

    pub(super) fn toggle_clipboard_history(self: &Rc<Self>) {
        let mode = self.domain.borrow().launcher_state.mode();
        if self.launcher_visible.get() && !self.start_is_open() && mode == LauncherMode::Clipboard {
            self.hide_launcher();
            return;
        }
        self.domain
            .borrow_mut()
            .launcher_state
            .open_mode(LauncherMode::Clipboard);
        self.launcher_window.set_query_text(Default::default());
        self.show_launcher();
    }

    fn report_in_launcher(self: &Rc<Self>, error: String) {
        self.domain
            .borrow_mut()
            .launcher_state
            .set_banner(Some(error));
        self.show_launcher();
    }

    pub(super) fn paste_into_previous_window(self: &Rc<Self>) {
        self.hide_launcher();
        // Without a target the text simply stays on the clipboard.
        let Some(window) = self.previous_window.get() else {
            return;
        };
        window.focus();
        let weak = Rc::downgrade(self);
        Timer::single_shot(PASTE_DELAY, move || {
            if let (Some(ctrl), Err(error)) = (weak.upgrade(), window.paste()) {
                ctrl.report_in_launcher(error);
            }
        });
    }

    pub(super) fn arrange_previous_window(self: &Rc<Self>, placement: WindowPlacement) {
        self.hide_launcher();
        let result = match self.previous_window.get() {
            Some(window) => window.arrange(placement),
            None => Err("There is no active window to move.".to_string()),
        };
        match (result, self.previous_window.get()) {
            (Err(error), _) => self.report_in_launcher(error),
            (Ok(()), Some(window)) => window.focus(),
            (Ok(()), None) => {}
        }
    }
}
