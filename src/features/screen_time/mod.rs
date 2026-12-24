//! How long each application was in front, per day. Only names and seconds are kept.

use std::collections::BTreeMap;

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

#[cfg(test)]
mod tests {
    use super::*;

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
