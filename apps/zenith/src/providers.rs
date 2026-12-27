//! The built-in providers joined to the Windows calls they read
//! (DESIGN §7, docs/specs/providers.md): the one place that knows both.

use std::time::Duration;

use zenith_core::provider::{Provider, ProviderKey};
use zenith_core::value::Key;
use zenith_platform_win::{metrics, system};
use zenith_providers::{
    audio, battery, calendar, cpu, diskio, disks, gpu, memory, network, time, uptime,
};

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

/// The letters of the volumes present now, as `disks.letters` gives them,
/// so Disk Space starts at the size it will have.
pub fn volume_letters() -> String {
    let letters: Vec<String> = metrics::volumes()
        .iter()
        .map(|(letter, ..)| letter.to_ascii_uppercase().to_string())
        .collect();
    letters.join(" ")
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
pub fn system(volume_control: &audio::Control) -> Vec<Source> {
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
            provider: Box::new(calendar::CalendarProvider::new(
                system::utc_offset_minutes,
                system::first_day_of_week,
            )),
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
            ]),
            interval: SECOND,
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
