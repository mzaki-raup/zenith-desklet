//! Facts about the running Windows that other crates need but must not ask
//! Windows for themselves.

use windows::Wdk::System::SystemServices::RtlGetVersion;
use windows::Win32::Globalization::{
    GetLocaleInfoEx, LOCALE_S1159, LOCALE_S2359, LOCALE_STIMEFORMAT,
};
use windows::Win32::System::SystemInformation::OSVERSIONINFOW;
use windows::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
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
    let mut info = OSVERSIONINFOW {
        dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    // SAFETY: `info` is a valid, writable OSVERSIONINFOW whose size field is
    // set, which is all RtlGetVersion requires; it writes only inside it.
    let status = unsafe { RtlGetVersion(&mut info) };
    if status.is_err() {
        return "Windows (version unknown)".to_string();
    }
    format!(
        "Windows {}.{}.{}",
        info.dwMajorVersion, info.dwMinorVersion, info.dwBuildNumber
    )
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
    let read = |kind: u32| -> Option<String> {
        let mut buf = [0u16; 80];
        // SAFETY: a null name means the user's default locale; a writable buffer; the call
        // returns how many UTF-16 units it wrote, counting the terminator.
        let n = unsafe { GetLocaleInfoEx(PCWSTR::null(), kind, Some(&mut buf)) };
        let n = usize::try_from(n).ok().filter(|&n| n > 0)?;
        Some(String::from_utf16_lossy(&buf[..n - 1]))
    };
    Some((
        read(LOCALE_STIMEFORMAT)?,
        read(LOCALE_S1159).unwrap_or_default(),
        read(LOCALE_S2359).unwrap_or_default(),
    ))
}

/// Declares per-monitor v2 DPI awareness (ADR-024), before any window or
/// tray icon is made: Windows takes the first declaration only.
pub fn set_per_monitor_dpi_aware() {
    // SAFETY: a process-wide setting with no pointers.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn the_time_format_is_a_pattern_with_hours() {
        let (pattern, _, _) = time_format().expect("Windows answers");
        assert!(pattern.contains('h') || pattern.contains('H'), "{pattern}");
    }
}
