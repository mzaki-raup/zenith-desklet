//! `network`: bytes received and sent each second over the connected
//! hardware adapters together (DESIGN §7, Network Monitor).

use std::time::{Duration, SystemTime};

use zenith_core::provider::{Provider, ProviderError, ProviderKey, SampleCtx};
use zenith_core::value::{Key, Value};

use crate::{History, all_unavailable, key};

/// Bytes per second.
pub const DOWN: &str = "network.down";
pub const UP: &str = "network.up";
pub const DOWN_HISTORY: &str = "network.down.history";
pub const UP_HISTORY: &str = "network.up.history";
/// Bytes since the provider started.
pub const RECEIVED: &str = "network.received";
pub const SENT: &str = "network.sent";
/// The adapters counted, by their Windows names, with a comma between.
pub const ADAPTERS: &str = "network.adapters";

const KEYS: [&str; 7] = [DOWN, UP, DOWN_HISTORY, UP_HISTORY, RECEIVED, SENT, ADAPTERS];

pub fn provider_key() -> ProviderKey {
    ProviderKey::plain("network")
}

/// One connected hardware adapter: its name and the bytes it has received
/// and sent since Windows started counting.
pub type Adapter = (String, u64, u64);

pub struct NetworkProvider {
    /// `None` when Windows doesn't answer.
    read: fn() -> Option<Vec<Adapter>>,
    /// When the last reading was taken, and its received and sent totals.
    last: Option<(SystemTime, u64, u64)>,
    received: u64,
    sent: u64,
    down: History,
    up: History,
}

impl NetworkProvider {
    pub fn new(read: fn() -> Option<Vec<Adapter>>) -> Self {
        Self {
            read,
            last: None,
            received: 0,
            sent: 0,
            down: History::default(),
            up: History::default(),
        }
    }
}

impl Provider for NetworkProvider {
    fn kind(&self) -> &'static str {
        "network"
    }

    fn restore(&mut self, last_run: &dyn Fn(&str) -> Option<Value>) {
        self.down.restore(last_run(DOWN_HISTORY));
        self.up.restore(last_run(UP_HISTORY));
    }

    fn min_interval(&self) -> Duration {
        Duration::from_secs(1)
    }

    fn sample(&mut self, ctx: &mut SampleCtx) -> Result<Vec<(Key, Value)>, ProviderError> {
        let adapters =
            (self.read)().ok_or_else(|| ProviderError("Windows gave no adapter list".into()))?;
        if adapters.is_empty() {
            self.last = None;
            return Ok(all_unavailable(&KEYS, "no network connection"));
        }
        let names: Vec<&str> = adapters.iter().map(|(name, ..)| name.as_str()).collect();
        let mut values = vec![(key(ADAPTERS), Value::Text(names.join(", ").into()))];
        let received: u64 = adapters.iter().map(|(_, r, _)| r).sum();
        let sent: u64 = adapters.iter().map(|(_, _, s)| s).sum();
        // A rate needs an earlier reading, time that moved forwards, and
        // counters that didn't go back (an adapter reset or unplugged).
        let rates = self.last.and_then(|(at, r0, s0)| {
            let secs = ctx.now.duration_since(at).ok()?.as_secs_f64();
            let (down, up) = (received.checked_sub(r0)?, sent.checked_sub(s0)?);
            (secs > 0.0).then_some((down, up, secs))
        });
        self.last = Some((ctx.now, received, sent));
        if let Some((down, up, secs)) = rates {
            self.received += down;
            self.sent += up;
            let (down, up) = (down as f64 / secs, up as f64 / secs);
            values.extend([
                (key(DOWN), Value::Number(down)),
                (key(UP), Value::Number(up)),
                (key(DOWN_HISTORY), self.down.push(down as f32)),
                (key(UP_HISTORY), self.up.push(up as f32)),
                (key(RECEIVED), Value::Number(self.received as f64)),
                (key(SENT), Value::Number(self.sent as f64)),
            ]);
        }
        Ok(values)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::UNIX_EPOCH;

    use super::*;
    use crate::unavailable;

    static STEP: AtomicUsize = AtomicUsize::new(0);

    fn adapters() -> Option<Vec<Adapter>> {
        Some(match STEP.load(Ordering::SeqCst) {
            0 => vec![("Ethernet".into(), 1_000, 500), ("Wi-Fi".into(), 0, 0)],
            1 => vec![
                ("Ethernet".into(), 5_000, 1_500),
                ("Wi-Fi".into(), 2_000, 0),
            ],
            // The Wi-Fi adapter went away: the totals fall.
            2 => vec![("Ethernet".into(), 6_000, 1_500)],
            3 => vec![("Ethernet".into(), 6_300, 2_100)],
            _ => Vec::new(),
        })
    }

    fn get(values: &[(Key, Value)], name: &str) -> Option<Value> {
        values
            .iter()
            .find(|(k, _)| &**k == name)
            .map(|(_, v)| v.clone())
    }

    #[test]
    fn rates_come_from_two_readings_and_survive_an_adapter_going_away() {
        let mut network = NetworkProvider::new(adapters);
        let at = |secs: u64| SampleCtx {
            now: UNIX_EPOCH + Duration::from_secs(secs),
        };
        let first = network.sample(&mut at(10)).unwrap();
        assert_eq!(
            get(&first, ADAPTERS),
            Some(Value::Text("Ethernet, Wi-Fi".into()))
        );
        assert_eq!(get(&first, DOWN), None, "one reading is not a rate");

        STEP.store(1, Ordering::SeqCst);
        let second = network.sample(&mut at(12)).unwrap();
        // 6 000 more received and 1 000 more sent, over two seconds.
        assert_eq!(get(&second, DOWN), Some(Value::Number(3_000.0)));
        assert_eq!(get(&second, UP), Some(Value::Number(500.0)));
        assert_eq!(get(&second, RECEIVED), Some(Value::Number(6_000.0)));
        assert_eq!(
            get(&second, DOWN_HISTORY),
            Some(Value::Series([3_000.0].into()))
        );

        STEP.store(2, Ordering::SeqCst);
        let third = network.sample(&mut at(13)).unwrap();
        assert_eq!(get(&third, DOWN), None, "the counters went back: no rate");
        assert_eq!(get(&third, ADAPTERS), Some(Value::Text("Ethernet".into())));

        STEP.store(3, Ordering::SeqCst);
        let fourth = network.sample(&mut at(14)).unwrap();
        assert_eq!(get(&fourth, DOWN), Some(Value::Number(300.0)));
        assert_eq!(get(&fourth, UP), Some(Value::Number(600.0)));
        assert_eq!(get(&fourth, RECEIVED), Some(Value::Number(6_300.0)));
        assert_eq!(get(&fourth, SENT), Some(Value::Number(1_600.0)));

        // A clock set back gives no rate, and no negative one.
        let fifth = network.sample(&mut at(5)).unwrap();
        assert_eq!(get(&fifth, DOWN), None);

        STEP.store(4, Ordering::SeqCst);
        let offline = network.sample(&mut at(20)).unwrap();
        assert_eq!(offline.len(), KEYS.len());
        assert!(
            offline
                .iter()
                .all(|(_, v)| *v == unavailable("no network connection"))
        );
    }

    #[test]
    fn windows_not_answering_is_a_fault() {
        let mut network = NetworkProvider::new(|| None);
        let mut ctx = SampleCtx { now: UNIX_EPOCH };
        assert!(network.sample(&mut ctx).is_err());
    }
}
