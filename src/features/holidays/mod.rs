//! Public holidays in Indonesia, kept here so that nothing has to be asked from the internet.

use crate::features::calendar::Date;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Holiday {
    pub date: Date,
    pub name: &'static str,
    /// "Cuti bersama": a day off next to a holiday, which not every employer gives.
    pub is_leave: bool,
}

/// Joint decree 1205, 3, and 2 of 2026 by three ministries. A new one comes out every autumn.
const YEAR: i32 = 2027;
const HOLIDAYS: [Holiday; 26] = [
    holiday(1, 1, "New Year"),
    holiday(1, 5, "Isra Mikraj"),
    leave(2, 5, "Chinese New Year"),
    holiday(2, 6, "Chinese New Year"),
    holiday(3, 8, "Nyepi"),
    leave(3, 9, "Eid al-Fitr"),
    holiday(3, 10, "Eid al-Fitr"),
    holiday(3, 11, "Eid al-Fitr"),
    leave(3, 12, "Eid al-Fitr"),
    leave(3, 15, "Eid al-Fitr"),
    leave(3, 25, "Good Friday"),
    holiday(3, 26, "Good Friday"),
    holiday(3, 28, "Easter"),
    holiday(5, 1, "Labor Day"),
    holiday(5, 6, "Ascension Day"),
    holiday(5, 17, "Eid al-Adha"),
    leave(5, 18, "Eid al-Adha"),
    leave(5, 19, "Vesak"),
    holiday(5, 20, "Vesak"),
    holiday(6, 1, "Pancasila Day"),
    holiday(6, 6, "Islamic New Year"),
    holiday(8, 15, "Birthday of the Prophet"),
    holiday(8, 17, "Independence Day"),
    leave(12, 24, "Christmas"),
    holiday(12, 25, "Christmas"),
    holiday(12, 26, "Isra Mikraj"),
];

const fn holiday(month: u32, day: u32, name: &'static str) -> Holiday {
    Holiday {
        date: Date::new(YEAR, month, day),
        name,
        is_leave: false,
    }
}

const fn leave(month: u32, day: u32, name: &'static str) -> Holiday {
    Holiday {
        is_leave: true,
        ..holiday(month, day, name)
    }
}

/// `None` for a year whose holidays are not known here.
pub fn in_month(year: i32, month: u32) -> Option<impl Iterator<Item = &'static Holiday>> {
    let found = HOLIDAYS.iter();
    (year == YEAR).then(|| found.filter(move |holiday| holiday.date.month == month))
}

/// One line for each holiday: its days, such as "10, 11", and its name.
pub fn lines(holidays: &[&Holiday]) -> Vec<(String, String)> {
    let mut lines: Vec<(&Holiday, String)> = Vec::new();
    for holiday in holidays {
        let same = lines
            .iter_mut()
            .find(|(first, _)| first.name == holiday.name && first.is_leave == holiday.is_leave);
        match same {
            Some((_, days)) => days.push_str(&format!(", {}", holiday.date.day)),
            None => lines.push((holiday, holiday.date.day.to_string())),
        }
    }
    let name = |holiday: &Holiday| match holiday.is_leave {
        true => format!("{}, joint leave", holiday.name),
        false => holiday.name.to_string(),
    };
    lines
        .into_iter()
        .map(|(holiday, days)| (days, name(holiday)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_decree_is_complete_and_in_order() {
        let leave = HOLIDAYS.iter().filter(|holiday| holiday.is_leave).count();
        assert_eq!((HOLIDAYS.len() - leave, leave), (18, 8));
        let day = |holiday: &Holiday| holiday.date.day_number();
        assert!(HOLIDAYS
            .windows(2)
            .all(|pair| day(&pair[0]) < day(&pair[1])));
        // The decree names these weekdays.
        let weekday = |month, day| Date::new(YEAR, month, day).weekday();
        assert_eq!((weekday(3, 10), weekday(5, 17), weekday(12, 24)), (2, 0, 4));
    }

    #[test]
    fn days_of_one_holiday_share_a_line() {
        let march: Vec<_> = in_month(2027, 3).unwrap().collect();
        let lines = lines(&march);
        let line = |index: usize| (lines[index].0.as_str(), lines[index].1.as_str());
        assert_eq!(line(0), ("8", "Nyepi"));
        assert_eq!(line(1), ("9, 12, 15", "Eid al-Fitr, joint leave"));
        assert_eq!(line(2), ("10, 11", "Eid al-Fitr"));
        assert_eq!(lines.len(), 6);
        assert_eq!(in_month(2027, 4).unwrap().count(), 0);
        assert!(in_month(2028, 1).is_none());
    }
}
