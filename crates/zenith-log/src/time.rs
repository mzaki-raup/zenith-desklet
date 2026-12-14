//! Local timestamps without a date library: the UTC offset comes from the
//! caller (the platform layer asks Windows), the calendar maths is here.

use std::time::{SystemTime, UNIX_EPOCH};

/// The broken-down local time of one instant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LocalTime {
    pub year: i64,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    pub millis: u32,
    /// Minutes east of UTC.
    pub offset_minutes: i32,
}

impl LocalTime {
    /// `when`, shifted by `offset_minutes` from UTC.
    pub fn new(when: SystemTime, offset_minutes: i32) -> Self {
        let since = when.duration_since(UNIX_EPOCH).unwrap_or_default();
        let local_ms = i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
            + i64::from(offset_minutes) * 60_000;
        let days = local_ms.div_euclid(86_400_000);
        let ms_of_day = local_ms.rem_euclid(86_400_000);
        let (year, month, day) = civil_from_days(days);
        // ms_of_day is in 0..86_400_000, so every part below fits a u32.
        let ms = ms_of_day as u32;
        Self {
            year,
            month,
            day,
            hour: ms / 3_600_000,
            minute: ms / 60_000 % 60,
            second: ms / 1000 % 60,
            millis: ms % 1000,
            offset_minutes,
        }
    }

    /// `2026-12-13T21:04:05.123+08:00`, the log line format (DESIGN §12.2).
    pub fn rfc3339(&self) -> String {
        let sign = if self.offset_minutes < 0 { '-' } else { '+' };
        let off = self.offset_minutes.unsigned_abs();
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}{sign}{:02}:{:02}",
            self.year,
            self.month,
            self.day,
            self.hour,
            self.minute,
            self.second,
            self.millis,
            off / 60,
            off % 60
        )
    }

    /// `2026-12-13-210405`, for file names (`crash/<date>-<time>.txt`).
    pub fn file_stamp(&self) -> String {
        format!(
            "{:04}-{:02}-{:02}-{:02}{:02}{:02}",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }
}

/// Days since 1970-01-01 to a (year, month, day) date in the proleptic
/// Gregorian calendar (Howard Hinnant's `civil_from_days`).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097); // 0..=146_096
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365; // 0..=399
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // 0..=365
    let mp = (5 * doy + 2) / 153; // 0..=11
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn at(secs: u64, ms: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(secs) + Duration::from_millis(ms)
    }

    #[test]
    fn the_epoch_in_utc() {
        assert_eq!(
            LocalTime::new(UNIX_EPOCH, 0).rfc3339(),
            "1970-01-01T00:00:00.000+00:00"
        );
    }

    #[test]
    fn the_design_example_in_malaysia() {
        // 2026-12-13T13:04:05.123Z is 21:04:05.123 at UTC+8.
        let t = LocalTime::new(at(1_797_167_045, 123), 480);
        assert_eq!(t.rfc3339(), "2026-12-13T21:04:05.123+08:00");
        assert_eq!(t.file_stamp(), "2026-12-13-210405");
    }

    #[test]
    fn a_negative_offset_crosses_midnight_backwards() {
        // 2024-03-01T02:30:00Z at UTC-05:30 is 2024-02-29 (leap day) 21:00.
        let t = LocalTime::new(at(1_709_260_200, 0), -330);
        assert_eq!(t.rfc3339(), "2024-02-29T21:00:00.000-05:30");
    }

    #[test]
    fn the_end_of_a_century_year() {
        // 2000-12-31T23:59:59Z: 2000 is a leap year, so day 366.
        assert_eq!(
            LocalTime::new(at(978_307_199, 999), 0).rfc3339(),
            "2000-12-31T23:59:59.999+00:00"
        );
    }
}
