//! What the day brings: prayer times, weather, agenda, and the activity in the bar.

use std::cell::{Cell, RefCell};
use std::fs;
use std::rc::Rc;
use std::time::{Duration, Instant};

use slint::ModelRc;

use crate::features::agenda::{events, Event};
use crate::features::calendar::Date;
use crate::features::config::replace_file;
use crate::features::config::schema::TaskbarItem;
use crate::features::prayer::{clock, next_prayer, prayer_times, Prayer, PrayerTimes};
use crate::features::weather::{Sky, Weather};
use crate::os::windows::online;
use crate::os::windows::protect::{protect, unprotect};
use crate::os::windows::window_tasks::{minutes_since_midnight, today, utc_offset_minutes};
use crate::{AgendaData, PrayerData};

use super::{on_ui_thread, AppController};

const WEATHER_INTERVAL: Duration = Duration::from_secs(30 * 60);
const FEED_INTERVAL: Duration = Duration::from_secs(15 * 60);
const RETRY_INTERVAL: Duration = Duration::from_secs(5 * 60);
/// How long before a prayer or an event the bar starts to mention it.
const NOTICE_MINUTES: i32 = 20;
const AGENDA_ROWS: usize = 5;
const DAY: i64 = 24 * 60;

#[derive(Default)]
pub(super) struct DayInfo {
    weather: RefCell<Option<Weather>>,
    next_weather: Cell<Option<Instant>>,
    /// The calendar address. It works like a password, so it is stored encrypted and never
    /// written to the config file.
    feed_url: RefCell<Option<String>>,
    feed_text: RefCell<Option<Rc<str>>>,
    next_feed: Cell<Option<Instant>>,
    /// Events of today and tomorrow, and the day they were read for.
    agenda: RefCell<(Option<Date>, Vec<Event>)>,
}

/// Whether the time for the next request has come. Schedules a retry in case it fails.
fn is_due(next: &Cell<Option<Instant>>) -> bool {
    let now = Instant::now();
    if next.get().is_some_and(|next| now < next) {
        return false;
    }
    next.set(Some(now + RETRY_INTERVAL));
    true
}

fn sky_glyph(weather: &Weather) -> &'static str {
    match weather.sky {
        Sky::Clear if weather.is_day => "\u{e706}",
        Sky::Clear => "\u{e708}",
        Sky::Rain => "\u{eb42}",
        Sky::Storm => "\u{e945}",
        Sky::Cloudy | Sky::Fog | Sky::Snow => "\u{e753}",
    }
}

fn left_label(minutes: i32) -> String {
    match (minutes / 60, minutes % 60) {
        (0, minutes) => format!("{minutes} mnt lagi"),
        (hours, 0) => format!("{hours} jam lagi"),
        (hours, minutes) => format!("{hours} jam {minutes} mnt lagi"),
    }
}

impl AppController {
    pub(super) fn load_calendar_feed(&self) {
        *self.day.feed_url.borrow_mut() = fs::read(self.data_file("calendar.bin"))
            .ok()
            .and_then(|data| unprotect(&data))
            .and_then(|data| String::from_utf8(data).ok());
    }

    pub(super) fn has_calendar_feed(&self) -> bool {
        self.day.feed_url.borrow().is_some()
    }

    /// Checks the address before it is stored, so a typo is noticed right away.
    pub(super) fn save_calendar_feed(self: &Rc<Self>, url: String) {
        let path = self.data_file("calendar.bin");
        if url.trim().is_empty() {
            let _ = fs::remove_file(path);
            *self.day.feed_url.borrow_mut() = None;
            *self.day.feed_text.borrow_mut() = None;
            self.refresh_agenda();
            self.calendar_feed_saved(Ok("Alamat kalender dihapus".to_string()));
            return;
        }
        std::thread::spawn(move || {
            let result = online::calendar_feed(&url).and_then(|text| {
                protect(url.as_bytes()).and_then(|data| replace_file(&path, &data))?;
                Ok((url, text))
            });
            on_ui_thread(move |ctrl| {
                let message = result.map(|(url, text)| {
                    *ctrl.day.feed_url.borrow_mut() = Some(url);
                    ctrl.feed_arrived(text);
                    "Kalender terhubung".to_string()
                });
                ctrl.calendar_feed_saved(message);
            });
        });
    }

    fn feed_arrived(&self, text: String) {
        *self.day.feed_text.borrow_mut() = Some(text.into());
        self.day.next_feed.set(Some(Instant::now() + FEED_INTERVAL));
        self.refresh_agenda();
        self.refresh_activity();
    }

    /// After the settings changed: ask right away instead of waiting for the next time.
    pub(super) fn restart_day_info(&self) {
        self.day.next_weather.set(None);
        self.day.next_feed.set(None);
        self.refresh_day_info();
    }

    /// Runs with the clock, once a minute.
    pub(super) fn refresh_day_info(&self) {
        let (calendar, place) = {
            let dom = self.domain.borrow();
            (
                dom.config.calendar.clone(),
                dom.config.location.coordinates(),
            )
        };
        if !calendar.weather {
            *self.day.weather.borrow_mut() = None;
        } else if let Some((latitude, longitude)) = place.filter(|_| is_due(&self.day.next_weather))
        {
            std::thread::spawn(move || {
                // Without a connection the last known weather stays until the next attempt.
                if let Ok(weather) = online::weather(latitude, longitude) {
                    on_ui_thread(move |ctrl| {
                        *ctrl.day.weather.borrow_mut() = Some(weather);
                        ctrl.day
                            .next_weather
                            .set(Some(Instant::now() + WEATHER_INTERVAL));
                        ctrl.show_weather();
                    });
                }
            });
        }
        let feed = self.day.feed_url.borrow().clone();
        if let Some(url) = feed.filter(|_| calendar.agenda && is_due(&self.day.next_feed)) {
            std::thread::spawn(move || {
                if let Ok(text) = online::calendar_feed(&url) {
                    on_ui_thread(move |ctrl| ctrl.feed_arrived(text));
                }
            });
        }
        if self.day.agenda.borrow().0 != Some(today()) {
            self.refresh_agenda();
        }
        self.show_weather();
        self.show_prayers();
        self.show_agenda();
        self.refresh_activity();
    }

    fn show_weather(&self) {
        let weather = *self.day.weather.borrow();
        let (glyph, short, long) = match weather {
            Some(weather) => (
                sky_glyph(&weather),
                weather.temperature(),
                format!("{} {}", weather.temperature(), weather.sky.label()),
            ),
            None => Default::default(),
        };
        self.taskbar_window.set_weather(short.into());
        self.taskbar_window.set_weather_glyph(glyph.into());
        self.flyout_window.set_weather(long.into());
        self.flyout_window.set_weather_glyph(glyph.into());
    }

    /// Today's times, and the next prayer with the minutes left until then.
    fn prayers(&self) -> Option<(PrayerTimes, Prayer, i32)> {
        let dom = self.domain.borrow();
        if !dom.config.calendar.prayer_times {
            return None;
        }
        let (latitude, longitude) = dom.config.location.coordinates()?;
        let offset = utc_offset_minutes();
        let date = today();
        let tomorrow = Date::from_day_number(date.day_number() + 1);
        let times = prayer_times(date, latitude, longitude, offset)?;
        let next = prayer_times(tomorrow, latitude, longitude, offset)?;
        let (prayer, left) = next_prayer(&times, &next, minutes_since_midnight());
        Some((times, prayer, left))
    }

    fn show_prayers(&self) {
        let Some((times, next, left)) = self.prayers() else {
            self.flyout_window.set_prayers(ModelRc::default());
            return;
        };
        let rows: Vec<PrayerData> = times
            .iter()
            .filter(|(prayer, _)| *prayer != Prayer::Sunrise)
            .map(|(prayer, time)| PrayerData {
                name: prayer.name().into(),
                time: clock(*time).into(),
                next: *prayer == next,
            })
            .collect();
        self.flyout_window
            .set_prayers(ModelRc::from(rows.as_slice()));
        self.flyout_window
            .set_prayer_title(format!("{} {}", next.name(), left_label(left)).into());
    }

    fn refresh_agenda(&self) {
        let date = today();
        let feed = self.day.feed_text.borrow().clone();
        let list = feed
            .map(|text| events(&text, date, 2, i64::from(utc_offset_minutes())))
            .unwrap_or_default();
        *self.day.agenda.borrow_mut() = (Some(date), list);
        self.show_agenda();
    }

    fn show_agenda(&self) {
        let is_on = self.domain.borrow().config.calendar.agenda;
        let has_feed = self.day.feed_text.borrow().is_some();
        self.flyout_window.set_has_agenda(is_on && has_feed);
        let midnight = today().day_number() * DAY;
        let now = midnight + i64::from(minutes_since_midnight());
        let agenda = self.day.agenda.borrow();
        let rows: Vec<AgendaData> = agenda
            .1
            .iter()
            .filter(|event| event.end > now || event.start >= now)
            .take(AGENDA_ROWS)
            .map(|event| {
                let time = if event.all_day {
                    "seharian".to_string()
                } else {
                    clock(event.start.rem_euclid(DAY) as i32)
                };
                let label = if event.start >= midnight + DAY {
                    format!("Besok {time}")
                } else {
                    let mut letters = time.chars();
                    let first = letters.next().map(|c| c.to_uppercase().to_string());
                    first.unwrap_or_default() + letters.as_str()
                };
                AgendaData {
                    time: label.into(),
                    title: event.title.as_str().into(),
                }
            })
            .collect();
        self.flyout_window
            .set_agenda(ModelRc::from(rows.as_slice()));
    }

    /// The next event that has not started, with the minutes left.
    fn next_event(&self) -> Option<(String, i32)> {
        let now = today().day_number() * DAY + i64::from(minutes_since_midnight());
        let agenda = self.day.agenda.borrow();
        let event = agenda
            .1
            .iter()
            .find(|event| !event.all_day && event.start > now)?;
        Some((event.title.clone(), (event.start - now) as i32))
    }

    /// Music while it plays, otherwise what comes up soon.
    pub(super) fn refresh_activity(&self) {
        let playing = self.now_playing().map(|media| {
            let text = if media.artist.is_empty() {
                media.title
            } else {
                format!("{}, {}", media.title, media.artist)
            };
            ("\u{e8d6}", text)
        });
        let soon = || {
            let prayer = self
                .prayers()
                .map(|(_, prayer, left)| (prayer.name().to_string(), left));
            let event = self
                .domain
                .borrow()
                .config
                .calendar
                .agenda
                .then(|| self.next_event())
                .flatten();
            prayer
                .into_iter()
                .chain(event)
                .filter(|(_, left)| *left <= NOTICE_MINUTES)
                .min_by_key(|(_, left)| *left)
                .map(|(name, left)| ("\u{e823}", format!("{name}, {}", left_label(left))))
        };
        self.activity_is_media.set(playing.is_some());
        let (glyph, text) = playing.or_else(soon).unwrap_or_default();
        self.taskbar_window.set_activity_glyph(glyph.into());
        self.taskbar_window.set_activity(text.into());
    }

    pub(super) fn bar_has(&self, item: TaskbarItem) -> bool {
        let dom = self.domain.borrow();
        let bar = &dom.config.taskbar;
        let groups = [&bar.left, &bar.center, &bar.right];
        bar.enabled && groups.iter().any(|group| group.contains(&item))
    }
}
