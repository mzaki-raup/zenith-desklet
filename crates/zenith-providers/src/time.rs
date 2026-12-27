//! `time`: the local time, sampled just past each second boundary
//! (DESIGN §7, Clock).

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use zenith_core::clock::next_tick_delay;
use zenith_core::provider::{Provider, ProviderError, ProviderKey, SampleCtx};
use zenith_core::value::{Key, Time, Value};

/// The key the time is published under.
pub const NOW: &str = "time.now";
/// The second of the minute, 0–59, as a number: what a ring of seconds
/// is a meter of.
pub const SECOND: &str = "time.second";
/// The minute of the hour, 0–59, and the hour on a dial, 0–11, for the
/// rings inside that one.
pub const MINUTE: &str = "time.minute";
pub const HOUR: &str = "time.hour";

/// The provider key of the one `time` instance every clock shares.
pub fn key() -> ProviderKey {
    ProviderKey::plain("time")
}

pub struct TimeProvider {
    /// Minutes east of UTC right now, asked at each sample so a
    /// daylight-saving or time-zone change is picked up.
    offset: fn() -> i32,
}

impl TimeProvider {
    pub fn new(offset: fn() -> i32) -> Self {
        Self { offset }
    }
}

impl Provider for TimeProvider {
    fn kind(&self) -> &'static str {
        "time"
    }

    fn min_interval(&self) -> Duration {
        Duration::from_secs(1)
    }

    fn sample(&mut self, ctx: &mut SampleCtx) -> Result<Vec<(Key, Value)>, ProviderError> {
        let since = ctx
            .now
            .duration_since(UNIX_EPOCH)
            .map_err(|_| ProviderError("the clock is before 1970".into()))?;
        // Whole seconds, so a second sample within the same second is not a
        // change and redraws nothing.
        let unix_ms = i64::try_from(since.as_secs())
            .map_err(|_| ProviderError("the clock is out of range".into()))?
            * 1000;
        let now = Time {
            unix_ms,
            offset_minutes: (self.offset)(),
        };
        let local = now.local();
        Ok(vec![
            (Key::from(NOW), Value::Time(now)),
            (Key::from(SECOND), Value::Number(f64::from(local.second))),
            (Key::from(MINUTE), Value::Number(f64::from(local.minute))),
            (Key::from(HOUR), Value::Number(f64::from(local.hour % 12))),
        ])
    }

    /// Just past the next second boundary, so the clock turns over on time
    /// however early or late this sample ran.
    fn next_due(&self, now: SystemTime, interval: Duration) -> Option<Duration> {
        let millis = now.duration_since(UNIX_EPOCH).ok()?.subsec_millis();
        let to_boundary = next_tick_delay(millis);
        // A minute clock (interval 60 s) waits for the minute boundary.
        let secs = interval.as_secs().max(1);
        let into_period = now.duration_since(UNIX_EPOCH).ok()?.as_secs() % secs;
        Some(to_boundary + Duration::from_secs(secs - 1 - into_period))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(ms: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_millis(ms)
    }

    #[test]
    fn it_publishes_whole_seconds_with_the_offset() {
        let mut p = TimeProvider::new(|| 480);
        let mut ctx = SampleCtx {
            now: at(1_765_850_000_789),
        };
        let values = p.sample(&mut ctx).expect("a sample");
        // 1 765 850 000 s is 20 s past a minute, in any whole-minute offset.
        assert_eq!(
            values,
            vec![
                (
                    Key::from(NOW),
                    Value::Time(Time {
                        unix_ms: 1_765_850_000_000,
                        offset_minutes: 480
                    })
                ),
                (Key::from(SECOND), Value::Number(20.0)),
                (Key::from(MINUTE), Value::Number(53.0)),
                (Key::from(HOUR), Value::Number(9.0)),
            ]
        );
    }

    #[test]
    fn the_next_sample_lands_just_past_the_boundary() {
        let p = TimeProvider::new(|| 0);
        let s = Duration::from_secs(1);
        assert_eq!(p.next_due(at(10_000), s), Some(Duration::from_millis(1005)));
        assert_eq!(p.next_due(at(10_998), s), Some(Duration::from_millis(7)));
        // A minute clock at 10.998 s past the minute waits ~49 s.
        let m = Duration::from_secs(60);
        assert_eq!(
            p.next_due(at(10_998), m),
            Some(Duration::from_millis(49_007))
        );
    }
}
