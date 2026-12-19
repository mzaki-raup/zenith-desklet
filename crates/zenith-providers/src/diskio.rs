//! `diskio`: bytes read from and written to all physical disks each
//! second (DESIGN §7, Disk Space).

use std::time::Duration;

use zenith_core::provider::{Provider, ProviderError, ProviderKey, SampleCtx};
use zenith_core::value::{Key, Value};

use crate::{Counters, History, all_unavailable, key};

/// The counters to open for [`DiskIoProvider`], in this order.
pub const COUNTERS: &[&str] = &[
    r"\PhysicalDisk(_Total)\Disk Read Bytes/sec",
    r"\PhysicalDisk(_Total)\Disk Write Bytes/sec",
];

/// Bytes per second.
pub const READ: &str = "diskio.read";
pub const WRITE: &str = "diskio.write";
pub const READ_HISTORY: &str = "diskio.read.history";
pub const WRITE_HISTORY: &str = "diskio.write.history";

pub fn provider_key() -> ProviderKey {
    ProviderKey::plain("diskio")
}

pub struct DiskIoProvider {
    counters: Counters,
    read: History,
    write: History,
    /// Whether the counters have had their first reading, after which no
    /// rate means this Windows keeps no such counters.
    read_once: bool,
}

impl DiskIoProvider {
    pub fn new(counters: Counters) -> Self {
        Self {
            counters,
            read: History::default(),
            write: History::default(),
            read_once: false,
        }
    }
}

impl Provider for DiskIoProvider {
    fn kind(&self) -> &'static str {
        "diskio"
    }

    fn restore(&mut self, last_run: &dyn Fn(&str) -> Option<Value>) {
        self.read.restore(last_run(READ_HISTORY));
        self.write.restore(last_run(WRITE_HISTORY));
    }

    fn min_interval(&self) -> Duration {
        Duration::from_secs(1)
    }

    fn sample(&mut self, _ctx: &mut SampleCtx) -> Result<Vec<(Key, Value)>, ProviderError> {
        let counters = (self.counters)().map_err(ProviderError)?;
        let rate = |n: usize| {
            counters
                .get(n)
                .and_then(|instances| instances.first())
                .map(|(_, v)| v.max(0.0))
        };
        let (Some(read), Some(write)) = (rate(0), rate(1)) else {
            // The first reading has no rate yet; the next one does.
            return Ok(if std::mem::replace(&mut self.read_once, true) {
                all_unavailable(
                    &[READ, WRITE, READ_HISTORY, WRITE_HISTORY],
                    "no disk counters",
                )
            } else {
                Vec::new()
            });
        };
        self.read_once = true;
        Ok(vec![
            (key(READ), Value::Number(read)),
            (key(WRITE), Value::Number(write)),
            (key(READ_HISTORY), self.read.push(read as f32)),
            (key(WRITE_HISTORY), self.write.push(write as f32)),
        ])
    }
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use super::*;

    #[test]
    fn rates_and_their_histories_are_published_once_there_are_two_readings() {
        let mut readings = vec![
            vec![Vec::new(), Vec::new()],
            vec![Vec::new(), Vec::new()],
            vec![
                vec![("_Total".to_owned(), 2048.0)],
                vec![("_Total".to_owned(), 512.0)],
            ],
        ]
        .into_iter();
        let mut io = DiskIoProvider::new(Box::new(move || Ok(readings.next().unwrap())));
        let mut ctx = SampleCtx {
            now: SystemTime::UNIX_EPOCH,
        };
        assert!(io.sample(&mut ctx).unwrap().is_empty());
        // Still nothing at the second reading: said, not left blank.
        let none = io.sample(&mut ctx).unwrap();
        assert_eq!(none.len(), 4);
        assert_eq!(none[0], (key(READ), crate::unavailable("no disk counters")));
        assert_eq!(
            io.sample(&mut ctx).unwrap(),
            vec![
                (key(READ), Value::Number(2048.0)),
                (key(WRITE), Value::Number(512.0)),
                (key(READ_HISTORY), Value::Series([2048.0].into())),
                (key(WRITE_HISTORY), Value::Series([512.0].into())),
            ]
        );
    }
}
