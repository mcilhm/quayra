//! Month grid and relative times for the notification panel.

pub const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const DAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Date {
    pub year: i32,
    /// 1 to 12
    pub month: u32,
    pub day: u32,
}

impl Date {
    pub const fn new(year: i32, month: u32, day: u32) -> Self {
        Self { year, month, day }
    }

    /// Days since 1970-01-01 in the Gregorian calendar.
    pub fn day_number(self) -> i64 {
        // Counting years from March puts the leap day at the end.
        let year = i64::from(self.year) - i64::from(self.month <= 2);
        let era = year.div_euclid(400);
        let year_of_era = year.rem_euclid(400);
        let month = (i64::from(self.month) + 9) % 12;
        let day_of_year = (153 * month + 2) / 5 + i64::from(self.day) - 1;
        let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
        era * 146_097 + day_of_era - 719_468
    }

    pub fn from_day_number(day: i64) -> Self {
        let shifted = day + 719_468;
        let era = shifted.div_euclid(146_097);
        let day_of_era = shifted.rem_euclid(146_097);
        let year_of_era =
            (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
        let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
        let month = (5 * day_of_year + 2) / 153;
        let month_of_year = (month + 2) % 12 + 1;
        Self {
            year: (era * 400 + year_of_era + i64::from(month_of_year <= 2)) as i32,
            month: month_of_year as u32,
            day: (day_of_year - (153 * month + 2) / 5 + 1) as u32,
        }
    }

    pub fn days_in_month(self) -> i64 {
        let (year, month) = shifted_month(self, 1);
        let first = Self { day: 1, ..self };
        let next = Self {
            year,
            month,
            day: 1,
        };
        next.day_number() - first.day_number()
    }

    /// 0 is Monday.
    pub fn weekday(self) -> usize {
        (self.day_number() + 3).rem_euclid(7) as usize
    }

    /// "Thu, 24 Dec"
    pub fn short_label(self) -> String {
        let month = &MONTHS[self.month as usize - 1][..3];
        format!("{}, {} {month}", WEEKDAYS[self.weekday()], self.day)
    }

    /// "Thursday, 24 December"
    pub fn long_label(self) -> String {
        format!(
            "{}, {} {}",
            DAYS[self.weekday()],
            self.day,
            MONTHS[self.month as usize - 1]
        )
    }
}

/// "Thu, 24 Dec  14:05", or "2:05 PM" without a date on a clock with 12 hours.
pub fn bar_label(date: Option<Date>, hour: u32, minute: u32, is_24h: bool) -> String {
    let time = if is_24h {
        format!("{hour:02}:{minute:02}")
    } else {
        let half = if hour < 12 { "AM" } else { "PM" };
        format!("{}:{minute:02} {half}", (hour + 11) % 12 + 1)
    };
    match date {
        Some(date) => format!("{}  {time}", date.short_label()),
        None => time,
    }
}

pub fn month_label(year: i32, month: u32) -> String {
    format!("{} {year}", MONTHS[month as usize - 1])
}

/// `month` moved by `offset` months.
pub fn shifted_month(date: Date, offset: i32) -> (i32, u32) {
    let index = date.year * 12 + date.month as i32 - 1 + offset;
    (index.div_euclid(12), index.rem_euclid(12) as u32 + 1)
}

/// Day numbers in weeks starting on Monday; 0 marks cells outside the month.
pub fn month_grid(year: i32, month: u32) -> Vec<u32> {
    let first = Date {
        year,
        month,
        day: 1,
    };
    let days = first.days_in_month() as u32;
    let mut cells = vec![0; first.weekday()];
    cells.extend(1..=days);
    cells.resize(cells.len().next_multiple_of(7), 0);
    cells
}

/// How long ago something happened, both in Unix seconds.
pub fn relative_time(now: i64, then: i64) -> String {
    let minutes = (now - then).max(0) / 60;
    match minutes {
        0 => "Just now".to_string(),
        1..=59 => format!("{minutes} min"),
        60..=1_439 => format!("{} h", minutes / 60),
        _ => format!("{} d", minutes / 1_440),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_has_24_or_12_hours() {
        let date = Date {
            year: 2026,
            month: 12,
            day: 24,
        };
        assert_eq!(bar_label(Some(date), 14, 5, true), "Thu, 24 Dec  14:05");
        assert_eq!(bar_label(None, 0, 0, false), "12:00 AM");
        assert_eq!(bar_label(None, 12, 30, false), "12:30 PM");
        assert_eq!(bar_label(None, 23, 59, false), "11:59 PM");
    }

    #[test]
    fn weekdays_and_month_lengths_match_known_dates() {
        let date = |year, month, day| Date { year, month, day };
        assert_eq!(date(1970, 1, 1).day_number(), 0);
        assert_eq!(date(2026, 12, 24).long_label(), "Thursday, 24 December");
        assert_eq!(date(2026, 5, 3).short_label(), "Sun, 3 May");
        assert_eq!(date(2024, 2, 29).weekday(), 3);

        for day in [-800_000, -1, 0, 59, 11_016, 20_811] {
            assert_eq!(Date::from_day_number(day).day_number(), day);
        }
        assert_eq!(Date::from_day_number(11_016), date(2000, 2, 29));

        let december = month_grid(2026, 12);
        assert_eq!(december[..3], [0, 1, 2]);
        assert_eq!(december.iter().max(), Some(&31));
        assert_eq!(december.len() % 7, 0);
        assert_eq!(month_grid(2024, 2).iter().max(), Some(&29));
        assert_eq!(month_grid(2100, 2).iter().max(), Some(&28));
    }

    #[test]
    fn months_shift_across_years_and_times_read_naturally() {
        let december = Date {
            year: 2026,
            month: 12,
            day: 24,
        };
        assert_eq!(shifted_month(december, 1), (2027, 1));
        assert_eq!(shifted_month(december, -12), (2025, 12));
        assert_eq!(relative_time(1_000, 990), "Just now");
        assert_eq!(relative_time(10_000, 10_000 - 300), "5 min");
        assert_eq!(relative_time(100_000, 100_000 - 7_200), "2 h");
        assert_eq!(relative_time(1_000_000, 1_000_000 - 200_000), "2 d");
    }
}
