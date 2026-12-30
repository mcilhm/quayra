//! Daily prayer times by the method of the Indonesian Ministry of Religious Affairs
//! (Kemenag): twilight angles of 20 and 18 degrees, the Shafi'i afternoon shadow, and a
//! safety margin of a few minutes.

use crate::features::calendar::Date;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prayer {
    /// Not a prayer, but the time to stop eating before a day of fasting.
    Imsak,
    Fajr,
    Sunrise,
    Dhuhr,
    Asr,
    Maghrib,
    Isha,
}

impl Prayer {
    pub fn name(self) -> &'static str {
        match self {
            Self::Imsak => "Imsak",
            Self::Fajr => "Fajr",
            Self::Sunrise => "Sunrise",
            Self::Dhuhr => "Dhuhr",
            Self::Asr => "Asr",
            Self::Maghrib => "Maghrib",
            Self::Isha => "Isha",
        }
    }
}

/// Minutes after local midnight, in the order of the day.
pub type PrayerTimes = [(Prayer, i32); 6];

/// Declination in radians and the equation of time in hours.
fn sun(days_since_2000: f64) -> (f64, f64) {
    let anomaly = (357.529 + 0.985_600_28 * days_since_2000).to_radians();
    let mean_longitude = (280.459 + 0.985_647_36 * days_since_2000).rem_euclid(360.0);
    let longitude =
        (mean_longitude + 1.915 * anomaly.sin() + 0.020 * (2.0 * anomaly).sin()).to_radians();
    let tilt = (23.439 - 0.000_000_36 * days_since_2000).to_radians();
    let ascension = (tilt.cos() * longitude.sin())
        .atan2(longitude.cos())
        .to_degrees()
        / 15.0;
    let equation = (mean_longitude / 15.0 - ascension + 12.0).rem_euclid(24.0) - 12.0;
    ((tilt.sin() * longitude.sin()).asin(), equation)
}

/// `None` near the poles, where the sun does not reach the needed angles.
pub fn prayer_times(
    date: Date,
    latitude: f64,
    longitude: f64,
    utc_offset_minutes: i32,
) -> Option<PrayerTimes> {
    // 2000-01-01 is day 10957 since 1970; the formulas count from its noon.
    let day = (date.day_number() - 10_957) as f64 - 0.5 - longitude / 360.0;
    let latitude = latitude.to_radians();
    let shift = f64::from(utc_offset_minutes) - longitude * 4.0;

    // Minutes from midnight at which the sun is `angle` degrees below the horizon. `guess` is
    // the rough hour, which only decides where the sun is read.
    let at_angle = |angle: f64, guess: f64, after_noon: bool| {
        let (declination, equation) = sun(day + guess / 24.0);
        let cosine = (-angle.to_radians().sin() - declination.sin() * latitude.sin())
            / (declination.cos() * latitude.cos());
        let hours = (cosine.abs() <= 1.0).then(|| cosine.acos().to_degrees() / 15.0)?;
        let noon = 12.0 - equation;
        let hour = if after_noon {
            noon + hours
        } else {
            noon - hours
        };
        Some(hour * 60.0 + shift)
    };
    let noon = (12.0 - sun(day + 0.5).1) * 60.0 + shift;
    let shadow = 1.0 + (latitude - sun(day + 13.0 / 24.0).0).abs().tan();
    let asr_angle = -(1.0 / shadow).atan().to_degrees();

    // One degree instead of 0.833 leaves room for places above sea level.
    let later = |time: f64, margin: f64| (time + margin).ceil() as i32;
    Some([
        (Prayer::Fajr, later(at_angle(20.0, 5.0, false)?, 2.0)),
        (
            Prayer::Sunrise,
            (at_angle(1.0, 6.0, false)? - 2.0).floor() as i32,
        ),
        (Prayer::Dhuhr, later(noon, 3.0)),
        (Prayer::Asr, later(at_angle(asr_angle, 13.0, true)?, 2.0)),
        (Prayer::Maghrib, later(at_angle(1.0, 18.0, true)?, 2.0)),
        (Prayer::Isha, later(at_angle(18.0, 18.0, true)?, 2.0)),
    ])
}

/// Minutes from imsak to Fajr in the schedules of Kemenag.
const IMSAK_MARGIN: i32 = 10;
/// A reminder that comes later than this, after the PC slept, is of no use anymore.
const LATEST_REMINDER: i64 = 5;

/// What happens on a day, in minutes after midnight.
pub type Schedule = Vec<(Prayer, i32)>;

/// What to show and announce on a day. Sunrise only marks the end of Fajr, so it is left out.
pub fn schedule(times: &PrayerTimes, is_ramadan: bool) -> Schedule {
    let imsak = is_ramadan.then_some((Prayer::Imsak, times[0].1 - IMSAK_MARGIN));
    let prayers = times.iter().copied();
    imsak
        .into_iter()
        .chain(prayers.filter(|(prayer, _)| *prayer != Prayer::Sunrise))
        .collect()
}

/// What comes next after `now` (minutes after midnight) and how many minutes are left.
pub fn next_prayer(today: &[(Prayer, i32)], tomorrow: &[(Prayer, i32)], now: i32) -> (Prayer, i32) {
    today
        .iter()
        .find(|(_, time)| *time > now)
        .map(|(prayer, time)| (*prayer, time - now))
        .unwrap_or((tomorrow[0].0, tomorrow[0].1 + 24 * 60 - now))
}

/// What began after `last` and until `now`. Both count minutes on the same clock as `midnight`,
/// the start of the day.
pub fn due(
    schedule: &[(Prayer, i32)],
    midnight: i64,
    last: i64,
    now: i64,
) -> Option<(Prayer, i32)> {
    let after = last.max(now - LATEST_REMINDER - 1);
    let began = |time: i32| (after + 1..=now).contains(&(midnight + i64::from(time)));
    schedule.iter().copied().rfind(|(_, time)| began(*time))
}

pub fn clock(minutes: i32) -> String {
    let minutes = minutes.rem_euclid(24 * 60);
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::location::coordinates;

    /// Published by Kemenag for 20 March, 21 June, and 24 December 2026.
    const OFFICIAL: [(&str, i32, [&str; 3]); 6] = [
        (
            "Jakarta",
            7,
            [
                "04:42 05:54 12:04 15:13 18:07 19:15",
                "04:40 05:58 11:58 15:19 17:51 19:05",
                "04:15 05:34 11:56 15:22 18:10 19:25",
            ],
        ),
        (
            "Banda Aceh",
            7,
            [
                "05:29 06:40 12:50 15:59 18:53 20:01",
                "05:04 06:24 12:44 16:10 18:57 20:13",
                "05:23 06:41 12:42 16:03 18:35 19:50",
            ],
        ),
        (
            "Makassar",
            8,
            [
                "04:52 06:03 12:13 15:21 18:16 19:25",
                "04:48 06:06 12:08 15:29 18:02 19:16",
                "04:26 05:46 12:05 15:31 18:18 19:33",
            ],
        ),
        (
            "Jayapura",
            9,
            [
                "04:27 05:38 11:48 14:52 17:51 18:59",
                "04:18 05:36 11:42 15:06 17:41 18:56",
                "04:06 05:25 11:40 15:06 17:48 19:03",
            ],
        ),
        (
            "Surabaya",
            7,
            [
                "04:18 05:30 11:40 14:51 17:43 18:52",
                "04:19 05:37 11:34 14:54 17:25 18:39",
                "03:49 05:09 11:32 14:58 17:48 19:04",
            ],
        ),
        (
            "Denpasar",
            8,
            [
                "05:08 06:20 12:30 15:43 18:33 19:42",
                "05:11 06:29 12:24 15:43 18:13 19:27",
                "04:36 05:56 12:22 15:48 18:41 19:57",
            ],
        ),
    ];

    #[test]
    fn times_match_the_official_schedule_within_one_minute() {
        let mut exact = 0;
        for (city, offset, days) in OFFICIAL {
            let (latitude, longitude) = coordinates(city).unwrap();
            for ((month, day), official) in [(3, 20), (6, 21), (12, 24)].into_iter().zip(days) {
                let date = Date {
                    year: 2026,
                    month,
                    day,
                };
                let times = prayer_times(date, latitude, longitude, offset * 60).unwrap();
                for ((prayer, minutes), expected) in times.iter().zip(official.split(' ')) {
                    let (hour, minute) = expected.split_once(':').unwrap();
                    let expected: i32 =
                        hour.parse::<i32>().unwrap() * 60 + minute.parse::<i32>().unwrap();
                    let difference = (minutes - expected).abs();
                    assert!(
                        difference <= 1,
                        "{city} {month}/{day} {prayer:?}: {difference}"
                    );
                    exact += i32::from(difference == 0);
                }
            }
        }
        assert!(exact >= 90, "only {exact} of 108 times are exact");
    }

    #[test]
    fn the_next_prayer_skips_sunrise_and_wraps_to_tomorrow() {
        let (latitude, longitude) = coordinates("Jakarta").unwrap();
        let day = |day| {
            let date = Date {
                year: 2026,
                month: 12,
                day,
            };
            schedule(
                &prayer_times(date, latitude, longitude, 420).unwrap(),
                false,
            )
        };
        let (today, tomorrow) = (day(24), day(25));
        assert_eq!(next_prayer(&today, &tomorrow, 5 * 60).0, Prayer::Dhuhr);
        let (prayer, left) = next_prayer(&today, &tomorrow, 23 * 60);
        assert_eq!(prayer, Prayer::Fajr);
        assert!((5 * 60..5 * 60 + 20).contains(&left));
        assert_eq!(clock(18 * 60 + 5), "18:05");
        // The polar night has no sunrise.
        let north = Date {
            year: 2026,
            month: 12,
            day: 24,
        };
        assert!(prayer_times(north, 78.0, 15.0, 60).is_none());
    }

    #[test]
    fn imsak_is_part_of_ramadan_only() {
        let (latitude, longitude) = coordinates("Jakarta").unwrap();
        let times = prayer_times(Date::new(2027, 2, 8), latitude, longitude, 420).unwrap();
        let (fasting, usual) = (schedule(&times, true), schedule(&times, false));
        assert_eq!(fasting[0], (Prayer::Imsak, times[0].1 - 10));
        assert_eq!(fasting[1..], usual);
        assert_eq!(usual.len(), 5);
        // On the evening before, imsak is what comes next.
        let (next, left) = next_prayer(&usual, &fasting, 23 * 60);
        assert_eq!((next, left), (Prayer::Imsak, fasting[0].1 + 60));
    }

    #[test]
    fn each_prayer_is_announced_once_and_never_late() {
        let day = [(Prayer::Fajr, 270), (Prayer::Dhuhr, 720)];
        let midnight = 1_000 * 24 * 60;
        let due = |last: i64, now: i64| {
            let found = due(&day, midnight, midnight + last, midnight + now);
            found.map(|(prayer, _)| prayer)
        };
        assert_eq!(due(269, 269), None);
        assert_eq!(due(269, 270), Some(Prayer::Fajr));
        assert_eq!(due(270, 270), None);
        assert_eq!(due(270, 271), None);
        // The PC slept.
        assert_eq!(due(-300, 275), Some(Prayer::Fajr));
        assert_eq!(due(-300, 276), None);
        assert_eq!(due(-300, 721), Some(Prayer::Dhuhr));
        // Someone set the clock back.
        assert_eq!(due(800, 720), None);
    }
}
