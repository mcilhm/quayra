//! How long each application was in front, per day. Only names and seconds are kept.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::features::calendar::Date;

const KEPT_DAYS: i64 = 30;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenTime {
    /// Day number as text, because TOML only has text keys.
    #[serde(default)]
    days: BTreeMap<String, BTreeMap<String, u32>>,
}

impl ScreenTime {
    pub fn add(&mut self, date: Date, app: &str, seconds: u32) {
        if seconds == 0 || app.is_empty() {
            return;
        }
        let day = date.day_number();
        let apps = self.days.entry(day.to_string()).or_default();
        *apps.entry(app.to_string()).or_default() += seconds;
        self.days
            .retain(|key, _| key.parse::<i64>().is_ok_and(|key| key > day - KEPT_DAYS));
    }

    /// Most used first.
    pub fn apps(&self, date: Date) -> Vec<(&str, u32)> {
        let day = self.days.get(&date.day_number().to_string());
        let mut apps: Vec<(&str, u32)> = day
            .into_iter()
            .flatten()
            .map(|(name, seconds)| (name.as_str(), *seconds))
            .collect();
        apps.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        apps
    }

    pub fn total(&self, date: Date) -> u32 {
        self.apps(date).iter().map(|(_, seconds)| seconds).sum()
    }

    pub fn clear(&mut self) {
        self.days.clear();
    }
}

pub fn duration_label(seconds: u32) -> String {
    match (seconds / 3_600, seconds / 60 % 60) {
        (0, 0) => "Kurang dari 1 mnt".to_string(),
        (0, minutes) => format!("{minutes} mnt"),
        (hours, 0) => format!("{hours} jam"),
        (hours, minutes) => format!("{hours} jam {minutes} mnt"),
    }
}

/// A longer gap between two calls means the computer was asleep.
const LONGEST_GAP: Duration = Duration::from_secs(120);

/// The application in front and since when it has been counted.
#[derive(Default)]
pub struct Counter(Option<(String, Instant)>);

impl Counter {
    /// The application in front and the whole seconds since the last call. The rest is kept
    /// for the next one, since changing titles can cause many calls a second.
    pub fn advance(&mut self, now: Instant, is_present: bool) -> Option<(&str, u32)> {
        let (app, since) = self.0.as_mut()?;
        let elapsed = now.duration_since(*since);
        if !is_present || elapsed > LONGEST_GAP {
            *since = now;
            return None;
        }
        let seconds = elapsed.as_secs();
        *since += Duration::from_secs(seconds);
        Some((app, seconds as u32))
    }

    /// `None` when no application is in front.
    pub fn switch_to(&mut self, app: Option<&str>, now: Instant) {
        if self.0.as_ref().map(|(app, _)| app.as_str()) != app {
            self.0 = app.map(|app| (app.to_string(), now));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frequent_calls_do_not_lose_time_and_sleep_is_not_counted() {
        let start = Instant::now();
        let at = |milliseconds| start + Duration::from_millis(milliseconds);
        let mut counter = Counter::default();
        assert_eq!(counter.advance(at(0), true), None);
        counter.switch_to(Some("Editor"), at(0));
        let mut total = 0;
        for call in 1..=100 {
            total += counter.advance(at(call * 100), true).unwrap().1;
            counter.switch_to(Some("Editor"), at(call * 100));
        }
        assert_eq!(total, 10);

        assert_eq!(counter.advance(at(20_000), false), None);
        assert_eq!(counter.advance(at(25_000), true), Some(("Editor", 5)));
        assert_eq!(counter.advance(at(3_600_000), true), None);
        counter.switch_to(None, at(3_600_000));
        assert_eq!(counter.advance(at(3_601_000), true), None);
    }

    #[test]
    fn time_adds_up_per_day_and_old_days_are_dropped() {
        let date = |month, day| Date {
            year: 2026,
            month,
            day,
        };
        let mut time = ScreenTime::default();
        time.add(date(11, 1), "Lama", 60);
        time.add(date(12, 24), "Brave", 60);
        time.add(date(12, 24), "Code", 600);
        time.add(date(12, 24), "Brave", 120);
        time.add(date(12, 24), "", 120);
        assert_eq!(time.apps(date(12, 24)), [("Code", 600), ("Brave", 180)]);
        assert_eq!(time.total(date(12, 24)), 780);
        assert_eq!(time.total(date(11, 1)), 0);
        let text = toml::to_string(&time).unwrap();
        assert_eq!(toml::from_str::<ScreenTime>(&text).unwrap(), time);

        assert_eq!(duration_label(30), "Kurang dari 1 mnt");
        assert_eq!(duration_label(3_600), "1 jam");
        assert_eq!(duration_label(7_500), "2 jam 5 mnt");
    }
}
