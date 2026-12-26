//! Several sources' lines as one, in time order, filtered and coloured.

use std::collections::VecDeque;
use std::sync::Arc;

use regex_lite::Regex;
use zenith_core::value::{Key, Table, Time, Value};
use zenith_core::widget::{Setting, Settings};

use super::Level;
use super::line::{Line, compile};
use super::{MAX_RULES, Source, color, text};

/// A text to look for, ignoring ASCII case, or a pattern.
#[derive(Clone, Debug)]
pub enum Matcher {
    /// In lower case.
    Text(String),
    Pattern(Regex),
}

impl Matcher {
    pub fn new(text: &str, pattern: bool) -> Result<Self, String> {
        if pattern {
            compile(text).map(Self::Pattern)
        } else {
            Ok(Self::Text(text.to_ascii_lowercase()))
        }
    }

    /// `lower` is `line` in lower case, made once for every text.
    fn finds(&self, line: &str, lower: &str) -> bool {
        match self {
            Self::Text(text) => lower.contains(text.as_str()),
            Self::Pattern(pattern) => pattern.is_match(line),
        }
    }
}

/// What to do with a line that matches.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    Include,
    Exclude,
    /// Draw it in this token.
    Color(String),
}

#[derive(Clone, Debug)]
pub struct Rule {
    matcher: Matcher,
    act: Act,
}

impl Rule {
    /// Reads `filters` (`highlight` false) or `highlights`; the error is
    /// for the user to read.
    pub fn read_all(list: Option<&Setting>, highlight: bool) -> Result<Vec<Self>, String> {
        let list = match list {
            None => return Ok(Vec::new()),
            Some(Setting::List(list)) => list,
            Some(_) => return Err("the rules must be a list".into()),
        };
        if list.len() > MAX_RULES {
            return Err(format!("there are more than {MAX_RULES} rules"));
        }
        list.iter()
            .map(|rule| match rule {
                Setting::Table(table) => Self::read(table, highlight),
                _ => Err("a rule must be a table".into()),
            })
            .collect()
    }

    fn read(table: &Settings, highlight: bool) -> Result<Self, String> {
        let words = text(table, "text")?.ok_or("a rule needs a text to look for")?;
        let pattern = matches!(table.get("pattern"), Some(Setting::Bool(true)));
        let act = if highlight {
            Act::Color(color(table, "crit")?)
        } else {
            match text(table, "kind")?.as_deref() {
                None | Some("include") => Act::Include,
                Some("exclude") => Act::Exclude,
                Some(other) => return Err(format!("{other} is not a kind of filter")),
            }
        };
        Ok(Self {
            matcher: Matcher::new(&words, pattern)?,
            act,
        })
    }
}

/// How the rows are given to the widget.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct View {
    /// The most lines kept.
    pub lines: usize,
}

struct Kept {
    ms: i64,
    source: usize,
    level: Option<Level>,
    text: String,
    color: Option<Arc<str>>,
}

/// The lines a widget shows.
pub struct Timeline {
    /// Each source's label, tag colour and least level.
    sources: Vec<(Arc<str>, Arc<str>, Option<Level>)>,
    filters: Vec<Rule>,
    highlights: Vec<Rule>,
    lines: usize,
    kept: VecDeque<Kept>,
}

/// The columns of [`Timeline::table`].
const COLUMNS: [&str; 6] = ["time", "level", "tag", "tag_color", "text", "color"];

impl Timeline {
    pub fn new(sources: &[Source], filters: Vec<Rule>, highlights: Vec<Rule>, view: View) -> Self {
        let lines = view.lines.clamp(1, Table::MAX_ROWS);
        Self {
            sources: sources
                .iter()
                .map(|s| (Arc::from(&*s.label), Arc::from(&*s.color), s.min_level))
                .collect(),
            filters,
            highlights,
            lines,
            kept: VecDeque::with_capacity(lines),
        }
    }

    /// Takes a line of the source numbered `source`; says whether it is
    /// shown.
    pub fn push(&mut self, source: usize, line: Line) -> bool {
        let Some((_, _, least)) = self.sources.get(source) else {
            return false;
        };
        // A line with no level counts as information.
        if least.is_some_and(|least| line.level.unwrap_or(Level::Info) < least) {
            return false;
        }
        let whole = if line.source.is_empty() {
            line.text
        } else {
            format!("{}: {}", line.source, line.text)
        };
        let lower = whole.to_ascii_lowercase();
        let (mut asked, mut included) = (false, false);
        for rule in &self.filters {
            let found = rule.matcher.finds(&whole, &lower);
            if rule.act == Act::Exclude {
                if found {
                    return false;
                }
            } else {
                asked = true;
                included |= found;
            }
        }
        if asked && !included {
            return false;
        }
        let color = self
            .highlights
            .iter()
            .find(|rule| rule.matcher.finds(&whole, &lower))
            .and_then(|rule| match &rule.act {
                Act::Color(color) => Some(Arc::from(&**color)),
                _ => None,
            });
        // Almost always the newest; after its equals, so those keep the
        // order they came in.
        let mut at = self.kept.len();
        while at > 0 && self.kept[at - 1].ms > line.ms {
            at -= 1;
        }
        if self.kept.len() == self.lines {
            if at == 0 {
                return false;
            }
            self.kept.pop_front();
            at -= 1;
        }
        self.kept.insert(
            at,
            Kept {
                ms: line.ms,
                source,
                level: line.level,
                text: whole,
                color,
            },
        );
        true
    }

    /// Its rows, oldest first.
    pub fn table(&self, offset_minutes: i32) -> Table {
        let text = |text: &str| Value::Text(Arc::from(text));
        Table {
            columns: COLUMNS.iter().map(|name| Key::from(*name)).collect(),
            rows: self
                .kept
                .iter()
                .map(|line| {
                    let (tag, tag_color, _) = &self.sources[line.source];
                    vec![
                        Value::Time(Time {
                            unix_ms: line.ms,
                            offset_minutes,
                        }),
                        text(line.level.map_or("", Level::name)),
                        Value::Text(Arc::clone(tag)),
                        Value::Text(Arc::clone(tag_color)),
                        text(&line.text),
                        Value::Text(line.color.clone().unwrap_or_else(|| Arc::from(""))),
                    ]
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::Kind;
    use super::*;

    fn source(label: &str, min_level: Option<Level>) -> Source {
        Source {
            kind: Kind::Zenith { category: None },
            label: label.into(),
            color: "accent".into(),
            min_level,
            format: "auto".into(),
        }
    }

    fn line(ms: i64, text: &str) -> Line {
        Line {
            ms,
            level: None,
            source: String::new(),
            text: text.into(),
        }
    }

    fn rules(rules: &[(&str, &str, bool)], highlight: bool) -> Vec<Rule> {
        let list = rules
            .iter()
            .map(|(kind, words, pattern)| {
                let key = if highlight { "color" } else { "kind" };
                Setting::Table(Settings::from([
                    (key.to_owned(), Setting::Text((*kind).into())),
                    ("text".to_owned(), Setting::Text((*words).into())),
                    ("pattern".to_owned(), Setting::Bool(*pattern)),
                ]))
            })
            .collect();
        Rule::read_all(Some(&Setting::List(list)), highlight).unwrap()
    }

    fn texts(timeline: &Timeline, column: &str) -> Vec<String> {
        let table = timeline.table(0);
        let at = table.column(column).unwrap();
        table
            .rows
            .iter()
            .map(|row| match &row[at] {
                Value::Text(text) => text.to_string(),
                other => format!("{other:?}"),
            })
            .collect()
    }

    #[test]
    fn two_sources_make_one_timeline_in_time_order() {
        let sources = [source("web", None), source("db", None)];
        let mut all = Timeline::new(&sources, Vec::new(), Vec::new(), View { lines: 4 });
        for (from, ms, text) in [(0, 10, "a"), (0, 30, "c"), (1, 20, "b"), (1, 30, "d")] {
            assert!(all.push(from, line(ms, text)));
        }
        assert_eq!(texts(&all, "text"), ["a", "b", "c", "d"]);
        assert_eq!(texts(&all, "tag"), ["web", "db", "web", "db"]);
        // Full: the oldest goes, and one older than everything is not kept.
        assert!(all.push(0, line(25, "between")));
        assert!(!all.push(0, line(1, "ancient")));
        assert_eq!(texts(&all, "text"), ["b", "between", "c", "d"]);
    }

    #[test]
    fn filters_and_the_least_level_leave_lines_out() {
        let sources = [source("web", Some(Level::Warn))];
        let filters = rules(
            &[
                ("include", "Disk", false),
                ("include", r"\b70\d\d\b", true),
                ("exclude", "ignore me", false),
            ],
            false,
        );
        let mut some = Timeline::new(&sources, filters, Vec::new(), View { lines: 10 });
        let at = |level, text: &str| Line {
            level,
            ..line(0, text)
        };
        assert!(some.push(0, at(Some(Level::Error), "the DISK is full")));
        assert!(some.push(0, at(Some(Level::Warn), "[7036] stopped")));
        assert!(!some.push(0, at(Some(Level::Warn), "nothing asked for")));
        assert!(!some.push(0, at(Some(Level::Warn), "disk, Ignore Me")));
        assert!(!some.push(0, at(Some(Level::Info), "disk but only info")));
        assert!(!some.push(0, at(None, "disk with no level")));
    }

    #[test]
    fn the_first_highlight_that_matches_colours_the_line() {
        let highlights = rules(
            &[("warn", "slow", false), ("crit", "^slow fail", true)],
            true,
        );
        let mut all = Timeline::new(
            &[source("web", None)],
            Vec::new(),
            highlights,
            View { lines: 10 },
        );
        for text in ["slow fail", "fine"] {
            all.push(0, line(0, text));
        }
        assert_eq!(texts(&all, "color"), ["warn", ""]);
    }

    #[test]
    fn a_rule_that_can_not_be_read_says_why() {
        let one = |pairs: &[(&str, Setting)]| {
            let table = pairs
                .iter()
                .map(|(k, v)| ((*k).to_owned(), v.clone()))
                .collect();
            Rule::read_all(Some(&Setting::List(vec![Setting::Table(table)])), false).unwrap_err()
        };
        assert!(one(&[]).contains("needs a text"));
        let bad = [
            ("text", Setting::Text("(".into())),
            ("pattern", Setting::Bool(true)),
        ];
        assert!(one(&bad).contains("pattern can't be read"));
        let many = vec![Setting::Table(Settings::new()); MAX_RULES + 1];
        assert!(Rule::read_all(Some(&Setting::List(many)), false).is_err());
    }
}
