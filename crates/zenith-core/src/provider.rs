//! The provider trait (DESIGN §4.2): something that samples data and
//! publishes values, on the scheduler's timing, never its own.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use crate::value::{Key, Value};

/// What a sample is taken with.
#[derive(Clone, Copy, Debug)]
pub struct SampleCtx {
    /// The wall-clock time the scheduler read just before sampling.
    pub now: SystemTime,
}

/// A sample that failed; the provider's values are left as they were.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct ProviderError(pub String);

/// A data source. `permissions()` (DESIGN §4.2) arrives with M3's
/// permission manifest.
pub trait Provider: Send {
    /// `cpu`, `time`, `weather`, ...
    fn kind(&self) -> &'static str;
    /// The shortest interval it may be sampled at, whatever is asked.
    fn min_interval(&self) -> Duration;
    /// Reads the source once and returns every key it publishes.
    fn sample(&mut self, ctx: &mut SampleCtx) -> Result<Vec<(Key, Value)>, ProviderError>;
    /// Before the first sample of a run: `last_run` gives what a key held
    /// when the last run ended, if that was moments ago (DESIGN §11.2). A
    /// provider that keeps a history carries it on from there, so a graph
    /// is not empty after a restart.
    fn restore(&mut self, _last_run: &dyn Fn(&str) -> Option<Value>) {}
    /// Blocking providers (network, disk scans) run on the worker pool.
    fn is_blocking(&self) -> bool {
        false
    }
    /// For a provider tied to the wall clock: how long after `now` the next
    /// sample is due, given the `interval` subscribers asked for. Overrides
    /// the interval and `min_interval`, so a clock can land just past the
    /// second boundary however early the last sample came.
    fn next_due(&self, _now: SystemTime, _interval: Duration) -> Option<Duration> {
        None
    }
    /// A source Windows tells us about (battery, power): after a good
    /// sample it is not sampled again on a timer, only when it is poked
    /// ([`crate::scheduler::Scheduler::poke`]), a subscriber arrives or
    /// resumes, or everything is re-planned.
    fn event_driven(&self) -> bool {
        false
    }
    /// How long a sample may take before it counts as slow (DESIGN §3): a
    /// blocking sample past it is abandoned, a local one only logged.
    fn timeout(&self) -> Duration {
        if self.is_blocking() {
            Duration::from_secs(10)
        } else {
            Duration::from_secs(2)
        }
    }
}

/// Which provider instance a subscription means: its kind and parameters.
/// Two subscriptions with equal keys share one instance (DESIGN §3).
/// Parameters are text in a sorted map, so equal settings compare equal.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProviderKey {
    pub kind: Arc<str>,
    pub params: BTreeMap<Arc<str>, Arc<str>>,
}

impl ProviderKey {
    /// A provider with no parameters, such as `cpu{}`.
    pub fn plain(kind: &str) -> Self {
        Self {
            kind: Arc::from(kind),
            params: BTreeMap::new(),
        }
    }
}

impl fmt::Display for ProviderKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{{", self.kind)?;
        for (i, (k, v)) in self.params.iter().enumerate() {
            if i > 0 {
                f.write_str(",")?;
            }
            write!(f, "{k}={v}")?;
        }
        f.write_str("}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_with_the_same_parameters_are_equal_whatever_the_order() {
        let mut a = ProviderKey::plain("weather");
        a.params.insert("lat".into(), "3.139".into());
        a.params.insert("lon".into(), "101.687".into());
        let mut b = ProviderKey::plain("weather");
        b.params.insert("lon".into(), "101.687".into());
        b.params.insert("lat".into(), "3.139".into());
        assert_eq!(a, b);
        assert_eq!(a.to_string(), "weather{lat=3.139,lon=101.687}");
        assert_eq!(ProviderKey::plain("cpu").to_string(), "cpu{}");
    }
}
