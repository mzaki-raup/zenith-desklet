//! `calendar`: this month as a grid of six weeks, with today marked
//! (DESIGN §7, Calendar). Sampled again just past local midnight, so the
//! grid turns over on time.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use zenith_core::clock::TICK_SLACK;
use zenith_core::format::{MONTHS, WEEKDAYS};
use zenith_core::provider::{Provider, ProviderError, ProviderKey, SampleCtx};
use zenith_core::value::{Key, Value, civil_from_days, days_from_civil, weekday};

use crate::key;

/// The month and the year: `December 2026`.
pub const TITLE: &str = "calendar.title";
/// The cells of the grid: six weeks of seven days.
pub const CELLS: usize = 42;

const DAY_S: u64 = 86_400;

/// The heading of column `n` (0–6): `Mo`, `Tu`, ...
pub fn weekday_key(n: usize) -> String {
    format!("calendar.weekday.{n}")
}

/// What cell `n` (0–41) shows when it is a day of this month other than
/// today: the day's number. Empty otherwise.
pub fn day_key(n: usize) -> String {
    format!("calendar.day.{n}")
}

/// What cell `n` shows when it is today: the day's number. Empty otherwise.
pub fn today_key(n: usize) -> String {
    format!("calendar.today.{n}")
}

pub fn provider_key() -> ProviderKey {
    ProviderKey::plain("calendar")
}

pub struct CalendarProvider {
    /// Minutes east of UTC right now.
    offset: fn() -> i32,
    /// The day a week starts on, 0 for Monday to 6 for Sunday.
    first_day: fn() -> u32,
}

impl CalendarProvider {
    pub fn new(offset: fn() -> i32, first_day: fn() -> u32) -> Self {
        Self { offset, first_day }
    }
}

fn text(text: &str) -> Value {
    Value::Text(text.into())
}

impl Provider for CalendarProvider {
    fn kind(&self) -> &'static str {
        "calendar"
    }

    fn min_interval(&self) -> Duration {
        Duration::from_secs(60)
    }

    fn sample(&mut self, ctx: &mut SampleCtx) -> Result<Vec<(Key, Value)>, ProviderError> {
        let since = ctx
            .now
            .duration_since(UNIX_EPOCH)
            .map_err(|_| ProviderError("the clock is before 1970".into()))?;
        let local_s = i64::try_from(since.as_secs())
            .map_err(|_| ProviderError("the clock is out of range".into()))?
            + i64::from((self.offset)()) * 60;
        let today = local_s.div_euclid(DAY_S as i64);
        let (year, month, day) = civil_from_days(today);
        let first = days_from_civil(year, month, 1);
        // The 1st of next month, whichever year that is in.
        let days = days_from_civil(year, month + 1, 1) - first;
        let first_day = (self.first_day)() % 7;
        // How many cells of the first week come before the 1st.
        let lead = i64::from((weekday(first) + 7 - first_day) % 7);

        let mut values = Vec::with_capacity(1 + 7 + 2 * CELLS);
        let month_name = MONTHS[(month.clamp(1, 12) - 1) as usize];
        values.push((key(TITLE), text(&format!("{month_name} {year}"))));
        for n in 0..7 {
            let name = WEEKDAYS[(first_day as usize + n) % 7];
            values.push((key(&weekday_key(n)), text(&name[..2])));
        }
        for n in 0..CELLS {
            let number = n as i64 - lead + 1;
            let shown = if (1..=days).contains(&number) {
                number.to_string()
            } else {
                String::new()
            };
            let is_today = number == i64::from(day);
            let (plain, marked) = if is_today {
                ("", shown.as_str())
            } else {
                (shown.as_str(), "")
            };
            values.push((key(&day_key(n)), text(plain)));
            values.push((key(&today_key(n)), text(marked)));
        }
        Ok(values)
    }

    /// Just past the next local midnight, or after `interval` if that comes
    /// first: the grid changes with the date and with nothing else.
    fn next_due(&self, now: SystemTime, interval: Duration) -> Option<Duration> {
        let since = now.duration_since(UNIX_EPOCH).ok()?;
        let local_s = i64::try_from(since.as_secs()).ok()? + i64::from((self.offset)()) * 60;
        // In 0..86_400.
        let into_day = local_s.rem_euclid(DAY_S as i64) as u64;
        let to_midnight = Duration::from_secs(DAY_S - into_day)
            .saturating_sub(Duration::from_nanos(u64::from(since.subsec_nanos())))
            + TICK_SLACK;
        Some(to_midnight.min(interval))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-12-19 15:30:00 UTC.
    const NOW_S: u64 = 1_797_694_200;

    fn sample(offset: fn() -> i32, first_day: fn() -> u32) -> Vec<(Key, Value)> {
        CalendarProvider::new(offset, first_day)
            .sample(&mut SampleCtx {
                now: UNIX_EPOCH + Duration::from_secs(NOW_S),
            })
            .expect("a sample")
    }

    fn shown(values: &[(Key, Value)], name: &str) -> String {
        match values.iter().find(|(k, _)| &**k == name) {
            Some((_, Value::Text(text))) => text.to_string(),
            other => panic!("{name}: {other:?}"),
        }
    }

    #[test]
    fn the_month_is_laid_out_from_the_first_day_of_the_week() {
        // December 2026 starts on a Tuesday; weeks from Monday.
        let values = sample(|| 0, || 0);
        assert_eq!(values.len(), 1 + 7 + 2 * CELLS);
        assert_eq!(shown(&values, TITLE), "December 2026");
        let heads: Vec<String> = (0..7).map(|n| shown(&values, &weekday_key(n))).collect();
        assert_eq!(heads, ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"]);
        assert_eq!(
            shown(&values, &day_key(0)),
            "",
            "Monday the 30th of November"
        );
        assert_eq!(shown(&values, &day_key(1)), "1");
        assert_eq!(shown(&values, &day_key(31)), "31");
        assert_eq!(shown(&values, &day_key(32)), "");
        // Today, the 19th, is in the marked set and not in the plain one.
        assert_eq!(shown(&values, &today_key(19)), "19");
        assert_eq!(shown(&values, &day_key(19)), "");
        let marked = (0..CELLS)
            .filter(|&n| !shown(&values, &today_key(n)).is_empty())
            .count();
        assert_eq!(marked, 1);
    }

    #[test]
    fn a_week_can_start_on_sunday() {
        let values = sample(|| 0, || 6);
        let heads: Vec<String> = (0..7).map(|n| shown(&values, &weekday_key(n))).collect();
        assert_eq!(heads, ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"]);
        // Sunday, Monday, then Tuesday the 1st.
        assert_eq!(shown(&values, &day_key(1)), "");
        assert_eq!(shown(&values, &day_key(2)), "1");
        assert_eq!(shown(&values, &today_key(20)), "19");
    }

    #[test]
    fn the_date_is_the_local_one() {
        // 15:30 UTC is already the 20th at UTC+9.
        let values = sample(|| 540, || 0);
        assert_eq!(shown(&values, &today_key(20)), "20");
        assert_eq!(shown(&values, &day_key(19)), "19");
    }

    #[test]
    fn february_in_a_leap_year_has_twenty_nine_days() {
        // 2024-02-10 12:00:00 UTC; February 2024 starts on a Thursday.
        let values = CalendarProvider::new(|| 0, || 0)
            .sample(&mut SampleCtx {
                now: UNIX_EPOCH + Duration::from_secs(1_707_566_400),
            })
            .expect("a sample");
        assert_eq!(shown(&values, TITLE), "February 2024");
        assert_eq!(shown(&values, &day_key(3)), "1");
        assert_eq!(shown(&values, &day_key(31)), "29");
        assert_eq!(shown(&values, &day_key(32)), "");
    }

    #[test]
    fn it_is_due_again_just_past_local_midnight() {
        let hour = Duration::from_secs(3600);
        let at = |s: u64, ms: u64| UNIX_EPOCH + Duration::from_secs(s) + Duration::from_millis(ms);
        // 15:30 UTC at UTC+8 is 23:30 local: half an hour to go.
        let p = CalendarProvider::new(|| 480, || 0);
        assert_eq!(
            p.next_due(at(NOW_S, 0), hour),
            Some(Duration::from_secs(1800) + TICK_SLACK)
        );
        assert_eq!(
            p.next_due(at(NOW_S + 1799, 250), hour),
            Some(Duration::from_millis(750) + TICK_SLACK)
        );
        // Far from midnight it is asked again after the interval, which
        // costs a sample and, the date being the same, redraws nothing.
        let utc = CalendarProvider::new(|| 0, || 0);
        assert_eq!(utc.next_due(at(NOW_S, 0), hour), Some(hour));
    }
}
