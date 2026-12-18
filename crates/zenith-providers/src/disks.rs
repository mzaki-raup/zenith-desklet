//! `disks`: how full each fixed or removable volume is (DESIGN §7, Disk
//! Space). A volume is known by its drive letter, lower case: `disks.c.used`.

use std::collections::BTreeSet;
use std::time::Duration;

use zenith_core::provider::{Provider, ProviderError, ProviderKey, SampleCtx};
use zenith_core::value::{Key, Value};

use crate::{key, unavailable};

/// The letters of the volumes present, upper case with a space between:
/// `C D E`.
pub const LETTERS: &str = "disks.letters";
/// What follows `disks.<letter>.` for each volume. Sizes are bytes.
pub const PARTS: [&str; 5] = ["percent", "used", "free", "total", "label"];

/// The key of one figure of one volume: `volume_key('C', "used")`.
pub fn volume_key(letter: char, part: &str) -> String {
    format!("disks.{}.{part}", letter.to_ascii_lowercase())
}

pub fn provider_key() -> ProviderKey {
    ProviderKey::plain("disks")
}

/// One volume as Windows reports it: letter, label, total and free bytes.
pub type Volume = (char, String, u64, u64);

pub struct DisksProvider {
    read: fn() -> Vec<Volume>,
    /// The volumes published so far, to say so when one is unplugged.
    seen: BTreeSet<char>,
}

impl DisksProvider {
    pub fn new(read: fn() -> Vec<Volume>) -> Self {
        Self {
            read,
            seen: BTreeSet::new(),
        }
    }
}

impl Provider for DisksProvider {
    fn kind(&self) -> &'static str {
        "disks"
    }

    /// A volume fills slowly, and asking can wake a sleeping disk.
    fn min_interval(&self) -> Duration {
        Duration::from_secs(5)
    }

    /// A sleeping or failing disk can keep Windows waiting.
    fn is_blocking(&self) -> bool {
        true
    }

    fn sample(&mut self, _ctx: &mut SampleCtx) -> Result<Vec<(Key, Value)>, ProviderError> {
        let volumes = (self.read)();
        let present: BTreeSet<char> = volumes
            .iter()
            .map(|(letter, ..)| letter.to_ascii_uppercase())
            .collect();
        let mut values = Vec::with_capacity(1 + 5 * (volumes.len() + self.seen.len()));
        let letters: Vec<String> = present.iter().map(char::to_string).collect();
        values.push((key(LETTERS), Value::Text(letters.join(" ").into())));
        for (letter, label, total, free) in volumes {
            let used = total.saturating_sub(free);
            let part = if total == 0 {
                0.0
            } else {
                (used as f64 / total as f64) as f32
            };
            let figures = [
                Value::Percent(part),
                Value::Number(used as f64),
                Value::Number(free as f64),
                Value::Number(total as f64),
                Value::Text(label.into()),
            ];
            for (name, value) in PARTS.iter().zip(figures) {
                values.push((Key::from(volume_key(letter, name)), value));
            }
        }
        for gone in self.seen.difference(&present) {
            for name in PARTS {
                values.push((
                    Key::from(volume_key(*gone, name)),
                    unavailable("not connected"),
                ));
            }
        }
        self.seen = present;
        Ok(values)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::SystemTime;

    use super::*;

    const GB: u64 = 1 << 30;
    static UNPLUGGED: AtomicBool = AtomicBool::new(false);

    fn volumes() -> Vec<Volume> {
        let mut all = vec![('C', "Windows".to_owned(), 100 * GB, 25 * GB)];
        if !UNPLUGGED.load(Ordering::SeqCst) {
            all.push(('e', String::new(), 0, 0));
        }
        all
    }

    #[test]
    fn each_volume_is_published_by_letter_and_an_unplugged_one_says_so() {
        let mut disks = DisksProvider::new(volumes);
        let mut ctx = SampleCtx {
            now: SystemTime::UNIX_EPOCH,
        };
        let values = disks.sample(&mut ctx).unwrap();
        let get = |values: &[(Key, Value)], name: &str| {
            values
                .iter()
                .find(|(k, _)| &**k == name)
                .map(|(_, v)| v.clone())
        };
        assert_eq!(get(&values, LETTERS), Some(Value::Text("C E".into())));
        assert_eq!(get(&values, "disks.c.percent"), Some(Value::Percent(0.75)));
        assert_eq!(
            get(&values, "disks.c.used"),
            Some(Value::Number((75 * GB) as f64))
        );
        assert_eq!(
            get(&values, "disks.c.free"),
            Some(Value::Number((25 * GB) as f64))
        );
        assert_eq!(
            get(&values, "disks.c.label"),
            Some(Value::Text("Windows".into()))
        );
        // An empty volume is 0 % full, not a division by zero.
        assert_eq!(get(&values, "disks.e.percent"), Some(Value::Percent(0.0)));

        UNPLUGGED.store(true, Ordering::SeqCst);
        let values = disks.sample(&mut ctx).unwrap();
        assert_eq!(get(&values, LETTERS), Some(Value::Text("C".into())));
        for part in PARTS {
            assert_eq!(
                get(&values, &volume_key('E', part)),
                Some(unavailable("not connected")),
                "{part}"
            );
        }
        // Said once: the next sample no longer mentions it.
        let values = disks.sample(&mut ctx).unwrap();
        assert_eq!(get(&values, "disks.e.used"), None);
    }
}
