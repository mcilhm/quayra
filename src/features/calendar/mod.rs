//! Month grid and relative times for the notification panel.

pub const WEEKDAYS: [&str; 7] = ["Sen", "Sel", "Rab", "Kam", "Jum", "Sab", "Min"];
const DAYS: [&str; 7] = [
    "Senin", "Selasa", "Rabu", "Kamis", "Jumat", "Sabtu", "Minggu",
];
const MONTHS: [&str; 12] = [
    "Januari", "Februari", "Maret", "April", "Mei", "Juni", "Juli", "Agustus", "September",
    "Oktober", "November", "Desember",
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Date {
    pub year: i32,
    /// 1 to 12
    pub month: u32,
    pub day: u32,
}

impl Date {
    /// Days since 1970-01-01 in the Gregorian calendar.
    fn day_number(self) -> i64 {
        // Counting years from March puts the leap day at the end.
        let year = i64::from(self.year) - i64::from(self.month <= 2);
        let era = year.div_euclid(400);
        let year_of_era = year.rem_euclid(400);
        let month = (i64::from(self.month) + 9) % 12;
        let day_of_year = (153 * month + 2) / 5 + i64::from(self.day) - 1;
        let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
        era * 146_097 + day_of_era - 719_468
    }

    /// 0 is Monday.
    fn weekday(self) -> usize {
        (self.day_number() + 3).rem_euclid(7) as usize
    }

    pub fn long_label(self) -> String {
        format!(
            "{}, {} {}",
            DAYS[self.weekday()],
            self.day,
            MONTHS[self.month as usize - 1]
        )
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
    let (next_year, next_month) = shifted_month(first, 1);
    let next = Date {
        year: next_year,
        month: next_month,
        day: 1,
    };
    let days = (next.day_number() - first.day_number()) as u32;
    let mut cells = vec![0; first.weekday()];
    cells.extend(1..=days);
    cells.resize(cells.len().next_multiple_of(7), 0);
    cells
}

/// How long ago something happened, both in Unix seconds.
pub fn relative_time(now: i64, then: i64) -> String {
    let minutes = (now - then).max(0) / 60;
    match minutes {
        0 => "Baru saja".to_string(),
        1..=59 => format!("{minutes} mnt"),
        60..=1_439 => format!("{} jam", minutes / 60),
        _ => format!("{} hari", minutes / 1_440),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weekdays_and_month_lengths_match_known_dates() {
        let date = |year, month, day| Date { year, month, day };
        assert_eq!(date(1970, 1, 1).day_number(), 0);
        assert_eq!(date(2026, 12, 24).long_label(), "Kamis, 24 Desember");
        assert_eq!(date(2024, 2, 29).weekday(), 3);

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
        assert_eq!(relative_time(1_000, 990), "Baru saja");
        assert_eq!(relative_time(10_000, 10_000 - 300), "5 mnt");
        assert_eq!(relative_time(100_000, 100_000 - 7_200), "2 jam");
        assert_eq!(relative_time(1_000_000, 1_000_000 - 200_000), "2 hari");
    }
}
