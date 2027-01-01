//! `network`: bytes received and sent each second over the connected
//! hardware adapters together, or over the one a widget chose
//! (DESIGN §7, Network Monitor; docs/specs/providers.md §4.6).

use std::time::{Duration, SystemTime};

use zenith_core::provider::{Provider, ProviderError, ProviderKey, SampleCtx};
use zenith_core::value::{Key, Value};

use crate::{History, key, unavailable};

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

/// Every connected adapter, a line each, whichever are counted: what
/// there is to choose from. Never under an adapter's own prefix.
pub const NAMES: &str = "network.names";
/// What every key of all the adapters together starts with.
pub const PREFIX: &str = "network.";

const KEYS: [&str; 7] = [DOWN, UP, DOWN_HISTORY, UP_HISTORY, RECEIVED, SENT, ADAPTERS];

pub fn provider_key() -> ProviderKey {
    ProviderKey::plain("network")
}

/// The provider of one adapter by its Windows name, shared by every
/// widget that chose it; of them all for no name.
pub fn provider_key_of(adapter: &str) -> ProviderKey {
    let mut key = provider_key();
    if !adapter.is_empty() {
        key.params.insert("adapter".into(), adapter.into());
    }
    key
}

/// What the keys of `adapter` start with, in place of [`PREFIX`].
pub fn prefix_of(adapter: &str) -> String {
    if adapter.is_empty() {
        PREFIX.into()
    } else {
        format!("{PREFIX}only.{adapter}.")
    }
}

/// Every key the provider of `adapter` publishes under its prefix.
pub fn keys_of(adapter: &str) -> Vec<Key> {
    let prefix = prefix_of(adapter);
    let own = |name: &&str| Key::from(format!("{prefix}{}", &name[PREFIX.len()..]));
    KEYS.iter().map(own).collect()
}

/// One connected hardware adapter: its name and the bytes it has received
/// and sent since Windows started counting.
pub type Adapter = (String, u64, u64);

pub struct NetworkProvider {
    /// `None` when Windows doesn't answer.
    read: fn() -> Option<Vec<Adapter>>,
    /// The one adapter counted; empty for them all.
    only: String,
    /// When the last reading was taken, and its received and sent totals.
    last: Option<(SystemTime, u64, u64)>,
    received: u64,
    sent: u64,
    down: History,
    up: History,
}

impl NetworkProvider {
    pub fn new(read: fn() -> Option<Vec<Adapter>>) -> Self {
        Self::of(read, "")
    }

    /// Counts `adapter` alone; one that is not connected is unavailable,
    /// never another in its place.
    pub fn of(read: fn() -> Option<Vec<Adapter>>, adapter: &str) -> Self {
        Self {
            read,
            only: adapter.into(),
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
        let prefix = prefix_of(&self.only);
        let own = |name: &str| format!("{prefix}{}", &name[PREFIX.len()..]);
        self.down.restore(last_run(&own(DOWN_HISTORY)));
        self.up.restore(last_run(&own(UP_HISTORY)));
    }

    fn min_interval(&self) -> Duration {
        Duration::from_secs(1)
    }

    fn sample(&mut self, ctx: &mut SampleCtx) -> Result<Vec<(Key, Value)>, ProviderError> {
        let mut adapters =
            (self.read)().ok_or_else(|| ProviderError("Windows gave no adapter list".into()))?;
        let prefix = prefix_of(&self.only);
        let own = |name: &str| Key::from(format!("{prefix}{}", &name[PREFIX.len()..]));
        let connected: Vec<&str> = adapters.iter().map(|(name, ..)| name.as_str()).collect();
        let listed = if connected.is_empty() {
            unavailable("no network connection")
        } else {
            Value::Text(connected.join("\n").into())
        };
        if !self.only.is_empty() {
            adapters.retain(|(name, ..)| *name == self.only);
        }
        if adapters.is_empty() {
            self.last = None;
            let why = match listed {
                Value::Text(_) => "adapter not connected",
                _ => "no network connection",
            };
            let mut values: Vec<(Key, Value)> = KEYS
                .iter()
                .map(|name| (own(name), unavailable(why)))
                .collect();
            values.push((key(NAMES), listed));
            return Ok(values);
        }
        let names: Vec<&str> = adapters.iter().map(|(name, ..)| name.as_str()).collect();
        let mut values = vec![
            (own(ADAPTERS), Value::Text(names.join(", ").into())),
            (key(NAMES), listed),
        ];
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
                (own(DOWN), Value::Number(down)),
                (own(UP), Value::Number(up)),
                (own(DOWN_HISTORY), self.down.push(down as f32)),
                (own(UP_HISTORY), self.up.push(up as f32)),
                (own(RECEIVED), Value::Number(self.received as f64)),
                (own(SENT), Value::Number(self.sent as f64)),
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
        assert_eq!(offline.len(), KEYS.len() + 1, "and what there is to choose");
        assert!(
            offline
                .iter()
                .all(|(_, v)| *v == unavailable("no network connection"))
        );
    }

    fn two() -> Option<Vec<Adapter>> {
        Some(match TURN.load(Ordering::SeqCst) {
            0 => vec![("Ethernet".into(), 1_000, 500), ("Wi-Fi".into(), 10, 20)],
            1 => vec![
                ("Ethernet".into(), 9_000, 7_500),
                ("Wi-Fi".into(), 410, 220),
            ],
            // Wi-Fi was switched off.
            _ => vec![("Ethernet".into(), 20_000, 9_000)],
        })
    }

    static TURN: AtomicUsize = AtomicUsize::new(0);

    #[test]
    fn a_chosen_adapter_is_counted_alone_and_never_replaced_by_another() {
        let mut wifi = NetworkProvider::of(two, "Wi-Fi");
        let at = |secs: u64| SampleCtx {
            now: UNIX_EPOCH + Duration::from_secs(secs),
        };
        let name = |name: &str| format!("network.only.Wi-Fi.{}", &name[PREFIX.len()..]);
        assert_eq!(keys_of("Wi-Fi")[0], Key::from(name(DOWN)));
        assert_eq!(keys_of("")[0], Key::from(DOWN));
        assert_ne!(provider_key_of("Wi-Fi"), provider_key_of("Ethernet"));
        assert_eq!(provider_key_of(""), provider_key());

        let first = wifi.sample(&mut at(10)).unwrap();
        assert_eq!(
            get(&first, &name(ADAPTERS)),
            Some(Value::Text("Wi-Fi".into()))
        );
        // What there is to choose is every adapter, under the plain key.
        assert_eq!(
            get(&first, NAMES),
            Some(Value::Text("Ethernet\nWi-Fi".into()))
        );
        assert_eq!(get(&first, DOWN), None, "nothing under the keys of all");

        TURN.store(1, Ordering::SeqCst);
        let second = wifi.sample(&mut at(12)).unwrap();
        // Wi-Fi's own 400 and 200 over two seconds, not Ethernet's.
        assert_eq!(get(&second, &name(DOWN)), Some(Value::Number(200.0)));
        assert_eq!(get(&second, &name(UP)), Some(Value::Number(100.0)));

        TURN.store(2, Ordering::SeqCst);
        let gone = wifi.sample(&mut at(13)).unwrap();
        for key in KEYS {
            assert_eq!(
                get(&gone, &name(key)),
                Some(unavailable("adapter not connected")),
                "{key}"
            );
        }
        assert_eq!(get(&gone, NAMES), Some(Value::Text("Ethernet".into())));
    }

    #[test]
    fn windows_not_answering_is_a_fault() {
        let mut network = NetworkProvider::new(|| None);
        let mut ctx = SampleCtx { now: UNIX_EPOCH };
        assert!(network.sample(&mut ctx).is_err());
    }
}
