//! Reading an answer of JAKIM's e-Solat (docs/specs/prayer-times.md §4,
//! ADR-016).
//!
//! It is not a documented service, so nothing about it is trusted: the
//! answer must be JSON whatever it says it is, `status` must be `OK!` with
//! a list of days, and a day with a field missing or malformed, or with its
//! times out of order, is set aside whole. Fields nobody knows are passed
//! over, so one added cannot break it.

use serde_json::Value as Json;
use zenith_core::value::{civil_from_days, days_from_civil};

use super::calc::PRAYERS;

/// The most an answer may be before it is read: a whole year is 77 KB.
pub const MAX_BODY: usize = 256 * 1024;
/// JAKIM's times are Malaysia's clock, wherever the PC is.
const MALAYSIA: i64 = 8 * 3600;

/// One day's times for a zone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Day {
    /// Year, month, day.
    pub date: (i64, u32, u32),
    /// The Hijri date JAKIM gives for it: year, month, day.
    pub hijri: (i64, u32, u32),
    /// Seconds into the day on Malaysia's clock, in [`PRAYERS`]' order.
    pub times: [u32; 8],
}

impl Day {
    /// When the `n`th time is, in seconds since 1970.
    pub fn at(&self, n: usize) -> i64 {
        let (y, m, d) = self.date;
        days_from_civil(y, m, d) * 86_400 + i64::from(self.times[n]) - MALAYSIA
    }
}

/// What an answer said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// The days that could be read, as sent, and how many were set aside.
    Days { days: Vec<Day>, set_aside: usize },
    /// Nothing for that zone and time: a zone nobody has, or a year not
    /// published yet. Asking again would say the same.
    NoRecord,
}

/// Why an answer could not be read at all.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Unreadable {
    #[error("the answer is too large")]
    TooLarge,
    /// An error page, whatever it called itself, or an answer cut short.
    #[error("the answer is not JSON")]
    NotJson,
    #[error("e-Solat answered {0:?}")]
    Status(String),
    #[error("the answer is not what e-Solat sends: {0}")]
    Shape(&'static str),
}

pub fn parse(body: &[u8]) -> Result<Answer, Unreadable> {
    if body.len() > MAX_BODY {
        return Err(Unreadable::TooLarge);
    }
    let answer: Json = serde_json::from_slice(body).map_err(|_| Unreadable::NotJson)?;
    let status = answer.get("status").and_then(Json::as_str);
    match status.ok_or(Unreadable::Shape("no status"))? {
        "OK!" => {}
        "NO_RECORD!" => return Ok(Answer::NoRecord),
        other => return Err(Unreadable::Status(other.chars().take(40).collect())),
    }
    let list = answer.get("prayerTime").and_then(Json::as_array);
    let list = list.ok_or(Unreadable::Shape("prayerTime is not a list"))?;
    let days: Vec<Day> = list.iter().filter_map(day).collect();
    Ok(Answer::Days {
        set_aside: list.len() - days.len(),
        days,
    })
}

/// One of the list, if all of it is as it should be.
fn day(item: &Json) -> Option<Day> {
    let text = |field: &str| item.get(field).and_then(Json::as_str);
    let date = date(text("date")?)?;
    let hijri = hijri(text("hijri")?)?;
    let mut times = [0; 8];
    for (time, field) in times.iter_mut().zip(PRAYERS) {
        *time = clock(text(field)?)?;
    }
    times
        .windows(2)
        .all(|pair| pair[0] < pair[1])
        .then_some(Day { date, hijri, times })
}

/// A day that is in the calendar.
fn real(year: i64, month: u32, day: u32) -> Option<(i64, u32, u32)> {
    let date = (year, month, day);
    let known = (1900..=2200).contains(&year) && (1..=12).contains(&month) && day >= 1;
    (known && civil_from_days(days_from_civil(year, month, day)) == date).then_some(date)
}

/// `20-Nov-2026`, the month in Malay as e-Solat writes it or in English.
fn date(text: &str) -> Option<(i64, u32, u32)> {
    let mut parts = text.split('-');
    let (day, month, year) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() {
        return None;
    }
    let month = match month.to_ascii_lowercase().as_str() {
        "jan" => 1,
        "feb" => 2,
        "mac" | "mar" => 3,
        "apr" => 4,
        "mei" | "may" => 5,
        "jun" => 6,
        "jul" => 7,
        "ogos" | "ogo" | "aug" => 8,
        "sep" => 9,
        "okt" | "oct" => 10,
        "nov" => 11,
        "dis" | "dec" => 12,
        _ => return None,
    };
    real(year.parse().ok()?, month, day.parse().ok()?)
}

/// `1448-06-10`: a year, one of twelve months and one of thirty days.
fn hijri(text: &str) -> Option<(i64, u32, u32)> {
    let mut parts = text.split('-');
    let year: i64 = parts.next()?.parse().ok()?;
    let month: u32 = parts.next()?.parse().ok()?;
    let day: u32 = parts.next()?.parse().ok()?;
    let known =
        (1300..=1700).contains(&year) && (1..=12).contains(&month) && (1..=30).contains(&day);
    (known && parts.next().is_none()).then_some((year, month, day))
}

/// `05:49:00` or `05:49`, in seconds into the day.
fn clock(text: &str) -> Option<u32> {
    let mut parts = text.split(':');
    let hour: u32 = parts.next()?.parse().ok()?;
    let minute: u32 = parts.next()?.parse().ok()?;
    let second: u32 = match parts.next() {
        Some(second) => second.parse().ok()?,
        None => 0,
    };
    let known = hour < 24 && minute < 60 && second < 60 && parts.next().is_none();
    known.then_some(hour * 3600 + minute * 60 + second)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prayer::calc::{DHUHA, FAJR, ISHA};

    const SGR01: &str = include_str!("../prayer_fixtures/SGR01-month.json");
    const WLY01: &str = include_str!("../prayer_fixtures/WLY01-month.json");
    const JHR01: &str = include_str!("../prayer_fixtures/JHR01-month.json");
    const NO_RECORD: &str = include_str!("../prayer_fixtures/unknown-zone-no-record.json");
    const SAMPLE: &str = include_str!("../prayer_fixtures/jakim_sample.json");
    const PUBLISHED: &str = include_str!("../prayer_fixtures/jakim_reference.csv");

    fn days(body: &str) -> (Vec<Day>, usize) {
        match parse(body.as_bytes()).unwrap() {
            Answer::Days { days, set_aside } => (days, set_aside),
            Answer::NoRecord => panic!("no record"),
        }
    }

    #[test]
    fn a_recorded_month_reads_whole_and_as_the_portal_shows_it() {
        for (zone, body) in [("SGR01", SGR01), ("WLY01", WLY01), ("JHR01", JHR01)] {
            let (days, set_aside) = days(body);
            assert_eq!((days.len(), set_aside), (30, 0), "{zone}");
            assert_eq!(days[0].date, (2026, 11, 1));
            assert_eq!(days[29].date, (2026, 11, 30));
            // What JAKIM's own page showed for these days.
            let mut seen = 0;
            for line in PUBLISHED.lines().filter(|l| l.starts_with(zone)) {
                let fields: Vec<&str> = line.split(',').collect();
                let day: u32 = fields[1][8..].parse().unwrap();
                let got = &days[day as usize - 1];
                // No Dhuha on the page.
                let shown = got.times.iter().enumerate().filter(|(n, _)| *n != DHUHA);
                for ((_, time), want) in shown.zip(&fields[2..]) {
                    assert_eq!(Some(*time), clock(want), "{line}");
                }
                seen += 1;
            }
            assert_eq!(seen, 5, "{zone}");
        }
        let (days, _) = days(SGR01);
        assert_eq!(days[0].hijri, (1448, 5, 21));
        assert_eq!(days[0].times[FAJR], 5 * 3600 + 48 * 60);
        // 05:48 in Malaysia on 1 November 2026 is 21:48 the evening before.
        let midnight = days_from_civil(2026, 11, 1) * 86_400;
        assert_eq!(days[0].at(FAJR), midnight - 8 * 3600 + 5 * 3600 + 48 * 60);
        assert!(days[0].at(ISHA) > days[0].at(FAJR));
    }

    #[test]
    fn a_day_that_is_not_right_is_set_aside_whole_and_the_others_stay() {
        let (days, set_aside) = days(SAMPLE);
        assert!(days.len() >= 3, "{}", days.len());
        assert!(set_aside >= 7, "{set_aside}");
        // The first is as sent; the second has times without seconds.
        assert_eq!(days[0].date, (2026, 11, 20));
        assert_eq!(days[0].hijri, (1448, 6, 10));
        assert_eq!(days[1].times[FAJR], 5 * 3600 + 49 * 60);
        // Each kept day is a real one with its times in order.
        for day in &days {
            assert!(real(day.date.0, day.date.1, day.date.2).is_some());
            assert!(day.times.windows(2).all(|pair| pair[0] < pair[1]));
        }
        assert_eq!(date("31-Nov-2026"), None);
        assert_eq!(date("01-Ogos-2026"), Some((2026, 8, 1)));
        assert_eq!(date("01-Dis-2026"), Some((2026, 12, 1)));
        assert_eq!(date("1-Foo-2026"), None);
        assert_eq!(clock("25:00:00"), None);
        assert_eq!(clock("05:49"), Some(5 * 3600 + 49 * 60));
        assert_eq!(hijri("1448-13-01"), None);
    }

    #[test]
    fn what_is_no_list_of_days_says_which() {
        assert_eq!(parse(NO_RECORD.as_bytes()), Ok(Answer::NoRecord));
        assert_eq!(parse(b"<pre><h2>Error 500</h2>"), Err(Unreadable::NotJson));
        assert_eq!(parse(b"{}"), Err(Unreadable::Shape("no status")));
        assert_eq!(
            parse(br#"{"status":"BUSY"}"#),
            Err(Unreadable::Status("BUSY".into()))
        );
        assert_eq!(
            parse(br#"{"status":"OK!","prayerTime":{}}"#),
            Err(Unreadable::Shape("prayerTime is not a list"))
        );
        let large = vec![b' '; MAX_BODY + 1];
        assert_eq!(parse(&large), Err(Unreadable::TooLarge));
    }
}
