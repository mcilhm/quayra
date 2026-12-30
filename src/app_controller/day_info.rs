//! What the day brings: prayer times, weather, agenda, and the activity in the bar.

use std::cell::{Cell, RefCell};
use std::fs;
use std::rc::Rc;
use std::time::{Duration, Instant};

use slint::{ModelRc, Timer, TimerMode};

use crate::features::agenda::{events, Event};
use crate::features::calendar::Date;
use crate::features::config::replace_file;
use crate::features::config::schema::BarItem;
use crate::features::hijri::HijriDate;
use crate::features::prayer::{clock, due, next_prayer, prayer_times, schedule, Prayer, Schedule};
use crate::features::weather::{Sky, Weather};
use crate::os::windows::online;
use crate::os::windows::protect::{protect, unprotect};
use crate::os::windows::toast;
use crate::os::windows::window_tasks::{minutes_since_midnight, today, utc_offset_minutes};
use crate::{AgendaData, PrayerData};

use super::{on_ui_thread, AppController};

const WEATHER_INTERVAL: Duration = Duration::from_secs(30 * 60);
const FEED_INTERVAL: Duration = Duration::from_secs(15 * 60);
const RETRY_INTERVAL: Duration = Duration::from_secs(5 * 60);
/// Twice a minute, so that a reminder is never a whole minute late.
const REMINDER_INTERVAL: Duration = Duration::from_secs(30);
/// How long before a prayer or an event the bar starts to mention it.
const NOTICE_MINUTES: i32 = 20;
const AGENDA_ROWS: usize = 5;
const DAY: i64 = 24 * 60;

/// Something from the internet, and how the last request for it went.
struct Loaded<T> {
    value: Option<T>,
    read_at: String,
    error: Option<String>,
}

impl<T> Default for Loaded<T> {
    fn default() -> Self {
        Self {
            value: None,
            read_at: String::new(),
            error: None,
        }
    }
}

impl<T> Loaded<T> {
    /// After an error the last value stays.
    fn update(&mut self, result: Result<T, String>, now: String) {
        match result {
            Ok(value) => {
                *self = Self {
                    value: Some(value),
                    read_at: now,
                    error: None,
                }
            }
            Err(error) => self.error = Some(error),
        }
    }

    /// Why there is nothing to show, or only something old. Empty if all is well.
    fn note(&self, name: &str) -> String {
        match (&self.value, &self.error) {
            (None, None) => format!("Loading the {name}"),
            (Some(_), None) => String::new(),
            (None, Some(error)) => {
                format!("Quayra could not load the {name}. {error} It tries again every 5 minutes.")
            }
            (Some(_), Some(error)) => {
                format!("This {name} is from {}. {error}", self.read_at)
            }
        }
    }
}

fn now_label() -> String {
    let time = clock(minutes_since_midnight());
    format!("{}, {time}", today().short_label())
}

#[derive(Default)]
pub(super) struct DayInfo {
    weather: RefCell<Loaded<Weather>>,
    next_weather: Cell<Option<Instant>>,
    /// The calendar address. It works like a password, so it is stored encrypted and never
    /// written to the config file.
    feed_url: RefCell<Option<String>>,
    feed_text: RefCell<Loaded<Rc<str>>>,
    next_feed: Cell<Option<Instant>>,
    /// Events of today and tomorrow, and the day they were read for.
    agenda: RefCell<(Option<Date>, Vec<Event>)>,
    reminder_timer: Timer,
    /// Until when prayers were announced, in minutes like `minutes_now`.
    reminded_until: Cell<i64>,
}

/// Minutes since 1970 on the clock of the user.
fn minutes_now() -> i64 {
    today().day_number() * DAY + i64::from(minutes_since_midnight())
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
        (0, minutes) => format!("in {minutes} min"),
        (hours, 0) => format!("in {hours} h"),
        (hours, minutes) => format!("in {hours} h {minutes} min"),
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
            *self.day.feed_text.borrow_mut() = Loaded::default();
            self.refresh_agenda();
            self.calendar_feed_saved(Ok("Calendar address removed".to_string()));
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
                    ctrl.feed_arrived(Ok(text));
                    "Calendar connected".to_string()
                });
                ctrl.calendar_feed_saved(message);
            });
        });
    }

    fn feed_arrived(&self, result: Result<String, String>) {
        if result.is_ok() {
            self.day.next_feed.set(Some(Instant::now() + FEED_INTERVAL));
        }
        let mut feed = self.day.feed_text.borrow_mut();
        feed.update(result.map(Rc::from), now_label());
        drop(feed);
        self.refresh_agenda();
        self.refresh_activity();
        self.layout_flyout();
    }

    fn weather_arrived(&self, place: (f64, f64), result: Result<Weather, String>) {
        // The user may have chosen another city in the meantime.
        if self.domain.borrow().config.location.coordinates() != Some(place) {
            return;
        }
        if result.is_ok() {
            let next = Instant::now() + WEATHER_INTERVAL;
            self.day.next_weather.set(Some(next));
        }
        self.day.weather.borrow_mut().update(result, now_label());
        self.show_weather();
        self.layout_flyout();
    }

    /// After the settings changed: ask right away instead of waiting for the next time.
    pub(super) fn restart_day_info(&self) {
        *self.day.weather.borrow_mut() = Loaded::default();
        self.day.next_weather.set(None);
        self.day.next_feed.set(None);
        self.sync_reminders();
        self.refresh_day_info();
    }

    /// Reminders have a timer of their own: the clock of the bar rests while the bar is hidden.
    pub(super) fn sync_reminders(&self) {
        if !self.domain.borrow().config.calendar.prayer_reminders {
            self.day.reminder_timer.stop();
            return;
        }
        self.day.reminded_until.set(minutes_now());
        self.day
            .reminder_timer
            .start(TimerMode::Repeated, REMINDER_INTERVAL, || {
                on_ui_thread(|ctrl| ctrl.remind_of_prayer());
            });
    }

    fn remind_of_prayer(&self) {
        let now = minutes_now();
        let last = self.day.reminded_until.replace(now);
        let date = today();
        let midnight = date.day_number() * DAY;
        let schedule = self.prayers_on(date).unwrap_or_default();
        let Some((prayer, time)) = due(&schedule, midnight, last, now) else {
            return;
        };
        let title = match prayer {
            Prayer::Imsak => "Imsak, 10 minutes until Fajr".to_string(),
            _ => format!("Time for {}", prayer.name()),
        };
        let place = self.domain.borrow().config.location.city.clone();
        let icon = self.data_file("icon.png");
        // Windows can take a moment to answer.
        std::thread::spawn(move || {
            let _ = toast::show(&title, &format!("{}, {place}", clock(time)), &icon);
        });
    }

    pub(super) fn hijri(&self, date: Date) -> Option<HijriDate> {
        let shift = self.domain.borrow().config.calendar.hijri_shift;
        HijriDate::of(date, shift.clamp(-1, 1))
    }

    fn prayers_on(&self, date: Date) -> Option<Schedule> {
        let place = self.domain.borrow().config.location.coordinates();
        let (latitude, longitude) = place?;
        let times = prayer_times(date, latitude, longitude, utc_offset_minutes())?;
        let is_ramadan = self.hijri(date).is_some_and(HijriDate::is_ramadan);
        Some(schedule(&times, is_ramadan))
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
        if let Some(place) = place.filter(|_| calendar.weather && is_due(&self.day.next_weather)) {
            std::thread::spawn(move || {
                let result = online::weather(place.0, place.1);
                on_ui_thread(move |ctrl| ctrl.weather_arrived(place, result));
            });
        }
        let feed = self.day.feed_url.borrow().clone();
        if let Some(url) = feed.filter(|_| calendar.agenda && is_due(&self.day.next_feed)) {
            std::thread::spawn(move || {
                let result = online::calendar_feed(&url);
                on_ui_thread(move |ctrl| {
                    // The user may have changed or removed the address in the meantime.
                    if ctrl.day.feed_url.borrow().as_ref() == Some(&url) {
                        ctrl.feed_arrived(result);
                    }
                });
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
        let (is_on, has_place) = {
            let dom = self.domain.borrow();
            let place = dom.config.location.coordinates();
            (dom.config.calendar.weather, place.is_some())
        };
        let weather = self.day.weather.borrow();
        let note = match (is_on, has_place) {
            (false, _) => String::new(),
            (true, false) => "Choose a city in Quayra settings to see the weather.".to_string(),
            (true, true) => weather.note("weather"),
        };
        self.flyout_window.set_weather_note(note.into());
        let (glyph, short, long) = match &weather.value {
            Some(weather) if is_on => (
                sky_glyph(weather),
                weather.temperature(),
                format!("{} {}", weather.temperature(), weather.sky.label()),
            ),
            _ => Default::default(),
        };
        self.top_bar_window.set_weather(short.into());
        self.top_bar_window.set_weather_glyph(glyph.into());
        self.flyout_window.set_weather(long.into());
        self.flyout_window.set_weather_glyph(glyph.into());
    }

    /// Today's times, and the next prayer with the minutes left until then.
    fn prayers(&self) -> Option<(Schedule, Prayer, i32)> {
        if !self.domain.borrow().config.calendar.prayer_times {
            return None;
        }
        let date = today();
        let times = self.prayers_on(date)?;
        let next = self.prayers_on(Date::from_day_number(date.day_number() + 1))?;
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
        let feed = self.day.feed_text.borrow().value.clone();
        let list = feed
            .map(|text| events(&text, date, 2, i64::from(utc_offset_minutes())))
            .unwrap_or_default();
        *self.day.agenda.borrow_mut() = (Some(date), list);
        self.show_agenda();
    }

    fn show_agenda(&self) {
        let is_on = self.domain.borrow().config.calendar.agenda;
        let note = if self.has_calendar_feed() {
            self.day.feed_text.borrow().note("agenda")
        } else {
            "Add a calendar address in Quayra settings.".to_string()
        };
        self.flyout_window.set_has_agenda(is_on);
        self.flyout_window.set_agenda_note(note.into());
        let midnight = today().day_number() * DAY;
        let now = midnight + i64::from(minutes_since_midnight());
        let agenda = self.day.agenda.borrow();
        let rows: Vec<AgendaData> = agenda
            .1
            .iter()
            .filter(|event| event.end > now || event.start >= now)
            .take(AGENDA_ROWS)
            .map(|event| {
                let time = clock(event.start.rem_euclid(DAY) as i32);
                let label = match (event.start >= midnight + DAY, event.all_day) {
                    (false, true) => "All day".to_string(),
                    (false, false) => time,
                    (true, true) => "Tomorrow".to_string(),
                    (true, false) => format!("Tomorrow {time}"),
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
        let now = minutes_now();
        let agenda = self.day.agenda.borrow();
        let event = agenda
            .1
            .iter()
            .find(|event| !event.all_day && event.start > now)?;
        Some((event.title.clone(), (event.start - now) as i32))
    }

    /// "Planning in 40 min". Empty without an event today or tomorrow.
    pub(super) fn next_event_label(&self) -> String {
        let is_on = self.domain.borrow().config.calendar.agenda;
        let event = is_on.then(|| self.next_event()).flatten();
        event.map_or(String::new(), |(title, left)| {
            format!("{title} {}", left_label(left))
        })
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
                .map(|(name, left)| ("\u{e823}", format!("{name} {}", left_label(left))))
        };
        self.activity_is_media.set(playing.is_some());
        let (glyph, text) = playing.or_else(soon).unwrap_or_default();
        self.top_bar_window.set_activity_glyph(glyph.into());
        self.top_bar_window.set_activity(text.into());
    }

    pub(super) fn bar_has(&self, item: BarItem) -> bool {
        let dom = self.domain.borrow();
        let bar = &dom.config.top_bar;
        let groups = [&bar.left, &bar.center, &bar.right];
        bar.enabled && groups.iter().any(|group| group.contains(&item))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_requests_are_explained_and_keep_the_last_value() {
        let mut weather = Loaded::default();
        assert_eq!(weather.note("weather"), "Loading the weather");
        weather.update(Err("No connection.".into()), "10:00".into());
        assert!(weather.note("weather").contains("No connection."));
        weather.update(Ok(29), "10:05".into());
        assert_eq!(weather.note("weather"), "");
        weather.update(Err("No connection.".into()), "10:35".into());
        assert_eq!(weather.value, Some(29));
        assert_eq!(
            weather.note("weather"),
            "This weather is from 10:05. No connection."
        );
    }
}
