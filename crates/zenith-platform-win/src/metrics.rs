//! System figures for the built-in providers (DESIGN §7, ADR-027): Windows'
//! performance counters, memory, volumes, network adapters, the power
//! status, the graphics adapter and the audio output. Each is one call
//! that returns plain data; what the figures mean is `zenith-providers`'
//! business.

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{ERROR_SUCCESS, RPC_E_CHANGED_MODE};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1,
};
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioMeterInformation};
use windows::Win32::Media::Audio::{
    IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender,
};
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
};
use windows::Win32::System::Diagnostics::Debug::MessageBeep;
use windows::Win32::System::Performance::{
    PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA,
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhOpenQueryW,
};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::UI::WindowsAndMessaging::MB_OK;
use windows::core::{HRESULT, HSTRING, PCWSTR};

/// `PDH_NO_DATA`: the query has nothing to give yet.
const PDH_NO_DATA: u32 = 0x8000_07D5;
/// A counter's value is good: `PDH_CSTATUS_VALID_DATA` or `_NEW_DATA`.
const PDH_VALID: [u32; 2] = [0, 1];
const DRIVE_REMOVABLE: u32 = 2;
const DRIVE_FIXED: u32 = 3;
/// `ERROR_NOT_FOUND` as an HRESULT: there is no default audio device.
const E_NOTFOUND: HRESULT = HRESULT(0x8007_0490_u32 as i32);

/// A set of performance counters read together.
pub struct Counters {
    query: PDH_HQUERY,
    /// One per path asked for; `None` for a counter this PC doesn't have.
    counters: Vec<Option<PDH_HCOUNTER>>,
    /// Reused for each reading; `u64`s so the items in it are aligned.
    buffer: Vec<u64>,
}

// SAFETY: a PDH query and its counters are plain handles with no thread
// affinity; `Counters` is used by one thread at a time (`&mut self`).
unsafe impl Send for Counters {}

impl Counters {
    /// Opens `paths` (English counter names, so they work on a Windows in
    /// any language). A path this PC has no counter for is kept as an
    /// empty place, so the readings stay in the order asked for.
    pub fn open(paths: &[&str]) -> Result<Self, String> {
        let mut query = PDH_HQUERY::default();
        // SAFETY: opens a live-data query into `query`.
        let status = unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut query) };
        if status != 0 {
            return Err(format!(
                "the performance counters could not be opened ({status:#010X})"
            ));
        }
        let counters = paths
            .iter()
            .map(|path| {
                let mut counter = PDH_HCOUNTER::default();
                // SAFETY: adds a counter to our own open query.
                let status =
                    unsafe { PdhAddEnglishCounterW(query, &HSTRING::from(*path), 0, &mut counter) };
                if status != 0 {
                    tracing::info!(
                        target: "provider",
                        "this PC has no counter {path} ({status:#010X})"
                    );
                }
                (status == 0).then_some(counter)
            })
            .collect();
        let mut opened = Self {
            query,
            counters,
            buffer: Vec::new(),
        };
        // Rates need two readings: take the first now, so the first one
        // asked for can already have values.
        // SAFETY: collects our own query.
        unsafe { PdhCollectQueryData(opened.query) };
        opened.buffer.reserve(64);
        Ok(opened)
    }

    /// Reads every counter: for each path, in order, its instances and
    /// their values. A counter without data yet gives an empty list.
    pub fn collect(&mut self) -> Result<Vec<Vec<(String, f64)>>, String> {
        // SAFETY: collects our own query.
        let status = unsafe { PdhCollectQueryData(self.query) };
        if status != 0 && status != PDH_NO_DATA {
            return Err(format!(
                "the performance counters could not be read ({status:#010X})"
            ));
        }
        let mut all = Vec::with_capacity(self.counters.len());
        for counter in self.counters.clone() {
            all.push(match counter {
                Some(counter) if status == 0 => self.instances(counter),
                _ => Vec::new(),
            });
        }
        Ok(all)
    }

    fn instances(&mut self, counter: PDH_HCOUNTER) -> Vec<(String, f64)> {
        let (mut size, mut count) = (0u32, 0u32);
        // SAFETY: asks how large a buffer the items need.
        let status = unsafe {
            PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, None)
        };
        if status != PDH_MORE_DATA {
            return Vec::new();
        }
        self.buffer.clear();
        self.buffer.resize(size as usize / 8 + 1, 0);
        let items = self
            .buffer
            .as_mut_ptr()
            .cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        // SAFETY: the buffer is at least `size` bytes and aligned for the
        // items; PDH writes `count` items at its start and their names
        // after them, all inside it.
        let status = unsafe {
            PdhGetFormattedCounterArrayW(
                counter,
                PDH_FMT_DOUBLE,
                &mut size,
                &mut count,
                Some(items),
            )
        };
        if status != 0 {
            return Vec::new();
        }
        // SAFETY: PDH filled `count` items, each name a NUL-terminated
        // string inside the buffer, which lives until this returns.
        unsafe { std::slice::from_raw_parts(items, count as usize) }
            .iter()
            .filter(|item| PDH_VALID.contains(&item.FmtValue.CStatus))
            .filter_map(|item| {
                // SAFETY: as above; a formatted double is in `doubleValue`.
                unsafe {
                    Some((
                        item.szName.to_string().ok()?,
                        item.FmtValue.Anonymous.doubleValue,
                    ))
                }
            })
            .collect()
    }
}

impl Drop for Counters {
    fn drop(&mut self) {
        // SAFETY: our own query, closed once; its counters go with it.
        unsafe { PdhCloseQuery(self.query) };
    }
}

/// Total and available physical memory, in bytes.
pub fn memory() -> Option<(u64, u64)> {
    let mut status = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: a MEMORYSTATUSEX with its length set, as the call requires.
    unsafe { GlobalMemoryStatusEx(&mut status) }.ok()?;
    Some((status.ullTotalPhys, status.ullAvailPhys))
}

/// The letters of the fixed and removable drives, whether or not they
/// answer: Windows knows them without asking a drive, so this never waits
/// for one.
pub fn drive_letters() -> Vec<char> {
    // SAFETY: a bit per drive letter.
    let drives = unsafe { GetLogicalDrives() };
    ('A'..='Z')
        .enumerate()
        .filter(|(n, letter)| {
            let root = HSTRING::from(format!("{letter}:\\"));
            // SAFETY: a NUL-terminated root path, only read.
            drives & (1 << n) != 0
                && [DRIVE_FIXED, DRIVE_REMOVABLE].contains(&unsafe { GetDriveTypeW(&root) })
        })
        .map(|(_, letter)| letter)
        .collect()
}

/// Every fixed or removable volume with a drive letter that answers: its
/// letter, label, total and free bytes. A card reader with no card, a CD
/// drive and a network drive are left out. Asks every drive, which can
/// take many seconds: never on the UI thread.
pub fn volumes() -> Vec<(char, String, u64, u64)> {
    let mut found = Vec::new();
    for letter in drive_letters() {
        let root = HSTRING::from(format!("{letter}:\\"));
        // SAFETY: calls that take the root path and write into the
        // variables and the buffer given.
        unsafe {
            let (mut total, mut free) = (0u64, 0u64);
            if GetDiskFreeSpaceExW(&root, None, Some(&mut total), Some(&mut free)).is_err() {
                continue;
            }
            let mut label = [0u16; 64];
            let label = match GetVolumeInformationW(&root, Some(&mut label), None, None, None, None)
            {
                Ok(()) => {
                    let end = label.iter().position(|&c| c == 0).unwrap_or(label.len());
                    String::from_utf16_lossy(&label[..end])
                }
                Err(_) => String::new(),
            };
            found.push((letter, label, total, free));
        }
    }
    found
}

/// Every connected hardware network adapter: its name and the bytes it has
/// received and sent. Filters and virtual adapters are left out, so nothing
/// is counted twice. `None` if Windows doesn't answer.
pub fn network_adapters() -> Option<Vec<(String, u64, u64)>> {
    /// `HardwareInterface` and `FilterInterface` in the row's flags.
    const HARDWARE: u8 = 0b01;
    const FILTER: u8 = 0b10;
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    // SAFETY: Windows allocates the table; it is freed below.
    if unsafe { GetIfTable2(&mut table) } != ERROR_SUCCESS || table.is_null() {
        return None;
    }
    // SAFETY: the table holds `NumEntries` rows, valid until it is freed.
    let rows = unsafe {
        std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize)
    };
    let adapters = rows
        .iter()
        .filter(|row| {
            let flags = row.InterfaceAndOperStatusFlags._bitfield;
            row.OperStatus == IfOperStatusUp && flags & HARDWARE != 0 && flags & FILTER == 0
        })
        .map(|row| {
            let end = row.Alias.iter().position(|&c| c == 0).unwrap_or(0);
            (
                String::from_utf16_lossy(&row.Alias[..end]),
                row.InOctets,
                row.OutOctets,
            )
        })
        .collect();
    // SAFETY: the table GetIfTable2 allocated, freed once.
    unsafe { FreeMibTable(table.cast()) };
    Some(adapters)
}

/// The power status as `GetSystemPowerStatus` gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PowerStatus {
    pub has_battery: bool,
    /// 0–100.
    pub percent: Option<u8>,
    pub plugged_in: bool,
    pub charging: bool,
    pub seconds_left: Option<u32>,
}

/// `None` if Windows doesn't answer.
pub fn power() -> Option<PowerStatus> {
    /// `BatteryFlag` bits.
    const CHARGING: u8 = 8;
    const NO_BATTERY: u8 = 128;
    const UNKNOWN: u8 = 255;
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: fills the structure given.
    unsafe { GetSystemPowerStatus(&mut status) }.ok()?;
    let flag = status.BatteryFlag;
    Some(PowerStatus {
        has_battery: flag != UNKNOWN && flag & NO_BATTERY == 0,
        percent: (status.BatteryLifePercent <= 100).then_some(status.BatteryLifePercent),
        plugged_in: status.ACLineStatus == 1,
        charging: flag != UNKNOWN && flag & CHARGING != 0,
        seconds_left: (status.BatteryLifeTime != u32::MAX).then_some(status.BatteryLifeTime),
    })
}

/// The graphics adapter with the most memory of its own: its name, the id
/// its performance-counter instances carry (`luid_0x00000000_0x0000ABCD`)
/// and its dedicated memory in bytes. Software adapters are left out.
pub fn gpu_adapter() -> Option<(String, String, u64)> {
    // SAFETY: creates a DXGI factory and reads each adapter's description.
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        (0..)
            .map_while(|n| factory.EnumAdapters1(n).ok())
            .filter_map(|adapter| adapter.GetDesc1().ok())
            .filter(|desc| desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0)
            .max_by_key(|desc| desc.DedicatedVideoMemory)
            .map(|desc| {
                let end = desc
                    .Description
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(desc.Description.len());
                (
                    String::from_utf16_lossy(&desc.Description[..end]),
                    format!(
                        "luid_0x{:08X}_0x{:08X}",
                        desc.AdapterLuid.HighPart, desc.AdapterLuid.LowPart
                    ),
                    desc.DedicatedVideoMemory as u64,
                )
            })
    }
}

/// The default output device, as this thread holds it.
struct Output {
    enumerator: IMMDeviceEnumerator,
    id: String,
    volume: IAudioEndpointVolume,
    meter: IAudioMeterInformation,
    /// When the default device was last asked for.
    checked: Instant,
}

/// How often to ask whether the default output device is still the same.
const RECHECK: Duration = Duration::from_secs(5);

thread_local! {
    static COM: Cell<bool> = const { Cell::new(false) };
    static OUTPUT: RefCell<Option<Output>> = const { RefCell::new(None) };
}

fn device_id(device: &IMMDevice) -> windows::core::Result<String> {
    // SAFETY: GetId returns a string we must free with CoTaskMemFree.
    unsafe {
        let id = device.GetId()?;
        let text = id.to_string().unwrap_or_default();
        CoTaskMemFree(Some(id.0.cast()));
        Ok(text)
    }
}

fn open_output() -> windows::core::Result<Output> {
    // SAFETY: COM is initialised on this thread (`audio_level`); the
    // objects made here stay on it.
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole)?;
        Ok(Output {
            id: device_id(&device)?,
            volume: device.Activate(CLSCTX_ALL, None)?,
            meter: device.Activate(CLSCTX_ALL, None)?,
            enumerator,
            checked: Instant::now(),
        })
    }
}

fn read_output(output: &mut Output) -> windows::core::Result<(f32, bool, f32)> {
    // SAFETY: calls on COM objects this thread made.
    unsafe {
        if output.checked.elapsed() >= RECHECK {
            let now = output
                .enumerator
                .GetDefaultAudioEndpoint(eRender, eConsole)?;
            if device_id(&now)? != output.id {
                *output = open_output()?;
            }
            output.checked = Instant::now();
        }
        Ok((
            output.volume.GetMasterVolumeLevelScalar()?,
            output.volume.GetMute()?.as_bool(),
            output.meter.GetPeakValue()?,
        ))
    }
}

/// The default output device's volume (0–1), whether it is muted, and the
/// peak level of what is playing (0–1). `Ok(None)` when there is no output
/// device. The device is kept open per calling thread, and looked up again
/// when the default changes or a call fails.
pub fn audio_level() -> Result<Option<(f32, bool, f32)>, String> {
    if !COM.replace(true) {
        // SAFETY: initialises COM for this thread, which keeps it until it
        // ends. A thread already in another mode keeps that one.
        let result = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if result.is_err() && result != RPC_E_CHANGED_MODE {
            COM.set(false);
            return Err(format!("COM could not be started: {result:?}"));
        }
    }
    OUTPUT.with_borrow_mut(|held| {
        // One retry with a freshly opened device: the one held may have
        // been unplugged.
        for _ in 0..2 {
            if held.is_none() {
                match open_output() {
                    Ok(output) => *held = Some(output),
                    Err(e) if e.code() == E_NOTFOUND => return Ok(None),
                    Err(e) => return Err(format!("the audio device could not be opened: {e}")),
                }
            }
            if let Some(output) = held.as_mut() {
                match read_output(output) {
                    Ok(level) => return Ok(Some(level)),
                    Err(e) if e.code() == E_NOTFOUND => {
                        *held = None;
                        return Ok(None);
                    }
                    Err(_) => *held = None,
                }
            }
        }
        Err("the audio device could not be read".into())
    })
}

/// How far one notch of the mouse wheel turns the volume: 2 %, as Windows'
/// own volume keys.
const VOLUME_STEP: f32 = 0.02;

/// Plays Windows' "Default Beep" sound without waiting for it, so a new
/// volume can be heard, as Windows' own volume slider does. Silent when
/// the user's sound scheme has no such sound.
pub fn volume_sound() {
    // SAFETY: takes a sound type; the sound is queued and the call returns.
    if let Err(e) = unsafe { MessageBeep(MB_OK) } {
        tracing::debug!(target: "provider", "the volume sound was not played: {e}");
    }
}

/// Turns the default output device's volume by a mouse-wheel `delta` (120
/// to a notch) and, with `toggle_mute`, switches mute; turning it up
/// unmutes, as Windows does. Nothing happens without an output device.
/// Call it on the thread that calls [`audio_level`]: the device is that
/// thread's.
pub fn audio_adjust(delta: i32, toggle_mute: bool) -> Result<(), String> {
    // Opens the device on this thread if it isn't open yet.
    if audio_level()?.is_none() {
        return Ok(());
    }
    OUTPUT
        .with_borrow(|held| {
            let Some(output) = held else { return Ok(()) };
            // SAFETY: calls on COM objects this thread made. The null pointer
            // is the event context, which we don't use.
            unsafe {
                if delta != 0 {
                    let now = output.volume.GetMasterVolumeLevelScalar()?;
                    let to = (now + delta as f32 / 120.0 * VOLUME_STEP).clamp(0.0, 1.0);
                    output
                        .volume
                        .SetMasterVolumeLevelScalar(to, std::ptr::null())?;
                }
                let muted = output.volume.GetMute()?.as_bool();
                let wanted = (muted != toggle_mute) && delta <= 0;
                if wanted != muted {
                    output.volume.SetMute(wanted, std::ptr::null())?;
                }
                windows::core::Result::Ok(())
            }
        })
        .map_err(|e| format!("the volume could not be changed: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Each test asks the real Windows once. What a PC lacks (a graphics
    // adapter, a battery, an audio device in a service session) must come
    // back as "none", never as a crash.

    #[test]
    fn counters_open_read_and_keep_the_order_asked_for() {
        let mut counters = Counters::open(&[
            r"\Processor Information(*)\% Processor Utility",
            r"\No Such Object(*)\No Such Counter",
            r"\PhysicalDisk(_Total)\Disk Read Bytes/sec",
        ])
        .unwrap();
        std::thread::sleep(Duration::from_millis(1100));
        let read = counters.collect().unwrap();
        assert_eq!(read.len(), 3);
        assert!(read[1].is_empty(), "a counter this PC lacks reads as empty");
        let total = read[0].iter().find(|(name, _)| name == "_Total");
        let (_, total) = total.expect("the processor counter has a total");
        // Utility reads past 100 on a processor above its base speed (146.9
        // seen in CI); the `cpu` provider clamps what it shows.
        assert!(total.is_finite() && *total >= 0.0, "{total}");
        assert!(read[0].len() >= 2, "a total and at least one core");
        assert!(read[2].iter().all(|(_, rate)| *rate >= 0.0));
    }

    #[test]
    fn memory_has_a_total_and_less_available_than_that() {
        let (total, available) = memory().unwrap();
        assert!(total > 0 && available <= total);
    }

    #[test]
    fn the_system_volume_is_listed_with_room_no_larger_than_its_size() {
        let volumes = volumes();
        let system = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
        let letter = system.chars().next().unwrap().to_ascii_uppercase();
        let (_, _, total, free) = volumes
            .iter()
            .find(|(l, ..)| *l == letter)
            .expect("the system volume");
        assert!(*total > 0 && free <= total);
    }

    #[test]
    fn the_other_sources_answer_or_say_there_is_none() {
        let adapters = network_adapters().expect("the adapter table");
        assert!(adapters.iter().all(|(name, ..)| !name.is_empty()));
        let power = power().expect("the power status");
        assert!(power.percent.is_none_or(|p| p <= 100));
        if let Some((name, luid, _)) = gpu_adapter() {
            assert!(!name.is_empty() && luid.starts_with("luid_0x"));
        }
        if let Some((volume, _, peak)) = audio_level().unwrap() {
            assert!((0.0..=1.0).contains(&volume) && (0.0..=1.0).contains(&peak));
            // A second read uses the device held open.
            assert!(audio_level().unwrap().is_some());
        }
    }
}
