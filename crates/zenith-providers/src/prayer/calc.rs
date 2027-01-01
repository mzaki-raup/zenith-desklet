//! Prayer times from where the sun is (docs/specs/prayer-times.md §5): the
//! standard algorithm, with no table and nothing asked of anybody.

use zenith_core::value::days_from_civil;

/// The times of a day, in its order. JAKIM's names: Syuruk is sunrise.
pub const PRAYERS: [&str; 8] = [
    "imsak", "fajr", "syuruk", "dhuha", "dhuhr", "asr", "maghrib", "isha",
];
/// Where each is in a day's list.
pub const IMSAK: usize = 0;
pub const FAJR: usize = 1;
pub const SYURUK: usize = 2;
pub const DHUHA: usize = 3;
pub const DHUHR: usize = 4;
pub const ASR: usize = 5;
pub const MAGHRIB: usize = 6;
pub const ISHA: usize = 7;

/// Imsak is this long before Fajr and Dhuha this long after sunrise:
/// JAKIM's own offsets.
const IMSAK_BEFORE: i64 = 10 * 60;
const DHUHA_AFTER: i64 = 25 * 60;
/// How far under the horizon the sun's middle is when its rim touches it.
const RIM: f64 = 0.833;

/// Whose angles for dawn and night.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Method {
    /// Fajr 18.0° and Isha 18.0°, which keep within three minutes of
    /// JAKIM's tables (DESIGN §7.4).
    #[default]
    Jakim,
    Mwl,
    Isna,
    Egypt,
    UmmAlQura,
    Karachi,
    Kemenag,
    Singapore,
}

/// When the night prayer is.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Night {
    /// The sun this far under the horizon.
    Angle(f64),
    /// This many minutes after sunset.
    After(f64),
}

impl Method {
    pub const NAMES: [(&'static str, Self); 8] = [
        ("jakim", Self::Jakim),
        ("mwl", Self::Mwl),
        ("isna", Self::Isna),
        ("egypt", Self::Egypt),
        ("umm-al-qura", Self::UmmAlQura),
        ("karachi", Self::Karachi),
        ("kemenag", Self::Kemenag),
        ("singapore", Self::Singapore),
    ];

    pub fn named(name: &str) -> Option<Self> {
        let found = Self::NAMES.iter().find(|(known, _)| *known == name);
        found.map(|(_, method)| *method)
    }

    /// The sun's angle under the horizon at Fajr, and the night prayer.
    fn angles(self) -> (f64, Night) {
        match self {
            Self::Jakim | Self::Karachi => (18.0, Night::Angle(18.0)),
            Self::Mwl => (18.0, Night::Angle(17.0)),
            Self::Isna => (15.0, Night::Angle(15.0)),
            Self::Egypt => (19.5, Night::Angle(17.5)),
            Self::UmmAlQura => (18.5, Night::After(90.0)),
            Self::Kemenag | Self::Singapore => (20.0, Night::Angle(18.0)),
        }
    }
}

/// How long a shadow is at Asr: once its thing's height over its length
/// at noon, or twice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Asr {
    #[default]
    Shafii,
    Hanafi,
}

/// What stands in for dawn and night where the sun does not go far
/// enough under the horizon.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum HighLatitude {
    /// Nothing: a time that does not happen is missing.
    #[default]
    None,
    MiddleOfNight,
    OneSeventh,
    AngleBased,
}

impl HighLatitude {
    pub const NAMES: [(&'static str, Self); 4] = [
        ("none", Self::None),
        ("middle", Self::MiddleOfNight),
        ("seventh", Self::OneSeventh),
        ("angle", Self::AngleBased),
    ];

    pub fn named(name: &str) -> Option<Self> {
        let found = Self::NAMES.iter().find(|(known, _)| *known == name);
        found.map(|(_, rule)| *rule)
    }

    /// The part of the night between its edge and a prayer at `angle`.
    fn part(self, angle: f64) -> Option<f64> {
        match self {
            Self::None => None,
            Self::MiddleOfNight => Some(0.5),
            Self::OneSeventh => Some(1.0 / 7.0),
            Self::AngleBased => Some(angle / 60.0),
        }
    }
}

/// How the times are worked out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Setup {
    pub method: Method,
    pub asr: Asr,
    pub high: HighLatitude,
}

/// A number of degrees within one turn.
fn turn(degrees: f64) -> f64 {
    degrees.rem_euclid(360.0)
}

/// The sun's declination in radians, and the equation of time in hours,
/// at the Julian day `jd`.
fn sun(jd: f64) -> (f64, f64) {
    let d = jd - 2_451_545.0;
    let g = turn(357.529 + 0.985_600_28 * d).to_radians();
    let q = turn(280.459 + 0.985_647_36 * d);
    let l = turn(q + 1.915 * g.sin() + 0.020 * (2.0 * g).sin()).to_radians();
    let e = (23.439 - 0.000_000_36 * d).to_radians();
    let ascension = turn((e.cos() * l.sin()).atan2(l.cos()).to_degrees()) / 15.0;
    let declination = (e.sin() * l.sin()).asin();
    (declination, q / 15.0 - ascension)
}

/// The times of the day `date` (year, month, day) at a place, each in
/// seconds since 1970 to the nearest minute, in [`PRAYERS`]' order.
/// `None` for one the sun does not make there on that day.
pub fn day(date: (i64, u32, u32), latitude: f64, longitude: f64, setup: Setup) -> [Option<i64>; 8] {
    let days = days_from_civil(date.0, date.1, date.2);
    // Midnight of that day where the place is, by the sun.
    let base = days as f64 + 2_440_587.5 - longitude / 360.0;
    let lat = latitude.to_radians();
    // Hours on the place's own sundial; `t` is about when, for the sun's place.
    let noon = |t: f64| (12.0 - sun(base + t / 24.0).1).rem_euclid(24.0);
    // When the sun is `angle` degrees under the horizon.
    let at = |angle: f64, t: f64, before: bool| {
        let (decl, _) = sun(base + t / 24.0);
        let cos = (-angle.to_radians().sin() - decl.sin() * lat.sin()) / (decl.cos() * lat.cos());
        let hours = (-1.0..=1.0)
            .contains(&cos)
            .then(|| cos.acos().to_degrees() / 15.0)?;
        Some(noon(t) + if before { -hours } else { hours })
    };
    let shadow = match setup.asr {
        Asr::Shafii => 1.0,
        Asr::Hanafi => 2.0,
    };
    let asr = |t: f64| {
        let (decl, _) = sun(base + t / 24.0);
        let angle = -(1.0 / (shadow + (lat - decl).abs().tan()))
            .atan()
            .to_degrees();
        at(angle, t, false)
    };
    let (dawn, night) = setup.method.angles();
    // Twice: the second time with the sun where it is at the first's times.
    let mut found = [
        Some(5.0),
        Some(6.0),
        Some(12.0),
        Some(13.0),
        Some(18.0),
        Some(18.0),
    ];
    for _ in 0..2 {
        let about = |n: usize, or: f64| found[n].unwrap_or(or);
        found = [
            at(dawn, about(0, 5.0), true),
            at(RIM, about(1, 6.0), true),
            Some(noon(about(2, 12.0))),
            asr(about(3, 13.0)),
            at(RIM, about(4, 18.0), false),
            match night {
                Night::Angle(angle) => at(angle, about(5, 18.0), false),
                Night::After(_) => None,
            },
        ];
    }
    let [mut fajr, sunrise, dhuhr, asr, sunset, mut isha] = found;
    if let Night::After(minutes) = night {
        isha = sunset.map(|sunset| sunset + minutes / 60.0);
    }
    if let (Some(rise), Some(set)) = (sunrise, sunset) {
        let dark = 24.0 - (set - rise);
        if let Some(part) = setup.high.part(dawn) {
            let earliest = rise - part * dark;
            fajr = Some(fajr.map_or(earliest, |fajr| fajr.max(earliest)));
        }
        let part = match night {
            Night::Angle(angle) => setup.high.part(angle),
            Night::After(_) => None,
        };
        if let Some(part) = part {
            let latest = set + part * dark;
            isha = Some(isha.map_or(latest, |isha| isha.min(latest)));
        }
    }
    // From the sundial's hours to the clock's seconds.
    let clock = |hours: Option<f64>| {
        let seconds = (hours? - longitude / 15.0) * 3600.0;
        Some(days * 86_400 + (seconds / 60.0).round() as i64 * 60)
    };
    let (fajr, sunrise) = (clock(fajr), clock(sunrise));
    [
        fajr.map(|fajr| fajr - IMSAK_BEFORE),
        fajr,
        sunrise,
        sunrise.map(|sunrise| sunrise + DHUHA_AFTER),
        clock(dhuhr),
        clock(asr),
        clock(sunset),
        clock(isha),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prayer::zones;

    const PUBLISHED: &str = include_str!("../prayer_fixtures/jakim_reference.csv");

    /// A clock time in Malaysia on a date, in seconds since 1970.
    fn malaysian(date: (i64, u32, u32), clock: &str) -> i64 {
        let mut parts = clock.split(':').map(|part| part.parse::<i64>().unwrap());
        let (h, m) = (parts.next().unwrap(), parts.next().unwrap());
        days_from_civil(date.0, date.1, date.2) * 86_400 + h * 3600 + m * 60 - 8 * 3600
    }

    #[test]
    fn jakims_angles_keep_within_three_minutes_of_jakims_published_tables() {
        let mut rows = 0;
        for line in PUBLISHED.lines().filter(|l| !l.starts_with('#')).skip(1) {
            let fields: Vec<&str> = line.split(',').collect();
            let mut date = fields[1].split('-');
            let mut next = || date.next().unwrap().parse::<i64>().unwrap();
            let date = (next(), next() as u32, next() as u32);
            let (lat, lon) = zones::reference(fields[0]).unwrap();
            let got = day(date, lat, lon, Setup::default());
            // imsak, fajr, syuruk, dhuhr, asr, maghrib, isha: no Dhuha there.
            let which = [IMSAK, FAJR, SYURUK, DHUHR, ASR, MAGHRIB, ISHA];
            for (n, clock) in which.into_iter().zip(&fields[2..]) {
                let off = got[n].unwrap() - malaysian(date, clock);
                assert!(off.abs() <= 180, "{line}: {} is {off} s off", PRAYERS[n]);
            }
            rows += 1;
        }
        assert_eq!(rows, 15);
    }

    #[test]
    fn the_times_of_a_day_are_in_order_and_hanafi_asr_is_later() {
        // Kuala Lumpur, Mecca, London in winter and Sydney.
        for (lat, lon) in [
            (3.139, 101.687),
            (21.42, 39.83),
            (51.5, -0.13),
            (-33.87, 151.21),
        ] {
            for (name, method) in Method::NAMES {
                let setup = Setup {
                    method,
                    ..Setup::default()
                };
                let got = day((2026, 12, 19), lat, lon, setup);
                let times: Vec<i64> = got.iter().map(|t| t.expect(name)).collect();
                assert!(
                    times.windows(2).all(|pair| pair[0] < pair[1]),
                    "{name} {lat}"
                );
                assert_eq!(times[FAJR] - times[IMSAK], 600);
                assert_eq!(times[DHUHA] - times[SYURUK], 1500);
                // On that day, whatever the place's clock says.
                let noon = days_from_civil(2026, 12, 19) * 86_400 + 43_200;
                let by_sun = noon - (lon / 15.0 * 3600.0) as i64;
                assert!((times[DHUHR] - by_sun).abs() < 1200, "{name} {lat}");
                let hanafi = Setup {
                    asr: Asr::Hanafi,
                    ..setup
                };
                let later = day((2026, 12, 19), lat, lon, hanafi)[ASR].unwrap() - times[ASR];
                assert!((20 * 60..120 * 60).contains(&later), "{name} {lat} {later}");
            }
        }
        // Ninety minutes after sunset, whatever the sun does.
        let umm = Setup {
            method: Method::UmmAlQura,
            ..Setup::default()
        };
        let got = day((2026, 6, 1), 21.42, 39.83, umm);
        assert_eq!(got[ISHA].unwrap() - got[MAGHRIB].unwrap(), 90 * 60);
        assert_eq!(Method::named("mwl"), Some(Method::Mwl));
        assert_eq!(Method::named("moon"), None);
    }

    #[test]
    fn where_the_night_never_gets_dark_a_rule_gives_the_times_or_they_are_missing() {
        // Stockholm at midsummer: the sun sets, but never gets 18° under.
        let at = |high| {
            let setup = Setup {
                method: Method::Mwl,
                high,
                ..Setup::default()
            };
            day((2026, 6, 21), 59.33, 18.07, setup)
        };
        let none = at(HighLatitude::None);
        assert!(none[FAJR].is_none() && none[IMSAK].is_none() && none[ISHA].is_none());
        assert!(none[SYURUK].is_some() && none[DHUHR].is_some() && none[MAGHRIB].is_some());
        let dark = 86_400 - (none[MAGHRIB].unwrap() - none[SYURUK].unwrap());
        let near = |got: Option<i64>, want: i64| (got.unwrap() - want).abs() <= 60;
        let middle = at(HighLatitude::MiddleOfNight);
        assert!(near(middle[FAJR], none[SYURUK].unwrap() - dark / 2));
        assert!(near(middle[ISHA], none[MAGHRIB].unwrap() + dark / 2));
        let seventh = at(HighLatitude::OneSeventh);
        assert!(near(seventh[FAJR], none[SYURUK].unwrap() - dark / 7));
        let angle = at(HighLatitude::AngleBased);
        assert!(near(angle[FAJR], none[SYURUK].unwrap() - dark * 18 / 60));
        assert!(near(angle[ISHA], none[MAGHRIB].unwrap() + dark * 17 / 60));
        // Where the sun does all it should, a rule changes nothing.
        let setup = |high| Setup {
            high,
            ..Setup::default()
        };
        assert_eq!(
            day(
                (2026, 6, 21),
                3.139,
                101.687,
                setup(HighLatitude::OneSeventh)
            ),
            day((2026, 6, 21), 3.139, 101.687, setup(HighLatitude::None))
        );
        // Midsummer far in the north: no sunrise, no sunset, noon alone.
        let polar = day(
            (2026, 6, 21),
            78.2,
            15.6,
            setup(HighLatitude::MiddleOfNight),
        );
        assert!(polar[DHUHR].is_some());
        for gone in [IMSAK, FAJR, SYURUK, DHUHA, MAGHRIB, ISHA] {
            assert!(polar[gone].is_none(), "{}", PRAYERS[gone]);
        }
        assert_eq!(
            HighLatitude::named("seventh"),
            Some(HighLatitude::OneSeventh)
        );
    }
}
