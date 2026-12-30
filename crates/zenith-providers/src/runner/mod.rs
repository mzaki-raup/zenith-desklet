//! What a Console Runner plays (docs/specs/console-runner.md): a collection
//! of make-believe commands and their answers, read from TOML. It is text to
//! show: nothing in it is ever run, sent or looked up.

mod built_in;
mod round;

pub use built_in::{BUILT_IN, TEMPLATE};
pub use round::{Now, Row, RowKind, columns, round, shuffle, table};

use toml_edit::{Array, Document, Item, TableLike, Value as Toml};
use zenith_core::config::line_of;

use crate::code::Language;

const FORMAT: i64 = 1;
/// The largest file, in bytes.
pub const MAX_FILE: usize = 256 * 1024;
const MAX_STEPS: usize = 200;
/// The most lines of one answer.
const MAX_ANSWER: usize = 200;
/// The most rows of a round, with those a dump or a table becomes.
const MAX_ROWS: usize = 5_000;
/// The most characters of a line.
const MAX_LINE: usize = 500;
/// The longest a thing may take, in seconds.
const MAX_SECONDS: f64 = 60.0;
const PROMPT: &str = "{user}@{host}:~$ ";

/// What is wrong with a collection, and where.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("Line {line}: {message}")]
pub struct Mistake {
    pub line: usize,
    pub message: String,
}

/// The colour of an answer's line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shade {
    #[default]
    Plain,
    Good,
    Warn,
    Bad,
    Dim,
    Accent,
}

impl Shade {
    const ALL: [(&'static str, Self); 6] = [
        ("plain", Self::Plain),
        ("good", Self::Good),
        ("warn", Self::Warn),
        ("bad", Self::Bad),
        ("dim", Self::Dim),
        ("accent", Self::Accent),
    ];

    pub fn id(self) -> &'static str {
        let mut all = Self::ALL.iter();
        all.find(|(_, shade)| *shade == self)
            .map_or("plain", |(id, _)| id)
    }
}

/// One thing an answer shows. Its texts may hold placeholders.
#[derive(Clone, Debug, PartialEq)]
pub enum Say {
    Line(String, Shade),
    Progress(String, f32),
    /// What it says while it turns, how long, and the word at its end.
    Spinner(String, f32, String),
    Counter {
        label: String,
        from: i64,
        to: i64,
        seconds: f32,
    },
    /// So many lines of made-up bytes.
    Hex(usize),
    Table(Vec<Vec<String>>),
    Rain(f32),
    Banner(String, Shade),
    Code(Vec<String>, Option<&'static Language>),
    Wait(f32),
}

impl Say {
    /// How many rows it becomes.
    fn rows(&self) -> usize {
        match self {
            Self::Hex(lines) => *lines,
            Self::Table(rows) => rows.len(),
            Self::Code(lines, _) => lines.len(),
            _ => 1,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    /// It stays after the step before it in a shuffled round.
    pub joined: bool,
    pub run: String,
    /// Seconds before the answer, in place of the setting.
    pub wait: Option<f32>,
    pub answer: Vec<Say>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Collection {
    pub name: String,
    pub description: String,
    pub user: String,
    pub host: String,
    pub prompt: String,
    pub steps: Vec<Step>,
}

/// A table being read: every key asked for, so that the others can be told.
struct Reader<'a> {
    text: &'a str,
    table: &'a dyn TableLike,
    line: usize,
    used: Vec<&'static str>,
}

fn mistake<T>(line: usize, message: impl Into<String>) -> Result<T, Mistake> {
    Err(Mistake {
        line,
        message: message.into(),
    })
}

/// `text` as it is shown: on one line and not too long.
fn one_line(text: &str, line: usize) -> Result<String, Mistake> {
    let text = text.replace('\t', "    ");
    if text.chars().any(char::is_control) {
        return mistake(line, "a line can't hold a line break or a control sign");
    }
    if text.chars().count() > MAX_LINE {
        return mistake(line, format!("a line is longer than {MAX_LINE} characters"));
    }
    Ok(text)
}

/// The same, and every placeholder in it is one that there is.
fn shown(text: &str, line: usize) -> Result<String, Mistake> {
    let text = one_line(text, line)?;
    match round::unknown(&text) {
        Some(name) => mistake(
            line,
            format!("{{{name}}} is no placeholder; {{{{ shows a brace"),
        ),
        None => Ok(text),
    }
}

impl<'a> Reader<'a> {
    fn new(text: &'a str, table: &'a dyn TableLike, line: usize) -> Self {
        Self {
            text,
            table,
            line,
            used: Vec::new(),
        }
    }

    fn item(&mut self, key: &'static str) -> Option<(&'a Item, usize)> {
        self.used.push(key);
        let item = self.table.get(key)?;
        Some((item, line_of(self.text, item.span())))
    }

    fn text(&mut self, key: &'static str) -> Result<Option<(&'a str, usize)>, Mistake> {
        match self.item(key) {
            None => Ok(None),
            Some((item, line)) => match item.as_str() {
                Some(text) => Ok(Some((text, line))),
                None => mistake(line, format!("{key} must be text in quotes")),
            },
        }
    }

    /// A text on one line, or `default`.
    fn words(&mut self, key: &'static str, default: &str) -> Result<String, Mistake> {
        match self.text(key)? {
            Some((text, line)) => shown(text, line),
            None => Ok(default.to_owned()),
        }
    }

    fn whole(&mut self, key: &'static str) -> Result<Option<i64>, Mistake> {
        match self.item(key) {
            None => Ok(None),
            Some((item, line)) => match item.as_integer() {
                Some(n) => Ok(Some(n)),
                None => mistake(line, format!("{key} must be a whole number")),
            },
        }
    }

    fn seconds(&mut self, key: &'static str) -> Result<Option<f32>, Mistake> {
        let Some((item, line)) = self.item(key) else {
            return Ok(None);
        };
        let number = item
            .as_float()
            .or_else(|| item.as_integer().map(|n| n as f64));
        match number {
            Some(n) if (0.0..=MAX_SECONDS).contains(&n) => Ok(Some(n as f32)),
            _ => mistake(line, format!("{key} must be 0 to {MAX_SECONDS} seconds")),
        }
    }

    fn shade(&mut self) -> Result<Shade, Mistake> {
        let Some((id, line)) = self.text("color")? else {
            return Ok(Shade::Plain);
        };
        match Shade::ALL.iter().find(|(name, _)| *name == id) {
            Some((_, shade)) => Ok(*shade),
            None => mistake(line, "color must be plain, good, warn, bad, dim or accent"),
        }
    }

    /// What it was not asked for.
    fn rest(&self, warnings: &mut Vec<String>) {
        for (key, item) in self.table.iter() {
            if !self.used.contains(&key) {
                let line = line_of(self.text, item.span());
                warnings.push(format!("Line {line}: {key} is not known and does nothing"));
            }
        }
    }
}

/// Reads a collection; with it come warnings about what it has no use for.
pub fn read(text: &str) -> Result<(Collection, Vec<String>), Mistake> {
    if text.len() > MAX_FILE {
        return mistake(1, "the file is larger than 256 KB");
    }
    let doc = match Document::parse(text) {
        Ok(doc) => doc,
        Err(e) => return mistake(line_of(text, e.span()), e.message()),
    };
    let mut warnings = Vec::new();
    let mut top = Reader::new(text, doc.as_table(), 1);
    match top.item("format") {
        Some((item, _)) if item.as_integer() == Some(FORMAT) => {}
        Some((_, line)) => return mistake(line, "this Zenith reads format 1"),
        None => return mistake(1, "format = 1 is missing"),
    }
    let name = top.words("name", "")?;
    if name.trim().is_empty() {
        return mistake(1, "name is missing");
    }
    let mut collection = Collection {
        name,
        description: top.words("description", "")?,
        user: top.words("user", "root")?,
        host: top.words("host", "localhost")?,
        prompt: top.words("prompt", PROMPT)?,
        steps: Vec::new(),
    };
    let Some((steps, line)) = top.item("step") else {
        return mistake(1, "there is no [[step]]");
    };
    let Some(steps) = steps.as_array_of_tables() else {
        return mistake(line, "a step is written [[step]]");
    };
    if steps.len() > MAX_STEPS {
        return mistake(line, format!("there are more than {MAX_STEPS} steps"));
    }
    let mut rows = 0;
    for table in steps {
        let line = line_of(text, table.span());
        let step = step(Reader::new(text, table, line), &mut warnings)?;
        rows += 1 + step.answer.iter().map(Say::rows).sum::<usize>();
        if rows > MAX_ROWS {
            return mistake(
                line,
                format!("the collection shows more than {MAX_ROWS} lines"),
            );
        }
        collection.steps.push(step);
    }
    top.rest(&mut warnings);
    Ok((collection, warnings))
}

fn step(mut from: Reader, warnings: &mut Vec<String>) -> Result<Step, Mistake> {
    let run = match from.text("run")? {
        Some((text, line)) => shown(text, line)?,
        None => return mistake(from.line, "run is missing: the command that is typed"),
    };
    let joined = match from.item("joined") {
        None => false,
        Some((item, line)) => match item.as_bool() {
            Some(joined) => joined,
            None => return mistake(line, "joined must be true or false"),
        },
    };
    let wait = from.seconds("wait")?;
    let answer = match from.item("answer") {
        None => Vec::new(),
        Some((item, line)) => {
            let answer = if let Some(text) = item.as_str() {
                lines(text, line, shown)?
                    .into_iter()
                    .map(|text| Say::Line(text, Shade::Plain))
                    .collect()
            } else if let Some(list) = item.as_array() {
                let mut answer = Vec::with_capacity(list.len());
                for value in list {
                    answer.push(say(from.text, value, warnings)?);
                }
                answer
            } else {
                return mistake(line, "answer must be a list in [ ], or text");
            };
            if answer.len() > MAX_ANSWER {
                return mistake(line, format!("an answer has more than {MAX_ANSWER} lines"));
            }
            answer
        }
    };
    from.rest(warnings);
    Ok(Step {
        joined,
        run,
        wait,
        answer,
    })
}

/// The lines of a text of more than one, each checked by `check`. `line` is
/// where the text begins.
fn lines(
    text: &str,
    line: usize,
    check: fn(&str, usize) -> Result<String, Mistake>,
) -> Result<Vec<String>, Mistake> {
    text.lines()
        .enumerate()
        .map(|(n, text)| check(text, line + n))
        .collect()
}

/// One thing of an answer: a text, or a table named by the kind it is.
fn say(text: &str, value: &Toml, warnings: &mut Vec<String>) -> Result<Say, Mistake> {
    let line = line_of(text, value.span());
    if let Some(words) = value.as_str() {
        return Ok(Say::Line(shown(words, line)?, Shade::Plain));
    }
    let Some(table) = value.as_inline_table() else {
        return mistake(line, "an answer holds texts and { kind = ... }");
    };
    let mut from = Reader::new(text, table, line);
    const KINDS: [&str; 10] = [
        "text", "progress", "spinner", "counter", "hex", "table", "rain", "banner", "code", "wait",
    ];
    let mut kinds = KINDS.iter().filter(|kind| table.contains_key(kind));
    let (Some(kind), None) = (kinds.next(), kinds.next()) else {
        return mistake(line, format!("it must have one of {}", KINDS.join(", ")));
    };
    let said = match *kind {
        "text" => Say::Line(from.words("text", "")?, from.shade()?),
        "banner" => Say::Banner(from.words("banner", "")?, from.shade()?),
        "progress" => {
            let label = from.words("progress", "")?;
            Say::Progress(label, from.seconds("seconds")?.unwrap_or(3.0))
        }
        "spinner" => {
            let label = from.words("spinner", "")?;
            let seconds = from.seconds("seconds")?.unwrap_or(2.0);
            Say::Spinner(label, seconds, from.words("done", "done")?)
        }
        "counter" => Say::Counter {
            label: from.words("counter", "")?,
            from: from.whole("from")?.unwrap_or(0),
            to: from.whole("to")?.unwrap_or(100),
            seconds: from.seconds("seconds")?.unwrap_or(3.0),
        },
        "hex" => match from.whole("hex")? {
            Some(n @ 1..=200) => Say::Hex(n as usize),
            _ => return mistake(line, "hex must be 1 to 200 lines"),
        },
        "rain" => Say::Rain(from.seconds("rain")?.unwrap_or_default()),
        "wait" => Say::Wait(from.seconds("wait")?.unwrap_or_default()),
        "code" => {
            let (code, at) = from.text("code")?.unwrap_or_default();
            let code = lines(code, at, one_line)?;
            if code.is_empty() || code.len() > MAX_ANSWER {
                return mistake(at, format!("code must be 1 to {MAX_ANSWER} lines"));
            }
            let language = match from.text("language")? {
                None | Some(("plain", _)) => None,
                Some((id, line)) => match Language::by_id(id) {
                    Some(language) => Some(language),
                    None => return mistake(line, format!("{id} is no language Zenith colours")),
                },
            };
            Say::Code(code, language)
        }
        _ => match from.item("table") {
            Some((item, line)) => Say::Table(cells(text, item.as_array(), line)?),
            None => return mistake(line, "table is missing"),
        },
    };
    from.rest(warnings);
    Ok(said)
}

/// The rows of a table, each a list of texts.
fn cells(text: &str, rows: Option<&Array>, line: usize) -> Result<Vec<Vec<String>>, Mistake> {
    let wrong = "table must be rows of texts: [[\"a\", \"b\"], [\"c\", \"d\"]]";
    let Some(rows) = rows.filter(|rows| (1..=MAX_ANSWER).contains(&rows.len())) else {
        return mistake(line, wrong);
    };
    let mut all = Vec::with_capacity(rows.len());
    for row in rows {
        let line = line_of(text, row.span());
        let Some(row) = row.as_array().filter(|row| (1..=16).contains(&row.len())) else {
            return mistake(line, wrong);
        };
        let mut cells = Vec::with_capacity(row.len());
        for cell in row {
            match cell.as_str() {
                Some(cell) => cells.push(shown(cell, line)?),
                None => return mistake(line, wrong),
            }
        }
        all.push(cells);
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(steps: &str) -> String {
        format!("format = 1\nname = \"Test\"\n{steps}")
    }

    fn wrong(steps: &str) -> (usize, String) {
        let mistake = read(&with(steps)).unwrap_err();
        (mistake.line, mistake.message)
    }

    #[test]
    fn a_collection_with_every_kind_of_answer_is_read() {
        let text = with(
            r#"user = "neo"
[[step]]
run = "scan --fast {ip}"
answer = [
    "Looking at {ip}...",
    { text = "22/tcp open", color = "good" },
    { progress = "Ports", seconds = 1.5 },
    { spinner = "Thinking", done = "yes" },
    { counter = "Keys", from = 9, to = 1 },
    { hex = 4 },
    { table = [["a", "b"], ["c", "d"]] },
    { rain = 2 },
    { banner = "ACCESS GRANTED", color = "good" },
    { code = """
fn main() {
}""", language = "rust" },
    { wait = 0.5 },
]
[[step]]
joined = true
wait = 2
run = "ls"
answer = """
one
two"""
"#,
        );
        let (made, warnings) = read(&text).unwrap();
        assert_eq!(warnings, Vec::<String>::new());
        assert_eq!(
            (made.user.as_str(), made.host.as_str()),
            ("neo", "localhost")
        );
        assert_eq!(made.prompt, PROMPT);
        let [scan, ls] = &made.steps[..] else {
            panic!("two steps");
        };
        assert_eq!(scan.answer.len(), 11);
        assert_eq!(scan.answer[1], Say::Line("22/tcp open".into(), Shade::Good));
        assert_eq!(
            scan.answer[3],
            Say::Spinner("Thinking".into(), 2.0, "yes".into())
        );
        assert_eq!((ls.joined, ls.wait), (true, Some(2.0)));
        assert_eq!(ls.answer[1], Say::Line("two".into(), Shade::Plain));
    }

    #[test]
    fn a_mistake_says_its_line() {
        assert_eq!(
            read("name = \"x\"").unwrap_err().message,
            "format = 1 is missing"
        );
        assert_eq!(
            read("format = 2").unwrap_err().message,
            "this Zenith reads format 1"
        );
        // Not TOML at all.
        assert_eq!(wrong("[[step]]\nrun = ls").0, 4);
        assert_eq!(wrong("[[step]]\nanswer = []").0, 3);
        for (steps, line, part) in [
            ("[[step]]\nrun = \"a {nope}\"", 4, "{nope}"),
            ("[[step]]\nrun = 4", 4, "text in quotes"),
            ("[[step]]\nrun = \"a\"\nwait = 61", 5, "0 to 60"),
            (
                "[[step]]\nrun = \"a\"\nanswer = [\n\"b\",\n{ text = \"c\", color = \"pink\" }]",
                7,
                "color must be",
            ),
            (
                "[[step]]\nrun = \"a\"\nanswer = [{ sound = 1 }]",
                5,
                "one of",
            ),
            ("[[step]]\nrun = \"a\"\nanswer = [{ hex = 201 }]", 5, "200"),
            ("[[step]]\nrun = \"a\\nb\"", 4, "line break"),
        ] {
            let (at, message) = wrong(steps);
            assert_eq!(at, line, "{message}");
            assert!(message.contains(part), "{message}");
        }
    }

    #[test]
    fn what_is_too_large_is_refused() {
        assert!(read(&" ".repeat(MAX_FILE + 1)).is_err());
        let many = "[[step]]\nrun = \"a\"\n";
        assert!(wrong(&many.repeat(201)).1.contains("200 steps"));
        assert!(
            wrong(&format!("[[step]]\nrun = \"{}\"", "a".repeat(501)))
                .1
                .contains("500")
        );
        // Few words can stand for many lines.
        let dumps = "[[step]]\nrun = \"a\"\nanswer = [{ hex = 200 }]\n";
        assert!(wrong(&dumps.repeat(30)).1.contains("5000 lines"));
    }

    #[test]
    fn an_unknown_key_is_a_warning() {
        let (_, warnings) = read(&with("sound = true\n[[step]]\nrun = \"a\"\nloud = 1")).unwrap();
        assert_eq!(
            warnings,
            [
                "Line 6: loud is not known and does nothing",
                "Line 3: sound is not known and does nothing",
            ]
        );
    }
}
