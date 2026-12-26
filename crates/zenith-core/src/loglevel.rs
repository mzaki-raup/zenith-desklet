//! The levels log lines have, every spelling of them, and where the level's
//! word stands in a line. The one list: the log reader and the console
//! element both use it. The spellings and the places are HyperStack's
//! (docs/specs/elements.md §4.15).

use std::ops::Range;

/// How serious a line is, least first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
    Fatal,
}

const ALIASES: &[(&str, Level)] = &[
    ("trace", Level::Trace),
    ("trc", Level::Trace),
    ("verbose", Level::Trace),
    ("finest", Level::Trace),
    ("debug", Level::Debug),
    ("dbg", Level::Debug),
    ("finer", Level::Debug),
    ("fine", Level::Debug),
    ("information", Level::Info),
    ("info", Level::Info),
    ("inf", Level::Info),
    ("notice", Level::Info),
    ("warning", Level::Warn),
    ("warn", Level::Warn),
    ("wrn", Level::Warn),
    ("error", Level::Error),
    ("err", Level::Error),
    ("severe", Level::Error),
    ("critical", Level::Fatal),
    ("crit", Level::Fatal),
    ("emergency", Level::Fatal),
    ("emerg", Level::Fatal),
    ("fatal", Level::Fatal),
    ("panic", Level::Fatal),
    ("alert", Level::Fatal),
];

/// The names of a field that holds a level.
pub const KEYS: &[&str] = &[
    "level",
    "lvl",
    "severity",
    "loglevel",
    "log_level",
    "levelname",
];

impl Level {
    /// A level by any of its spellings, in any case, or by syslog's number
    /// (0 to 7).
    pub fn parse(word: &str) -> Option<Self> {
        let known = |(name, _): &&(&str, Level)| word.eq_ignore_ascii_case(name);
        if let Some((_, level)) = ALIASES.iter().find(known) {
            return Some(*level);
        }
        Some(match word {
            "7" => Self::Trace,
            "6" => Self::Debug,
            "5" => Self::Info,
            "4" => Self::Warn,
            "3" => Self::Error,
            "0" | "1" | "2" => Self::Fatal,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Trace => "trace",
            Self::Debug => "debug",
            Self::Info => "info",
            Self::Warn => "warn",
            Self::Error => "error",
            Self::Fatal => "fatal",
        }
    }
}

/// The level a field names in `text` (`level=info`, `"severity": "warn"`),
/// and where its word is.
pub fn assigned(text: &str) -> Option<(Range<usize>, Level)> {
    let b = text.as_bytes();
    let skip = |mut at: usize, any: &[u8]| {
        while b.get(at).is_some_and(|c| any.contains(c)) {
            at += 1;
        }
        at
    };
    (0..b.len()).find_map(|start| {
        KEYS.iter().find_map(|key| {
            let end = start + key.len();
            if !b.get(start..end)?.eq_ignore_ascii_case(key.as_bytes()) {
                return None;
            }
            let sign = skip(end, b"\"' \t");
            if !matches!(b.get(sign), Some(b':' | b'=')) {
                return None;
            }
            let from = skip(sign + 1, b"\"' \t");
            let word = from..letters_end(b, from);
            Some((word.clone(), Level::parse(text.get(word)?)?))
        })
    })
}

/// Every word of `text` that is a level's spelling and stands on its own:
/// between spaces, brackets, bars and colons.
pub fn words(text: &str) -> impl Iterator<Item = (Range<usize>, Level)> + '_ {
    let b = text.as_bytes();
    let mut at = 0;
    std::iter::from_fn(move || {
        while at < b.len() {
            let start = at;
            at = letters_end(b, start);
            if at == start {
                at += 1;
                continue;
            }
            let before = start == 0 || b[start - 1].is_ascii_whitespace() || {
                matches!(b[start - 1], b'[' | b'(' | b'|' | b':')
            };
            let after = at == b.len() || b[at].is_ascii_whitespace() || {
                matches!(b[at], b']' | b')' | b'|' | b':')
            };
            if before
                && after
                && let Some(level) = Level::parse(&text[start..at])
            {
                return Some((start..at, level));
            }
        }
        None
    })
}

/// The level's word in `text`: the one a field names, else the first that
/// stands on its own. With `known`, the line's level where that was read
/// already, only a word that says the same.
pub fn find(text: &str, known: Option<Level>) -> Option<(Range<usize>, Level)> {
    match known {
        Some(known) => words(text)
            .find(|(_, level)| *level == known)
            .or_else(|| assigned(text).filter(|(_, level)| *level == known)),
        None => assigned(text).or_else(|| words(text).next()),
    }
}

/// Where the run of ASCII letters that starts at `from` ends.
fn letters_end(b: &[u8], from: usize) -> usize {
    let rest = b.get(from..).unwrap_or_default();
    from + rest.iter().take_while(|c| c.is_ascii_alphabetic()).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_spelling_is_its_level_in_any_case_and_found_in_a_line() {
        for (name, level) in ALIASES {
            for word in [(*name).to_owned(), name.to_ascii_uppercase()] {
                assert_eq!(Level::parse(&word), Some(*level), "{word}");
                let line = format!("12:00 [{word}] é x");
                let (at, found) = find(&line, None).unwrap();
                assert_eq!((&line[at], found), (word.as_str(), *level));
            }
        }
        assert_eq!(Level::parse("3"), Some(Level::Error));
        assert_eq!(Level::parse("water"), None);
        assert!(Level::Fatal > Level::Error && Level::Debug > Level::Trace);
    }

    #[test]
    fn the_level_s_word_is_found_wherever_a_line_writes_it() {
        for (line, word, level) in [
            (r#"time="..." level=info msg="up""#, "info", Level::Info),
            (r#"{"level":"error","msg":"x"}"#, "error", Level::Error),
            ("ts=1 lvl=dbg msg=x", "dbg", Level::Debug),
            ("severity: CRITICAL something", "CRITICAL", Level::Fatal),
            ("{'levelname': 'WARNING'}", "WARNING", Level::Warn),
            ("LOG_LEVEL=trc", "trc", Level::Trace),
            ("09:00:01 WARN OrderSvc slow", "WARN", Level::Warn),
            ("a|ERR|b", "ERR", Level::Error),
            // The field wins over a word elsewhere.
            ("ERROR was logged level=info", "info", Level::Info),
        ] {
            let (at, found) = find(line, None).unwrap_or_else(|| panic!("no level in {line}"));
            assert_eq!((&line[at], found), (word, level), "{line}");
        }
        for line in [
            "",
            "levels of water",
            "/error/404",
            "level=",
            "errors: 2",
            "éerror",
        ] {
            assert_eq!(find(line, None), None, "{line}");
        }
    }

    #[test]
    fn a_line_whose_level_is_known_has_only_that_level_s_word_found() {
        let line = "info retrying after an error";
        assert_eq!(find(line, Some(Level::Info)), Some((0..4, Level::Info)));
        assert_eq!(find("after an error", Some(Level::Info)), None);
    }
}
