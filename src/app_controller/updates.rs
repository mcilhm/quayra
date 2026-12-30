//! Newer versions of Quayra: looks for them, tells the user once, and installs one on request.

use std::cell::{Cell, RefCell};
use std::fs;
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use slint::{Timer, TimerMode};

use crate::features::config::replace_file;
use crate::features::updates::{is_newer, page_of, Release};
use crate::os::traits::PlatformServices;
use crate::os::windows::{online, setup, toast};
use crate::{AboutLink, UpdateAction, UpdateData};

use super::{on_ui_thread, AppController};

pub(super) const ABOUT_PAGE: i32 = 8;
const VERSION: &str = env!("CARGO_PKG_VERSION");
/// How often to see whether a day has passed. A failed look is repeated after this long.
const TICK: Duration = Duration::from_secs(10 * 60);
/// Signing in is busy enough without it.
const FIRST_LOOK: Duration = Duration::from_secs(60);
const DAY: u64 = 24 * 60 * 60;
/// The setup closes Quayra within seconds. If Quayra is still there, something stopped the setup.
const SETUP_TIME: Duration = Duration::from_secs(90);

const REPOSITORY: &str = "https://github.com/mcilhm/quayra";

/// Kept in `updates.toml`.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct History {
    /// Unix time of the last answer from GitHub, in seconds.
    checked_at: u64,
    /// The version the user was told about.
    announced: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum Progress {
    #[default]
    Idle,
    Checking,
    /// Percent.
    Downloading(u32),
    Installing,
    Failed(String),
}

#[derive(Default)]
pub(super) struct UpdateState {
    timer: Timer,
    setup_timer: Timer,
    history: RefCell<History>,
    /// What GitHub answered since Quayra started.
    latest: RefCell<Option<Release>>,
    progress: RefCell<Progress>,
    /// Whether the user asked, and so wants to hear about a failure.
    asked: Cell<bool>,
}

fn unix_now() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map_or(0, |now| now.as_secs())
}

/// A clock that was set back must not stop the checks for years.
fn is_due(checked_at: u64, now: u64) -> bool {
    now >= checked_at + DAY || now < checked_at
}

/// The title of the notification, and how to recognize it in the panel.
fn announcement(version: &str) -> String {
    format!("Quayra {version} is available")
}

pub(super) fn is_announcement(title: &str) -> bool {
    title.starts_with("Quayra ") && title.ends_with(" is available")
}

/// What the page says and which button it has.
fn describe(
    newer: Option<&Release>,
    is_known: bool,
    progress: &Progress,
    replaces_itself: bool,
) -> UpdateData {
    let own = format!("You have version {VERSION}.");
    let (title, hint, action, percent) = match (progress, newer) {
        (Progress::Checking, _) => {
            let title = "Looking for a new version".to_string();
            (title, own, UpdateAction::None, -1)
        }
        (Progress::Downloading(percent), Some(release)) => (
            format!("Downloading Quayra {}", release.version),
            format!("{percent}% of {} MB", release.size.div_ceil(1_000_000)),
            UpdateAction::None,
            *percent as i32,
        ),
        (Progress::Installing, _) => (
            "Installing the update".to_string(),
            "Quayra closes for a moment and opens again by itself.".to_string(),
            UpdateAction::None,
            100,
        ),
        (Progress::Failed(error), Some(release)) => {
            let title = format!("Quayra {} was not installed", release.version);
            (title, error.clone(), UpdateAction::Install, -1)
        }
        (Progress::Failed(error), None) => {
            let title = "Quayra could not look for a new version".to_string();
            (title, error.clone(), UpdateAction::Check, -1)
        }
        (_, Some(release)) => {
            let how = if replaces_itself {
                format!("The download has {} MB.", release.size.div_ceil(1_000_000))
            } else {
                "This copy was not installed by the setup, so get the new one by hand.".to_string()
            };
            let action = if replaces_itself {
                UpdateAction::Install
            } else {
                UpdateAction::OpenPage
            };
            (
                announcement(&release.version),
                format!("{own} {how}"),
                action,
                -1,
            )
        }
        _ if is_known => (
            format!("Quayra {VERSION}"),
            "This is the latest version.".to_string(),
            UpdateAction::Check,
            -1,
        ),
        _ => (
            format!("Quayra {VERSION}"),
            "Quayra has not looked for a newer version yet.".to_string(),
            UpdateAction::Check,
            -1,
        ),
    };
    UpdateData {
        title: title.into(),
        hint: hint.into(),
        action,
        percent,
        available: newer.is_some(),
    }
}

impl AppController {
    pub(super) fn load_updates(self: &Rc<Self>) {
        let stored = fs::read_to_string(self.data_file("updates.toml"))
            .ok()
            .and_then(|text| toml::from_str(&text).ok());
        *self.updates.history.borrow_mut() = stored.unwrap_or_default();
        std::thread::spawn(setup::remove_download);

        let window = &self.settings_window;
        let weak = Rc::downgrade(self);
        window.on_update_pressed(move |action| {
            let Some(ctrl) = weak.upgrade() else { return };
            match action {
                UpdateAction::None => {}
                UpdateAction::Check => ctrl.look_for_update(true),
                UpdateAction::Install => ctrl.install_update(),
                UpdateAction::OpenPage => ctrl.open_about_link(AboutLink::WhatsNew),
            }
        });
        let weak = Rc::downgrade(self);
        window.on_about_link_opened(move |link| {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.open_about_link(link);
            }
        });
        self.show_update();
        self.sync_updates();
    }

    /// Starts or stops the daily look after the setting changed.
    pub(super) fn sync_updates(self: &Rc<Self>) {
        let timer = &self.updates.timer;
        if !self.domain.borrow().config.updates.daily_check {
            timer.stop();
            return;
        }
        if timer.running() {
            return;
        }
        let weak = Rc::downgrade(self);
        timer.start(TimerMode::Repeated, TICK, move || {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.look_if_due();
            }
        });
        let weak = Rc::downgrade(self);
        Timer::single_shot(FIRST_LOOK, move || {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.look_if_due();
            }
        });
    }

    fn look_if_due(self: &Rc<Self>) {
        let is_on = self.domain.borrow().config.updates.daily_check;
        let checked_at = self.updates.history.borrow().checked_at;
        if is_on && is_due(checked_at, unix_now()) {
            self.look_for_update(false);
        }
    }

    fn is_updating(&self) -> bool {
        !matches!(
            *self.updates.progress.borrow(),
            Progress::Idle | Progress::Failed(_)
        )
    }

    fn set_update_progress(&self, progress: Progress) {
        *self.updates.progress.borrow_mut() = progress;
        self.show_update();
    }

    fn look_for_update(self: &Rc<Self>, asked: bool) {
        if self.is_updating() {
            return;
        }
        self.updates.asked.set(asked);
        self.set_update_progress(Progress::Checking);
        std::thread::spawn(|| {
            let result = online::latest_release();
            on_ui_thread(|ctrl| ctrl.update_answered(result));
        });
    }

    fn update_answered(self: &Rc<Self>, result: Result<Release, String>) {
        let asked = self.updates.asked.get();
        let release = match result {
            Ok(release) => release,
            Err(error) => {
                // Without a connection the daily look simply tries again later.
                self.set_update_progress(match asked {
                    true => Progress::Failed(error),
                    false => Progress::Idle,
                });
                return;
            }
        };
        let is_news = {
            let mut history = self.updates.history.borrow_mut();
            history.checked_at = unix_now();
            let is_news = !asked
                && is_newer(&release.version, VERSION)
                && history.announced != release.version;
            if is_news {
                history.announced = release.version.clone();
            }
            is_news
        };
        self.save_update_history();
        if is_news {
            let title = announcement(&release.version);
            let icon = self.data_file("icon.png");
            std::thread::spawn(move || {
                let body = "Open Quayra settings and choose About to install it.";
                let _ = toast::show(&title, body, &icon);
            });
        }
        *self.updates.latest.borrow_mut() = Some(release);
        self.set_update_progress(Progress::Idle);
    }

    fn save_update_history(&self) {
        // At worst the user hears about the same version again.
        if let Ok(text) = toml::to_string(&*self.updates.history.borrow()) {
            let _ = replace_file(&self.data_file("updates.toml"), text.as_bytes());
        }
    }

    fn newer_release(&self) -> Option<Release> {
        let latest = self.updates.latest.borrow();
        latest
            .clone()
            .filter(|release| is_newer(&release.version, VERSION))
    }

    fn install_update(self: &Rc<Self>) {
        let Some(release) = self.newer_release().filter(|_| !self.is_updating()) else {
            return;
        };
        self.set_update_progress(Progress::Downloading(0));
        std::thread::spawn(move || {
            let program = online::download(&release, |percent| {
                on_ui_thread(move |ctrl| {
                    if ctrl.is_updating() {
                        ctrl.set_update_progress(Progress::Downloading(percent));
                    }
                });
            });
            on_ui_thread(move |ctrl| {
                let started = program.and_then(|program| {
                    // The setup closes Quayra without another word.
                    ctrl.flush_launcher_data();
                    ctrl.sync_screen_time();
                    setup::run(&release.version, &program)
                });
                match started {
                    Ok(()) => ctrl.wait_for_setup(),
                    Err(error) => ctrl.set_update_progress(Progress::Failed(error)),
                }
            });
        });
    }

    fn wait_for_setup(self: &Rc<Self>) {
        self.set_update_progress(Progress::Installing);
        let weak = Rc::downgrade(self);
        self.updates
            .setup_timer
            .start(TimerMode::SingleShot, SETUP_TIME, move || {
                if let Some(ctrl) = weak.upgrade() {
                    let error = "The setup did not finish. Quayra stays as it was.";
                    ctrl.set_update_progress(Progress::Failed(error.to_string()));
                }
            });
    }

    fn show_update(&self) {
        let shown = describe(
            self.newer_release().as_ref(),
            self.updates.latest.borrow().is_some(),
            &self.updates.progress.borrow(),
            setup::replaces_this_program(),
        );
        self.settings_window.set_update(shown);
    }

    pub(super) fn show_about(self: &Rc<Self>) {
        self.settings_window.set_page(ABOUT_PAGE);
        self.show_settings();
    }

    fn open_about_link(self: &Rc<Self>, link: AboutLink) {
        let target = match link {
            AboutLink::WhatsNew => {
                let newer = self.newer_release();
                page_of(newer.as_ref().map_or(VERSION, |release| &release.version))
            }
            AboutLink::Documentation => "https://quayra.github.io/docs.html".to_string(),
            AboutLink::Problem => format!("{REPOSITORY}/issues"),
            AboutLink::Donate => "https://saweria.co/mcilhm".to_string(),
            AboutLink::Licenses => {
                let installed = std::env::current_exe()
                    .map(|exe| exe.with_file_name("THIRD-PARTY-LICENSES.txt"))
                    .ok()
                    .filter(|file| file.exists());
                match installed {
                    Some(file) => file.to_string_lossy().into_owned(),
                    None => format!("{REPOSITORY}/blob/main/THIRD-PARTY-LICENSES.txt"),
                }
            }
        };
        let result = self.domain.borrow().platform.launch_target(&target, "", "");
        if let Err(error) = result {
            self.show_feedback(Err(error));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release() -> Release {
        Release {
            version: "99.0.0".into(),
            url: String::new(),
            size: 35_300_000,
            hash: String::new(),
        }
    }

    #[test]
    fn the_daily_look_happens_once_a_day_also_after_the_clock_changed() {
        assert!(is_due(0, 1_800_000_000));
        assert!(!is_due(1_800_000_000, 1_800_000_000 + DAY - 1));
        assert!(is_due(1_800_000_000, 1_800_000_000 + DAY));
        assert!(is_due(1_900_000_000, 1_800_000_000));
    }

    #[test]
    fn the_page_offers_what_is_possible_now() {
        let newer = release();
        let action = |newer, is_known, progress: &Progress, replaces_itself| {
            describe(newer, is_known, progress, replaces_itself).action
        };
        let idle = Progress::Idle;
        assert_eq!(action(None, false, &idle, true), UpdateAction::Check);
        assert_eq!(action(None, true, &idle, true), UpdateAction::Check);
        assert_eq!(
            action(Some(&newer), true, &idle, true),
            UpdateAction::Install
        );
        // A copy in another folder would only get a second Quayra.
        assert_eq!(
            action(Some(&newer), true, &idle, false),
            UpdateAction::OpenPage
        );
        let busy = Progress::Downloading(40);
        let shown = describe(Some(&newer), true, &busy, true);
        assert_eq!((shown.action, shown.percent), (UpdateAction::None, 40));
        assert_eq!(shown.hint, "40% of 36 MB");
        let failed = Progress::Failed("No connection.".into());
        assert_eq!(action(None, false, &failed, true), UpdateAction::Check);
        assert_eq!(
            action(Some(&newer), true, &failed, true),
            UpdateAction::Install
        );
    }

    #[test]
    fn its_notification_is_told_from_the_reminders() {
        assert!(is_announcement(&announcement("0.5.0")));
        assert!(!is_announcement("Time for Dhuhr"));
        assert!(!is_announcement("Imsak, 10 minutes until Fajr"));
    }
}
