//! `cpu`: how busy the processor is, overall and per logical core
//! (DESIGN §7, System Monitor). Read from Windows' "% Processor Utility"
//! counter, the figure Task Manager shows.

use std::time::Duration;

use zenith_core::provider::{Provider, ProviderError, ProviderKey, SampleCtx};
use zenith_core::value::{Key, Value};

use crate::{Counters, History, all_unavailable, key, percent};

/// The counters to open for [`CpuProvider`], in this order.
pub const COUNTERS: &[&str] = &[r"\Processor Information(*)\% Processor Utility"];

pub const TOTAL: &str = "cpu.total";
pub const HISTORY: &str = "cpu.history";
/// How many logical cores there are; core `n` is `cpu.core.<n>`, from 0.
pub const CORES: &str = "cpu.cores";

/// The key of core `n`'s load.
pub fn core(n: usize) -> String {
    format!("cpu.core.{n}")
}

pub fn provider_key() -> ProviderKey {
    ProviderKey::plain("cpu")
}

pub struct CpuProvider {
    counters: Counters,
    history: History,
    /// Whether the counter has had its first reading, after which no
    /// total means this Windows keeps no such counter.
    read_once: bool,
}

impl CpuProvider {
    pub fn new(counters: Counters) -> Self {
        Self {
            counters,
            history: History::default(),
            read_once: false,
        }
    }
}

/// A core's place among the instances: `"0,3"` is core 3 of processor
/// group 0. The totals (`"_Total"`, `"0,_Total"`) are not cores.
fn core_place(instance: &str) -> Option<(u32, u32)> {
    let (group, core) = instance.split_once(',')?;
    Some((group.parse().ok()?, core.parse().ok()?))
}

impl Provider for CpuProvider {
    fn kind(&self) -> &'static str {
        "cpu"
    }

    fn restore(&mut self, last_run: &dyn Fn(&str) -> Option<Value>) {
        self.history.restore(last_run(HISTORY));
    }

    /// The counter is a rate between two readings; closer together than
    /// this it jumps about.
    fn min_interval(&self) -> Duration {
        Duration::from_secs(1)
    }

    fn sample(&mut self, _ctx: &mut SampleCtx) -> Result<Vec<(Key, Value)>, ProviderError> {
        let read = (self.counters)().map_err(ProviderError)?;
        let instances = read.first().map(Vec::as_slice).unwrap_or_default();
        let Some(total) = instances
            .iter()
            .find(|(name, _)| name == "_Total")
            .map(|(_, v)| *v)
        else {
            // The first reading has no rate yet; the next one does.
            return Ok(if std::mem::replace(&mut self.read_once, true) {
                all_unavailable(&[TOTAL, HISTORY, CORES], "no processor counters")
            } else {
                Vec::new()
            });
        };
        self.read_once = true;
        let mut cores: Vec<((u32, u32), f64)> = instances
            .iter()
            .filter_map(|(name, v)| Some((core_place(name)?, *v)))
            .collect();
        cores.sort_by_key(|(place, _)| *place);
        let mut values = Vec::with_capacity(cores.len() + 3);
        values.push((key(TOTAL), percent(total)));
        values.push((
            key(HISTORY),
            self.history.push((total / 100.0).clamp(0.0, 1.0) as f32),
        ));
        values.push((key(CORES), Value::Number(cores.len() as f64)));
        for (n, (_, load)) in cores.into_iter().enumerate() {
            values.push((Key::from(core(n)), percent(load)));
        }
        Ok(values)
    }
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

    use super::*;

    fn ctx() -> SampleCtx {
        SampleCtx {
            now: SystemTime::UNIX_EPOCH,
        }
    }

    fn reading(instances: &[(&str, f64)]) -> Vec<Vec<(String, f64)>> {
        vec![
            instances
                .iter()
                .map(|(name, v)| ((*name).to_owned(), *v))
                .collect(),
        ]
    }

    #[test]
    fn the_total_each_core_in_order_and_a_history_are_published() {
        let mut readings = vec![
            reading(&[
                ("0,10", 5.0),
                ("0,1", 80.0),
                ("0,0", 20.0),
                ("0,_Total", 35.0),
                ("_Total", 35.0),
            ]),
            reading(&[("0,0", 50.0), ("_Total", 131.0)]),
        ]
        .into_iter();
        let mut cpu = CpuProvider::new(Box::new(move || Ok(readings.next().unwrap())));
        let values = cpu.sample(&mut ctx()).unwrap();
        let get = |name: &str| values.iter().find(|(k, _)| &**k == name).map(|(_, v)| v);
        assert_eq!(get(TOTAL), Some(&Value::Percent(0.35)));
        assert_eq!(get(CORES), Some(&Value::Number(3.0)));
        assert_eq!(get("cpu.core.0"), Some(&Value::Percent(0.2)));
        assert_eq!(get("cpu.core.1"), Some(&Value::Percent(0.8)));
        // Core 10 comes after core 1, not between 1 and 2 as text would put it.
        assert_eq!(get("cpu.core.2"), Some(&Value::Percent(0.05)));
        assert_eq!(get(HISTORY), Some(&Value::Series([0.35].into())));
        // Utility can read past 100 on a boosted processor: shown as full.
        let values = cpu.sample(&mut ctx()).unwrap();
        assert_eq!(values[0], (key(TOTAL), Value::Percent(1.0)));
        assert_eq!(values[1], (key(HISTORY), Value::Series([0.35, 1.0].into())));
    }

    #[test]
    fn the_first_reading_publishes_nothing_and_a_failed_one_is_a_fault() {
        let mut cpu = CpuProvider::new(Box::new(|| Ok(vec![Vec::new()])));
        assert!(cpu.sample(&mut ctx()).unwrap().is_empty());
        // Still nothing at the second: this Windows has no such counter.
        let values = cpu.sample(&mut ctx()).unwrap();
        assert_eq!(values.len(), 3);
        assert_eq!(
            values[0],
            (key(TOTAL), crate::unavailable("no processor counters"))
        );
        let mut cpu = CpuProvider::new(Box::new(|| Err("no counters".into())));
        assert_eq!(
            cpu.sample(&mut ctx()).unwrap_err().to_string(),
            "no counters"
        );
    }
}
