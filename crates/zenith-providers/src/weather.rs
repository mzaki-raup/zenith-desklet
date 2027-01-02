//! `weather`: now and the next five days at one place, from Open-Meteo
//! (docs/specs/weather.md). A blocking provider: one request a sample, the
//! last good answer kept in `cache/weather/` and shown, with its age, when
//! a sample fails.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::Value as Json;
use zenith_core::config::Units;
use zenith_core::format::WEEKDAYS;
use zenith_core::provider::{Provider, ProviderError, ProviderKey, SampleCtx};
use zenith_core::value::{Key, Time, Value, days_from_civil, weekday};

use crate::net::{Cancel, Net, NetError, Request};
use crate::{percent, unavailable};

pub const KIND: &str = "weather";
/// What every key starts with in a definition; an instance's own keys
/// start with [`prefix`].
pub const PREFIX: &str = "weather.";
/// The days after today that are shown.
pub const DAYS: usize = 5;

const URL: &str = "https://api.open-meteo.com/v1/forecast";
/// Who asks for the air's quality, in `fetch.log` and for the user's switch
/// (ADR-059).
pub const AIR: &str = "air";
const AIR_URL: &str = "https://air-quality-api.open-meteo.com/v1/air-quality";
/// Fine dust (PM2.5, µg/m³) from which a sky without rain or fog is hazy:
/// where the US index passes 100.
const HAZE_FROM: f64 = 35.5;
/// The air of this long ago is not now's.
const AIR_KEEP: Duration = Duration::from_secs(3 * 3600);
/// Never asked more often, whatever a widget wants (DESIGN §7).
const MIN_INTERVAL: Duration = Duration::from_secs(15 * 60);
/// A kept answer older than this is not shown.
const KEEP: Duration = Duration::from_secs(7 * 24 * 3600);

/// What every instance publishes, after its prefix.
pub const NOW: [&str; 14] = [
    "temp",
    "feels",
    "temp_unit",
    "wind_unit",
    "icon",
    "sky",
    "humidity",
    "rain",
    "wind",
    "wind_from",
    "sunrise",
    "sunset",
    "aqi",
    "age",
];
/// What each day publishes, after `day.<n>.`: 0 is tomorrow.
pub const DAY: [&str; 5] = ["name", "icon", "max", "min", "rain"];

/// The sign after a temperature.
fn temp_unit(units: Units) -> &'static str {
    match units {
        Units::Metric => "°C",
        Units::Imperial => "°F",
    }
}

fn wind_unit(units: Units) -> &'static str {
    match units {
        Units::Metric => "km/h",
        Units::Imperial => "mph",
    }
}

/// The coldest and hottest a temperature can be: ±100 °C.
fn temp_range(units: Units) -> (f64, f64) {
    match units {
        Units::Metric => (-100.0, 100.0),
        Units::Imperial => (-148.0, 212.0),
    }
}

/// A place as it is sent and shared: hundredths of a degree, about a
/// kilometre, so the service is not told the house.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spot {
    lat: i32,
    lon: i32,
    units: Units,
}

impl Spot {
    pub fn new(lat: f64, lon: f64, units: Units) -> Self {
        Self {
            lat: (lat.clamp(-90.0, 90.0) * 100.0).round() as i32,
            lon: (lon.clamp(-180.0, 180.0) * 100.0).round() as i32,
            units,
        }
    }

    /// `314_10169_metric`: in a key and in the cache file's name.
    fn id(self) -> String {
        format!("{}_{}_{}", self.lat, self.lon, self.units.as_str())
    }

    /// The provider instance for this spot: two widgets with one share it.
    pub fn provider_key(self) -> ProviderKey {
        let mut key = ProviderKey::plain(KIND);
        key.params.insert("at".into(), self.id().into());
        key
    }

    /// What this spot's keys start with, in place of [`PREFIX`].
    pub fn prefix(self) -> String {
        format!("{PREFIX}{}.", self.id())
    }

    /// Every key its provider publishes.
    pub fn keys(self) -> Vec<Key> {
        let prefix = self.prefix();
        let own = |name: String| Key::from(format!("{prefix}{}", &name[PREFIX.len()..]));
        names().into_iter().map(own).collect()
    }

    fn url(self) -> String {
        let degrees = |hundredths: i32| f64::from(hundredths) / 100.0;
        let mut url = format!(
            "{URL}?latitude={:.2}&longitude={:.2}\
             &current=temperature_2m,apparent_temperature,relative_humidity_2m,weather_code,wind_speed_10m,wind_direction_10m,is_day\
             &daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max,sunrise,sunset\
             &forecast_days={}&timezone=auto",
            degrees(self.lat),
            degrees(self.lon),
            DAYS + 1
        );
        if self.units == Units::Imperial {
            url.push_str("&temperature_unit=fahrenheit&wind_speed_unit=mph");
        }
        url
    }
}

impl Spot {
    fn air_url(self) -> String {
        let degrees = |hundredths: i32| f64::from(hundredths) / 100.0;
        format!(
            "{AIR_URL}?latitude={:.2}&longitude={:.2}&current=us_aqi,pm2_5",
            degrees(self.lat),
            degrees(self.lon)
        )
    }
}

/// Every key a definition may bind, as it names them.
pub fn names() -> Vec<String> {
    let mut names: Vec<String> = NOW.iter().map(|name| format!("{PREFIX}{name}")).collect();
    for day in 0..DAYS {
        names.extend(DAY.iter().map(|name| format!("{PREFIX}day.{day}.{name}")));
    }
    names
}

/// The glyph and the words for a WMO weather code, as Open-Meteo lists
/// them. `None` for a code it does not list.
fn sky(code: i64, day: bool) -> Option<(&'static str, &'static str)> {
    let clear = if day { "sun" } else { "moon" };
    let partly = if day { "cloud-sun" } else { "cloud-moon" };
    Some(match code {
        0 => (clear, "Clear sky"),
        1 => (clear, "Mainly clear"),
        2 => (partly, "Partly cloudy"),
        3 => ("cloud", "Overcast"),
        45 => ("fog", "Fog"),
        48 => ("fog", "Rime fog"),
        51 => ("drizzle", "Light drizzle"),
        53 => ("drizzle", "Moderate drizzle"),
        55 => ("drizzle", "Dense drizzle"),
        56 => ("sleet", "Light freezing drizzle"),
        57 => ("sleet", "Dense freezing drizzle"),
        61 => ("rain", "Slight rain"),
        63 => ("rain", "Moderate rain"),
        65 => ("rain", "Heavy rain"),
        66 => ("sleet", "Light freezing rain"),
        67 => ("sleet", "Heavy freezing rain"),
        71 => ("snow", "Slight snowfall"),
        73 => ("snow", "Moderate snowfall"),
        75 => ("snow", "Heavy snowfall"),
        77 => ("snow", "Snow grains"),
        80 => ("rain", "Slight rain showers"),
        81 => ("rain", "Moderate rain showers"),
        82 => ("rain", "Violent rain showers"),
        85 => ("snow", "Slight snow showers"),
        86 => ("snow", "Heavy snow showers"),
        95 => ("storm", "Thunderstorm"),
        96 => ("storm", "Thunderstorm with slight hail"),
        97 => ("storm", "Heavy thunderstorm"),
        99 => ("storm", "Thunderstorm with heavy hail"),
        _ => return None,
    })
}

/// The glyph and words of the code under `item`, a cloud and "Unknown"
/// for one nobody lists, unavailable for none at all.
fn sky_values(item: Option<&Json>, day: bool) -> (Value, Value) {
    match item.and_then(Json::as_i64) {
        Some(code) => {
            let (icon, words) = sky(code, day).unwrap_or(("cloud", "Unknown"));
            (Value::Text(icon.into()), Value::Text(words.into()))
        }
        None => (unavailable("not reported"), unavailable("not reported")),
    }
}

/// The number under `item` if it is within `range`.
fn number(item: Option<&Json>, (low, high): (f64, f64)) -> Value {
    match item.and_then(Json::as_f64) {
        Some(n) if (low..=high).contains(&n) => Value::Number(n),
        _ => unavailable("not reported"),
    }
}

/// The 0–100 under `item` as a part of one.
fn part(item: Option<&Json>) -> Value {
    match item.and_then(Json::as_f64) {
        Some(n) if (0.0..=100.0).contains(&n) => percent(n),
        _ => unavailable("not reported"),
    }
}

/// `2026-12-31T07:17` or `2026-12-31` (taken as its noon) at `offset`
/// minutes east of UTC.
fn time(item: Option<&Json>, offset: i32) -> Value {
    let parsed = item.and_then(Json::as_str).and_then(|text| {
        let (date, clock) = text.split_once('T').unwrap_or((text, "12:00"));
        let mut date = date.splitn(3, '-').map(str::parse::<i64>);
        let (year, month, day) = (date.next()?.ok()?, date.next()?.ok()?, date.next()?.ok()?);
        let (hour, minute) = clock.split_once(':')?;
        let (hour, minute) = (
            hour.parse::<i64>().ok()?,
            minute.get(..2)?.parse::<i64>().ok()?,
        );
        let fits = (1970..=9999).contains(&year)
            && (1..=12).contains(&month)
            && (1..=31).contains(&day)
            && (0..24).contains(&hour)
            && (0..60).contains(&minute);
        fits.then(|| {
            let days = days_from_civil(year, month as u32, day as u32);
            let local_s = days * 86_400 + hour * 3600 + minute * 60;
            Time {
                unix_ms: (local_s - i64::from(offset) * 60) * 1000,
                offset_minutes: offset,
            }
        })
    });
    parsed.map_or_else(|| unavailable("not reported"), Value::Time)
}

/// The day of the week of the date under `item`, in three letters.
fn day_name(item: Option<&Json>) -> Value {
    match time(item, 0) {
        Value::Time(noon) => {
            let name = WEEKDAYS[weekday(noon.unix_ms.div_euclid(86_400_000)) as usize];
            Value::Text(name.chars().take(3).collect::<String>().into())
        }
        gone => gone,
    }
}

/// One of eight directions the wind blows from.
fn wind_from(item: Option<&Json>) -> Value {
    const NAMES: [&str; 8] = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
    match item.and_then(Json::as_f64) {
        Some(degrees) if (0.0..=360.0).contains(&degrees) => {
            let at = ((degrees + 22.5) / 45.0) as usize % 8;
            Value::Text(NAMES[at].into())
        }
        _ => unavailable("not reported"),
    }
}

/// What an answer holds, as `(name after the prefix, value)`; `age` is
/// what `age` says. An answer that is no forecast at all is an error.
fn parse(body: &[u8], units: Units, age: &str) -> Result<Vec<(String, Value)>, String> {
    const UNREADABLE: &str = "the answer could not be read";
    let answer: Json = serde_json::from_slice(body).map_err(|_| UNREADABLE.to_owned())?;
    if answer.get("error").and_then(Json::as_bool) == Some(true) {
        return Err("the service refused the request".to_owned());
    }
    let current = answer
        .get("current")
        .filter(|c| c.is_object())
        .ok_or(UNREADABLE)?;
    // A quarter of a day at most: no place is further from UTC.
    let offset = answer
        .get("utc_offset_seconds")
        .and_then(Json::as_i64)
        .filter(|s| s.abs() <= 16 * 3600)
        .map_or(0, |s| (s / 60) as i32);
    let day = current.get("is_day").and_then(Json::as_i64) != Some(0);
    let (icon, words) = sky_values(current.get("weather_code"), day);
    let daily = answer.get("daily");
    // The value of the day `n` (0 is today) in the list `name`.
    let of_day = |name: &str, n: usize| daily?.get(name)?.get(n);
    let temps = temp_range(units);
    let mut values = vec![
        (
            "temp".to_owned(),
            number(current.get("temperature_2m"), temps),
        ),
        (
            "feels".to_owned(),
            number(current.get("apparent_temperature"), temps),
        ),
        ("temp_unit".to_owned(), Value::Text(temp_unit(units).into())),
        ("wind_unit".to_owned(), Value::Text(wind_unit(units).into())),
        ("icon".to_owned(), icon),
        ("sky".to_owned(), words),
        (
            "humidity".to_owned(),
            part(current.get("relative_humidity_2m")),
        ),
        (
            "rain".to_owned(),
            part(of_day("precipitation_probability_max", 0)),
        ),
        (
            "wind".to_owned(),
            number(current.get("wind_speed_10m"), (0.0, 500.0)),
        ),
        (
            "wind_from".to_owned(),
            wind_from(current.get("wind_direction_10m")),
        ),
        ("sunrise".to_owned(), time(of_day("sunrise", 0), offset)),
        ("sunset".to_owned(), time(of_day("sunset", 0), offset)),
        ("aqi".to_owned(), unavailable("not reported")),
        ("age".to_owned(), Value::Text(age.into())),
    ];
    for n in 0..DAYS {
        // The first of the answer's days is today.
        let at = n + 1;
        let (icon, _) = sky_values(of_day("weather_code", at), true);
        let day = |name: &str| format!("day.{n}.{name}");
        values.extend([
            (day("name"), day_name(of_day("time", at))),
            (day("icon"), icon),
            (day("max"), number(of_day("temperature_2m_max", at), temps)),
            (day("min"), number(of_day("temperature_2m_min", at), temps)),
            (
                day("rain"),
                part(of_day("precipitation_probability_max", at)),
            ),
        ]);
    }
    Ok(values)
}

/// The US air quality index and the fine dust in an answer of the air
/// quality service, each if it is there and a possible figure. `None` for
/// an answer with neither.
fn air(body: &[u8]) -> Option<(Option<f64>, Option<f64>)> {
    let answer: Json = serde_json::from_slice(body).ok()?;
    let current = answer.get("current")?;
    let within = |name: &str, most: f64| {
        let n = current.get(name).and_then(Json::as_f64)?;
        (0.0..=most).contains(&n).then_some(n)
    };
    let (index, dust) = (within("us_aqi", 1000.0), within("pm2_5", 5000.0));
    (index.is_some() || dust.is_some()).then_some((index, dust))
}

/// Whether the forecast in `body` says it is night where it is for.
fn night(body: &[u8]) -> bool {
    let answer: Option<Json> = serde_json::from_slice(body).ok();
    let day = answer
        .as_ref()
        .and_then(|a| a.get("current")?.get("is_day")?.as_i64());
    day == Some(0)
}

/// Puts the air into `values`: the index, and a hazy sky in place of a
/// clear or a cloudy one when the dust says so, under the moon at `night`.
/// Rain, snow and fog stay.
fn with_air(
    values: &mut [(String, Value)],
    (index, dust): (Option<f64>, Option<f64>),
    night: bool,
) {
    let hazy = dust.map_or(index.is_some_and(|i| i > 100.0), |d| d >= HAZE_FROM);
    let clear = values.iter().any(|(name, value)| {
        let dry = ["sun", "moon", "cloud-sun", "cloud-moon", "cloud"];
        name == "icon" && matches!(value, Value::Text(icon) if dry.contains(&&**icon))
    });
    for (name, value) in values.iter_mut() {
        match name.as_str() {
            "aqi" => *value = index.map_or_else(|| unavailable("not reported"), Value::Number),
            "icon" if hazy && clear => {
                *value = Value::Text(if night { "haze-moon" } else { "haze" }.into());
            }
            "sky" if hazy && clear => *value = Value::Text("Haze".into()),
            _ => {}
        }
    }
}

/// How old a kept answer is, for the widget's last line.
fn age_text(age: Duration) -> String {
    let old = match age.as_secs() {
        0..3600 => format!("{} min", (age.as_secs() / 60).max(1)),
        s @ 3600..86_400 => format!("{} h", s / 3600),
        s => format!("{} d", s / 86_400),
    };
    format!("Offline · {old} old")
}

/// Why there is no answer.
struct Failed {
    why: String,
    /// The network or this service is switched off: asking again soon
    /// would be refused again.
    switched_off: bool,
}

impl From<String> for Failed {
    fn from(why: String) -> Self {
        Self {
            why,
            switched_off: false,
        }
    }
}

/// No value at all, and `why` as a sentence on the widget's last line.
fn nothing(why: &str) -> Vec<(String, Value)> {
    let mut letters = why.chars();
    let first = letters.next().map(|c| c.to_uppercase().collect::<String>());
    let said = format!("{}{}", first.unwrap_or_default(), letters.as_str());
    names()
        .into_iter()
        .map(|name| {
            let name = name[PREFIX.len()..].to_owned();
            let value = match name.as_str() {
                "age" => Value::Text(said.as_str().into()),
                _ => unavailable(why),
            };
            (name, value)
        })
        .collect()
}

pub struct WeatherProvider {
    net: Arc<Net>,
    spot: Spot,
    /// `cache/weather/` in the data folder.
    cache: PathBuf,
    url: String,
    air_url: String,
    /// It has not been asked yet: its first answer may be one kept a
    /// moment ago.
    first: bool,
}

impl WeatherProvider {
    /// `cache` is the folder the last good answer is kept in.
    pub fn new(net: Arc<Net>, spot: Spot, cache: &Path) -> Self {
        Self {
            net,
            spot,
            cache: cache.to_path_buf(),
            url: spot.url(),
            air_url: spot.air_url(),
            first: true,
        }
    }

    fn air_file(&self) -> PathBuf {
        self.cache.join(format!("{}.air.json", self.spot.id()))
    }

    /// Asks for the air and puts it into `values`. No answer, or the
    /// service switched off, is a sky without haze and nothing kept.
    fn fetch_air(&self, values: &mut [(String, Value)], night: bool) {
        let asked = self
            .net
            .get(&Request::new(AIR, &self.air_url), &Cancel::new());
        let read = asked
            .ok()
            .filter(|answer| (200..300).contains(&answer.status))
            .and_then(|answer| Some((air(&answer.body)?, answer.body)));
        match read {
            Some((found, body)) => {
                with_air(values, found, night);
                if let Err(e) = std::fs::write(self.air_file(), body) {
                    tracing::warn!(target: "error", "the air could not be kept for later: {e}");
                }
            }
            // Nothing to remove is the usual case.
            None => drop(std::fs::remove_file(self.air_file())),
        }
    }

    /// The kept air, if it is of the last hours at `now`.
    fn kept_air(&self, now: SystemTime) -> Option<(Option<f64>, Option<f64>)> {
        let file = self.air_file();
        let written = std::fs::metadata(&file).and_then(|m| m.modified()).ok()?;
        if now.duration_since(written).unwrap_or_default() > AIR_KEEP {
            return None;
        }
        air(&std::fs::read(&file).ok()?)
    }

    fn file(&self) -> PathBuf {
        self.cache.join(format!("{}.json", self.spot.id()))
    }

    /// The answer of the service, kept if it is a forecast.
    fn fetch(&self) -> Result<Vec<(String, Value)>, Failed> {
        let asked = self.net.get(&Request::new(KIND, &self.url), &Cancel::new());
        let answer = asked.map_err(|e| Failed {
            switched_off: matches!(e, NetError::Off | NetError::ServiceOff),
            why: e.to_string(),
        })?;
        if !(200..300).contains(&answer.status) {
            return Err(format!("the service answered {}", answer.status).into());
        }
        let mut values = parse(&answer.body, self.spot.units, "")?;
        let kept = std::fs::create_dir_all(&self.cache)
            .and_then(|()| std::fs::write(self.file(), &answer.body));
        if let Err(e) = kept {
            tracing::warn!(target: "error", "the weather could not be kept for later: {e}");
        }
        self.fetch_air(&mut values, night(&answer.body));
        Ok(values)
    }

    /// The kept answer as it is, if the service gave it within the last
    /// [`MIN_INTERVAL`] before `now`: a Zenith that was started again does
    /// not ask the service again so soon.
    fn recent(&self, now: SystemTime) -> Option<Vec<(String, Value)>> {
        let file = self.file();
        let written = std::fs::metadata(&file).and_then(|m| m.modified()).ok()?;
        if now.duration_since(written).unwrap_or_default() >= MIN_INTERVAL {
            return None;
        }
        let body = std::fs::read(&file).ok()?;
        let mut values = parse(&body, self.spot.units, "").ok()?;
        if let Some(found) = self.kept_air(now) {
            with_air(&mut values, found, night(&body));
        }
        Some(values)
    }

    /// The kept answer, if there is one that is not too old at `now`.
    fn kept(&self, now: SystemTime) -> Option<Vec<(String, Value)>> {
        let file = self.file();
        let written = std::fs::metadata(&file).and_then(|m| m.modified()).ok()?;
        let age = now.duration_since(written).unwrap_or_default();
        if age > KEEP {
            return None;
        }
        let body = std::fs::read(&file).ok()?;
        let mut values = parse(&body, self.spot.units, &age_text(age)).ok()?;
        if let Some(found) = self.kept_air(now) {
            with_air(&mut values, found, night(&body));
        }
        Some(values)
    }
}

impl Provider for WeatherProvider {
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
        let recent = std::mem::take(&mut self.first)
            .then(|| self.recent(ctx.now))
            .flatten();
        let values = match recent.map_or_else(|| self.fetch(), Ok) {
            Ok(values) => values,
            Err(failed) => match self.kept(ctx.now) {
                Some(kept) => kept,
                // The user's own switch: the widget says so, and nothing
                // is tried again before the next sample is due.
                None if failed.switched_off => nothing(&failed.why),
                None => return Err(ProviderError(failed.why)),
            },
        };
        let prefix = self.spot.prefix();
        Ok(values
            .into_iter()
            .map(|(name, value)| (Key::from(format!("{prefix}{name}")), value))
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::testing::{reply, server, test_net};
    use std::collections::BTreeMap;

    const KUALA_LUMPUR: &str = include_str!("weather_fixtures/kuala-lumpur-metric.json");
    const REYKJAVIK: &str = include_str!("weather_fixtures/reykjavik-imperial.json");
    const HAZE: &str = include_str!("weather_fixtures/air-kuala-lumpur-haze.json");

    fn read(body: &str, units: Units) -> BTreeMap<String, Value> {
        parse(body.as_bytes(), units, "")
            .unwrap()
            .into_iter()
            .collect()
    }

    fn text(value: &Value) -> &str {
        match value {
            Value::Text(text) => text,
            other => panic!("{other:?} is not text"),
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("zenith-weather-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn a_recorded_answer_gives_now_and_five_days() {
        let kl = read(KUALA_LUMPUR, Units::Metric);
        assert_eq!(kl["temp"], Value::Number(26.2));
        assert_eq!(kl["feels"], Value::Number(31.8));
        assert_eq!(
            (text(&kl["temp_unit"]), text(&kl["wind_unit"])),
            ("°C", "km/h")
        );
        assert_eq!((text(&kl["icon"]), text(&kl["sky"])), ("cloud", "Overcast"));
        assert_eq!(kl["humidity"], Value::Percent(0.89));
        assert_eq!(kl["rain"], Value::Percent(1.0));
        assert_eq!(kl["wind"], Value::Number(4.2));
        assert_eq!(text(&kl["wind_from"]), "SW");
        // 07:17 in Kuala Lumpur is 23:17 UTC the day before.
        let Value::Time(sunrise) = kl["sunrise"] else {
            panic!("no sunrise")
        };
        assert_eq!(sunrise.offset_minutes, 480);
        let local = sunrise.local();
        assert_eq!((local.day, local.hour, local.minute), (31, 7, 17));
        assert_eq!(text(&kl["age"]), "");
        // Tomorrow first, never today again: the first of January 2027.
        assert_eq!(
            (text(&kl["day.0.name"]), text(&kl["day.4.name"])),
            ("Fri", "Tue")
        );
        assert_eq!(text(&kl["day.0.icon"]), "rain");
        assert_eq!(
            (&kl["day.0.max"], &kl["day.0.min"]),
            (&Value::Number(32.8), &Value::Number(24.0))
        );
        assert_eq!(kl["day.4.rain"], Value::Percent(0.91));
        assert_eq!(kl.len(), NOW.len() + DAYS * DAY.len());
        // All but the air's index, which the forecast does not hold.
        let gone = kl
            .iter()
            .filter(|(_, v)| matches!(v, Value::Unavailable(_)));
        assert_eq!(
            gone.map(|(name, _)| name.as_str()).collect::<Vec<_>>(),
            ["aqi"]
        );
    }

    #[test]
    fn a_night_in_fahrenheit_reads_as_it_is() {
        let r = read(REYKJAVIK, Units::Imperial);
        assert_eq!(r["temp"], Value::Number(34.7));
        assert_eq!(
            (text(&r["temp_unit"]), text(&r["wind_unit"])),
            ("°F", "mph")
        );
        assert_eq!(
            (text(&r["icon"]), text(&r["sky"])),
            ("snow", "Moderate snowfall")
        );
        assert_eq!(text(&r["wind_from"]), "NE");
        // A day ahead is drawn as by day, whatever the hour is now.
        assert_eq!(text(&r["day.0.icon"]), "cloud-sun");
        assert_eq!(text(&r["day.1.icon"]), "fog");
        assert_eq!(sky(0, false), Some(("moon", "Clear sky")));
        assert_eq!(sky(2, false), Some(("cloud-moon", "Partly cloudy")));
        assert_eq!(sky(4, true), None);
    }

    #[test]
    fn a_bad_field_makes_that_value_unavailable_and_no_other() {
        let mut answer: Json = serde_json::from_str(KUALA_LUMPUR).unwrap();
        answer["current"]["temperature_2m"] = Json::from("warm");
        answer["current"]["relative_humidity_2m"] = Json::from(140);
        answer["current"]["weather_code"] = Json::from(4);
        answer["current"]["wind_direction_10m"] = Json::Null;
        answer["daily"]["sunrise"][0] = Json::from("soon");
        answer["daily"]["temperature_2m_max"][2] = Json::from(900.0);
        answer["daily"]["time"].as_array_mut().unwrap().truncate(4);
        answer.as_object_mut().unwrap().remove("utc_offset_seconds");
        let got = read(&answer.to_string(), Units::Metric);
        let gone = |name: &str| matches!(got[name], Value::Unavailable(_));
        for name in [
            "temp",
            "humidity",
            "wind_from",
            "sunrise",
            "day.1.max",
            "day.3.name",
            "day.4.name",
        ] {
            assert!(gone(name), "{name}");
        }
        assert_eq!(
            (text(&got["icon"]), text(&got["sky"])),
            ("cloud", "Unknown")
        );
        assert_eq!(got["feels"], Value::Number(31.8));
        assert_eq!(got["day.1.min"], Value::Number(23.4));
        assert!(!gone("day.2.name") && !gone("sunset") && !gone("day.3.max"));
        let unavailable = got.values().filter(|v| matches!(v, Value::Unavailable(_)));
        // The seven above, and the air's index.
        assert_eq!(unavailable.count(), 8);
    }

    #[test]
    fn what_is_no_forecast_is_an_error() {
        for (body, says) in [
            ("<html>", "the answer could not be read"),
            ("{}", "the answer could not be read"),
            (r#"{"current":3}"#, "the answer could not be read"),
            (
                r#"{"error":true,"reason":"Latitude must be in range of -90 to 90"}"#,
                "the service refused the request",
            ),
        ] {
            assert_eq!(
                parse(body.as_bytes(), Units::Metric, "").unwrap_err(),
                says,
                "{body}"
            );
        }
    }

    #[test]
    fn a_spot_is_a_kilometre_wide_and_two_in_it_share_a_provider() {
        let (a, b) = (
            Spot::new(2.9228, 101.6572, Units::Metric),
            Spot::new(2.9249, 101.6610, Units::Metric),
        );
        assert_eq!(a.provider_key(), b.provider_key());
        assert_eq!(a.prefix(), "weather.292_10166_metric.");
        assert_ne!(
            a.provider_key(),
            Spot::new(2.9228, 101.6572, Units::Imperial).provider_key()
        );
        assert!(
            a.url().contains("latitude=2.92&longitude=101.66&"),
            "{}",
            a.url()
        );
        assert!(!a.url().contains("2.9228"));
        assert!(!a.url().contains("fahrenheit"));
        let south = Spot::new(-33.8688, -151.2093, Units::Imperial);
        assert!(south.url().contains("latitude=-33.87&longitude=-151.21&"));
        assert!(
            south
                .url()
                .ends_with("&temperature_unit=fahrenheit&wind_speed_unit=mph")
        );
        assert_eq!(names().len(), NOW.len() + DAYS * DAY.len());
        assert_eq!(a.keys().len(), names().len());
        assert_eq!(&*a.keys()[0], "weather.292_10166_metric.temp");
        let last = a.keys().pop().unwrap();
        assert_eq!(&*last, "weather.292_10166_metric.day.4.rain");
        assert_eq!(MIN_INTERVAL, Duration::from_secs(900));
    }

    #[test]
    fn a_weather_started_again_within_fifteen_minutes_shows_the_kept_answer_unasked() {
        let (address, requests) = server(|s, _| reply(s, "200 OK", "", KUALA_LUMPUR.as_bytes()));
        let net = Arc::new(test_net());
        let cache = scratch("again").join("cache").join("weather");
        let spot = Spot::new(3.139, 101.687, Units::Metric);
        let started = || {
            let mut provider = WeatherProvider::new(Arc::clone(&net), spot, &cache);
            provider.url = format!("{address}/v1/forecast");
            provider.air_url = format!("{address}/v1/air-quality");
            provider
        };
        let asked = || requests.try_iter().count();
        let now = SystemTime::now();
        started().sample(&mut SampleCtx { now }).unwrap();
        assert!(asked() > 0);
        // Started again five minutes on: the same figures, not marked old,
        // and the service is not asked.
        let soon = now + Duration::from_secs(5 * 60);
        let mut again = started();
        let got = again.sample(&mut SampleCtx { now: soon }).unwrap();
        let got: BTreeMap<_, _> = got.into_iter().collect();
        assert_eq!(got["weather.314_10169_metric.temp"], Value::Number(26.2));
        assert_eq!(text(&got["weather.314_10169_metric.age"]), "");
        assert_eq!(asked(), 0);
        // Its next sample asks, as every later one does.
        again.sample(&mut SampleCtx { now: soon }).unwrap();
        assert!(asked() > 0);
        // One started sixteen minutes after the answer asks at once.
        let later = now + Duration::from_secs(16 * 60);
        started().sample(&mut SampleCtx { now: later }).unwrap();
        assert!(asked() > 0);
    }

    #[test]
    fn a_good_answer_is_kept_in_the_cache_folder_and_shown_with_its_age_when_offline() {
        let (address, requests) = server(|s, _| reply(s, "200 OK", "", KUALA_LUMPUR.as_bytes()));
        let net = Arc::new(test_net());
        let home = scratch("kept");
        let cache = home.join("cache").join("weather");
        let spot = Spot::new(3.139, 101.687, Units::Metric);
        let mut provider = WeatherProvider::new(Arc::clone(&net), spot, &cache);
        provider.url = format!("{address}/v1/forecast?x=1");
        provider.air_url = format!("{address}/v1/air-quality");
        let now = SystemTime::now();
        let got = provider.sample(&mut SampleCtx { now }).unwrap();
        assert!(
            requests
                .recv()
                .unwrap()
                .starts_with("GET /v1/forecast?x=1 ")
        );
        assert!(net.asked().iter().any(|one| one.who == "weather"));
        let got: BTreeMap<_, _> = got.into_iter().collect();
        assert_eq!(got["weather.314_10169_metric.temp"], Value::Number(26.2));
        assert_eq!(text(&got["weather.314_10169_metric.age"]), "");
        // Where it landed, and nowhere else.
        let kept = cache.join("314_10169_metric.json");
        assert_eq!(std::fs::read_to_string(&kept).unwrap(), KUALA_LUMPUR);
        assert_eq!(std::fs::read_dir(&cache).unwrap().count(), 1);

        // Offline, three hours on: the same figures, marked.
        net.set_allowed(false);
        let later = now + Duration::from_secs(3 * 3600 + 5);
        let got = provider.sample(&mut SampleCtx { now: later }).unwrap();
        let got: BTreeMap<_, _> = got.into_iter().collect();
        assert_eq!(got["weather.314_10169_metric.temp"], Value::Number(26.2));
        assert_eq!(
            text(&got["weather.314_10169_metric.age"]),
            "Offline · 3 h old"
        );
        // Too old, or nothing kept: no value, and the fetcher's own
        // sentence where the widget says how old its weather is.
        let late = now + KEEP + Duration::from_secs(60);
        let got = provider.sample(&mut SampleCtx { now: late }).unwrap();
        let got: BTreeMap<_, _> = got.into_iter().collect();
        assert_eq!(got.len(), names().len());
        assert_eq!(
            text(&got["weather.314_10169_metric.age"]),
            "The network is switched off"
        );
        let gone = got.values().filter(|v| matches!(v, Value::Unavailable(_)));
        assert_eq!(gone.count(), names().len() - 1);
        net.set_allowed(true);
        net.set_off(&[KIND.to_owned()]);
        let mut other = WeatherProvider::new(net, Spot::new(1.0, 2.0, Units::Metric), &cache);
        let got = other.sample(&mut SampleCtx { now }).unwrap();
        let said = got.iter().find(|(key, _)| key.ends_with(".age")).unwrap();
        assert_eq!(
            text(&said.1),
            "The service is switched off in Data & Privacy"
        );
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn dust_makes_a_dry_sky_hazy_and_leaves_rain_as_it_is() {
        let icon = |values: &[(String, Value)]| {
            let found = values.iter().find(|(name, _)| name == "icon").unwrap();
            text(&found.1).to_owned()
        };
        let found = air(HAZE.as_bytes()).unwrap();
        assert_eq!(found, (Some(156.0), Some(64.3)));
        // Overcast over Kuala Lumpur.
        let mut values = parse(KUALA_LUMPUR.as_bytes(), Units::Metric, "").unwrap();
        assert_eq!(icon(&values), "cloud");
        with_air(&mut values, found, false);
        let got: BTreeMap<_, _> = values.iter().cloned().collect();
        assert_eq!(text(&got["icon"]), "haze");
        assert_eq!(text(&got["sky"]), "Haze");
        assert_eq!(got["aqi"], Value::Number(156.0));
        assert_eq!(
            text(&got["day.0.icon"]),
            text(&read(KUALA_LUMPUR, Units::Metric)["day.0.icon"])
        );
        // Clean air, and the index alone when no dust is told.
        let mut values = parse(KUALA_LUMPUR.as_bytes(), Units::Metric, "").unwrap();
        with_air(&mut values, (Some(40.0), Some(9.0)), false);
        assert_eq!(icon(&values), "cloud");
        with_air(&mut values, (Some(120.0), None), false);
        assert_eq!(icon(&values), "haze");
        // By night the haze is under the moon, never under a sun.
        assert!(!night(KUALA_LUMPUR.as_bytes()));
        let dark = KUALA_LUMPUR.replace("\"is_day\": 1", "\"is_day\": 0");
        let dark = dark.replace("\"is_day\":1", "\"is_day\":0");
        assert!(night(dark.as_bytes()));
        let mut values = parse(dark.as_bytes(), Units::Metric, "").unwrap();
        with_air(&mut values, found, night(dark.as_bytes()));
        assert_eq!(icon(&values), "haze-moon");
        let got: BTreeMap<_, _> = values.iter().cloned().collect();
        assert_eq!(text(&got["sky"]), "Haze");
        // What falls is said before what floats.
        let mut wet = parse(KUALA_LUMPUR.as_bytes(), Units::Metric, "").unwrap();
        for (name, value) in &mut wet {
            if name == "icon" {
                *value = Value::Text("rain".into());
            }
        }
        with_air(&mut wet, found, false);
        assert_eq!(icon(&wet), "rain");
        // A figure that cannot be is not one; an answer with none is no answer.
        let odd = br#"{"current":{"us_aqi":-4,"pm2_5":"much"}}"#;
        assert_eq!(air(odd), None);
        assert_eq!(
            air(br#"{"current":{"us_aqi":80,"pm2_5":1e9}}"#),
            Some((Some(80.0), None))
        );
        assert_eq!(air(b"later"), None);
    }

    #[test]
    fn the_air_is_asked_after_the_weather_kept_for_three_hours_and_can_be_switched_off() {
        let (address, _requests) = server(|s, request| {
            let body = if request.contains("air-quality") {
                HAZE
            } else {
                KUALA_LUMPUR
            };
            reply(s, "200 OK", "", body.as_bytes());
        });
        let net = Arc::new(test_net());
        let home = scratch("air");
        let cache = home.join("cache").join("weather");
        let spot = Spot::new(3.139, 101.687, Units::Metric);
        assert!(spot.air_url().starts_with(
            "https://air-quality-api.open-meteo.com/v1/air-quality?latitude=3.14&longitude=101.69&"
        ));
        let mut provider = WeatherProvider::new(Arc::clone(&net), spot, &cache);
        provider.url = format!("{address}/v1/forecast");
        provider.air_url = format!("{address}/v1/air-quality");
        let now = SystemTime::now();
        let icon_at = |provider: &mut WeatherProvider, now| {
            let got = provider.sample(&mut SampleCtx { now }).unwrap();
            let got: BTreeMap<_, _> = got.into_iter().collect();
            text(&got["weather.314_10169_metric.icon"]).to_owned()
        };
        assert_eq!(icon_at(&mut provider, now), "haze");
        assert!(net.asked().iter().any(|one| one.who == "air"));
        // Where it landed, beside the weather's.
        let kept = cache.join("314_10169_metric.air.json");
        assert_eq!(std::fs::read_to_string(&kept).unwrap(), HAZE);
        assert_eq!(std::fs::read_dir(&cache).unwrap().count(), 2);
        // Offline: the air of an hour ago still counts, of four hours ago not.
        net.set_allowed(false);
        let hour = Duration::from_secs(3600);
        assert_eq!(icon_at(&mut provider, now + hour), "haze");
        assert_eq!(icon_at(&mut provider, now + 4 * hour), "cloud");
        // Switched off: the weather alone, and the kept air is gone.
        net.set_allowed(true);
        net.set_off(&[AIR.to_owned()]);
        assert_eq!(icon_at(&mut provider, now), "cloud");
        assert!(!kept.exists());
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn a_bad_answer_is_not_kept_and_a_status_is_said() {
        let (address, _requests) = server(|s, request| {
            if request.contains("bad") {
                reply(s, "200 OK", "", b"{}");
            } else {
                reply(s, "503 Busy", "", b"later");
            }
        });
        let cache = scratch("bad");
        let spot = Spot::new(3.139, 101.687, Units::Metric);
        let mut provider = WeatherProvider::new(Arc::new(test_net()), spot, &cache);
        let now = SystemTime::now();
        provider.air_url = format!("{address}/air");
        provider.url = format!("{address}/bad");
        let failed = provider.sample(&mut SampleCtx { now }).unwrap_err();
        assert_eq!(failed.0, "the answer could not be read");
        provider.url = format!("{address}/busy");
        let failed = provider.sample(&mut SampleCtx { now }).unwrap_err();
        assert_eq!(failed.0, "the service answered 503");
        assert!(!cache.exists());
        assert_eq!(age_text(Duration::from_secs(20)), "Offline · 1 min old");
        assert_eq!(
            age_text(Duration::from_secs(2 * 86_400)),
            "Offline · 2 d old"
        );
    }
}
