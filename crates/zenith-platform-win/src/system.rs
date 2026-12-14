//! Facts about the running Windows that other crates need but must not ask
//! Windows for themselves.

use windows::Wdk::System::SystemServices::RtlGetVersion;
use windows::Win32::System::SystemInformation::OSVERSIONINFOW;
use windows::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};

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
}
