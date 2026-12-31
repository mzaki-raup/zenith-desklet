//! Where Windows says the PC is (docs/specs/location.md §4.2): Windows'
//! Location API, asked once, on the caller's thread, which is never the UI
//! thread. Windows' own consent is the user's to give in Windows'
//! Settings; nothing here opens or changes it.

use std::time::Duration;

use windows::Devices::Geolocation::{GeolocationAccessStatus, Geolocator};
use windows::Foundation::TimeSpan;

/// How long Windows has to find the PC.
pub const TIMEOUT: Duration = Duration::from_secs(10);
/// A place Windows found this long ago still counts.
const FRESH: Duration = Duration::from_secs(60 * 60);

/// The latitude and longitude Windows gives, in degrees, or why it gave
/// none, as a sentence for the Data & Privacy page. Blocks for up to
/// [`TIMEOUT`].
pub fn ask() -> Result<(f64, f64), String> {
    let access = Geolocator::RequestAccessAsync()
        .and_then(|asked| asked.join())
        .map_err(|e| {
            tracing::warn!(target: "error", "Windows Location did not answer: {e}");
            "Windows Location is not available on this PC".to_owned()
        })?;
    if access != GeolocationAccessStatus::Allowed {
        return Err(
            "Windows has location switched off, or off for desktop apps. Turn it on in Windows Settings, Privacy & security, Location"
                .to_owned(),
        );
    }
    let found = Geolocator::new()
        .and_then(|locator| {
            locator.GetGeopositionAsyncWithAgeAndTimeout(span(FRESH), span(TIMEOUT))
        })
        .and_then(|asked| asked.join())
        .and_then(|position| position.Coordinate())
        .and_then(|coordinate| coordinate.Point())
        .and_then(|point| point.Position());
    match found {
        Ok(position) => Ok((position.Latitude, position.Longitude)),
        Err(e) => {
            // The code alone: Windows' words may name the place.
            tracing::warn!(target: "error", "Windows Location gave no place: {:#010x}", e.code().0);
            Err("Windows could not find where this PC is".to_owned())
        }
    }
}

/// A WinRT time span: 100-nanosecond steps.
fn span(d: Duration) -> TimeSpan {
    TimeSpan {
        duration: i64::try_from(d.as_nanos() / 100).unwrap_or(i64::MAX),
    }
}
