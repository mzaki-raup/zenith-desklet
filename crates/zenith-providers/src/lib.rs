//! The built-in data providers (DESIGN §7). Each publishes values to the bus
//! on the scheduler's timing; none knows which widgets show them. Windows
//! facts reach them as functions the host passes in, so this crate builds
//! and tests anywhere. The keys each one publishes are listed in
//! docs/specs/providers.md.

use std::collections::VecDeque;
use std::sync::Arc;

use zenith_core::value::{Key, Value};

pub mod audio;
pub mod battery;
pub mod calendar;
pub mod calendars;
pub mod code;
pub mod cpu;
pub mod diskio;
pub mod disks;
pub mod feed;
pub mod gpu;
pub mod ip;
pub mod location;
pub mod logs;
pub mod memory;
pub mod net;
pub mod network;
pub mod prayer;
pub mod runner;
pub mod time;
pub mod update;
pub mod uptime;
pub mod weather;

/// Reads a set of Windows performance counters: for each counter path
/// asked for, in order, its instances and their values. A counter with no
/// data yet (rates need two readings) or that this PC lacks gives an empty
/// list.
pub type Counters = Box<dyn FnMut() -> Result<Vec<Vec<(String, f64)>>, String> + Send>;

/// How many samples a history keeps: a minute at one a second.
const HISTORY: usize = 60;

/// The last [`HISTORY`] samples of one value, for a graph.
#[derive(Default)]
struct History(VecDeque<f32>);

impl History {
    /// Adds `value` and returns the whole history, oldest first.
    fn push(&mut self, value: f32) -> Value {
        if self.0.len() == HISTORY {
            self.0.pop_front();
        }
        self.0.push_back(value);
        Value::Series(self.0.iter().copied().collect())
    }

    /// Carries on from `last_run`, the series the last run ended with, if
    /// there is one.
    fn restore(&mut self, last_run: Option<Value>) {
        if let Some(Value::Series(series)) = last_run {
            let from = series.len().saturating_sub(HISTORY);
            self.0 = series[from..].iter().copied().collect();
        }
    }
}

fn key(name: &str) -> Key {
    Key::from(name)
}

/// `percent` (0–100) as a part of one, kept inside 0–1.
fn percent(percent: f64) -> Value {
    Value::Percent((percent / 100.0).clamp(0.0, 1.0) as f32)
}

fn unavailable(reason: &str) -> Value {
    Value::Unavailable(Arc::from(reason))
}

/// Every one of `names` unavailable for `reason`: hardware this PC lacks is
/// a value, not an error (DESIGN §7).
fn all_unavailable(names: &[&str], reason: &str) -> Vec<(Key, Value)> {
    names
        .iter()
        .map(|name| (key(name), unavailable(reason)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_history_carries_on_from_the_last_run() {
        let mut history = History::default();
        let old: Vec<f32> = (0..70).map(|i| i as f32).collect();
        history.restore(Some(Value::Series(old.into())));
        // The last minute of it, then the new sample at the end.
        let Value::Series(series) = history.push(99.0) else {
            panic!("not a series");
        };
        assert_eq!(series.len(), HISTORY);
        assert_eq!(series[0], 11.0);
        assert_eq!(series[HISTORY - 1], 99.0);
        // Anything else leaves it as it was.
        history.restore(Some(Value::Number(1.0)));
        history.restore(None);
        let Value::Series(series) = history.push(100.0) else {
            panic!("not a series");
        };
        assert_eq!(series[HISTORY - 1], 100.0);
        assert_eq!(series[HISTORY - 2], 99.0);
    }

    #[test]
    fn a_history_keeps_the_last_minute_oldest_first() {
        let mut history = History::default();
        let mut last = Value::Number(0.0);
        for n in 0..70 {
            last = history.push(n as f32);
        }
        let Value::Series(series) = last else {
            panic!("a history is a series");
        };
        assert_eq!(series.len(), HISTORY);
        assert_eq!((series[0], series[HISTORY - 1]), (10.0, 69.0));
    }

    #[test]
    fn a_percent_stays_between_nothing_and_everything() {
        assert_eq!(percent(42.0), Value::Percent(0.42));
        assert_eq!(percent(-3.0), Value::Percent(0.0));
        assert_eq!(percent(250.0), Value::Percent(1.0));
    }
}
