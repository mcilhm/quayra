//! The date in the Islamic calendar of the Indonesian Ministry of Religious Affairs (Kemenag).
//! Windows only knows the one of Saudi Arabia, which is often a day ahead.

use crate::features::calendar::Date;

const MONTHS: [&str; 12] = [
    "Muharram",
    "Safar",
    "Rabi al-Awwal",
    "Rabi al-Thani",
    "Jumada al-Ula",
    "Jumada al-Thani",
    "Rajab",
    "Shaban",
    "Ramadan",
    "Shawwal",
    "Dhu al-Qadah",
    "Dhu al-Hijjah",
];
const RAMADAN: u32 = 9;

/// Year and month of the first entry in `STARTS`.
const FIRST: (i32, u32) = (1448, 7);
/// First days of the months, from the "Kalender Hijriah Indonesia 2027" of Kemenag. Every
/// year brings a new one to add here.
const STARTS: [Date; 14] = [
    Date::new(2026, 12, 10),
    Date::new(2027, 1, 9),
    Date::new(2027, 2, 8),
    Date::new(2027, 3, 10),
    Date::new(2027, 4, 8),
    Date::new(2027, 5, 8),
    Date::new(2027, 6, 6),
    Date::new(2027, 7, 6),
    Date::new(2027, 8, 4),
    Date::new(2027, 9, 2),
    Date::new(2027, 10, 2),
    Date::new(2027, 10, 31),
    Date::new(2027, 11, 30),
    Date::new(2027, 12, 29),
];
/// Every month has at least this many days. More is not known of the last one.
const SHORTEST_MONTH: i64 = 29;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HijriDate {
    pub year: i32,
    /// 1 to 12
    pub month: u32,
    pub day: u32,
}

impl HijriDate {
    /// `None` outside the known months. `shift` moves the calendar by days, because the
    /// government confirms some months only the evening before.
    pub fn of(date: Date, shift: i32) -> Option<Self> {
        let day = date.day_number() + i64::from(shift);
        let index = STARTS.iter().rposition(|start| start.day_number() <= day)?;
        let day = day - STARTS[index].day_number() + 1;
        if index == STARTS.len() - 1 && day > SHORTEST_MONTH {
            return None;
        }
        let months = FIRST.1 as usize - 1 + index;
        Some(Self {
            year: FIRST.0 + (months / 12) as i32,
            month: (months % 12) as u32 + 1,
            day: day as u32,
        })
    }

    pub fn is_ramadan(self) -> bool {
        self.month == RAMADAN
    }

    /// "21 Rajab 1448"
    pub fn label(self) -> String {
        let month = MONTHS[self.month as usize - 1];
        format!("{} {month} {}", self.day, self.year)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::holidays::in_month;

    fn hijri(date: Date) -> (u32, u32, i32) {
        let date = HijriDate::of(date, 0).unwrap();
        (date.day, date.month, date.year)
    }

    /// The government sets both calendars, so they have to agree.
    #[test]
    fn islamic_holidays_fall_on_their_islamic_dates() {
        let mut found = 0;
        for month in 1..=12 {
            for holiday in in_month(2027, month).unwrap() {
                let expected = match (holiday.name, month) {
                    _ if holiday.is_leave => continue,
                    ("Isra Mikraj", 1) => (27, 7, 1448),
                    ("Eid al-Fitr", _) if holiday.date.day == 10 => (1, 10, 1448),
                    ("Eid al-Fitr", _) => (2, 10, 1448),
                    ("Eid al-Adha", _) => (10, 12, 1448),
                    ("Islamic New Year", _) => (1, 1, 1449),
                    ("Birthday of the Prophet", _) => (12, 3, 1449),
                    ("Isra Mikraj", _) => (27, 7, 1449),
                    _ => continue,
                };
                assert_eq!(hijri(holiday.date), expected, "{}", holiday.name);
                found += 1;
            }
        }
        assert_eq!(found, 7);
    }

    #[test]
    fn months_have_29_or_30_days_and_unknown_ones_stay_empty() {
        for pair in STARTS.windows(2) {
            let days = pair[1].day_number() - pair[0].day_number();
            assert!((29..=30).contains(&days), "{:?}", pair[0]);
        }
        assert_eq!(HijriDate::of(Date::new(2026, 12, 9), 0), None);
        assert!(HijriDate::of(Date::new(2028, 1, 26), 0).is_some());
        assert_eq!(HijriDate::of(Date::new(2028, 1, 27), 0), None);
        let today = HijriDate::of(Date::new(2026, 12, 30), 0).unwrap();
        assert_eq!(today.label(), "21 Rajab 1448");
    }

    #[test]
    fn ramadan_can_be_moved_by_a_day() {
        let is_ramadan = |day, shift| {
            let date = HijriDate::of(Date::new(2027, 2, day), shift);
            date.unwrap().is_ramadan()
        };
        assert!(!is_ramadan(7, 0) && is_ramadan(8, 0));
        assert!(!is_ramadan(8, -1) && is_ramadan(9, -1));
        assert!(is_ramadan(7, 1));
        assert!(!HijriDate::of(Date::new(2027, 3, 10), 0)
            .unwrap()
            .is_ramadan());
    }
}
