//! The built-in providers joined to the Windows calls they read
//! (DESIGN §7, docs/specs/providers.md): the one place that knows both.

use std::path::Path;
use std::sync::{Arc, Condvar, LazyLock, Mutex};
use std::time::Duration;

use zenith_core::provider::{Provider, ProviderKey};
use zenith_core::value::Key;
use zenith_platform_win::{metrics, system};
use zenith_providers::{
    audio, battery, calendar, cpu, diskio, disks, gpu, ip, memory, network, time, uptime,
};

/// The traffic of one adapter alone, by its Windows name.
pub fn adapter(name: &str) -> Box<dyn Provider> {
    Box::new(network::NetworkProvider::of(
        metrics::network_adapters,
        name,
    ))
}

/// One provider, ready to be subscribed to.
pub struct Source {
    pub key: ProviderKey,
    pub provider: Box<dyn Provider>,
    /// The values it publishes on every PC. `cpu` adds one per core and
    /// `disks` five per volume; here it is the system volume's.
    pub keys: Vec<Key>,
    /// How often a widget showing plain figures wants it.
    pub interval: Duration,
}

/// Performance counters opened on first use, on the thread that samples:
/// opening them takes too long for the thread that starts the widgets.
fn counters(paths: &'static [&'static str]) -> zenith_providers::Counters {
    let mut opened: Option<metrics::Counters> = None;
    Box::new(move || match &mut opened {
        Some(counters) => counters.collect(),
        None => {
            opened = Some(metrics::Counters::open(paths)?);
            // Opening took the first reading; rates come with the next.
            Ok(vec![Vec::new(); paths.len()])
        }
    })
}

fn power() -> Option<battery::Power> {
    metrics::power().map(|p| battery::Power {
        has_battery: p.has_battery,
        percent: p.percent,
        plugged_in: p.plugged_in,
        charging: p.charging,
        seconds_left: p.seconds_left,
    })
}

/// Whether this PC has a battery at all: a desktop PC shows no Battery
/// widget (DESIGN §7).
pub fn has_battery() -> bool {
    metrics::power().is_some_and(|power| power.has_battery)
}

/// How long the first question may hold up the thread that asks for the
/// letters: far more than drives that answer take.
const FIRST_ANSWER: Duration = Duration::from_millis(250);

/// The drives' letters as they were last found, asked for on a thread of
/// their own: a drive that does not answer can take many seconds, and the
/// UI thread never waits for one (DESIGN §3).
#[derive(Default)]
struct Letters {
    state: Mutex<LettersNow>,
    answered: Condvar,
}

#[derive(Default)]
struct LettersNow {
    found: Option<String>,
    asking: bool,
}

impl Letters {
    /// The letters found last, while `ask` finds them anew for the next
    /// call. Only the first call waits, for at most `wait`; `None` if
    /// there is no answer by then.
    fn get(
        self: &Arc<Self>,
        ask: impl FnOnce() -> String + Send + 'static,
        wait: Duration,
    ) -> Option<String> {
        let mut now = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if !now.asking {
            let letters = Arc::clone(self);
            now.asking = std::thread::Builder::new()
                .name("drives".into())
                .spawn(move || {
                    let found = ask();
                    let mut now = letters.state.lock().unwrap_or_else(|e| e.into_inner());
                    now.found = Some(found);
                    now.asking = false;
                    letters.answered.notify_all();
                })
                .is_ok();
            if now.asking && now.found.is_none() {
                now = self
                    .answered
                    .wait_timeout_while(now, wait, |now| now.found.is_none())
                    .unwrap_or_else(|e| e.into_inner())
                    .0;
            }
        }
        now.found.clone()
    }
}

/// The letters of the volumes present now, as `disks.letters` gives them,
/// so Disk Space starts at the size it will have. Never waits for a drive
/// that does not answer: until the drives have, every drive Windows knows
/// of counts.
pub fn volume_letters() -> String {
    static LETTERS: LazyLock<Arc<Letters>> = LazyLock::new(Arc::default);
    let text = |letters: Vec<char>| {
        let letters: Vec<String> = letters.iter().map(char::to_string).collect();
        letters.join(" ")
    };
    LETTERS
        .get(
            move || text(metrics::volumes().iter().map(|(l, ..)| *l).collect()),
            FIRST_ANSWER,
        )
        .unwrap_or_else(|| text(metrics::drive_letters()))
}

/// The volume Windows is on, for the keys a first look shows.
pub fn system_volume() -> char {
    std::env::var("SystemDrive")
        .ok()
        .and_then(|drive| drive.chars().next())
        .unwrap_or('C')
}

fn keys(names: &[&str]) -> Vec<Key> {
    names.iter().map(|name| Key::from(*name)).collect()
}

/// Every built-in provider. `audio` does what `volume` is asked before
/// each sample.
pub fn system(volume_control: &audio::Control, prayer_cache: Option<&Path>) -> Vec<Source> {
    const SECOND: Duration = Duration::from_secs(1);
    let volume = system_volume();
    let mut disk_keys = keys(&[disks::LETTERS]);
    disk_keys.extend(
        disks::PARTS
            .iter()
            .map(|part| Key::from(disks::volume_key(volume, part))),
    );
    vec![
        Source {
            key: time::key(),
            provider: Box::new(time::TimeProvider::new(system::utc_offset_minutes)),
            keys: keys(&[time::NOW]),
            interval: SECOND,
        },
        Source {
            key: calendar::provider_key(),
            provider: Box::new({
                let calendar = calendar::CalendarProvider::new(
                    system::utc_offset_minutes,
                    system::first_day_of_week,
                );
                match prayer_cache {
                    Some(cache) => calendar.with_jakim(cache),
                    None => calendar,
                }
            }),
            keys: keys(&[calendar::TITLE]),
            interval: Duration::from_secs(3600),
        },
        Source {
            key: uptime::provider_key(),
            provider: Box::new(uptime::UptimeProvider::new(
                system::uptime,
                system::utc_offset_minutes,
            )),
            keys: keys(&[uptime::CLOCK, uptime::SINCE]),
            interval: SECOND,
        },
        Source {
            key: cpu::provider_key(),
            provider: Box::new(cpu::CpuProvider::new(counters(cpu::COUNTERS))),
            keys: keys(&[cpu::TOTAL, cpu::HISTORY, cpu::CORES]),
            interval: SECOND,
        },
        Source {
            key: memory::provider_key(),
            provider: Box::new(memory::MemoryProvider::new(metrics::memory)),
            keys: keys(&[
                memory::PERCENT,
                memory::USED,
                memory::TOTAL,
                memory::AVAILABLE,
            ]),
            interval: SECOND,
        },
        Source {
            key: gpu::provider_key(),
            provider: Box::new(gpu::GpuProvider::new(
                metrics::gpu_adapter,
                counters(gpu::COUNTERS),
            )),
            keys: keys(&[
                gpu::PERCENT,
                gpu::HISTORY,
                gpu::NAME,
                gpu::MEMORY_USED,
                gpu::MEMORY_TOTAL,
                gpu::MEMORY_PERCENT,
            ]),
            interval: SECOND,
        },
        Source {
            key: disks::provider_key(),
            provider: Box::new(disks::DisksProvider::new(metrics::volumes)),
            keys: disk_keys,
            interval: Duration::from_secs(30),
        },
        Source {
            key: diskio::provider_key(),
            provider: Box::new(diskio::DiskIoProvider::new(counters(diskio::COUNTERS))),
            keys: keys(&[
                diskio::READ,
                diskio::WRITE,
                diskio::READ_HISTORY,
                diskio::WRITE_HISTORY,
            ]),
            interval: SECOND,
        },
        Source {
            key: network::provider_key(),
            provider: Box::new(network::NetworkProvider::new(metrics::network_adapters)),
            keys: keys(&[
                network::DOWN,
                network::UP,
                network::DOWN_HISTORY,
                network::UP_HISTORY,
                network::RECEIVED,
                network::SENT,
                network::ADAPTERS,
                network::NAMES,
            ]),
            interval: SECOND,
        },
        Source {
            key: ip::provider_key(),
            provider: Box::new(ip::IpProvider::new(metrics::ip_adapters)),
            keys: keys(&[ip::LOCAL, ip::LOCAL_ALL]),
            interval: Duration::from_secs(60),
        },
        Source {
            key: battery::provider_key(),
            provider: Box::new(battery::BatteryProvider::new(power)),
            keys: keys(&[battery::PERCENT, battery::STATE, battery::SECONDS]),
            interval: SECOND,
        },
        Source {
            key: audio::provider_key(),
            provider: Box::new(
                audio::AudioProvider::new(metrics::audio_level).with_control(
                    volume_control.clone(),
                    metrics::audio_adjust,
                    metrics::volume_sound,
                ),
            ),
            keys: keys(&[audio::VOLUME, audio::MUTED, audio::PEAK, audio::STATE]),
            interval: SECOND,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Instant;

    #[test]
    fn a_drive_that_does_not_answer_holds_nobody_up() {
        let letters = Arc::new(Letters::default());
        let wait = Duration::from_millis(50);
        let (answer, answers) = mpsc::channel::<String>();
        let silent = move || answers.recv().unwrap_or_default();
        // The first call gives up after its wait; while the drive is still
        // being asked, the next ones don't wait or ask again.
        assert_eq!(letters.get(silent, wait), None);
        let began = Instant::now();
        for _ in 0..100 {
            let again = || panic!("asked twice at once");
            assert_eq!(letters.get(again, Duration::from_secs(60)), None);
        }
        assert!(began.elapsed() < Duration::from_secs(10));
        // It answers after all: known from then on.
        answer.send("C E".into()).expect("still asking");
        let until = Instant::now() + Duration::from_secs(10);
        while letters.state.lock().expect("unpoisoned").asking && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        // It goes quiet again: what was found last, at once.
        let (_hold, never) = mpsc::channel::<String>();
        let quiet = move || never.recv().unwrap_or_default();
        let began = Instant::now();
        let known = letters.get(quiet, Duration::from_secs(60));
        assert_eq!(known.as_deref(), Some("C E"));
        assert!(began.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn drives_that_answer_are_known_at_the_first_call() {
        let letters = Arc::new(Letters::default());
        let found = letters.get(|| "C".into(), Duration::from_secs(10));
        assert_eq!(found.as_deref(), Some("C"));
    }
}
