//! The one formatter for what widgets show (docs/specs/elements.md §4.9):
//! `"CPU {:.0}%"`, `"{mem.used:bytes} / {mem.total:bytes}"`. Every text
//! element and, later, the settings app write numbers, sizes, rates,
//! durations, times and dates through it, so they read the same everywhere.

use std::fmt::Write;

use crate::clock::TimeFormat;
use crate::value::{Key, Value, days_from_civil, weekday};

/// What a field shows when its value is missing, unavailable or of a kind
/// its spec can't write.
pub const NO_VALUE: &str = "--";

/// How Windows is set to write times and dates. The platform layer reads
/// it; nothing here asks Windows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Locale {
    pub time: TimeFormat,
    /// The short date pattern in Windows' notation (`d/M/yyyy`,
    /// `yyyy-MM-dd`, text in single quotes).
    pub short_date: String,
}

impl Locale {
    /// 24-hour time and an ISO date, for when Windows can't be asked.
    pub fn fallback() -> Self {
        Self {
            time: TimeFormat::fallback(),
            short_date: "yyyy-MM-dd".into(),
        }
    }
}

/// A format string that could not be read.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("format \"{format}\", character {at}: {message}")]
pub struct FormatError {
    pub format: String,
    /// The character the problem is at, counted from 1.
    pub at: usize,
    pub message: &'static str,
}

#[derive(Clone, Debug, PartialEq)]
enum Spec {
    Plain,
    Decimals(u8),
    Bytes,
    Rate,
    Duration,
    Time,
    /// A time without its seconds.
    Minute,
    Date,
    /// The day, the month's name and the year: `31 December 2026`.
    FullDate,
    /// The day, the month's name cut short and the year: `31 Dec 2026`.
    MediumDate,
    /// The day, the month and the year in numbers: `31/12/2026`.
    NumberDate,
    /// One cell of a table: the row from 0, and the column by name.
    Cell(usize, Key),
}

#[derive(Clone, Debug, PartialEq)]
enum Part {
    Text(String),
    Field { key: Option<Key>, spec: Spec },
}

/// A parsed format string.
#[derive(Clone, Debug, PartialEq)]
pub struct Format {
    parts: Vec<Part>,
}

impl Format {
    /// Reads `text`: literal text with `{key:spec}` fields, both parts of
    /// a field optional, `{{` and `}}` for the braces themselves.
    pub fn parse(text: &str) -> Result<Self, FormatError> {
        let error = |at: usize, message| FormatError {
            format: text.into(),
            at: at + 1,
            message,
        };
        let chars: Vec<char> = text.chars().collect();
        let mut parts = Vec::new();
        let mut literal = String::new();
        let mut i = 0;
        while i < chars.len() {
            match chars[i] {
                '{' if chars.get(i + 1) == Some(&'{') => {
                    literal.push('{');
                    i += 2;
                }
                '}' if chars.get(i + 1) == Some(&'}') => {
                    literal.push('}');
                    i += 2;
                }
                '}' => return Err(error(i, "a } with no { before it; write }} for a brace")),
                '{' => {
                    let Some(len) = chars[i + 1..].iter().position(|&c| c == '}') else {
                        return Err(error(i, "a { that is never closed; write {{ for a brace"));
                    };
                    let field: String = chars[i + 1..i + 1 + len].iter().collect();
                    let (key, spec) = match field.split_once(':') {
                        Some((key, spec)) => (key, spec),
                        None => (field.as_str(), ""),
                    };
                    if key.contains(['{', ' ']) {
                        return Err(error(i + 1, "a key has no spaces or braces in it"));
                    }
                    let spec = match spec {
                        "" => Spec::Plain,
                        "bytes" => Spec::Bytes,
                        "rate" => Spec::Rate,
                        "duration" => Spec::Duration,
                        "time" => Spec::Time,
                        "minute" => Spec::Minute,
                        "date" => Spec::Date,
                        "fulldate" => Spec::FullDate,
                        "mediumdate" => Spec::MediumDate,
                        "numberdate" => Spec::NumberDate,
                        other if other.starts_with("row ") => {
                            let cell = other[4..].split_once(' ');
                            let cell = cell.and_then(|(row, column)| {
                                Some(Spec::Cell(row.parse().ok()?, Key::from(column)))
                            });
                            cell.ok_or_else(|| {
                                error(
                                    i + 1 + key.chars().count() + 1,
                                    "a cell is its row's number and its column: row 3 name",
                                )
                            })?
                        }
                        other => match other.strip_prefix('.').map(str::parse::<u8>) {
                            Some(Ok(n)) if n <= 6 => Spec::Decimals(n),
                            _ => {
                                return Err(error(
                                    i + 1 + key.chars().count() + 1,
                                    "not a spec: use .0 to .6, bytes, rate, duration, time, date or row",
                                ));
                            }
                        },
                    };
                    if !literal.is_empty() {
                        parts.push(Part::Text(std::mem::take(&mut literal)));
                    }
                    parts.push(Part::Field {
                        key: (!key.is_empty()).then(|| Key::from(key)),
                        spec,
                    });
                    i += len + 2;
                }
                c => {
                    literal.push(c);
                    i += 1;
                }
            }
        }
        if !literal.is_empty() {
            parts.push(Part::Text(literal));
        }
        Ok(Self { parts })
    }

    /// Whether the text shows any value at all.
    pub fn has_fields(&self) -> bool {
        self.parts.iter().any(|p| matches!(p, Part::Field { .. }))
    }

    /// The keys the fields name, besides the element's own.
    pub fn keys(&self) -> impl Iterator<Item = &Key> {
        self.parts.iter().filter_map(|p| match p {
            Part::Field { key, .. } => key.as_ref(),
            Part::Text(_) => None,
        })
    }

    /// Writes the text onto the end of `out`. A field with no key shows
    /// `own`'s value. Returns `false` if any field had nothing to show and
    /// was written as [`NO_VALUE`].
    pub fn write(
        &self,
        out: &mut String,
        own: Option<&str>,
        value: &dyn Fn(&str) -> Option<Value>,
        locale: &Locale,
    ) -> bool {
        let mut complete = true;
        for part in &self.parts {
            match part {
                Part::Text(text) => out.push_str(text),
                Part::Field { key, spec } => {
                    let found = key.as_deref().or(own).and_then(value);
                    let wrote = found.is_some_and(|v| write_value(out, &v, spec, locale));
                    if !wrote {
                        out.push_str(NO_VALUE);
                        complete = false;
                    }
                }
            }
        }
        complete
    }
}

/// Writes `value` as `spec` says; `false`, with nothing written, if the
/// two don't go together.
fn write_value(out: &mut String, value: &Value, spec: &Spec, locale: &Locale) -> bool {
    // Writing to a String never fails.
    match (spec, value) {
        (Spec::Plain, Value::Number(n)) if n.is_finite() => {
            let text = format!("{n:.2}");
            out.push_str(text.trim_end_matches('0').trim_end_matches('.'));
        }
        (Spec::Plain, Value::Percent(p)) if p.is_finite() => {
            let _ = write!(out, "{:.0}", f64::from(*p) * 100.0);
        }
        (Spec::Plain, Value::Text(text)) => out.push_str(text),
        (Spec::Decimals(n), Value::Number(v)) if v.is_finite() => {
            let _ = write!(out, "{v:.*}", usize::from(*n));
        }
        (Spec::Decimals(n), Value::Percent(p)) if p.is_finite() => {
            let _ = write!(out, "{:.*}", usize::from(*n), f64::from(*p) * 100.0);
        }
        (Spec::Bytes, Value::Number(n)) if n.is_finite() && *n >= 0.0 => write_bytes(out, *n),
        (Spec::Rate, Value::Number(n)) if n.is_finite() && *n >= 0.0 => {
            write_bytes(out, *n);
            out.push_str("/s");
        }
        (Spec::Duration, Value::Number(n)) if n.is_finite() && *n >= 0.0 => {
            write_duration(out, *n as u64);
        }
        (Spec::Plain | Spec::Time, Value::Time(time)) => {
            let t = time.local();
            out.push_str(&locale.time.format(t.hour, t.minute, t.second));
        }
        (Spec::Minute, Value::Time(time)) => {
            let t = time.local();
            out.push_str(&locale.time.to_the_minute().format(t.hour, t.minute, 0));
        }
        (Spec::Date, Value::Time(time)) => {
            let t = time.local();
            write_date(out, &locale.short_date, t.year, t.month, t.day);
        }
        (Spec::FullDate, Value::Time(time)) => {
            let t = time.local();
            write_date(out, "d MMMM yyyy", t.year, t.month, t.day);
        }
        (Spec::MediumDate, Value::Time(time)) => {
            let t = time.local();
            write_date(out, "d MMM yyyy", t.year, t.month, t.day);
        }
        (Spec::NumberDate, Value::Time(time)) => {
            let t = time.local();
            write_date(out, "dd/MM/yyyy", t.year, t.month, t.day);
        }
        // A table that has no such row or column has nothing to say there.
        (Spec::Cell(row, column), Value::Table(table)) => {
            let at = table.column(column);
            let row = table.rows.get(*row);
            if let Some(cell) = row.zip(at).and_then(|(row, at)| row.get(at)) {
                return write_value(out, cell, &Spec::Plain, locale);
            }
        }
        _ => return false,
    }
    true
}

/// A size in bytes as text, as a widget writes one: `512 B`, `1.50 KB`.
pub fn bytes_text(bytes: u64) -> String {
    let mut out = String::new();
    write_bytes(&mut out, bytes as f64);
    out
}

/// Binary units with three significant digits: `512 B`, `1.50 KB`,
/// `12.3 GB`.
fn write_bytes(out: &mut String, bytes: f64) {
    const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    let mut size = bytes;
    let mut unit = 0;
    // 999.5 would be written "1000": move it up a unit instead.
    while size >= 999.5 && unit + 1 < UNITS.len() {
        size /= 1024.0;
        unit += 1;
    }
    let decimals = match size {
        _ if unit == 0 => 0,
        s if s < 9.995 => 2,
        s if s < 99.95 => 1,
        _ => 0,
    };
    let _ = write!(out, "{size:.decimals$} {}", UNITS[unit]);
}

/// The two largest units: `45s`, `12m 05s`, `3h 07m`, `2d 4h`.
fn write_duration(out: &mut String, seconds: u64) {
    let (d, h, m, s) = (
        seconds / 86_400,
        seconds / 3600 % 24,
        seconds / 60 % 60,
        seconds % 60,
    );
    let _ = match (d, h, m) {
        (0, 0, 0) => write!(out, "{s}s"),
        (0, 0, _) => write!(out, "{m}m {s:02}s"),
        (0, _, _) => write!(out, "{h}h {m:02}m"),
        _ => write!(out, "{d}d {h}h"),
    };
}

/// The months and the days of the week, in English as the rest of the app
/// (DESIGN §13.2). A short name is the first three letters.
pub const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
/// From Monday, as [`crate::value::weekday`] counts.
pub const WEEKDAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

/// A date in a Windows date pattern: `d` and `dd` the day, `ddd` and
/// `dddd` the day of the week short and whole, `M` and `MM` the month's
/// number, `MMM` and `MMMM` its name, `yy` and `yyyy` the year.
fn write_date(out: &mut String, pattern: &str, year: i64, month: u32, day: u32) {
    let month_name = MONTHS[(month.clamp(1, 12) - 1) as usize];
    let day_name = WEEKDAYS[weekday(days_from_civil(year, month, day)) as usize];
    let chars: Vec<char> = pattern.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\'' {
            i += 1;
            while i < chars.len() && chars[i] != '\'' {
                out.push(chars[i]);
                i += 1;
            }
            i += 1;
            continue;
        }
        let run = chars[i..].iter().take_while(|&&d| d == c).count();
        let _ = match (c, run) {
            ('d', 1) => write!(out, "{day}"),
            ('d', 2) => write!(out, "{day:02}"),
            ('d', 3) => write!(out, "{}", &day_name[..3]),
            ('d', _) => write!(out, "{day_name}"),
            ('M', 1) => write!(out, "{month}"),
            ('M', 2) => write!(out, "{month:02}"),
            ('M', 3) => write!(out, "{}", &month_name[..3]),
            ('M', _) => write!(out, "{month_name}"),
            ('y', 1 | 2) => write!(out, "{:02}", year.rem_euclid(100)),
            ('y', _) => write!(out, "{year}"),
            _ => {
                out.extend(std::iter::repeat_n(c, run));
                Ok(())
            }
        };
        i += run;
    }
}

/// `text` as a line that stands alone: its first letter a capital. A
/// reason written to follow a name ("it can't be read") is shown this way
/// where it is the whole status line.
pub fn sentence(text: &str) -> std::borrow::Cow<'_, str> {
    let mut letters = text.chars();
    match letters.next() {
        Some(first) if first.is_lowercase() => {
            let mut line: String = first.to_uppercase().collect();
            line.push_str(letters.as_str());
            line.into()
        }
        _ => text.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reason_standing_alone_begins_with_a_capital() {
        assert_eq!(
            sentence("it can't be read: denied"),
            "It can't be read: denied"
        );
        assert_eq!(sentence("WSL can't be started"), "WSL can't be started");
        assert_eq!(sentence(""), "");
    }
    use crate::value::Time;
    use std::sync::Arc;

    fn show(format: &str, own: Value) -> String {
        show_with(format, &[("own", own)])
    }

    fn show_with(format: &str, values: &[(&str, Value)]) -> String {
        let format = Format::parse(format).unwrap();
        let mut out = String::new();
        format.write(
            &mut out,
            Some("own"),
            &|key| {
                values
                    .iter()
                    .find(|(k, _)| *k == key)
                    .map(|(_, v)| v.clone())
            },
            &Locale::fallback(),
        );
        out
    }

    #[test]
    fn a_field_can_be_one_cell_of_a_table() {
        let table = Value::Table(Arc::new(crate::value::Table {
            columns: vec!["a".into(), "b".into()],
            rows: vec![
                vec![Value::Number(1.0), Value::Text("one".into())],
                vec![Value::Number(2.0), Value::Text("".into())],
            ],
        }));
        assert_eq!(show("<{:row 0 b}>", table.clone()), "<one>");
        assert_eq!(show("<{:row 1 a}>", table.clone()), "<2>");
        // An empty cell, and a row or a column there isn't.
        assert_eq!(show("<{:row 1 b}>", table.clone()), "<>");
        assert_eq!(show("<{:row 2 a}{:row 0 c}>", table), "<>");
        assert_eq!(show("<{:row 0 a}>", Value::Number(1.0)), "<-->");
        assert!(Format::parse("{:row}").is_err() && Format::parse("{:row x a}").is_err());
    }

    #[test]
    fn text_and_fields_are_written_in_order() {
        assert_eq!(show("CPU {:.0}%", Value::Percent(0.417)), "CPU 42%");
        assert_eq!(
            show_with(
                "{a:bytes} / {b:bytes}",
                &[
                    ("a", Value::Number(1536.0)),
                    ("b", Value::Number(17_179_869_184.0))
                ]
            ),
            "1.50 KB / 16.0 GB"
        );
        assert_eq!(show("{{{}}}", Value::Number(3.0)), "{3}");
        assert_eq!(show("no fields", Value::Number(3.0)), "no fields");
    }

    #[test]
    fn numbers_and_percents() {
        assert_eq!(show("{}", Value::Number(3.0)), "3");
        assert_eq!(show("{}", Value::Number(3.5)), "3.5");
        assert_eq!(show("{}", Value::Number(9.87654)), "9.88");
        assert_eq!(show("{}", Value::Number(-0.5)), "-0.5");
        assert_eq!(show("{}", Value::Number(100.0)), "100");
        assert_eq!(show("{:.2}", Value::Number(9.87654)), "9.88");
        assert_eq!(show("{:.0}", Value::Number(2.5)), "2");
        assert_eq!(show("{}", Value::Percent(0.417)), "42");
        assert_eq!(show("{:.1}", Value::Percent(0.417)), "41.7");
        assert_eq!(show("{}", Value::Text(Arc::from("Wi-Fi"))), "Wi-Fi");
    }

    #[test]
    fn bytes_have_three_significant_digits() {
        let bytes = |n: f64| show("{:bytes}", Value::Number(n));
        assert_eq!(bytes(0.0), "0 B");
        assert_eq!(bytes(512.0), "512 B");
        assert_eq!(bytes(999.0), "999 B");
        assert_eq!(bytes(1000.0), "0.98 KB");
        assert_eq!(bytes(1024.0), "1.00 KB");
        assert_eq!(bytes(10.0 * 1024.0), "10.0 KB");
        assert_eq!(bytes(123.4 * 1024.0), "123 KB");
        assert_eq!(bytes(1023.0 * 1024.0), "1.00 MB");
        assert_eq!(bytes(12.34 * 1024.0 * 1024.0 * 1024.0), "12.3 GB");
        assert_eq!(show("{:rate}", Value::Number(2048.0)), "2.00 KB/s");
    }

    #[test]
    fn durations_show_their_two_largest_units() {
        let duration = |n: f64| show("{:duration}", Value::Number(n));
        assert_eq!(duration(0.0), "0s");
        assert_eq!(duration(45.9), "45s");
        assert_eq!(duration(725.0), "12m 05s");
        assert_eq!(duration(3.0 * 3600.0 + 7.0 * 60.0 + 59.0), "3h 07m");
        assert_eq!(duration(2.0 * 86_400.0 + 4.0 * 3600.0 + 100.0), "2d 4h");
    }

    #[test]
    fn times_and_dates_follow_the_locale() {
        // 2026-12-18 09:05:07 at UTC+8.
        let time = Value::Time(Time {
            unix_ms: 1_797_555_907_000,
            offset_minutes: 480,
        });
        assert_eq!(show("{}", time.clone()), "09:05:07");
        assert_eq!(show("{:time}", time.clone()), "09:05:07");
        assert_eq!(show("{:minute}", time.clone()), "09:05");
        assert_eq!(show("{:date}", time.clone()), "2026-12-18");
        let format = Format::parse("{:date} {:time}").unwrap();
        let locale = Locale {
            time: TimeFormat::new("h:mm tt", "AM", "PM"),
            short_date: "d/M/yy 'on' dd.MM".into(),
        };
        let mut out = String::new();
        format.write(&mut out, Some("t"), &|_| Some(time.clone()), &locale);
        assert_eq!(out, "18/12/26 on 18.12 9:05 AM");
    }

    #[test]
    fn a_full_date_is_the_day_the_months_name_and_the_year_whatever_windows_has() {
        // 2026-12-18.
        let time = Value::Time(Time {
            unix_ms: 1_797_555_907_000,
            offset_minutes: 480,
        });
        let locale = Locale {
            time: TimeFormat::fallback(),
            short_date: "M/d/yy".into(),
        };
        let mut out = String::new();
        Format::parse("{:fulldate}").unwrap().write(
            &mut out,
            Some("t"),
            &|_| Some(time.clone()),
            &locale,
        );
        assert_eq!(out, "18 December 2026");
        for (spec, wanted) in [
            ("{:mediumdate}", "18 Dec 2026"),
            ("{:numberdate}", "18/12/2026"),
        ] {
            let mut out = String::new();
            let format = Format::parse(spec).unwrap();
            format.write(&mut out, Some("t"), &|_| Some(time.clone()), &locale);
            assert_eq!(out, wanted);
        }
    }

    #[test]
    fn a_date_pattern_can_ask_for_the_names_of_the_day_and_the_month() {
        // 2026-12-18, a Friday.
        let time = Value::Time(Time {
            unix_ms: 1_797_555_907_000,
            offset_minutes: 480,
        });
        let locale = Locale {
            time: TimeFormat::fallback(),
            short_date: "dddd, d MMMM yyyy | ddd dd-MMM-yy".into(),
        };
        let mut out = String::new();
        Format::parse("{:date}").unwrap().write(
            &mut out,
            Some("t"),
            &|_| Some(time.clone()),
            &locale,
        );
        assert_eq!(out, "Friday, 18 December 2026 | Fri 18-Dec-26");
    }

    #[test]
    fn a_field_with_nothing_to_show_is_two_dashes() {
        let format = Format::parse("{} of {total:bytes}").unwrap();
        let mut out = String::new();
        let complete = format.write(
            &mut out,
            Some("own"),
            &|key| (key == "own").then(|| Value::Unavailable(Arc::from("no sensor"))),
            &Locale::fallback(),
        );
        assert_eq!(out, "-- of --");
        assert!(!complete);
        // A spec that doesn't go with the value, and numbers that aren't.
        assert_eq!(show("{:bytes}", Value::Text(Arc::from("x"))), "--");
        assert_eq!(show("{:date}", Value::Number(1.0)), "--");
        assert_eq!(show("{:bytes}", Value::Number(-1.0)), "--");
        assert_eq!(show("{}", Value::Number(f64::NAN)), "--");
        // No own key at all.
        let mut out = String::new();
        assert!(!Format::parse("{}").unwrap().write(
            &mut out,
            None,
            &|_| Some(Value::Number(1.0)),
            &Locale::fallback()
        ));
        assert_eq!(out, "--");
    }

    #[test]
    fn a_complete_text_says_so() {
        let format = Format::parse("{:.0}%").unwrap();
        let mut out = String::new();
        assert!(format.write(
            &mut out,
            Some("k"),
            &|_| Some(Value::Percent(0.5)),
            &Locale::fallback()
        ));
        assert_eq!(out, "50%");
    }

    #[test]
    fn the_keys_a_format_names_are_listed() {
        let format = Format::parse("{} {a.b:bytes} x {c}").unwrap();
        let keys: Vec<&str> = format.keys().map(|k| &**k).collect();
        assert_eq!(keys, ["a.b", "c"]);
        assert!(format.has_fields());
        assert!(!Format::parse("plain").unwrap().has_fields());
    }

    #[test]
    fn a_format_that_cannot_be_read_names_the_character() {
        let at = |text: &str| Format::parse(text).unwrap_err().at;
        assert_eq!(at("CPU {"), 5);
        assert_eq!(at("CPU }"), 5);
        assert_eq!(at("{:%.0f}"), 3);
        assert_eq!(at("{cpu:.9}"), 6);
        assert_eq!(at("ab {my key}"), 5);
        let e = Format::parse("{:nope}").unwrap_err();
        assert!(
            e.to_string()
                .starts_with("format \"{:nope}\", character 3:")
        );
    }
}
