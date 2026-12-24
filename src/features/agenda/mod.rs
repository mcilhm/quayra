//! Reads calendar events from an iCalendar (`.ics`) file.

use crate::features::calendar::Date;

const DAY: i64 = 24 * 60;
const WEEKDAYS: [&str; 7] = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    /// Minutes since 1970-01-01 00:00 in local time.
    pub start: i64,
    pub end: i64,
    pub all_day: bool,
    pub title: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Frequency {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

#[derive(Clone, Debug)]
struct Rule {
    frequency: Frequency,
    interval: i64,
    count: Option<i64>,
    until: Option<i64>,
    /// Which one in the month (0 for every, negative from the end) and the weekday.
    weekdays: Vec<(i64, usize)>,
    month_days: Vec<i64>,
}

#[derive(Default)]
struct RawEvent {
    uid: String,
    title: String,
    start: Option<(i64, bool)>,
    end: Option<i64>,
    rule: Option<Rule>,
    excluded: Vec<i64>,
    /// Set on a changed occurrence of a repeating event.
    replaces: Option<i64>,
    cancelled: bool,
}

/// Events that touch the `days` days from `first` on, in order.
///
/// ponytail: times with a named time zone count as local, and one offset is used for the
/// whole file. That is right unless the calendar belongs to another zone or the region
/// changes its clocks; read the VTIMEZONE blocks if that ever matters.
pub fn events(text: &str, first: Date, days: i64, utc_offset: i64) -> Vec<Event> {
    let raw = parse(text, utc_offset);
    let from = first.day_number();
    let window = from * DAY..(from + days) * DAY;
    let mut list = Vec::new();
    for event in raw.iter().filter(|event| !event.cancelled) {
        let Some((start, all_day)) = event.start else {
            continue;
        };
        let length = event
            .end
            .map_or(if all_day { DAY } else { 0 }, |end| (end - start).max(0));
        let mut add = |start: i64| {
            if start < window.end && (start + length > window.start || start >= window.start) {
                list.push(Event {
                    start,
                    end: start + length,
                    all_day,
                    title: event.title.clone(),
                });
            }
        };
        let Some(rule) = &event.rule else {
            add(start);
            continue;
        };
        let replaced = |time: i64| {
            raw.iter()
                .any(|other| other.uid == event.uid && other.replaces == Some(time))
        };
        let first_day = start.div_euclid(DAY);
        let mut seen = 0;
        // Counting needs every occurrence; without a count only the window matters.
        let search_from = match rule.count {
            Some(_) => first_day,
            None => first_day.max(from - length.div_euclid(DAY) - 1),
        };
        for day in search_from..from + days {
            if !rule.includes(first_day, day) {
                continue;
            }
            seen += 1;
            let time = day * DAY + start.rem_euclid(DAY);
            if rule.count.is_some_and(|count| seen > count)
                || rule.until.is_some_and(|until| time > until)
            {
                break;
            }
            if !event.excluded.contains(&time) && !replaced(time) {
                add(time);
            }
        }
    }
    list.sort_by(|a, b| a.start.cmp(&b.start).then(a.title.cmp(&b.title)));
    list
}

impl Rule {
    /// Whether an event that first happens on `first` also happens on `day`.
    fn includes(&self, first: i64, day: i64) -> bool {
        if day < first {
            return false;
        }
        let (start, date) = (Date::from_day_number(first), Date::from_day_number(day));
        let weekday = |day: i64| (day + 3).rem_euclid(7);
        let every = |distance: i64| distance % self.interval == 0;
        match self.frequency {
            Frequency::Daily => every(day - first),
            Frequency::Weekly => {
                let week = |day: i64| (day - weekday(day)).div_euclid(7);
                let on_weekday = if self.weekdays.is_empty() {
                    weekday(day) == weekday(first)
                } else {
                    self.weekdays
                        .iter()
                        .any(|(_, name)| *name as i64 == weekday(day))
                };
                on_weekday && every(week(day) - week(first))
            }
            Frequency::Monthly => {
                let months = |date: Date| i64::from(date.year) * 12 + i64::from(date.month);
                let of_month = i64::from(date.day);
                let length = date.days_in_month();
                let matches = if !self.month_days.is_empty() {
                    self.month_days
                        .iter()
                        .any(|wanted| *wanted == of_month || wanted + length + 1 == of_month)
                } else if !self.weekdays.is_empty() {
                    self.weekdays.iter().any(|(nth, name)| {
                        let from_start = (of_month - 1) / 7 + 1;
                        let from_end = -((length - of_month) / 7 + 1);
                        *name as i64 == weekday(day)
                            && (*nth == 0 || *nth == from_start || *nth == from_end)
                    })
                } else {
                    date.day == start.day
                };
                matches && every(months(date) - months(start))
            }
            Frequency::Yearly => {
                (date.month, date.day) == (start.month, start.day)
                    && every(i64::from(date.year - start.year))
            }
        }
    }
}

fn parse(text: &str, utc_offset: i64) -> Vec<RawEvent> {
    // Long lines continue on the next one after a space.
    let text = text
        .replace("\r\n", "\n")
        .replace("\n ", "")
        .replace("\n\t", "");
    let mut list = Vec::new();
    let mut current: Option<RawEvent> = None;
    // Alarms inside an event have properties with the same names.
    let mut nested = 0;
    for line in text.lines() {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let property = name
            .split(';')
            .next()
            .unwrap_or_default()
            .to_ascii_uppercase();
        match (property.as_str(), value) {
            ("BEGIN", "VEVENT") => current = Some(RawEvent::default()),
            ("END", "VEVENT") => list.extend(current.take()),
            ("BEGIN", _) if current.is_some() => nested += 1,
            ("END", _) if current.is_some() => nested -= 1,
            _ => {}
        }
        let Some(event) = current.as_mut().filter(|_| nested == 0) else {
            continue;
        };
        let time = |value: &str| parse_time(value, utc_offset);
        match property.as_str() {
            "UID" => event.uid = value.to_string(),
            "SUMMARY" => event.title = unescape(value),
            "DTSTART" => event.start = time(value),
            "DTEND" => event.end = time(value).map(|(time, _)| time),
            "RRULE" => event.rule = parse_rule(value, utc_offset),
            "EXDATE" => event
                .excluded
                .extend(value.split(',').filter_map(time).map(|(time, _)| time)),
            "RECURRENCE-ID" => event.replaces = time(value).map(|(time, _)| time),
            "STATUS" => event.cancelled = value.eq_ignore_ascii_case("CANCELLED"),
            _ => {}
        }
    }
    list
}

/// `20261224`, `20261224T140000`, or `20261224T070000Z`. The flag marks a whole day.
fn parse_time(value: &str, utc_offset: i64) -> Option<(i64, bool)> {
    let value = value.trim();
    let number = |from: usize, to: usize| value.get(from..to)?.parse::<u32>().ok();
    let date = Date {
        year: number(0, 4)? as i32,
        month: number(4, 6).filter(|month| (1..=12).contains(month))?,
        day: number(6, 8).filter(|day| (1..=31).contains(day))?,
    };
    let midnight = date.day_number() * DAY;
    if value.len() == 8 {
        return Some((midnight, true));
    }
    let minutes = i64::from(number(9, 11)? * 60 + number(11, 13)?);
    let offset = if value.ends_with('Z') { utc_offset } else { 0 };
    Some((midnight + minutes + offset, false))
}

fn parse_rule(value: &str, utc_offset: i64) -> Option<Rule> {
    let part = |wanted: &str| {
        value
            .split(';')
            .filter_map(|part| part.split_once('='))
            .find(|(name, _)| name.eq_ignore_ascii_case(wanted))
            .map(|(_, value)| value)
    };
    Some(Rule {
        frequency: match part("FREQ")? {
            "DAILY" => Frequency::Daily,
            "WEEKLY" => Frequency::Weekly,
            "MONTHLY" => Frequency::Monthly,
            "YEARLY" => Frequency::Yearly,
            _ => return None,
        },
        interval: part("INTERVAL")
            .and_then(|value| value.parse().ok())
            .filter(|interval| *interval > 0)
            .unwrap_or(1),
        count: part("COUNT").and_then(|value| value.parse().ok()),
        until: part("UNTIL")
            .and_then(|value| parse_time(value, utc_offset))
            // A date without a time includes that whole day.
            .map(|(time, all_day)| if all_day { time + DAY - 1 } else { time }),
        weekdays: part("BYDAY")
            .into_iter()
            .flat_map(|value| value.split(','))
            .filter_map(|day| {
                let (nth, name) = day.split_at_checked(day.len().checked_sub(2)?)?;
                let weekday = WEEKDAYS.iter().position(|known| *known == name)?;
                Some((nth.parse().unwrap_or(0), weekday))
            })
            .collect(),
        month_days: part("BYMONTHDAY")
            .into_iter()
            .flat_map(|value| value.split(','))
            .filter_map(|day| day.parse().ok())
            .collect(),
    })
}

fn unescape(value: &str) -> String {
    let mut text = String::with_capacity(value.len());
    let mut characters = value.chars();
    while let Some(character) = characters.next() {
        match character {
            '\\' => match characters.next() {
                Some('n' | 'N') => text.push(' '),
                Some(other) => text.push(other),
                None => {}
            },
            other => text.push(other),
        }
    }
    text.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIB: i64 = 7 * 60;

    fn calendar(events: &str) -> String {
        format!("BEGIN:VCALENDAR\r\n{events}END:VCALENDAR\r\n")
    }

    fn event(lines: &str) -> String {
        let lines = lines.trim().replace("\n            ", "\r\n");
        format!("BEGIN:VEVENT\r\n{lines}\r\nEND:VEVENT\r\n")
    }

    fn december(day: u32) -> Date {
        Date {
            year: 2026,
            month: 12,
            day,
        }
    }

    /// Day of the month, clock, and title.
    fn list(text: &str, first: Date, days: i64) -> Vec<(u32, String, String)> {
        events(text, first, days, WIB)
            .into_iter()
            .map(|event| {
                let date = Date::from_day_number(event.start.div_euclid(DAY));
                let minutes = event.start.rem_euclid(DAY);
                let time = format!("{:02}:{:02}", minutes / 60, minutes % 60);
                (date.day, time, event.title)
            })
            .collect()
    }

    #[test]
    fn utc_local_and_all_day_events_land_on_the_right_local_time() {
        let text = calendar(
            &[
                event(
                    "DTSTART:20261224T070000Z
            DTEND:20261224T080000Z
            SUMMARY:Meeting\\, sm
             all team",
                ),
                event(
                    "DTSTART;TZID=Asia/Jakarta:20261224T093000
            SUMMARY:Coffee
            BEGIN:VALARM
            SUMMARY:Must not be used
            END:VALARM",
                ),
                event(
                    "DTSTART;VALUE=DATE:20261225
            SUMMARY:Day off",
                ),
                event(
                    "DTSTART:20261224T100000
            STATUS:CANCELLED
            SUMMARY:Cancelled",
                ),
            ]
            .concat(),
        );
        let found = list(&text, december(24), 2);
        assert_eq!(
            found,
            [
                (24, "09:30".into(), "Coffee".into()),
                (24, "14:00".into(), "Meeting, small team".into()),
                (25, "00:00".into(), "Day off".into()),
            ]
        );
        assert!(events(&text, december(25), 1, WIB)[0].all_day);
    }

    #[test]
    fn repeating_events_respect_days_interval_end_exceptions_and_changes() {
        let weekly = calendar(
            &[
                event(
                    "UID:a
            DTSTART:20261201T090000
            RRULE:FREQ=WEEKLY;BYDAY=TU,TH
            EXDATE:20261203T090000
            SUMMARY:Standup",
                ),
                event(
                    "UID:a
            RECURRENCE-ID:20261208T090000
            DTSTART:20261208T110000
            SUMMARY:Standup pindah",
                ),
            ]
            .concat(),
        );
        let days: Vec<_> = list(&weekly, december(1), 12)
            .into_iter()
            .map(|(day, time, _)| (day, time))
            .collect();
        assert_eq!(
            days,
            [
                (1, "09:00".into()),
                (8, "11:00".into()),
                (10, "09:00".into())
            ]
        );

        let count = |rule: &str, first: Date, days: i64| {
            let text = calendar(&event(&format!(
                "DTSTART:20261201T090000\n            RRULE:{rule}\n            SUMMARY:x"
            )));
            list(&text, first, days)
                .into_iter()
                .map(|(day, ..)| day)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            count("FREQ=DAILY;INTERVAL=2;COUNT=3", december(1), 31),
            [1, 3, 5]
        );
        assert_eq!(count("FREQ=DAILY;UNTIL=20261203", december(2), 10), [2, 3]);
        assert_eq!(
            count("FREQ=WEEKLY;INTERVAL=2", december(1), 31),
            [1, 15, 29]
        );
        assert_eq!(count("FREQ=MONTHLY;BYDAY=-1FR", december(1), 31), [25]);
        assert_eq!(count("FREQ=MONTHLY;BYMONTHDAY=-1", december(1), 31), [31]);
        assert_eq!(count("FREQ=MONTHLY;BYDAY=2TU", december(1), 31), [8]);
        let next_year = Date {
            year: 2027,
            month: 12,
            day: 1,
        };
        assert_eq!(count("FREQ=YEARLY", next_year, 5), [1]);
    }

    #[test]
    fn broken_input_is_skipped_without_panicking() {
        for text in [
            "",
            "BEGIN:VEVENT\nDTSTART:2026\nEND:VEVENT",
            "BEGIN:VEVENT\nDTSTART:2026é224T0900\nSUMMARY:x\\\nRRULE:FREQ=WEEKLY;BYDAY=é\nEND:VEVENT",
            "END:VEVENT\nBEGIN:VEVENT",
        ] {
            assert!(events(text, december(24), 30, WIB).is_empty());
        }
    }
}
