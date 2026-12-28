//! `gpu`: how busy the main graphics adapter is and how much of its own
//! memory is in use (DESIGN §7, System Monitor), as Task Manager shows them.

use std::collections::BTreeMap;
use std::time::Duration;

use zenith_core::provider::{Provider, ProviderError, ProviderKey, SampleCtx};
use zenith_core::value::{Key, Value};

use crate::{Counters, History, all_unavailable, key, percent};

/// The counters to open for [`GpuProvider`], in this order.
pub const COUNTERS: &[&str] = &[
    r"\GPU Engine(*)\Utilization Percentage",
    r"\GPU Adapter Memory(*)\Dedicated Usage",
];

pub const PERCENT: &str = "gpu.percent";
pub const HISTORY: &str = "gpu.history";
pub const NAME: &str = "gpu.name";
/// Bytes of the adapter's own (dedicated) memory.
pub const MEMORY_USED: &str = "gpu.memory.used";
pub const MEMORY_TOTAL: &str = "gpu.memory.total";
pub const MEMORY_PERCENT: &str = "gpu.memory.percent";

const KEYS: [&str; 6] = [
    PERCENT,
    HISTORY,
    NAME,
    MEMORY_USED,
    MEMORY_TOTAL,
    MEMORY_PERCENT,
];

pub fn provider_key() -> ProviderKey {
    ProviderKey::plain("gpu")
}

/// The adapter to report on: its name, the id its counter instances carry
/// (`luid_0x00000000_0x0000ABCD`) and its dedicated memory in bytes.
pub type Adapter = (String, String, u64);

pub struct GpuProvider {
    adapter: fn() -> Option<Adapter>,
    /// The adapter as last looked up: asking Windows for it goes through
    /// every adapter there is, so it is done again only when no counter
    /// is this one's.
    known: Option<Adapter>,
    counters: Counters,
    history: History,
    /// Whether the engine counters have had their first reading, after
    /// which an adapter with no engines is one Windows keeps no counters for.
    read_once: bool,
}

impl GpuProvider {
    pub fn new(adapter: fn() -> Option<Adapter>, counters: Counters) -> Self {
        Self {
            adapter,
            known: None,
            counters,
            history: History::default(),
            read_once: false,
        }
    }
}

/// The engine an instance belongs to, from a name like
/// `pid_1234_luid_0x0_0xabcd_phys_0_eng_3_engtype_3D`: the part from
/// `phys_` up to the engine's type, without the process.
fn engine(instance: &str) -> Option<&str> {
    let from = instance.find("_phys_")?;
    let to = instance.find("_engtype_").unwrap_or(instance.len());
    instance.get(from..to)
}

/// Whether `instance` is one of the adapter `luid`, in any case: there are
/// hundreds of instances every second, so nothing is allocated.
fn is_of(instance: &str, luid: &str) -> bool {
    let mut parts = instance.as_bytes().windows(luid.len().max(1));
    parts.any(|part| part.eq_ignore_ascii_case(luid.as_bytes()))
}

/// The busiest engine's load: an engine's load is the sum over the
/// processes using it, and the adapter is as busy as its busiest engine.
fn busiest(instances: &[(String, f64)], luid: &str) -> Option<f64> {
    let mut engines: BTreeMap<&str, f64> = BTreeMap::new();
    for (name, load) in instances {
        if is_of(name, luid)
            && let Some(engine) = engine(name)
        {
            *engines.entry(engine).or_default() += load;
        }
    }
    engines.into_values().reduce(f64::max)
}

impl Provider for GpuProvider {
    fn kind(&self) -> &'static str {
        "gpu"
    }

    fn restore(&mut self, last_run: &dyn Fn(&str) -> Option<Value>) {
        self.history.restore(last_run(HISTORY));
    }

    fn min_interval(&self) -> Duration {
        Duration::from_secs(1)
    }

    /// The engine counter has an instance for every process on every
    /// engine: reading hundreds of them is not for the scheduler's thread.
    fn is_blocking(&self) -> bool {
        true
    }

    fn sample(&mut self, _ctx: &mut SampleCtx) -> Result<Vec<(Key, Value)>, ProviderError> {
        if self.known.is_none() {
            self.known = (self.adapter)();
        }
        let Some((name, luid, dedicated)) = self.known.clone() else {
            return Ok(all_unavailable(&KEYS, "no graphics adapter"));
        };
        let counters = (self.counters)().map_err(ProviderError)?;
        let instances = |n: usize| counters.get(n).map(Vec::as_slice).unwrap_or_default();
        let mut values = vec![
            (key(NAME), Value::Text(name.into())),
            (key(MEMORY_TOTAL), Value::Number(dedicated as f64)),
        ];
        match busiest(instances(0), &luid) {
            Some(load) => {
                self.read_once = true;
                values.push((key(PERCENT), percent(load)));
                values.push((
                    key(HISTORY),
                    self.history.push((load / 100.0).clamp(0.0, 1.0) as f32),
                ));
            }
            // The first reading has no rate yet; say nothing until the next.
            None if !self.read_once => self.read_once = true,
            None => values.extend(all_unavailable(
                &[PERCENT, HISTORY],
                "no usage counters for this adapter",
            )),
        }
        let used = instances(1)
            .iter()
            .find(|(instance, _)| is_of(instance, &luid))
            .map(|(_, bytes)| bytes.max(0.0));
        if used.is_none() {
            self.known = None;
        }
        match used {
            Some(used) => {
                values.push((key(MEMORY_USED), Value::Number(used)));
                values.push((
                    key(MEMORY_PERCENT),
                    if dedicated == 0 {
                        crate::unavailable("no dedicated memory")
                    } else {
                        percent(used / dedicated as f64 * 100.0)
                    },
                ));
            }
            None => values.extend(all_unavailable(
                &[MEMORY_USED, MEMORY_PERCENT],
                "no memory counters for this adapter",
            )),
        }
        Ok(values)
    }
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use super::*;
    use crate::unavailable;

    const LUID: &str = "luid_0x00000000_0x0000ABCD";
    const GB: u64 = 1 << 30;

    fn ctx() -> SampleCtx {
        SampleCtx {
            now: SystemTime::UNIX_EPOCH,
        }
    }

    fn adapter() -> Option<Adapter> {
        Some(("Radeon RX 7800".into(), LUID.into(), 16 * GB))
    }

    fn get(values: &[(Key, Value)], name: &str) -> Option<Value> {
        values
            .iter()
            .find(|(k, _)| &**k == name)
            .map(|(_, v)| v.clone())
    }

    #[test]
    fn the_load_is_the_busiest_engine_summed_over_its_processes() {
        let engine = |pid: u32, luid: &str, eng: u32, kind: &str, load: f64| {
            (
                format!(
                    "pid_{pid}_{}_phys_0_eng_{eng}_engtype_{kind}",
                    luid.to_lowercase()
                ),
                load,
            )
        };
        let mut gpu = GpuProvider::new(
            adapter,
            Box::new(move || {
                Ok(vec![
                    vec![
                        engine(100, LUID, 0, "3D", 30.0),
                        engine(200, LUID, 0, "3D", 12.0),
                        engine(100, LUID, 1, "VideoDecode", 25.0),
                        // Another adapter's engine, busier, is not ours.
                        engine(300, "luid_0x00000000_0x00001111", 0, "3D", 90.0),
                    ],
                    vec![
                        ("luid_0x00000000_0x00001111_phys_0".to_owned(), 1e9),
                        (format!("{}_phys_0", LUID.to_lowercase()), (4 * GB) as f64),
                    ],
                ])
            }),
        );
        let values = gpu.sample(&mut ctx()).unwrap();
        assert_eq!(get(&values, PERCENT), Some(Value::Percent(0.42)));
        assert_eq!(get(&values, HISTORY), Some(Value::Series([0.42].into())));
        assert_eq!(
            get(&values, NAME),
            Some(Value::Text("Radeon RX 7800".into()))
        );
        assert_eq!(
            get(&values, MEMORY_USED),
            Some(Value::Number((4 * GB) as f64))
        );
        assert_eq!(
            get(&values, MEMORY_TOTAL),
            Some(Value::Number((16 * GB) as f64))
        );
        assert_eq!(get(&values, MEMORY_PERCENT), Some(Value::Percent(0.25)));
    }

    #[test]
    fn a_pc_without_an_adapter_or_without_counters_is_unavailable_not_a_fault() {
        let mut none = GpuProvider::new(|| None, Box::new(|| Ok(Vec::new())));
        let values = none.sample(&mut ctx()).unwrap();
        assert_eq!(values.len(), KEYS.len());
        assert!(
            values
                .iter()
                .all(|(_, v)| *v == unavailable("no graphics adapter"))
        );

        let mut bare = GpuProvider::new(adapter, Box::new(|| Ok(vec![Vec::new(), Vec::new()])));
        // The first reading could be the counters warming up.
        let first = bare.sample(&mut ctx()).unwrap();
        assert_eq!(get(&first, PERCENT), None);
        let second = bare.sample(&mut ctx()).unwrap();
        assert_eq!(
            get(&second, PERCENT),
            Some(unavailable("no usage counters for this adapter"))
        );
        assert_eq!(
            get(&second, MEMORY_USED),
            Some(unavailable("no memory counters for this adapter"))
        );
        assert_eq!(
            get(&second, NAME),
            Some(Value::Text("Radeon RX 7800".into()))
        );
    }

    #[test]
    fn the_adapter_is_looked_up_again_only_when_no_counter_is_its() {
        use std::sync::atomic::{AtomicU32, Ordering};
        static ASKED: AtomicU32 = AtomicU32::new(0);
        static THERE: AtomicU32 = AtomicU32::new(1);
        fn asked() -> Option<Adapter> {
            ASKED.fetch_add(1, Ordering::SeqCst);
            adapter()
        }
        let counters = || {
            let memory = (format!("{LUID}_phys_0"), 1.0);
            let there = THERE.load(Ordering::SeqCst) == 1;
            Ok(vec![
                Vec::new(),
                there.then_some(memory).into_iter().collect(),
            ])
        };
        let mut gpu = GpuProvider::new(asked, Box::new(counters));
        for _ in 0..3 {
            gpu.sample(&mut ctx()).unwrap();
        }
        assert_eq!(ASKED.load(Ordering::SeqCst), 1);
        THERE.store(0, Ordering::SeqCst);
        gpu.sample(&mut ctx()).unwrap();
        gpu.sample(&mut ctx()).unwrap();
        assert_eq!(ASKED.load(Ordering::SeqCst), 2);
    }
}
