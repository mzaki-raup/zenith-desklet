//! One line of a log taken apart: its time, its level and what it says.

use std::borrow::Cow;

use regex_lite::Regex;
use zenith_core::loglevel::{self, Level};
use zenith_core::value::days_from_civil;

/// The longest line kept, in characters.
const MAX_LINE: usize = 1000;
/// The longest pattern, in characters.
pub(super) const MAX_PATTERN: usize = 256;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// When, in milliseconds since 1970-01-01 UTC.
    pub ms: i64,
    pub level: Option<Level>,
    /// Who said it, where the line tells.
    pub source: String,
    pub text: String,
}

/// How a source's lines are written.
#[derive(Clone, Debug)]
pub enum Format {
    Auto,
    Plain,
    Json,
    /// With the groups `time`, `level`, `source` and `message`, any of
    /// them.
    Pattern(Regex),
}

impl Format {
    pub fn new(text: &str) -> Result<Self, String> {
        Ok(match text {
            "auto" => Self::Auto,
            "plain" => Self::Plain,
            "json" => Self::Json,
            pattern => Self::Pattern(compile(pattern)?),
        })
    }
}

/// `pattern` compiled, or why it can't be.
pub(super) fn compile(pattern: &str) -> Result<Regex, String> {
    if pattern.chars().count() > MAX_PATTERN {
        return Err(format!(
            "the pattern is longer than {MAX_PATTERN} characters"
        ));
    }
    Regex::new(pattern).map_err(|e| format!("the pattern can't be read: {e}"))
}

/// Takes one source's lines apart, in the order they were written.
pub struct LineReader {
    format: Format,
    /// The time and level of the line before, for one that goes on from
    /// it.
    last: Option<(i64, Option<Level>)>,
}

impl LineReader {
    pub fn new(format: Format) -> Self {
        Self { format, last: None }
    }

    /// `raw` taken apart; `None` for an empty one. `now` is the time of a
    /// line that has none, and `offset_minutes` where a time that names no
    /// zone was written.
    pub fn read(&mut self, raw: &str, now: i64, offset_minutes: i32) -> Option<Line> {
        let raw = clean(raw);
        if raw.trim().is_empty() {
            return None;
        }
        let goes_on = raw.starts_with([' ', '\t']);
        let (ms, level, source, text) = match &self.format {
            Format::Plain => (None, None, String::new(), raw.into_owned()),
            Format::Json => json_line(&raw, offset_minutes)
                .unwrap_or_else(|| (None, None, String::new(), raw.into_owned())),
            Format::Pattern(pattern) => by_pattern(pattern, &raw, offset_minutes),
            Format::Auto => {
                json_line(&raw, offset_minutes).unwrap_or_else(|| auto(&raw, offset_minutes))
            }
        };
        let (ms, level) = match (ms, self.last) {
            (None, Some((last, was))) if goes_on => (last, level.or(was)),
            _ => (ms.unwrap_or(now), level),
        };
        self.last = Some((ms, level));
        Some(Line {
            ms,
            level,
            source,
            text,
        })
    }
}

type Parts = (Option<i64>, Option<Level>, String, String);

/// `raw` without ANSI colours and control characters, cut at
/// [`MAX_LINE`].
fn clean(raw: &str) -> Cow<'_, str> {
    let raw = raw.trim_end();
    if raw.len() <= MAX_LINE && !raw.contains(|c: char| c.is_control() && c != '\t') {
        return Cow::Borrowed(raw);
    }
    let mut out = String::with_capacity(raw.len().min(MAX_LINE * 4));
    let mut chars = raw.chars().peekable();
    let mut kept = 0;
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            match chars.next() {
                // A sequence ends with a letter or one of `@[\]^_{|}~`.
                Some('[') => while chars.next().is_some_and(|c| !('@'..='~').contains(&c)) {},
                // A title or a link ends with a bell or `ESC \`.
                Some(']') => {
                    while let Some(c) = chars.next() {
                        if c == '\u{7}' || (c == '\u{1b}' && chars.next_if_eq(&'\\').is_some()) {
                            break;
                        }
                    }
                }
                _ => {}
            }
        } else if c == '\t' || !c.is_control() {
            if kept == MAX_LINE {
                out.push('…');
                break;
            }
            out.push(c);
            kept += 1;
        }
    }
    Cow::Owned(out)
}

/// A time at the start, then a level, bracketed or not; or a level further
/// on, which stays in the text.
fn auto(raw: &str, offset_minutes: i32) -> Parts {
    let inner = raw.strip_prefix('[').unwrap_or(raw);
    let (ms, rest) = match time(inner, offset_minutes) {
        Some((ms, rest)) => (
            Some(ms),
            rest.trim_start_matches([']', ' ', '\t', ',', '-', '|']),
        ),
        None => (None, raw),
    };
    let word = rest.trim_start_matches(['[', '<', '(']);
    let end = word
        .find(|c: char| !c.is_ascii_alphabetic())
        .unwrap_or(word.len());
    let (first, after) = word.split_at(end);
    // "Error reading x" is a sentence: a bare word is a level only after a
    // time, before a colon, or in capitals.
    let marked = ms.is_some()
        || word.len() != rest.len()
        || after.starts_with(':')
        || first.chars().all(|c| c.is_ascii_uppercase());
    match Level::parse(first).filter(|_| marked) {
        Some(level) => {
            let text = after.trim_start_matches([']', '>', ')', ':', ' ', '\t', '-', '|']);
            (ms, Some(level), String::new(), text.to_owned())
        }
        None => (ms, level_within(rest), String::new(), rest.to_owned()),
    }
}

/// The level `text` names somewhere in it: in a field, or as a word written
/// as one. "All is fine" is a sentence, and must not be left out as a debug
/// line.
fn level_within(text: &str) -> Option<Level> {
    let marked = |(at, _): &(std::ops::Range<usize>, Level)| {
        let after = text.as_bytes().get(at.end);
        matches!(after, Some(b']' | b')' | b'|' | b':'))
            || text[at.clone()].bytes().all(|c| c.is_ascii_uppercase())
    };
    loglevel::assigned(text)
        .or_else(|| loglevel::words(text).find(marked))
        .map(|(_, level)| level)
}

fn by_pattern(pattern: &Regex, raw: &str, offset_minutes: i32) -> Parts {
    let Some(found) = pattern.captures(raw) else {
        return (None, None, String::new(), raw.to_owned());
    };
    let group = |name: &str| found.name(name).map(|m| m.as_str().trim());
    (
        group("time").and_then(|t| Some(time(t, offset_minutes)?.0)),
        group("level").and_then(Level::parse),
        group("source").unwrap_or_default().to_owned(),
        group("message").unwrap_or(raw).to_owned(),
    )
}

/// The ISO time `text` starts with (`2026-12-26T21:04:05.123+08:00`, a
/// space for the `T`, the fraction and the zone optional), and what
/// follows it.
fn time(text: &str, offset_minutes: i32) -> Option<(i64, &str)> {
    let b = text.as_bytes();
    let number = |from: usize, len: usize| -> Option<i64> {
        let digits = b.get(from..from + len)?;
        digits.iter().try_fold(0, |n, d| {
            d.is_ascii_digit().then(|| n * 10 + i64::from(d - b'0'))
        })
    };
    let at = |i: usize, c: u8| b.get(i) == Some(&c);
    let split = (at(4, b'-') && at(7, b'-')) || (at(4, b'/') && at(7, b'/'));
    if !split || !(at(10, b'T') || at(10, b' ')) || !at(13, b':') || !at(16, b':') {
        return None;
    }
    let (year, month, day) = (number(0, 4)?, number(5, 2)?, number(8, 2)?);
    let (hour, minute, second) = (number(11, 2)?, number(14, 2)?, number(17, 2)?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 {
        return None;
    }
    if second > 60 {
        return None;
    }
    let mut end = 19;
    let mut millis = 0;
    if at(end, b'.') || at(end, b',') {
        let mut place = 100;
        end += 1;
        while let Some(d) = b.get(end).filter(|d| d.is_ascii_digit()) {
            millis += i64::from(d - b'0') * place;
            place /= 10;
            end += 1;
        }
    }
    let mut east = i64::from(offset_minutes);
    if at(end, b'Z') {
        east = 0;
        end += 1;
    } else if let Some(sign) = b.get(end).filter(|c| matches!(c, b'+' | b'-')) {
        let minutes_at = if at(end + 3, b':') { end + 4 } else { end + 3 };
        if let (Some(h), Some(m)) = (number(end + 1, 2), number(minutes_at, 2)) {
            east = (h * 60 + m) * if *sign == b'-' { -1 } else { 1 };
            end = minutes_at + 2;
        }
    }
    let days = days_from_civil(year, month as u32, day as u32);
    let seconds = days * 86_400 + hour * 3600 + minute * 60 + second - east * 60;
    Some((seconds * 1000 + millis, &text[end..]))
}

/// A line that is one flat JSON object, by the names loggers use.
fn json_line(raw: &str, offset_minutes: i32) -> Option<Parts> {
    let fields = json_object(raw.trim())?;
    let find = |names: &[&str]| {
        names
            .iter()
            .find_map(|name| {
                fields
                    .iter()
                    .find(|(key, _)| key.eq_ignore_ascii_case(name))
            })
            .map(|(_, value)| value.as_str())
    };
    let ms = find(&["time", "timestamp", "ts", "@timestamp", "@t", "date"]).and_then(|t| {
        time(t, offset_minutes).map(|(ms, _)| ms).or_else(|| {
            // Seconds or milliseconds since 1970.
            let n: f64 = t.parse().ok().filter(|n: &f64| n.is_finite() && *n > 0.0)?;
            Some(if n < 1e11 { n * 1000.0 } else { n } as i64)
        })
    });
    let level = find(loglevel::KEYS)
        .or_else(|| find(&["@l"]))
        .and_then(|word| {
            Level::parse(word).or_else(|| match word.parse::<u32>().ok()? {
                // Pino's and bunyan's numbers.
                0..=19 => Some(Level::Trace),
                20..=29 => Some(Level::Debug),
                30..=39 => Some(Level::Info),
                40..=49 => Some(Level::Warn),
                50..=59 => Some(Level::Error),
                _ => Some(Level::Fatal),
            })
        });
    let text = find(&["message", "msg", "@m", "@mt", "text", "event"])?;
    Some((
        ms,
        level,
        find(&["logger", "source", "name", "target"])
            .unwrap_or_default()
            .to_owned(),
        clean(text).into_owned(),
    ))
}

/// The top level of a JSON object: each key with its text. What is nested
/// is passed over. `None` if it is not one whole object.
fn json_object(text: &str) -> Option<Vec<(String, String)>> {
    let mut rest = text.strip_prefix('{')?.trim_start();
    let mut fields = Vec::new();
    if let Some(after) = rest.strip_prefix('}') {
        return after.trim().is_empty().then_some(fields);
    }
    loop {
        let (key, after) = json_string(rest)?;
        rest = after.trim_start().strip_prefix(':')?.trim_start();
        let value;
        (value, rest) = json_value(rest)?;
        if let Some(value) = value {
            fields.push((key, value));
        }
        rest = rest.trim_start();
        match rest.strip_prefix(',') {
            Some(after) => rest = after.trim_start(),
            None => {
                let after = rest.strip_prefix('}')?;
                return after.trim().is_empty().then_some(fields);
            }
        }
    }
}

fn json_value(text: &str) -> Option<(Option<String>, &str)> {
    if text.starts_with('"') {
        let (value, rest) = json_string(text)?;
        return Some((Some(value), rest));
    }
    if text.starts_with(['{', '[']) {
        // Only its end matters; a count, so depth costs nothing.
        let mut depth = 0_usize;
        let mut rest = text;
        loop {
            match rest.chars().next()? {
                '"' => {
                    rest = json_string(rest)?.1;
                    continue;
                }
                '{' | '[' => depth += 1,
                '}' | ']' => depth -= 1,
                _ => {}
            }
            rest = &rest[rest.chars().next()?.len_utf8()..];
            if depth == 0 {
                return Some((None, rest));
            }
        }
    }
    let end = text.find([',', '}']).unwrap_or(text.len());
    let word = text[..end].trim();
    if word.is_empty() || word.contains(char::is_whitespace) {
        return None;
    }
    Some(((word != "null").then(|| word.to_owned()), &text[end..]))
}

/// The string `text` starts with, and what follows it.
fn json_string(text: &str) -> Option<(String, &str)> {
    let body = text.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = body.char_indices();
    while let Some((at, c)) = chars.next() {
        match c {
            '"' => return Some((out, &body[at + 1..])),
            '\\' => out.push(match chars.next()?.1 {
                'n' | 'r' | 't' => ' ',
                'b' | 'f' => continue,
                'u' => {
                    let mut hex = || {
                        let mut n = 0;
                        for _ in 0..4 {
                            n = n * 16 + chars.next()?.1.to_digit(16)?;
                        }
                        Some(n)
                    };
                    let first = hex()?;
                    if (0xD800..0xDC00).contains(&first) {
                        // The other half follows as another `\u`.
                        if chars.next()?.1 != '\\' || chars.next()?.1 != 'u' {
                            return None;
                        }
                        let mut second = 0;
                        for _ in 0..4 {
                            second = second * 16 + chars.next()?.1.to_digit(16)?;
                        }
                        let low = second.checked_sub(0xDC00).filter(|n| *n < 0x400)?;
                        char::from_u32(0x1_0000 + ((first - 0xD800) << 10) + low)?
                    } else {
                        char::from_u32(first)?
                    }
                }
                c => c,
            }),
            c => out.push(c),
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000_000;
    /// 2026-12-26T13:04:05Z.
    const THEN: i64 = 1_798_290_245_000;

    fn read(format: &str, raw: &str) -> Line {
        LineReader::new(Format::new(format).unwrap())
            .read(raw, NOW, 480)
            .unwrap()
    }

    #[test]
    fn auto_finds_the_time_and_the_level_logs_start_with() {
        for (raw, ms, level, text) in [
            (
                "2026-12-26T21:04:05.123+08:00 WARN  render slow",
                THEN + 123,
                Some(Level::Warn),
                "render slow",
            ),
            (
                "2026-12-26T13:04:05Z [error] gone",
                THEN,
                Some(Level::Error),
                "gone",
            ),
            // No zone: the PC's own.
            (
                "2026-12-26 21:04:05,5 INFO: up",
                THEN + 500,
                Some(Level::Info),
                "up",
            ),
            (
                "[2026-12-26 21:04:05] [Server thread/INFO]: hi",
                THEN,
                None,
                "[Server thread/INFO]: hi",
            ),
            (
                "2026/12/26 21:04:05 [notice] 1#1: start",
                THEN,
                Some(Level::Info),
                "1#1: start",
            ),
            (
                "ERROR no time here",
                NOW,
                Some(Level::Error),
                "no time here",
            ),
            ("warning: unused", NOW, Some(Level::Warn), "unused"),
            // A sentence, not a level.
            (
                "Error reading the file",
                NOW,
                None,
                "Error reading the file",
            ),
            ("just words", NOW, None, "just words"),
            ("all is fine now", NOW, None, "all is fine now"),
            // Further on: read, and left where it is.
            (
                "2026-12-26T13:04:05Z web[7]: level=error msg=x",
                THEN,
                Some(Level::Error),
                "web[7]: level=error msg=x",
            ),
            ("app [DBG] up", NOW, Some(Level::Debug), "app [DBG] up"),
            (
                "a.rs:4: error: no",
                NOW,
                Some(Level::Error),
                "a.rs:4: error: no",
            ),
            ("SEVERE: gone", NOW, Some(Level::Error), "gone"),
            ("2026-99-26 21:04:05 x", NOW, None, "2026-99-26 21:04:05 x"),
        ] {
            let line = read("auto", raw);
            assert_eq!(
                (line.ms, line.level, line.text.as_str()),
                (ms, level, text),
                "{raw}"
            );
        }
    }

    #[test]
    fn a_json_line_is_read_by_the_names_loggers_use() {
        let line = read(
            "auto",
            r#"{"time":"2026-12-26T13:04:05Z","level":"warn","logger":"db","x":{"a":["}",1]},"msg":"slow \"q\" \u00e9\ud83d\ude00\nnext"}"#,
        );
        assert_eq!((line.ms, line.level), (THEN, Some(Level::Warn)));
        assert_eq!(
            (line.source.as_str(), line.text.as_str()),
            ("db", "slow \"q\" é😀 next")
        );
        let pino = read("json", r#"{"level":50,"time":1798290245000,"msg":"down"}"#);
        assert_eq!((pino.ms, pino.level), (THEN, Some(Level::Error)));
        let python = read("json", r#"{"levelname":"CRITICAL","message":"x"}"#);
        assert_eq!(python.level, Some(Level::Fatal));
        // Not whole, or saying nothing: shown as it is.
        for raw in [
            r#"{"msg":"cut"#,
            r#"{"a":1}"#,
            r#"{"msg":"a"} b"#,
            "{",
            r#"{"a":[[["#,
        ] {
            assert_eq!(read("json", raw).text, raw);
        }
    }

    #[test]
    fn a_pattern_names_the_parts() {
        let line = read(
            r"^(?<time>\S+ \S+) (?<source>\w+)\((?<level>\w+)\) (?<message>.*)$",
            "2026-12-26 21:04:05 web(err) it broke",
        );
        assert_eq!((line.ms, line.level), (THEN, Some(Level::Error)));
        assert_eq!(
            (line.source.as_str(), line.text.as_str()),
            ("web", "it broke")
        );
        assert!(Format::new("(").is_err());
        assert!(Format::new(&"a".repeat(MAX_PATTERN + 1)).is_err());
    }

    #[test]
    fn a_line_that_goes_on_keeps_the_time_and_level_above_it() {
        let mut reader = LineReader::new(Format::Auto);
        reader.read("2026-12-26T13:04:05Z ERROR boom", NOW, 0);
        let more = reader.read("    at main.rs:4", NOW, 0).unwrap();
        assert_eq!((more.ms, more.level), (THEN, Some(Level::Error)));
        let next = reader.read("on its own", NOW, 0).unwrap();
        assert_eq!((next.ms, next.level), (NOW, None));
        assert!(reader.read("   \r", NOW, 0).is_none());
    }

    #[test]
    fn colours_and_control_characters_go_and_a_long_line_is_cut() {
        assert_eq!(
            read("plain", "\u{1b}[31;1mred\u{1b}[0m\u{7} x\r").text,
            "red x"
        );
        assert_eq!(read("plain", "\u{1b}]0;title\u{7}text").text, "text");
        let long = read("plain", &"é".repeat(5000)).text;
        assert_eq!(long.chars().count(), MAX_LINE + 1);
        assert!(long.ends_with('…'));
    }
}
