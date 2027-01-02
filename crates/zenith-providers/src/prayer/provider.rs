//! The `prayer` provider (docs/specs/prayer-times.md §6): today's times
//! for a place, from the best source that has them, and which is next.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use zenith_core::provider::{Provider, ProviderError, ProviderKey, SampleCtx};
use zenith_core::value::{Key, Time, Value, civil_from_days};

use super::calc::{self, ASR, DHUHR, FAJR, ISHA, MAGHRIB, PRAYERS, SYURUK, Setup};
use super::{jakim, zones};
use crate::net::{Cancel, Net, Request};
use crate::unavailable;

pub const KIND: &str = "prayer";
/// What every key of a prayer provider begins with.
pub const PREFIX: &str = "prayer.";
const URL: &str = "https://www.e-solat.gov.my/index.php";
/// The widget counts down by the second.
const MIN_INTERVAL: Duration = Duration::from_secs(1);
/// A kept answer younger than this is used without a word.
const FRESH: Duration = Duration::from_secs(30 * 86_400);
/// After a request that brought nothing, none for this long.
const TRY_AGAIN: Duration = Duration::from_secs(15 * 60);
const MALAYSIA: i64 = 8 * 3600;

/// What is published besides the eight times, after the prefix.
pub const OTHERS: [&str; 22] = [
    "next",
    "next_at",
    "next_in",
    // The wait as a clock, "02:31:05", and how far it has come, 0 to 1.
    "countdown",
    "progress",
    // The places of the zone, on three lines.
    "areas.0",
    "areas.1",
    "areas.2",
    // 1 for the one of the five that is next, 0 for the others.
    "up.fajr",
    "up.dhuhr",
    "up.asr",
    "up.maghrib",
    "up.isha",
    "now",
    "source",
    "zone",
    "hijri",
    // 1 for the one of the five whose time has come, 0 for the others.
    "on.fajr",
    "on.dhuhr",
    "on.asr",
    "on.maghrib",
    "on.isha",
];
/// The five prayers among the eight times.
const FIVE: [usize; 5] = [FAJR, DHUHR, ASR, MAGHRIB, ISHA];
const TITLES: [&str; 8] = [
    "Imsak", "Fajr", "Syuruk", "Dhuha", "Dhuhr", "Asr", "Maghrib", "Isha",
];
/// Whose times an instance wants.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Mode {
    /// JAKIM's inside Malaysia, worked out elsewhere.
    #[default]
    Auto,
    Jakim,
    /// Never asks anybody.
    Calculated,
}

impl Mode {
    pub const NAMES: [(&'static str, Self); 3] = [
        ("auto", Self::Auto),
        ("jakim", Self::Jakim),
        ("calculated", Self::Calculated),
    ];

    pub fn named(name: &str) -> Option<Self> {
        let found = Self::NAMES.iter().find(|(known, _)| *known == name);
        found.map(|(_, mode)| *mode)
    }
}

/// What an instance asks for: providers are shared by this.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Wanted {
    /// A zone picked from the list, in capitals.
    pub zone: Option<String>,
    /// A place in hundredths of a degree, about a kilometre.
    pub place: Option<(i32, i32)>,
    pub setup: Setup,
    pub mode: Mode,
}

impl Wanted {
    pub fn new(zone: Option<&str>, place: Option<(f64, f64)>, setup: Setup, mode: Mode) -> Self {
        let round = |degrees: f64| (degrees * 100.0).round() as i32;
        Self {
            zone: zone.and_then(zones::zone).map(|zone| zone.code.clone()),
            place: place.map(|(lat, lon)| (round(lat), round(lon))),
            setup,
            mode,
        }
    }

    fn degrees(&self) -> Option<(f64, f64)> {
        let (lat, lon) = self.place?;
        Some((f64::from(lat) / 100.0, f64::from(lon) / 100.0))
    }

    /// The zone whose times JAKIM is asked for, if any.
    fn asked_zone(&self) -> Option<&'static zones::Zone> {
        if self.mode == Mode::Calculated {
            return None;
        }
        let picked = self.zone.as_deref().and_then(zones::zone);
        picked.or_else(|| {
            let (lat, lon) = self.degrees()?;
            zones::at(lat, lon)
        })
    }

    /// Where the times are worked out for.
    fn spot(&self) -> Option<(f64, f64)> {
        // A zone picked by hand is where the times are for, wherever the
        // place is.
        let picked = self.zone.as_deref().and_then(zones::reference);
        picked.or_else(|| self.degrees())
    }

    fn id(&self) -> String {
        let place = self
            .place
            .map_or(String::new(), |(lat, lon)| format!("{lat}_{lon}"));
        let zone = self.zone.as_deref().unwrap_or("").to_ascii_lowercase();
        format!(
            "{zone}_{place}_{:?}_{:?}_{:?}_{:?}",
            self.setup.method, self.setup.asr, self.setup.high, self.mode
        )
        .to_ascii_lowercase()
    }

    pub fn provider_key(&self) -> ProviderKey {
        let mut key = ProviderKey::plain(KIND);
        key.params.insert("for".into(), self.id().into());
        key
    }

    /// What this one's keys begin with.
    pub fn prefix(&self) -> String {
        format!("{PREFIX}{}.", self.id())
    }

    pub fn keys(&self) -> Vec<Key> {
        let prefix = self.prefix();
        let names = PRAYERS.iter().chain(&OTHERS);
        names
            .map(|name| Key::from(format!("{prefix}{name}")))
            .collect()
    }
}

/// Every key a definition may bind, as it names them.
pub fn names() -> Vec<String> {
    let names = PRAYERS.iter().chain(&OTHERS);
    names.map(|name| format!("{PREFIX}{name}")).collect()
}

/// Where a day's times came from, as the widget says it.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Source {
    Jakim,
    /// Kept from this day (year, month, day), too long ago to be sure of.
    JakimOld((i64, u32, u32)),
    Calculated,
    /// Worked out where JAKIM's should have been.
    Fallback,
    /// Nothing today: what was last known.
    LastKnown,
}

impl Source {
    fn said(&self) -> String {
        match self {
            Self::Jakim => "JAKIM e-Solat".to_owned(),
            Self::JakimOld((y, m, d)) => format!("JAKIM (fetched {y:04}-{m:02}-{d:02})"),
            Self::Calculated => "Calculated".to_owned(),
            Self::Fallback => "Calculated (fallback)".to_owned(),
            Self::LastKnown => "Last known times".to_owned(),
        }
    }
}

/// A day's times, and what else is known of it.
#[derive(Clone, Debug, PartialEq)]
struct Today {
    times: [Option<i64>; 8],
    /// Tomorrow's Fajr, if the source has it.
    then: Option<i64>,
    /// The day they are of, in days since 1970.
    day: i64,
    hijri: Option<(i64, u32, u32)>,
    source: Source,
}

/// The day of `unix` seconds on a clock `offset` seconds east.
fn date_at(unix: i64, offset: i64) -> (i64, u32, u32) {
    civil_from_days((unix + offset).div_euclid(86_400))
}

/// `areas`, a list with commas, on three lines of some forty letters; what
/// is over stays on the last.
fn lines_of(areas: &str) -> [String; 3] {
    const WIDE: usize = 40;
    let mut lines: [String; 3] = Default::default();
    let mut at = 0;
    for part in areas.split(", ").filter(|part| !part.is_empty()) {
        let full =
            !lines[at].is_empty() && lines[at].chars().count() + part.chars().count() + 2 > WIDE;
        if full && at < 2 {
            lines[at].push(',');
            at += 1;
        }
        if !lines[at].is_empty() {
            lines[at].push_str(", ");
        }
        lines[at].push_str(part);
    }
    lines
}

/// "In 2 h 5 min", "In 12 min" or "Now".
fn until(seconds: i64) -> String {
    let minutes = (seconds + 59) / 60;
    match (minutes / 60, minutes % 60) {
        (0, m) if m <= 0 => "Now".to_owned(),
        (0, m) => format!("In {m} min"),
        (h, 0) => format!("In {h} h"),
        (h, m) => format!("In {h} h {m} min"),
    }
}

/// JAKIM's Hijri date (year, month, day) for `day` (days since
/// 1970-01-01), from a month kept in `cache` for any zone: the date is the
/// same all over Malaysia.
pub fn kept_hijri(cache: &Path, day: i64) -> Option<(i64, u32, u32)> {
    let date = civil_from_days(day);
    let ending = format!("-{:04}-{:02}.json", date.0, date.1);
    let files = std::fs::read_dir(cache).ok()?;
    let of_month = files.flatten().filter(|file| {
        let small = file
            .metadata()
            .is_ok_and(|m| m.len() <= jakim::MAX_BODY as u64);
        small && file.file_name().to_string_lossy().ends_with(&ending)
    });
    of_month.into_iter().find_map(|file| {
        let body = std::fs::read(file.path()).ok()?;
        let jakim::Answer::Days { days, .. } = jakim::parse(&body).ok()? else {
            return None;
        };
        days.iter()
            .find(|kept| kept.date == date)
            .map(|kept| kept.hijri)
    })
}

pub struct PrayerProvider {
    net: Arc<Net>,
    wanted: Wanted,
    /// `cache/prayer/` in the data folder.
    cache: PathBuf,
    base: String,
    /// Minutes east of UTC on the PC's clock.
    offset: Box<dyn Fn() -> i32 + Send>,
    /// When JAKIM was last asked and brought nothing.
    missed: Option<i64>,
    last: Option<Today>,
    /// The day the last "nothing known" was logged.
    logged: Option<(i64, u32, u32)>,
}

impl PrayerProvider {
    /// `cache` is the folder JAKIM's months are kept in.
    pub fn new(
        net: Arc<Net>,
        wanted: Wanted,
        cache: &Path,
        offset: Box<dyn Fn() -> i32 + Send>,
    ) -> Self {
        Self {
            net,
            wanted,
            cache: cache.to_path_buf(),
            base: URL.to_owned(),
            offset,
            missed: None,
            last: None,
            logged: None,
        }
    }

    fn file(&self, zone: &str, (year, month, _): (i64, u32, u32)) -> PathBuf {
        self.cache.join(format!("{zone}-{year:04}-{month:02}.json"))
    }

    /// The day `date` in a list of JAKIM's days.
    fn of_jakim(days: &[jakim::Day], date: (i64, u32, u32), source: Source) -> Option<Today> {
        let at = days.iter().position(|day| day.date == date)?;
        let day = &days[at];
        let mut times = [None; 8];
        for (n, time) in times.iter_mut().enumerate() {
            *time = Some(day.at(n));
        }
        Some(Today {
            times,
            // On a month's last day tomorrow is in no answer yet: its Fajr
            // is within a minute of today's, a day on.
            then: Some(
                days.get(at + 1)
                    .map_or(day.at(FAJR) + 86_400, |next| next.at(FAJR)),
            ),
            day: zenith_core::value::days_from_civil(date.0, date.1, date.2),
            hijri: Some(day.hijri),
            source,
        })
    }

    /// The kept month of `zone` with `date` in it, and how old it is at
    /// `now`.
    fn kept(
        &self,
        zone: &str,
        date: (i64, u32, u32),
        now: SystemTime,
    ) -> Option<(Vec<jakim::Day>, Duration)> {
        let file = self.file(zone, date);
        let written = std::fs::metadata(&file).and_then(|m| m.modified()).ok()?;
        let body = std::fs::read(&file).ok()?;
        let jakim::Answer::Days { days, .. } = jakim::parse(&body).ok()? else {
            return None;
        };
        let age = now.duration_since(written).unwrap_or_default();
        days.iter()
            .any(|day| day.date == date)
            .then_some((days, age))
    }

    /// JAKIM's current month for `zone`, kept if it has `date`.
    fn ask(&self, zone: &str, date: (i64, u32, u32)) -> Option<Vec<jakim::Day>> {
        let url = format!(
            "{}?r=esolatApi/takwimsolat&period=month&zone={zone}",
            self.base
        );
        let answer = match self.net.get(&Request::new(KIND, &url), &Cancel::new()) {
            Ok(answer) if (200..300).contains(&answer.status) => answer,
            Ok(answer) => {
                tracing::warn!(target: "fetch", "prayer {zone}: e-Solat answered {}", answer.status);
                return None;
            }
            // The fetcher has logged why.
            Err(_) => return None,
        };
        let days = match jakim::parse(&answer.body) {
            Ok(jakim::Answer::Days { days, set_aside }) => {
                if set_aside > 0 {
                    tracing::warn!(target: "fetch", "prayer {zone}: {set_aside} days set aside");
                }
                days
            }
            Ok(jakim::Answer::NoRecord) => {
                tracing::warn!(target: "fetch", "prayer {zone}: e-Solat has no record");
                return None;
            }
            Err(e) => {
                tracing::warn!(target: "fetch", "prayer {zone}: {e}");
                return None;
            }
        };
        if !days.iter().any(|day| day.date == date) {
            tracing::warn!(target: "fetch", "prayer {zone}: the answer is without today");
            return None;
        }
        let kept = std::fs::create_dir_all(&self.cache)
            .and_then(|()| std::fs::write(self.file(zone, date), &answer.body));
        if let Err(e) = kept {
            tracing::warn!(target: "error", "prayer times could not be kept for later: {e}");
        }
        Some(days)
    }

    /// The times worked out for the day at `now` on the PC's clock.
    fn worked_out(&self, now: i64, source: Source) -> Option<Today> {
        let (lat, lon) = self.wanted.spot()?;
        let offset = i64::from((self.offset)()) * 60;
        let today = (now + offset).div_euclid(86_400);
        let of = |days: i64| calc::day(civil_from_days(days), lat, lon, self.wanted.setup);
        Some(Today {
            times: of(today),
            then: of(today + 1)[FAJR],
            day: today,
            hijri: None,
            source,
        })
    }

    /// Today's times from the best source that has them: the one place
    /// the order of DESIGN §7.4 lives.
    fn today(&mut self, at: SystemTime, now: i64) -> Option<Today> {
        let date = date_at(now, MALAYSIA);
        let waited = self
            .missed
            .is_none_or(|then| now - then >= TRY_AGAIN.as_secs() as i64);
        // A day's times are found once, not each second.
        if let Some(last) = &self.last {
            let malaysian = zenith_core::value::days_from_civil(date.0, date.1, date.2);
            let local = (now + i64::from((self.offset)()) * 60).div_euclid(86_400);
            let still = match last.source {
                Source::Jakim => last.day == malaysian,
                Source::Calculated => last.day == local,
                // Until JAKIM may be asked again.
                Source::JakimOld(_) => last.day == malaysian && !waited,
                Source::Fallback => last.day == local && !waited,
                Source::LastKnown => false,
            };
            if still {
                return Some(last.clone());
            }
        }
        let Some(zone) = self.wanted.asked_zone() else {
            return self.worked_out(now, Source::Calculated);
        };
        let zone = zone.code.as_str();
        let kept = self.kept(zone, date, at);
        // 1. Kept, and not long ago.
        if let Some((days, age)) = &kept
            && *age <= FRESH
        {
            return Self::of_jakim(days, date, Source::Jakim);
        }
        // 2. Asked now, unless that just failed.
        let may_ask = self
            .missed
            .is_none_or(|then| now - then >= TRY_AGAIN.as_secs() as i64);
        if may_ask {
            match self.ask(zone, date) {
                Some(days) => {
                    self.missed = None;
                    tracing::info!(target: "fetch", "prayer {zone}: from e-Solat");
                    return Self::of_jakim(&days, date, Source::Jakim);
                }
                None => self.missed = Some(now),
            }
        }
        // 3. Kept long ago: JAKIM's own still beat a calculation.
        if let Some((days, age)) = &kept {
            let fetched = date_at(now - age.as_secs() as i64, MALAYSIA);
            tracing::info!(target: "fetch", "prayer {zone}: from an old kept answer");
            return Self::of_jakim(days, date, Source::JakimOld(fetched));
        }
        // 4. Nothing of JAKIM's is bundled. 5. Worked out.
        if let Some(today) = self.worked_out(now, Source::Fallback) {
            if may_ask {
                tracing::info!(target: "fetch", "prayer {zone}: worked out instead");
            }
            return Some(today);
        }
        // 6. What was last known, said to be so.
        if self.logged != Some(date) {
            self.logged = Some(date);
            tracing::error!(target: "error", "prayer {zone}: no times for today from any source");
        }
        let mut last = self.last.clone()?;
        last.source = Source::LastKnown;
        Some(last)
    }
}

impl Provider for PrayerProvider {
    fn kind(&self) -> &'static str {
        KIND
    }

    fn min_interval(&self) -> Duration {
        MIN_INTERVAL
    }

    fn is_blocking(&self) -> bool {
        true
    }

    fn sample(&mut self, ctx: &mut SampleCtx) -> Result<Vec<(Key, Value)>, ProviderError> {
        let since = ctx.now.duration_since(UNIX_EPOCH);
        let now = since.map_err(|_| ProviderError("the clock is before 1970".into()))?;
        let now = now.as_secs() as i64;
        let today = self
            .today(ctx.now, now)
            .ok_or_else(|| ProviderError("no times for this place".into()))?;
        if today.source != Source::LastKnown {
            self.last = Some(today.clone());
        }
        let offset_minutes = (self.offset)();
        let time = |unix: i64| {
            Value::Time(Time {
                unix_ms: unix * 1000,
                offset_minutes,
            })
        };
        let text = |text: &str| Value::Text(text.into());
        let prefix = self.wanted.prefix();
        let key = |name: &str| Key::from(format!("{prefix}{name}"));
        let mut values: Vec<(Key, Value)> = Vec::with_capacity(PRAYERS.len() + OTHERS.len());
        for (name, at) in PRAYERS.iter().zip(today.times) {
            values.push((key(name), at.map_or_else(|| unavailable("not today"), time)));
        }
        // The next of the five, today's or tomorrow's first.
        let ahead = FIVE
            .iter()
            .find_map(|&n| Some((n, today.times[n].filter(|at| *at > now)?)));
        let next = ahead.or_else(|| Some((FAJR, today.then.filter(|at| *at > now)?)));
        // The one whose time has come: Fajr only until the sun is up.
        let come = FIVE
            .iter()
            .rev()
            .find(|&&n| today.times[n].is_some_and(|at| at <= now));
        let over = today.times[SYURUK].is_some_and(|rise| rise <= now);
        let come = come.filter(|&&n| n != FAJR || !over);
        let (lat_lon, zone) = (self.wanted.degrees(), self.wanted.asked_zone());
        let in_malaysia =
            zone.is_some() || lat_lon.is_some_and(|(lat, lon)| zones::at(lat, lon).is_some());
        // Worked out inside Malaysia, where only JAKIM's are the times.
        let worked_out = matches!(today.source, Source::Calculated | Source::Fallback);
        let zone = match (zone, in_malaysia && worked_out) {
            (Some(zone), true) => format!("{} · Approximate", zone.code),
            (Some(zone), false) => zone.code.clone(),
            (None, true) => "Approximate".to_owned(),
            (None, false) => String::new(),
        };
        let none = || unavailable("not today");
        // From the prayer before to the next one.
        let before = FIVE
            .iter()
            .rev()
            .find_map(|&n| today.times[n].filter(|at| *at <= now));
        let before = before.or_else(|| today.times[ISHA].map(|isha| isha - 86_400));
        let progress = next.zip(before).map(|((_, at), before)| {
            let whole = (at - before).max(1) as f64;
            Value::Number(((now - before) as f64 / whole).clamp(0.0, 1.0))
        });
        let countdown = next.map(|(_, at)| {
            let left = (at - now).max(0);
            text(&format!(
                "{:02}:{:02}:{:02}",
                left / 3600,
                left / 60 % 60,
                left % 60
            ))
        });
        let areas = lines_of(
            self.wanted
                .asked_zone()
                .map_or("", |zone| zone.areas.as_str()),
        );
        for (n, line) in areas.iter().enumerate() {
            values.push((key(&format!("areas.{n}")), text(line)));
        }
        for n in FIVE {
            let up = next.is_some_and(|(next, _)| next == n);
            let name = format!("up.{}", PRAYERS[n]);
            values.push((key(&name), Value::Number(if up { 1.0 } else { 0.0 })));
        }
        values.extend([
            (key("countdown"), countdown.unwrap_or_else(none)),
            (key("progress"), progress.unwrap_or_else(none)),
            (
                key("next"),
                next.map_or_else(none, |(n, _)| text(TITLES[n])),
            ),
            (key("next_at"), next.map_or_else(none, |(_, at)| time(at))),
            (
                key("next_in"),
                next.map_or_else(none, |(_, at)| text(&until(at - now))),
            ),
            (key("now"), text(come.map_or("", |&n| PRAYERS[n]))),
            (key("source"), text(&today.source.said())),
            (key("zone"), text(&zone)),
            // JAKIM's own where the times are JAKIM's.
            (
                key("hijri"),
                text(&today.hijri.map_or_else(
                    || crate::calendars::hijri_of(today.day),
                    |(y, m, d)| crate::calendars::hijri_words(y, m, d),
                )),
            ),
        ]);
        for n in FIVE {
            let on = come == Some(&n);
            let name = format!("on.{}", PRAYERS[n]);
            values.push((key(&name), Value::Number(if on { 1.0 } else { 0.0 })));
        }
        Ok(values)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::testing::{reply, server, test_net};
    use std::collections::BTreeMap;
    use zenith_core::value::days_from_civil;

    const SGR01: &str = include_str!("../prayer_fixtures/SGR01-month.json");
    const NO_RECORD: &str = include_str!("../prayer_fixtures/unknown-zone-no-record.json");

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("zenith-prayer-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    /// A clock time in Malaysia, as a moment.
    fn malaysian(date: (i64, u32, u32), hour: i64, minute: i64) -> SystemTime {
        let unix =
            days_from_civil(date.0, date.1, date.2) * 86_400 + hour * 3600 + minute * 60 - MALAYSIA;
        UNIX_EPOCH + Duration::from_secs(unix as u64)
    }

    fn provider(net: Arc<Net>, wanted: Wanted, cache: &Path, base: &str) -> PrayerProvider {
        let mut provider = PrayerProvider::new(net, wanted, cache, Box::new(|| 480));
        provider.base = base.to_owned();
        provider
    }

    fn sampled(provider: &mut PrayerProvider, now: SystemTime) -> BTreeMap<String, Value> {
        let prefix = provider.wanted.prefix();
        let got = provider.sample(&mut SampleCtx { now }).unwrap();
        got.into_iter()
            .map(|(key, value)| (key[prefix.len()..].to_owned(), value))
            .collect()
    }

    fn text(value: &Value) -> &str {
        match value {
            Value::Text(text) => text,
            other => panic!("{other:?} is no text"),
        }
    }

    fn clock(value: &Value) -> (u32, u32) {
        match value {
            Value::Time(time) => (time.local().hour, time.local().minute),
            other => panic!("{other:?} is no time"),
        }
    }

    fn selangor() -> Wanted {
        Wanted::new(Some("sgr01"), None, Setup::default(), Mode::Auto)
    }

    #[test]
    fn jakims_month_is_asked_once_kept_and_then_read_from_where_it_was_kept() {
        let (address, requests) = server(|s, _| reply(s, "200 OK", "", SGR01.as_bytes()));
        let net = Arc::new(test_net());
        let home = scratch("kept");
        let cache = home.join("cache").join("prayer");
        let base = format!("{address}/index.php");
        let mut provider = provider(Arc::clone(&net), selangor(), &cache, &base);
        // Noon on 20 November 2026: Fajr has been, Dhuhr is at 13:02.
        let noon = malaysian((2026, 11, 20), 12, 0);
        let got = sampled(&mut provider, noon);
        assert_eq!(
            requests.recv().unwrap().split(' ').nth(1),
            Some("/index.php?r=esolatApi/takwimsolat&period=month&zone=SGR01")
        );
        assert_eq!(net.asked()[0].who, "prayer");
        assert_eq!(got.len(), names().len());
        assert_eq!(clock(&got["imsak"]), (5, 39));
        assert_eq!(clock(&got["fajr"]), (5, 49));
        assert_eq!(clock(&got["dhuha"]), (7, 23));
        assert_eq!(clock(&got["isha"]), (20, 12));
        assert_eq!(text(&got["next"]), "Dhuhr");
        assert_eq!(clock(&got["next_at"]), (13, 2));
        assert_eq!(text(&got["next_in"]), "In 1 h 2 min");
        assert_eq!(text(&got["countdown"]), "01:02:00");
        // Fajr was at 5:49 and Dhuhr is at 13:02: most of the way.
        let Value::Number(progress) = got["progress"] else {
            panic!("no progress");
        };
        assert!((progress - 371.0 / 433.0).abs() < 1e-9, "{progress}");
        assert_eq!(got["up.dhuhr"], Value::Number(1.0));
        assert_eq!(got["up.asr"], Value::Number(0.0));
        assert_eq!(
            text(&got["areas.0"]),
            "Gombak, Petaling, Sepang, Hulu Langat,"
        );
        assert_eq!(text(&got["areas.1"]), "Hulu Selangor, Shah Alam");
        assert_eq!(text(&got["areas.2"]), "");
        // The sun is up: Fajr's time is over, and Dhuhr's has not come.
        assert_eq!(text(&got["now"]), "");
        assert_eq!(text(&got["source"]), "JAKIM e-Solat");
        assert_eq!(text(&got["zone"]), "SGR01");
        assert_eq!(text(&got["hijri"]), "10 Jamadilakhir 1448 AH");
        assert_eq!(got["on.fajr"], Value::Number(0.0));
        // Where it landed, and nowhere else.
        let kept = cache.join("SGR01-2026-11.json");
        assert_eq!(std::fs::read_to_string(&kept).unwrap(), SGR01);
        assert_eq!(std::fs::read_dir(&cache).unwrap().count(), 1);
        // The Calendar reads JAKIM's date from there, for that month alone.
        let day = |m, d| days_from_civil(2026, m, d);
        assert_eq!(kept_hijri(&cache, day(11, 20)), Some((1448, 6, 10)));
        assert_eq!(kept_hijri(&cache, day(12, 20)), None);
        assert_eq!(kept_hijri(&home, day(11, 20)), None);

        // A minute on, and with the network gone: nobody is asked.
        net.set_allowed(false);
        let got = sampled(&mut provider, malaysian((2026, 11, 20), 13, 2));
        assert!(requests.try_recv().is_err());
        assert_eq!(text(&got["now"]), "dhuhr");
        assert_eq!(
            (text(&got["next"]), text(&got["next_in"])),
            ("Asr", "In 3 h 22 min")
        );
        assert_eq!(got["on.dhuhr"], Value::Number(1.0));
        assert_eq!(got["on.asr"], Value::Number(0.0));
        // After Isha the next is tomorrow's Fajr, from the same month.
        let got = sampled(&mut provider, malaysian((2026, 11, 20), 23, 0));
        assert_eq!(text(&got["now"]), "isha");
        assert_eq!(text(&got["next"]), "Fajr");
        assert_eq!(clock(&got["next_at"]), (5, 50));
        assert_eq!(text(&got["next_in"]), "In 6 h 50 min");
        // On the month's last night the next is still Fajr, a day after
        // that day's: January is asked for when it comes.
        let got = sampled(&mut provider, malaysian((2026, 11, 30), 23, 0));
        assert_eq!(text(&got["next"]), "Fajr");
        assert_eq!(text(&got["source"]), "JAKIM e-Solat");
        let (fajr, next) = (clock(&got["fajr"]), clock(&got["next_at"]));
        assert_eq!(fajr, next);
        assert_ne!(text(&got["countdown"]), "00:00:00");
        // Kept forty days ago: still JAKIM's, and said to be old.
        let then = malaysian((2026, 11, 20), 12, 0) - Duration::from_secs(40 * 86_400);
        let file = std::fs::File::options().write(true).open(&kept).unwrap();
        file.set_modified(then).unwrap();
        drop(file);
        // The same day's times are not looked for twice: after a restart.
        let mut provider = self::provider(Arc::clone(&net), selangor(), &cache, &base);
        let got = sampled(&mut provider, noon);
        assert_eq!(text(&got["source"]), "JAKIM (fetched 2026-10-11)");
        assert_eq!(clock(&got["fajr"]), (5, 49));
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn without_jakim_the_times_are_worked_out_and_said_to_be() {
        let (address, requests) = server(|s, request| {
            if request.contains("SGR01") {
                reply(s, "500 Error", "", b"<pre><h2>Error 500</h2>");
            } else {
                reply(s, "200 OK", "", NO_RECORD.as_bytes());
            }
        });
        let net = Arc::new(test_net());
        let cache = scratch("fallback");
        let base = format!("{address}/index.php");
        let noon = malaysian((2026, 11, 20), 12, 0);
        // The service is broken: worked out for the zone's first town.
        let mut broken = provider(Arc::clone(&net), selangor(), &cache, &base);
        let got = sampled(&mut broken, noon);
        assert!(requests.recv().unwrap().contains("zone=SGR01"));
        assert_eq!(text(&got["source"]), "Calculated (fallback)");
        let (h, m) = clock(&got["fajr"]);
        assert!(
            (5 * 60 + 46..=5 * 60 + 52).contains(&(h * 60 + m)),
            "{h}:{m}"
        );
        // Not JAKIM's: the calendar's own.
        assert!(
            text(&got["hijri"]).ends_with(" 1448 AH"),
            "{:?}",
            got["hijri"]
        );
        assert_eq!(text(&got["zone"]), "SGR01 · Approximate");
        // Not asked again a minute later, and asked again after a quarter.
        sampled(&mut broken, noon + Duration::from_secs(60));
        assert!(requests.try_recv().is_err());
        sampled(&mut broken, noon + Duration::from_secs(16 * 60));
        assert!(requests.recv().unwrap().contains("zone=SGR01"));
        assert!(!cache.exists());

        // A place in Kuala Lumpur is its zone's; one told to calculate asks nobody.
        let here = Some((3.139, 101.687));
        let auto = Wanted::new(None, here, Setup::default(), Mode::Auto);
        assert_eq!(auto.asked_zone().map(|z| z.code.as_str()), Some("WLY01"));
        let own = Wanted::new(None, here, Setup::default(), Mode::Calculated);
        let mut own = provider(Arc::clone(&net), own, &cache, &base);
        let got = sampled(&mut own, noon);
        assert_eq!(text(&got["source"]), "Calculated");
        assert_eq!(text(&got["zone"]), "Approximate");
        // London: no zone, nobody asked, nothing approximate about it.
        let london = Wanted::new(None, Some((51.5, -0.13)), Setup::default(), Mode::Auto);
        let mut london = provider(Arc::clone(&net), london, &cache, &base);
        let got = sampled(&mut london, noon);
        assert_eq!(text(&got["source"]), "Calculated");
        assert_eq!(text(&got["zone"]), "");
        assert_eq!(
            got.values().filter(|v| matches!(v, Value::Time(_))).count(),
            9
        );
        assert!(requests.try_recv().is_err());

        // The one zone with no town: nothing to show until something was.
        let far = Wanted::new(Some("SWK09"), None, Setup::default(), Mode::Auto);
        let mut far = provider(net, far, &cache, &base);
        let failed = far.sample(&mut SampleCtx { now: noon }).unwrap_err();
        assert_eq!(failed.0, "no times for this place");
        assert!(requests.recv().unwrap().contains("zone=SWK09"));
    }

    #[test]
    fn providers_are_shared_by_what_is_asked_and_a_wait_is_said_in_hours_and_minutes() {
        let a = Wanted::new(Some("sgr01"), None, Setup::default(), Mode::Auto);
        let b = Wanted::new(Some("SGR01"), None, Setup::default(), Mode::Auto);
        assert_eq!(a.provider_key(), b.provider_key());
        let near = |lat| Wanted::new(None, Some((lat, 101.687)), Setup::default(), Mode::Auto);
        assert_eq!(near(3.139).provider_key(), near(3.143).provider_key());
        assert_ne!(near(3.139).provider_key(), near(3.2).provider_key());
        let hanafi = Setup {
            asr: calc::Asr::Hanafi,
            ..Setup::default()
        };
        let other = Wanted::new(Some("SGR01"), None, hanafi, Mode::Auto);
        assert_ne!(a.provider_key(), other.provider_key());
        assert_eq!(
            Wanted::new(Some("nowhere"), None, Setup::default(), Mode::Auto).zone,
            None
        );
        assert_eq!(a.keys().len(), 30);
        let long = "Kampung Gajah, Teluk Intan, Bagan Datuk, Seri Iskandar, Beruas, Parit, Lumut, Sitiawan, Pulau Pangkor";
        assert_eq!(
            lines_of(long),
            [
                "Kampung Gajah, Teluk Intan, Bagan Datuk,",
                "Seri Iskandar, Beruas, Parit, Lumut,",
                "Sitiawan, Pulau Pangkor"
            ]
        );
        assert_eq!(lines_of(""), ["", "", ""]);
        assert!(a.keys().iter().all(|key| key.starts_with(&a.prefix())));
        assert_eq!(until(0), "Now");
        assert_eq!(until(59), "In 1 min");
        assert_eq!(until(3600), "In 1 h");
        assert_eq!(until(3661), "In 1 h 2 min");
        assert_eq!(Mode::named("jakim"), Some(Mode::Jakim));
    }
}
