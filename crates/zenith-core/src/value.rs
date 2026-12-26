//! What providers publish and widgets show (DESIGN §4.1).

use std::collections::BTreeMap;
use std::sync::Arc;

/// The name a value is published under, for example `cpu.total` or
/// `time.now`.
pub type Key = Arc<str>;

/// One published value. Variants arrive with the first widget that needs
/// them: `Geo` (DESIGN §4.1) is not here yet.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Number(f64),
    /// 0.0..=1.0
    Percent(f32),
    Text(Arc<str>),
    /// A ring buffer's snapshot, oldest first, for graphs.
    Series(Arc<[f32]>),
    /// A decoded picture.
    Image(Arc<ImageRef>),
    Time(Time),
    Record(Arc<BTreeMap<Key, Value>>),
    /// Rows of data, whole: a list is never shown half changed.
    Table(Arc<Table>),
    /// The source has no value: no such hardware, a fault, not permitted.
    Unavailable(Arc<str>),
}

/// Rows of named cells (docs/specs/elements.md §4.13). A cell is a value
/// a text can show. Whoever makes one keeps to the two limits; an element
/// reads no further.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    pub columns: Vec<Key>,
    /// Each row holds a cell per column, in the columns' order.
    pub rows: Vec<Vec<Value>>,
}

impl Table {
    pub const MAX_ROWS: usize = 1000;
    pub const MAX_COLUMNS: usize = 16;

    /// Where the column `name` is in every row.
    pub fn column(&self, name: &str) -> Option<usize> {
        self.columns.iter().position(|column| &**column == name)
    }
}

/// An instant and the local offset it was read with. Our own type rather
/// than `chrono` (ADR-019): the widgets only need the broken-down local
/// time, which `zenith-log` already computes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Time {
    /// Milliseconds since 1970-01-01 UTC.
    pub unix_ms: i64,
    /// Minutes east of UTC.
    pub offset_minutes: i32,
}

/// The parts of a [`Time`] on a calendar and a clock, in its own offset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalParts {
    pub year: i64,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

impl Time {
    /// The local date and time of day.
    pub fn local(&self) -> LocalParts {
        let local_s = self.unix_ms.div_euclid(1000) + i64::from(self.offset_minutes) * 60;
        let (year, month, day) = civil_from_days(local_s.div_euclid(86_400));
        // In 0..86_400, so every part fits a u32.
        let s = local_s.rem_euclid(86_400) as u32;
        LocalParts {
            year,
            month,
            day,
            hour: s / 3600,
            minute: s / 60 % 60,
            second: s % 60,
        }
    }
}

/// Days since 1970-01-01 to (year, month, day) in the proleptic Gregorian
/// calendar (Howard Hinnant's `civil_from_days`).
pub fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    // doy is in 0..366 and mp in 0..12, so both parts fit a u32.
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    (yoe + era * 400 + i64::from(month <= 2), month, day)
}

/// The other way: a date to its days since 1970-01-01 (Howard Hinnant's
/// `days_from_civil`). A day past the month's end counts on into the next.
pub fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = year - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    // March is month 0 of the shifted year.
    let mp = (i64::from(month) + 9) % 12;
    let doy = (153 * mp + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The day of the week `days` after 1970-01-01, a Thursday: 0 is Monday,
/// 6 Sunday.
pub fn weekday(days: i64) -> u32 {
    // In 0..7.
    (days + 3).rem_euclid(7) as u32
}

/// A decoded picture: premultiplied RGBA, four bytes a pixel, rows from the
/// top. Whoever decodes the file makes it (off the UI thread); the
/// renderer only draws it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageRef {
    width: u32,
    height: u32,
    rgba: Arc<[u8]>,
}

impl ImageRef {
    /// `None` unless `rgba` is exactly `width × height × 4` bytes and
    /// neither side is zero.
    pub fn new(width: u32, height: u32, rgba: Arc<[u8]>) -> Option<Self> {
        let len = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(4)?;
        (len != 0 && rgba.len() == len).then_some(Self {
            width,
            height,
            rgba,
        })
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }
}

impl Value {
    /// Whether `self` is a change from `seen` that a subscriber with this
    /// `epsilon` must redraw for: numbers that moved more than `epsilon`,
    /// anything else that is not equal.
    pub fn differs(&self, seen: &Value, epsilon: f64) -> bool {
        match (self, seen) {
            (Value::Number(a), Value::Number(b)) => (a - b).abs() > epsilon,
            (Value::Percent(a), Value::Percent(b)) => {
                (f64::from(*a) - f64::from(*b)).abs() > epsilon
            }
            _ => self != seen,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_differ_only_past_the_epsilon() {
        let a = Value::Number(10.0);
        assert!(!Value::Number(10.05).differs(&a, 0.1));
        assert!(Value::Number(10.2).differs(&a, 0.1));
        assert!(!Value::Percent(0.501).differs(&Value::Percent(0.5), 0.01));
        assert!(Value::Percent(0.52).differs(&Value::Percent(0.5), 0.01));
    }

    #[test]
    fn a_time_has_its_local_date_and_time_of_day() {
        // 2026-12-18 01:05:07 UTC.
        let utc = Time {
            unix_ms: 1_797_555_907_000,
            offset_minutes: 0,
        };
        let at = |t: Time| {
            let p = t.local();
            (p.year, p.month, p.day, p.hour, p.minute, p.second)
        };
        assert_eq!(at(utc), (2026, 12, 18, 1, 5, 7));
        // West of UTC it is still the day before.
        assert_eq!(
            at(Time {
                offset_minutes: -300,
                ..utc
            }),
            (2026, 12, 17, 20, 5, 7)
        );
        // Before 1970, and a leap day.
        assert_eq!(
            at(Time {
                unix_ms: -1000,
                offset_minutes: 0
            }),
            (1969, 12, 31, 23, 59, 59)
        );
        assert_eq!(
            at(Time {
                unix_ms: 1_709_164_800_000,
                offset_minutes: 0
            }),
            (2024, 2, 29, 0, 0, 0)
        );
    }

    #[test]
    fn a_date_goes_to_days_and_back_and_has_its_weekday() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(weekday(0), 3, "a Thursday");
        for (y, m, d, day) in [
            (2026, 12, 19, 5), // a Saturday
            (2024, 2, 29, 3),
            (2000, 1, 1, 5),
            (1969, 12, 31, 2),
            (2027, 1, 1, 4),
        ] {
            let days = days_from_civil(y, m, d);
            assert_eq!(civil_from_days(days), (y, m, d));
            assert_eq!(weekday(days), day, "{y}-{m}-{d}");
        }
        // The day after the 31st of December is the 1st of January.
        assert_eq!(civil_from_days(days_from_civil(2026, 12, 32)), (2027, 1, 1));
    }

    #[test]
    fn an_image_must_have_all_its_pixels() {
        assert!(ImageRef::new(2, 3, Arc::from(vec![0u8; 24])).is_some());
        assert!(ImageRef::new(2, 3, Arc::from(vec![0u8; 23])).is_none());
        assert!(ImageRef::new(0, 3, Arc::from(Vec::new())).is_none());
    }

    #[test]
    fn other_values_differ_when_not_equal() {
        let t = |s| Value::Text(Arc::from(s));
        assert!(!t("a").differs(&t("a"), 1.0));
        assert!(t("b").differs(&t("a"), 1.0));
        assert!(Value::Number(1.0).differs(&Value::Unavailable(Arc::from("gone")), 5.0));
    }
}
