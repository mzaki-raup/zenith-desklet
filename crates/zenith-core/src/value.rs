//! What providers publish and widgets show (DESIGN §4.1).

use std::collections::BTreeMap;
use std::sync::Arc;

/// The name a value is published under, for example `cpu.total` or
/// `time.now`.
pub type Key = Arc<str>;

/// One published value. Variants arrive with the first widget that needs
/// them: `Table`, `Image` and `Geo` (DESIGN §4.1) are not here yet.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Number(f64),
    /// 0.0..=1.0
    Percent(f32),
    Text(Arc<str>),
    /// A ring buffer's snapshot, oldest first, for graphs.
    Series(Arc<[f32]>),
    Time(Time),
    Record(Arc<BTreeMap<Key, Value>>),
    /// The source has no value: no such hardware, a fault, not permitted.
    Unavailable(Arc<str>),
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
    fn other_values_differ_when_not_equal() {
        let t = |s| Value::Text(Arc::from(s));
        assert!(!t("a").differs(&t("a"), 1.0));
        assert!(t("b").differs(&t("a"), 1.0));
        assert!(Value::Number(1.0).differs(&Value::Unavailable(Arc::from("gone")), 5.0));
    }
}
