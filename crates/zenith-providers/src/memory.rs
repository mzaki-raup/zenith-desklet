//! `memory`: physical memory in use (DESIGN §7, System Monitor). "In use"
//! is the total less what is available, as Task Manager counts it.

use std::time::Duration;

use zenith_core::provider::{Provider, ProviderError, ProviderKey, SampleCtx};
use zenith_core::value::{Key, Value};

use crate::key;

pub const PERCENT: &str = "memory.percent";
/// Bytes.
pub const USED: &str = "memory.used";
pub const TOTAL: &str = "memory.total";
pub const AVAILABLE: &str = "memory.available";

pub fn provider_key() -> ProviderKey {
    ProviderKey::plain("memory")
}

pub struct MemoryProvider {
    /// Total and available physical memory, in bytes.
    read: fn() -> Option<(u64, u64)>,
}

impl MemoryProvider {
    pub fn new(read: fn() -> Option<(u64, u64)>) -> Self {
        Self { read }
    }
}

impl Provider for MemoryProvider {
    fn kind(&self) -> &'static str {
        "memory"
    }

    fn min_interval(&self) -> Duration {
        Duration::from_secs(1)
    }

    fn sample(&mut self, _ctx: &mut SampleCtx) -> Result<Vec<(Key, Value)>, ProviderError> {
        let (total, available) = (self.read)()
            .filter(|(total, _)| *total > 0)
            .ok_or_else(|| ProviderError("Windows gave no memory figures".into()))?;
        let used = total.saturating_sub(available);
        Ok(vec![
            (
                key(PERCENT),
                Value::Percent((used as f64 / total as f64) as f32),
            ),
            (key(USED), Value::Number(used as f64)),
            (key(TOTAL), Value::Number(total as f64)),
            (key(AVAILABLE), Value::Number(available as f64)),
        ])
    }
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use super::*;

    const GB: u64 = 1 << 30;

    #[test]
    fn used_is_the_total_less_what_is_available() {
        let mut memory = MemoryProvider::new(|| Some((16 * GB, 4 * GB)));
        let mut ctx = SampleCtx {
            now: SystemTime::UNIX_EPOCH,
        };
        assert_eq!(
            memory.sample(&mut ctx).unwrap(),
            vec![
                (key(PERCENT), Value::Percent(0.75)),
                (key(USED), Value::Number((12 * GB) as f64)),
                (key(TOTAL), Value::Number((16 * GB) as f64)),
                (key(AVAILABLE), Value::Number((4 * GB) as f64)),
            ]
        );
        for read in [(|| None) as fn() -> _, || Some((0, 0))] {
            assert!(MemoryProvider::new(read).sample(&mut ctx).is_err());
        }
    }
}
