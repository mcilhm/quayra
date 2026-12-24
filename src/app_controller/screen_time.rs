//! Counts how long each application is in front, if the user wants to know.

use std::cell::{Cell, RefCell};
use std::fs;
use std::rc::Rc;
use std::time::{Duration, Instant};

use slint::{ModelRc, Timer, TimerMode};

use crate::features::calendar::{Date, WEEKDAYS};
use crate::features::config::replace_file;
use crate::features::screen_time::{duration_label, ScreenTime};
use crate::os::windows::window_tasks::{idle_time, today};
use crate::{UsageAppData, UsageDayData};

use super::AppController;

const TICK: Duration = Duration::from_secs(60);
/// Without any input for this long, nobody is looking.
const AWAY_AFTER: Duration = Duration::from_secs(5 * 60);
const SAVE_EVERY: Duration = Duration::from_secs(10 * 60);
const SHOWN_APPS: usize = 8;

#[derive(Default)]
pub(super) struct ScreenTimeState {
    time: RefCell<ScreenTime>,
    /// The application in front and since when it has been counted.
    current: RefCell<Option<(String, Instant)>>,
    saved_at: Cell<Option<Instant>>,
    timer: Timer,
}

impl AppController {
    pub(super) fn load_screen_time(self: &Rc<Self>) {
        let stored = fs::read_to_string(self.data_file("screen_time.toml"))
            .ok()
            .and_then(|text| toml::from_str(&text).ok());
        *self.screen_time.time.borrow_mut() = stored.unwrap_or_default();
        self.sync_screen_time();
    }

    /// Starts or stops counting after the setting changed.
    pub(super) fn sync_screen_time(self: &Rc<Self>) {
        if !self.domain.borrow().config.screen_time.enabled {
            self.pause_screen_time();
            return;
        }
        if !self.screen_time.timer.running() {
            let weak = Rc::downgrade(self);
            self.screen_time
                .timer
                .start(TimerMode::Repeated, TICK, move || {
                    if let Some(ctrl) = weak.upgrade() {
                        ctrl.count_screen_time(None);
                    }
                });
        }
    }

    /// While the computer is locked nothing is counted and the timer rests.
    pub(super) fn pause_screen_time(&self) {
        self.screen_time.timer.stop();
        self.count_screen_time(Some(""));
        self.save_screen_time();
    }

    /// Adds the time since the last call to the application that was in front, then goes on
    /// with `next` or, without one, with the same application.
    pub(super) fn count_screen_time(&self, next: Option<&str>) {
        let now = Instant::now();
        let mut current = self.screen_time.current.borrow_mut();
        if let Some((app, since)) = current.as_mut() {
            if idle_time() < AWAY_AFTER {
                let seconds = now.duration_since(*since).min(TICK * 2).as_secs() as u32;
                self.screen_time
                    .time
                    .borrow_mut()
                    .add(today(), app, seconds);
            }
            *since = now;
        }
        if let Some(next) = next {
            *current = (!next.is_empty() && self.screen_time.timer.running())
                .then(|| (next.to_string(), now));
        }
        drop(current);
        let saved = self.screen_time.saved_at.get();
        if saved.is_none_or(|at| at.elapsed() > SAVE_EVERY) {
            self.save_screen_time();
        }
    }

    pub(super) fn save_screen_time(&self) {
        self.screen_time.saved_at.set(Some(Instant::now()));
        if let Ok(text) = toml::to_string(&*self.screen_time.time.borrow()) {
            // Losing a few minutes of statistics is not worth a message.
            let _ = replace_file(&self.data_file("screen_time.toml"), text.as_bytes());
        }
    }

    pub(super) fn clear_screen_time(&self) {
        self.screen_time.time.borrow_mut().clear();
        self.save_screen_time();
        self.show_screen_time();
    }

    pub(super) fn show_screen_time(&self) {
        self.count_screen_time(None);
        let time = self.screen_time.time.borrow();
        let today = today();
        let week: Vec<(Date, u32)> = (0..7)
            .rev()
            .map(|back| {
                let date = Date::from_day_number(today.day_number() - back);
                (date, time.total(date))
            })
            .collect();
        let busiest = week
            .iter()
            .map(|(_, total)| *total)
            .max()
            .unwrap_or(0)
            .max(1);
        let days: Vec<UsageDayData> = week
            .iter()
            .map(|(date, total)| UsageDayData {
                name: if *date == today {
                    "Hari ini".into()
                } else {
                    WEEKDAYS[date.weekday()].into()
                },
                label: duration_label(*total).into(),
                share: *total as f32 / busiest as f32,
                is_today: *date == today,
            })
            .collect();
        let apps = time.apps(today);
        let longest = apps.first().map_or(1, |(_, seconds)| (*seconds).max(1));
        let apps: Vec<UsageAppData> = apps
            .iter()
            .take(SHOWN_APPS)
            .map(|(name, seconds)| UsageAppData {
                name: (*name).into(),
                label: duration_label(*seconds).into(),
                share: *seconds as f32 / longest as f32,
            })
            .collect();
        let window = &self.settings_window;
        window.set_usage_total(duration_label(time.total(today)).into());
        window.set_usage_days(ModelRc::from(days.as_slice()));
        window.set_usage_apps(ModelRc::from(apps.as_slice()));
    }
}
