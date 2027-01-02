//! `calendar`: this month as a grid of six weeks, with today marked
//! (DESIGN §7, Calendar). Sampled again just past local midnight, so the
//! grid turns over on time.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use zenith_core::clock::TICK_SLACK;
use zenith_core::format::WEEKDAYS;
use zenith_core::provider::{Provider, ProviderError, ProviderKey, SampleCtx};
use zenith_core::value::{Key, Table, Value, weekday};

use crate::{calendars, key};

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

/// The same in one of [`calendars::SYSTEMS`]: `name` is `title`, `day.<n>`,
/// `today.<n>`, `date` for today's whole date, or `with`: a table with a row
/// for each cell and what every other system numbers that day as a column.
pub fn system_key(system: &str, name: &str) -> String {
    format!("calendar.system.{system}.{name}")
}

pub fn provider_key() -> ProviderKey {
    ProviderKey::plain("calendar")
}

pub struct CalendarProvider {
    /// Minutes east of UTC right now.
    offset: fn() -> i32,
    /// The day a week starts on, 0 for Monday to 6 for Sunday.
    first_day: fn() -> u32,
    /// Where Prayer Times keeps JAKIM's months, whose Hijri date the
    /// `islamic` calendar then follows (docs/specs/prayer-times.md §8).
    jakim: Option<PathBuf>,
}

impl CalendarProvider {
    pub fn new(offset: fn() -> i32, first_day: fn() -> u32) -> Self {
        Self {
            offset,
            first_day,
            jakim: None,
        }
    }

    /// Follows JAKIM's Hijri date while a month of it is kept in `cache`.
    pub fn with_jakim(mut self, cache: &Path) -> Self {
        self.jakim = Some(cache.to_path_buf());
        self
    }
}

fn text(text: &str) -> Value {
    Value::Text(text.into())
}

/// The number of each day of `month`, which is `system`'s and has `lead`
/// cells before it, in every other system; `shift` is the Hijri one's.
fn others(system: &str, month: &calendars::Month, lead: i64, shift: i64) -> Value {
    let others = calendars::SYSTEMS.iter().filter(|other| **other != system);
    let columns: Vec<Key> = others.map(|other| key(other)).collect();
    let mut rows = vec![vec![text(""); columns.len()]; CELLS];
    for (at, other) in columns.iter().enumerate() {
        let mut now: Option<calendars::Month> = None;
        for of_month in 0..month.days {
            let day = month.first + of_month;
            // The month it was in yesterday, while that lasts.
            if now.as_ref().is_none_or(|m| day >= m.first + m.days) {
                now = calendars::month_with(other, day, shift);
            }
            let cell = usize::try_from(lead + of_month).ok();
            let cell = cell.and_then(|cell| rows.get_mut(cell));
            if let (Some(now), Some(cell)) = (&now, cell) {
                cell[at] = Value::Number((day - now.first + now.from) as f64);
            }
        }
    }
    Value::Table(Arc::new(Table { columns, rows }))
}

impl Provider for CalendarProvider {
    fn kind(&self) -> &'static str {
        "calendar"
    }

    fn min_interval(&self) -> Duration {
        Duration::from_secs(60)
    }

    /// With JAKIM's date it reads a file.
    fn is_blocking(&self) -> bool {
        self.jakim.is_some()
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
        let first_day = (self.first_day)() % 7;
        let kept = self.jakim.as_deref();
        let jakims = kept.and_then(|cache| crate::prayer::provider::kept_hijri(cache, today));
        let shift = jakims.and_then(|date| calendars::hijri_shift(today, date));
        let shift = shift.unwrap_or(0);

        let grids = calendars::SYSTEMS.len() + 1;
        let mut values = Vec::with_capacity(7 + grids * (2 + 2 * CELLS));
        for n in 0..7 {
            let name = WEEKDAYS[(first_day as usize + n) % 7];
            values.push((key(&weekday_key(n)), text(&name[..2])));
        }
        for system in calendars::SYSTEMS {
            let Some(month) = calendars::month_with(system, today, shift) else {
                continue;
            };
            // The Gregorian month has its keys without a system too.
            let plain = system == "gregorian";
            // How many cells of the first week come before the month.
            let lead = i64::from((weekday(month.first) + 7 - first_day) % 7);
            values.push((
                key(&system_key(system, "with")),
                others(system, &month, lead, shift),
            ));
            let mut add = |name: &str, shown: &str| {
                if plain && name != "date" {
                    values.push((key(&format!("calendar.{name}")), text(shown)));
                }
                values.push((key(&system_key(system, name)), text(shown)));
            };
            add("title", &month.title);
            add("date", &month.date);
            for n in 0..CELLS {
                let of_month = n as i64 - lead;
                let shown = if (0..month.days).contains(&of_month) {
                    (of_month + month.from).to_string()
                } else {
                    String::new()
                };
                let is_today = month.first + of_month == today;
                let (day, marked) = if is_today {
                    ("", shown.as_str())
                } else {
                    (shown.as_str(), "")
                };
                add(&format!("day.{n}"), day);
                add(&format!("today.{n}"), marked);
            }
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
    fn every_other_calendar_has_the_same_day_in_the_same_column() {
        let values = sample(|| 0, || 0);
        let marked = |system: &str| {
            let at =
                |n: &usize| !shown(&values, &system_key(system, &format!("today.{n}"))).is_empty();
            let found: Vec<usize> = (0..CELLS).filter(at).collect();
            assert_eq!(found.len(), 1, "{system}");
            found[0]
        };
        for system in calendars::SYSTEMS {
            assert_eq!(marked(system) % 7, 5, "{system}: a Saturday");
            assert!(!shown(&values, &system_key(system, "date")).is_empty());
        }
        let title = shown(&values, &system_key("islamic", "title"));
        assert_eq!(title, "Rejab 1448 AH");
        assert_eq!(shown(&values, &system_key("gregorian", "today.19")), "19");
    }

    #[test]
    fn a_day_has_its_number_in_every_other_calendar_too() {
        let values = sample(|| 0, || 0);
        let find = |name: &str| {
            let found = values.iter().find(|(k, _)| **k == *name);
            found.expect("published").1.clone()
        };
        for system in calendars::SYSTEMS {
            let Value::Table(table) = find(&system_key(system, "with")) else {
                panic!("{system}: no table");
            };
            assert!(table.columns.len() <= Table::MAX_COLUMNS);
            assert_eq!((table.rows.len(), table.column(system)), (CELLS, None));
            // Each cell of the month has a number and no other cell has.
            for (n, row) in table.rows.iter().enumerate() {
                let own = |name: &str| !shown(&values, &system_key(system, name)).is_empty();
                let of_month = own(&format!("day.{n}")) || own(&format!("today.{n}"));
                let numbers = row.iter().all(|v| matches!(v, Value::Number(_)));
                assert_eq!(numbers, of_month, "{system}: {n}");
            }
        }
        // Saturday 19 December 2026 is 10 Rejab 1448; the 10th is the 1st.
        let Value::Table(table) = find(&system_key("gregorian", "with")) else {
            panic!("no table");
        };
        let islamic = table.column("islamic").expect("a column");
        assert_eq!(table.rows[19][islamic], Value::Number(10.0));
        assert_eq!(table.rows[10][islamic], Value::Number(1.0));
        // Jamadilakhir, from 11 November, had 29 days.
        assert_eq!(table.rows[9][islamic], Value::Number(29.0));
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
    fn the_hijri_calendar_follows_jakims_date_while_a_month_of_it_is_kept() {
        let name = format!("zenith-calendar-jakim-{}", std::process::id());
        let cache = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&cache);
        std::fs::create_dir_all(&cache).unwrap();
        let month = include_str!("prayer_fixtures/SGR01-month.json");
        std::fs::write(cache.join("SGR01-2026-11.json"), month).unwrap();
        // 2026-11-20 04:00 UTC, noon in Malaysia: JAKIM has 10 Jamadilakhir.
        let now = UNIX_EPOCH + Duration::from_secs(1_795_147_200);
        let mut jakims = CalendarProvider::new(|| 480, || 0).with_jakim(&cache);
        assert!(jakims.is_blocking());
        let values = jakims.sample(&mut SampleCtx { now }).expect("a sample");
        let date = system_key("islamic", "date");
        assert_eq!(shown(&values, &date), "10 Jamadilakhir 1448 AH");
        // Its grid marks today as that day too.
        let marks = (0..CELLS).map(|n| system_key("islamic", &format!("today.{n}")));
        let marked: Vec<String> = marks
            .map(|key| shown(&values, &key).to_string())
            .filter(|mark| !mark.is_empty())
            .collect();
        assert_eq!(marked, ["10"]);
        // A month later nothing is kept, and the calendar is its own.
        let later = now + Duration::from_secs(40 * 86_400);
        let values = jakims
            .sample(&mut SampleCtx { now: later })
            .expect("a sample");
        let mut own = CalendarProvider::new(|| 480, || 0);
        assert!(!own.is_blocking());
        let plain = own.sample(&mut SampleCtx { now: later }).expect("a sample");
        assert_eq!(shown(&values, &date), shown(&plain, &date));
        std::fs::remove_dir_all(cache).unwrap();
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
