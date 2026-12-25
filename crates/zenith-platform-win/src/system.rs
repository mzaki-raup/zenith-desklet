//! Facts about the running Windows that other crates need but must not ask
//! Windows for themselves.

use std::time::Duration;

use windows::Wdk::System::SystemServices::RtlGetVersion;
use windows::Win32::Foundation::FILETIME;
use windows::Win32::Globalization::{
    GetLocaleInfoEx, LOCALE_IFIRSTDAYOFWEEK, LOCALE_S1159, LOCALE_S2359, LOCALE_SSHORTDATE,
    LOCALE_STIMEFORMAT,
};
use windows::Win32::System::SystemInformation::{
    GetSystemTimeAsFileTime, GetTickCount64, OSVERSIONINFOW,
};
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
use windows::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
};
use windows::core::BOOL;
use windows::core::PCWSTR;

/// `TIME_ZONE_ID_STANDARD` and `TIME_ZONE_ID_DAYLIGHT` from `GetTimeZoneInformation`.
const TIME_ZONE_ID_STANDARD: u32 = 1;
const TIME_ZONE_ID_DAYLIGHT: u32 = 2;
const TIME_ZONE_ID_INVALID: u32 = u32::MAX;

/// The Windows version and build, for example `Windows 10.0.26300`.
///
/// `RtlGetVersion` reports the real version; `GetVersionEx` lies to an exe
/// without a compatibility manifest.
pub fn windows_version() -> String {
    let Some(info) = version_info() else {
        return "Windows (version unknown)".to_string();
    };
    format!(
        "Windows {}.{}.{}",
        info.dwMajorVersion, info.dwMinorVersion, info.dwBuildNumber
    )
}

/// The Windows build number (`26300`). `None` if Windows doesn't answer.
pub(crate) fn windows_build() -> Option<u32> {
    version_info().map(|info| info.dwBuildNumber)
}

fn version_info() -> Option<OSVERSIONINFOW> {
    let mut info = OSVERSIONINFOW {
        dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    // SAFETY: `info` is a valid, writable OSVERSIONINFOW whose size field is
    // set, which is all RtlGetVersion requires; it writes only inside it.
    let status = unsafe { RtlGetVersion(&mut info) };
    status.is_ok().then_some(info)
}

/// The local time's offset from UTC right now, in minutes (`+480` in
/// Malaysia). Asked each time, so a daylight-saving change is picked up.
pub fn utc_offset_minutes() -> i32 {
    let mut tz = TIME_ZONE_INFORMATION::default();
    // SAFETY: `tz` is a valid, writable TIME_ZONE_INFORMATION; the call only
    // fills it in.
    let id = unsafe { GetTimeZoneInformation(&mut tz) };
    let bias = match id {
        TIME_ZONE_ID_INVALID => return 0,
        TIME_ZONE_ID_STANDARD => tz.Bias + tz.StandardBias,
        TIME_ZONE_ID_DAYLIGHT => tz.Bias + tz.DaylightBias,
        _ => tz.Bias,
    };
    // Windows' bias is UTC minus local.
    -bias
}

/// The user's time format from Windows' region settings: the long time
/// pattern (`h:mm:ss tt`, `HH:mm:ss`, ...) and the AM and PM designators.
/// `None` if Windows doesn't answer.
pub fn time_format() -> Option<(String, String, String)> {
    Some((
        locale_info(LOCALE_STIMEFORMAT)?,
        locale_info(LOCALE_S1159).unwrap_or_default(),
        locale_info(LOCALE_S2359).unwrap_or_default(),
    ))
}

/// The user's short date pattern from Windows' region settings
/// (`d/M/yyyy`, `yyyy-MM-dd`, ...). `None` if Windows doesn't answer.
pub fn short_date_format() -> Option<String> {
    locale_info(LOCALE_SSHORTDATE)
}

/// The day the user's region settings start a week on: 0 for Monday to 6
/// for Sunday. Monday if Windows doesn't answer.
pub fn first_day_of_week() -> u32 {
    locale_info(LOCALE_IFIRSTDAYOFWEEK)
        .and_then(|day| day.trim().parse().ok())
        .filter(|day| *day < 7)
        .unwrap_or(0)
}

/// The DPI of the primary monitor: what a widget is sized by before it has
/// a window on a monitor of its own.
pub fn system_dpi() -> u32 {
    // SAFETY: no arguments; returns a number.
    unsafe { GetDpiForSystem() }.max(96)
}

/// Windows' "Animation effects" setting (Settings, Accessibility, Visual
/// effects). On if Windows doesn't answer.
pub fn animations_enabled() -> bool {
    let mut on = BOOL(1);
    // SAFETY: this query writes one BOOL through the pointer, which is to
    // a BOOL that outlives the call.
    let asked = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut on).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    asked.is_err() || on.as_bool()
}

/// One text of the user's default locale.
fn locale_info(kind: u32) -> Option<String> {
    let mut buf = [0u16; 80];
    // SAFETY: a null name means the user's default locale; a writable buffer; the call
    // returns how many UTF-16 units it wrote, counting the terminator.
    let n = unsafe { GetLocaleInfoEx(PCWSTR::null(), kind, Some(&mut buf)) };
    let n = usize::try_from(n).ok().filter(|&n| n > 0)?;
    Some(String::from_utf16_lossy(&buf[..n - 1]))
}

/// Declares per-monitor v2 DPI awareness (ADR-024), before any window or
/// tray icon is made: Windows takes the first declaration only.
pub fn set_per_monitor_dpi_aware() {
    // SAFETY: a process-wide setting with no pointers.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

/// How long Windows has been running.
pub fn uptime() -> Duration {
    // SAFETY: no arguments; returns milliseconds since the system started.
    Duration::from_millis(unsafe { GetTickCount64() })
}

/// How long this process has been running, measured from its creation
/// time, so it includes everything before `main`. `None` if Windows doesn't
/// answer.
pub fn process_uptime() -> Option<Duration> {
    let mut created = FILETIME::default();
    let (mut exited, mut kernel, mut user) = Default::default();
    // SAFETY: the pseudo-handle of our own process and four writable FILETIMEs.
    unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut created,
            &mut exited,
            &mut kernel,
            &mut user,
        )
    }
    .ok()?;
    // SAFETY: no arguments; returns the current system time.
    let now = unsafe { GetSystemTimeAsFileTime() };
    let ticks = |f: FILETIME| (u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime);
    let hundred_ns = ticks(now).checked_sub(ticks(created))?;
    Some(Duration::from_nanos(hundred_ns.saturating_mul(100)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_uptime_is_since_this_process_started() {
        let up = process_uptime().expect("Windows reports our own process times");
        assert!(up < Duration::from_secs(24 * 3600), "{up:?}");
    }

    #[test]
    fn the_version_names_a_build() {
        let v = windows_version();
        assert!(v.starts_with("Windows 10.0."), "{v}");
        let build: u32 = v.rsplit('.').next().unwrap().parse().unwrap();
        assert!(build >= 10240, "{v}");
    }

    #[test]
    fn the_offset_is_a_real_time_zone() {
        // UTC-12:00 to UTC+14:00 are the extremes in use.
        let offset = utc_offset_minutes();
        assert!((-12 * 60..=14 * 60).contains(&offset), "{offset}");
    }

    #[test]
    fn a_week_starts_on_a_day_of_the_week_and_the_dpi_is_at_least_100_percent() {
        assert!(first_day_of_week() < 7);
        assert!(system_dpi() >= 96);
    }

    #[test]
    fn the_time_format_is_a_pattern_with_hours() {
        let (pattern, _, _) = time_format().expect("Windows answers");
        assert!(pattern.contains('h') || pattern.contains('H'), "{pattern}");
    }
}
