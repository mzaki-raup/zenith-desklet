//! `uptime`: how long Windows has been running, since when, and how far it
//! is to the next round number (docs/specs/providers.md §4.11).

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use zenith_core::clock::next_tick_delay;
use zenith_core::provider::{Provider, ProviderError, ProviderKey, SampleCtx};
use zenith_core::value::{Key, Time, Value};

/// Whole days, and the hours, minutes and seconds beside them.
pub const DAYS: &str = "uptime.days";
/// `1 day`, `12 days`: the days in words.
pub const DAYS_TEXT: &str = "uptime.days_text";
pub const HOURS: &str = "uptime.hours";
pub const MINUTES: &str = "uptime.minutes";
pub const SECONDS: &str = "uptime.seconds";
/// `04:33:21`, beside the days.
pub const CLOCK: &str = "uptime.clock";
/// When Windows started.
pub const SINCE: &str = "uptime.since";
/// `7 days`: the next milestone, and how far from the last one to it.
pub const GOAL: &str = "uptime.goal";
pub const PROGRESS: &str = "uptime.progress";
/// A word for how long that is.
pub const STAGE: &str = "uptime.stage";

const DAY: u64 = 86_400;
/// The milestones in days; past the last, every year is one.
const GOALS: [u64; 6] = [1, 3, 7, 30, 100, 365];
/// A start worked out again may differ by this much before it is another:
/// the two clocks it is made from are not read at once, and drift.
const SAME_START_MS: u64 = 120_000;

pub fn provider_key() -> ProviderKey {
    ProviderKey::plain("uptime")
}

pub struct UptimeProvider {
    uptime: fn() -> Duration,
    /// Minutes east of UTC right now.
    offset: fn() -> i32,
    since_ms: Option<i64>,
}

impl UptimeProvider {
    pub fn new(uptime: fn() -> Duration, offset: fn() -> i32) -> Self {
        Self {
            uptime,
            offset,
            since_ms: None,
        }
    }
}

/// The milestone `days` is on the way to, and the one it last passed.
fn goal(days: u64) -> (u64, u64) {
    let year = GOALS[GOALS.len() - 1];
    if days >= year {
        let years = days / year;
        return (years * year, (years + 1) * year);
    }
    let next = GOALS.iter().position(|g| days < *g).unwrap_or(0);
    let last = next.checked_sub(1).map_or(0, |n| GOALS[n]);
    (last, GOALS[next])
}

fn stage(days: u64) -> &'static str {
    match days {
        0 => "Fresh Start",
        1..=6 => "Steady",
        7..=29 => "Long Run",
        30..=99 => "Marathon",
        _ => "Unstoppable",
    }
}

impl Provider for UptimeProvider {
    fn kind(&self) -> &'static str {
        "uptime"
    }

    fn min_interval(&self) -> Duration {
        Duration::from_secs(1)
    }

    fn sample(&mut self, ctx: &mut SampleCtx) -> Result<Vec<(Key, Value)>, ProviderError> {
        let now = ctx
            .now
            .duration_since(UNIX_EPOCH)
            .map_err(|_| ProviderError("the clock is before 1970".into()))?;
        let up = (self.uptime)();
        let out_of_range = |_| ProviderError("the clock is out of range".into());
        let worked_out = i64::try_from(now.as_millis()).map_err(out_of_range)?
            - i64::try_from(up.as_millis()).map_err(out_of_range)?;
        let same = |since: &i64| since.abs_diff(worked_out) <= SAME_START_MS;
        let unix_ms = self.since_ms.filter(same).unwrap_or(worked_out);
        self.since_ms = Some(unix_ms);

        let secs = up.as_secs();
        let days = secs / DAY;
        let (hours, minutes, seconds) = (secs / 3600 % 24, secs / 60 % 60, secs % 60);
        let (last, next) = goal(days);
        let part = (secs - last * DAY) as f32 / ((next - last) * DAY) as f32;
        let named = if next == 1 { "day" } else { "days" };
        let counted = if days == 1 { "day" } else { "days" };
        let text = |text: &str| Value::Text(text.into());
        let number = |n: u64| Value::Number(n as f64);
        Ok(vec![
            (Key::from(DAYS), number(days)),
            (Key::from(DAYS_TEXT), text(&format!("{days} {counted}"))),
            (Key::from(HOURS), number(hours)),
            (Key::from(MINUTES), number(minutes)),
            (Key::from(SECONDS), number(seconds)),
            (
                Key::from(CLOCK),
                text(&format!("{hours:02}:{minutes:02}:{seconds:02}")),
            ),
            (
                Key::from(SINCE),
                Value::Time(Time {
                    unix_ms,
                    offset_minutes: (self.offset)(),
                }),
            ),
            (Key::from(GOAL), text(&format!("{next} {named}"))),
            (Key::from(PROGRESS), Value::Percent(part)),
            (Key::from(STAGE), text(stage(days))),
        ])
    }

    /// Just past the next second of the uptime, so its seconds turn over
    /// evenly.
    fn next_due(&self, _now: SystemTime, interval: Duration) -> Option<Duration> {
        let more = interval.saturating_sub(Duration::from_secs(1));
        Some(next_tick_delay((self.uptime)().subsec_millis()) + more)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(uptime: fn() -> Duration, name: &str) -> Value {
        let mut provider = UptimeProvider::new(uptime, || 480);
        let now = UNIX_EPOCH + Duration::from_secs(1_797_694_200);
        let values = provider.sample(&mut SampleCtx { now }).expect("a sample");
        let found = values.into_iter().find(|(key, _)| &**key == name);
        found.expect("published").1
    }

    #[test]
    fn the_time_is_split_into_days_and_a_clock() {
        let up = || Duration::from_secs(12 * DAY + 4 * 3600 + 33 * 60 + 21);
        assert_eq!(shown(up, DAYS), Value::Number(12.0));
        assert_eq!(shown(up, HOURS), Value::Number(4.0));
        assert_eq!(shown(up, CLOCK), Value::Text("04:33:21".into()));
        assert_eq!(shown(up, STAGE), Value::Text("Long Run".into()));
        assert_eq!(shown(up, GOAL), Value::Text("30 days".into()));
        let just = || Duration::from_secs(DAY / 2);
        assert_eq!(shown(just, PROGRESS), Value::Percent(0.5));
        assert_eq!(shown(just, GOAL), Value::Text("1 day".into()));
    }

    #[test]
    fn one_day_is_a_day_and_more_are_days() {
        let one = || Duration::from_secs(DAY + 5);
        assert_eq!(shown(one, DAYS_TEXT), Value::Text("1 day".into()));
        let none = || Duration::from_secs(5);
        assert_eq!(shown(none, DAYS_TEXT), Value::Text("0 days".into()));
        let two = || Duration::from_secs(2 * DAY);
        assert_eq!(shown(two, DAYS_TEXT), Value::Text("2 days".into()));
    }

    #[test]
    fn there_is_always_another_milestone() {
        assert_eq!(goal(0), (0, 1));
        assert_eq!(goal(1), (1, 3));
        assert_eq!(goal(364), (100, 365));
        assert_eq!(goal(365), (365, 730));
        assert_eq!(goal(800), (730, 1095));
    }

    #[test]
    fn the_start_stands_still_while_the_clocks_drift() {
        let mut provider = UptimeProvider::new(|| Duration::from_secs(1000), || 0);
        let mut since = |s: u64| {
            let now = UNIX_EPOCH + Duration::from_secs(s);
            let values = provider.sample(&mut SampleCtx { now }).expect("a sample");
            let (_, value) = values.into_iter().find(|(k, _)| &**k == SINCE).unwrap();
            value
        };
        let first = since(1_797_694_200);
        assert_eq!(since(1_797_694_230), first);
        // The user set the clock: another start.
        assert_ne!(since(1_797_697_800), first);
    }
}
