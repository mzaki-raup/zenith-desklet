//! A round of a collection: its steps in order, every placeholder filled in
//! and every line coloured, as the rows a `terminal` element plays
//! (docs/specs/console-runner.md §5).

use std::collections::HashMap;
use std::fmt::Write;
use std::sync::Arc;

use zenith_core::value::{Key, Table, Value};

use super::{Collection, Say, Shade, Step};
use crate::code::{Open, random_from};

/// The time a round starts, as it is shown.
#[derive(Clone, Debug, Default)]
pub struct Now {
    pub time: String,
    pub date: String,
}

/// What a row is, as the `kind` column writes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    /// A command: `label` is the prompt before it, `seconds` the wait after
    /// it, less than 0 for the setting's.
    Command,
    Line,
    Progress,
    Spinner,
    Counter,
    Rain,
    Banner,
    Wait,
    /// The prompt, `label`, at the end of the round.
    End,
}

impl RowKind {
    fn id(self) -> &'static str {
        match self {
            Self::Command => "command",
            Self::Line => "",
            Self::Progress => "progress",
            Self::Spinner => "spinner",
            Self::Counter => "counter",
            Self::Rain => "rain",
            Self::Banner => "banner",
            Self::Wait => "wait",
            Self::End => "end",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub kind: RowKind,
    pub text: String,
    /// What each part of the text is, as a `code` element's are written.
    pub spans: String,
    pub shade: Shade,
    pub seconds: f32,
    pub from: f64,
    pub to: f64,
    /// The prompt before a command, or a spinner's last word.
    pub label: String,
}

impl Row {
    fn new(kind: RowKind, text: String) -> Self {
        Self {
            kind,
            text,
            spans: String::new(),
            shade: Shade::Plain,
            seconds: 0.0,
            from: 0.0,
            to: 0.0,
            label: String::new(),
        }
    }

    fn cells(&self) -> Vec<Value> {
        let text = |text: &str| Value::Text(Arc::from(text));
        vec![
            text(self.kind.id()),
            text(&self.text),
            text(&self.spans),
            text(self.shade.id()),
            Value::Number(f64::from(self.seconds)),
            Value::Number(self.from),
            Value::Number(self.to),
            text(&self.label),
        ]
    }
}

const NAMES: [&str; 8] = [
    "kind", "text", "spans", "color", "seconds", "from", "to", "label",
];

/// The columns of the table a `terminal` element is given.
pub fn columns() -> Vec<Key> {
    NAMES.iter().map(|name| Key::from(*name)).collect()
}

/// `rows` as that table.
pub fn table(rows: &[Row]) -> Table {
    Table {
        columns: columns(),
        rows: rows.iter().map(Row::cells).collect(),
    }
}

/// Made-up names of machines, all under names kept for examples.
const HOSTS: [&str; 16] = [
    "atlas", "borealis", "cobalt", "delta", "ember", "falcon", "granite", "harbour", "indigo",
    "jade", "kestrel", "lumen", "meridian", "nimbus", "onyx", "pelican",
];
const ENDS: [&str; 3] = ["example", "test", "invalid"];
/// The addresses kept for examples (RFC 5737).
const NETS: [&str; 3] = ["192.0.2", "198.51.100", "203.0.113"];
const PORTS: [u16; 10] = [22, 25, 53, 80, 443, 3306, 5432, 6379, 8080, 8443];

/// A placeholder: its name, and the numbers behind it.
fn placeholder(inside: &str) -> Option<(&str, Option<usize>)> {
    let mut parts = inside.split(':');
    let name = parts.next()?;
    let numbers: Vec<usize> = parts
        .map(|n| n.parse().ok().filter(|n| (1..=99).contains(n)))
        .collect::<Option<_>>()?;
    match (name, &numbers[..]) {
        ("user" | "host" | "time" | "date", []) => Some((name, None)),
        ("ip" | "name" | "port", [] | [_]) => Some((name, None)),
        // How many digits, and which one.
        ("number", [n @ 1..=15] | [n @ 1..=15, _]) => Some((name, Some(*n))),
        ("hex", [n @ 1..=64] | [n @ 1..=64, _]) => Some((name, Some(*n))),
        _ => None,
    }
}

/// `text` in parts: words as they are, and what stands in braces.
fn parts(text: &str, mut part: impl FnMut(Result<&str, &str>)) {
    let mut rest = text;
    while let Some(at) = rest.find('{') {
        part(Ok(&rest[..at]));
        rest = &rest[at + 1..];
        if let Some(after) = rest.strip_prefix('{') {
            part(Ok("{"));
            rest = after;
        } else if let Some(end) = rest.find('}') {
            part(Err(&rest[..end]));
            rest = &rest[end + 1..];
        } else {
            part(Err(rest));
            rest = "";
        }
    }
    part(Ok(rest));
}

/// The first thing in braces that is no placeholder.
pub(super) fn unknown(text: &str) -> Option<String> {
    let mut wrong = None;
    parts(text, |part| {
        if let Err(inside) = part
            && placeholder(inside).is_none()
        {
            wrong.get_or_insert_with(|| inside.to_owned());
        }
    });
    wrong
}

/// What the placeholders of a round stand for: made up when first asked for,
/// the same from then on.
struct Names<'a> {
    collection: &'a Collection,
    now: &'a Now,
    seed: u64,
    made: HashMap<String, String>,
}

impl Names<'_> {
    fn pick(&mut self, count: usize) -> usize {
        (random_from(&mut self.seed) % count.max(1) as u64) as usize
    }

    fn hex(&mut self, digits: usize) -> String {
        (0..digits)
            .filter_map(|_| char::from_digit(self.pick(16) as u32, 16))
            .collect()
    }

    fn make(&mut self, name: &str, digits: usize) -> String {
        match name {
            "ip" => {
                let net = NETS[self.pick(NETS.len())];
                format!("{net}.{}", 1 + self.pick(254))
            }
            "name" => {
                let host = HOSTS[self.pick(HOSTS.len())];
                format!("{host}.{}", ENDS[self.pick(ENDS.len())])
            }
            "port" => PORTS[self.pick(PORTS.len())].to_string(),
            "number" => {
                let mut number = (1 + self.pick(9)).to_string();
                for _ in 1..digits {
                    let _ = write!(number, "{}", self.pick(10));
                }
                number
            }
            _ => self.hex(digits),
        }
    }

    fn fill(&mut self, text: &str) -> String {
        let mut filled = String::with_capacity(text.len());
        parts(text, |part| match part {
            Ok(words) => filled.push_str(words),
            Err(inside) => match placeholder(inside) {
                Some(("user", _)) => filled.push_str(&self.collection.user),
                Some(("host", _)) => filled.push_str(&self.collection.host),
                Some(("time", _)) => filled.push_str(&self.now.time),
                Some(("date", _)) => filled.push_str(&self.now.date),
                Some((name, digits)) => {
                    if !self.made.contains_key(inside) {
                        let made = self.make(name, digits.unwrap_or(1));
                        self.made.insert(inside.to_owned(), made);
                    }
                    if let Some(made) = self.made.get(inside) {
                        filled.push_str(made);
                    }
                }
                // Refused when the file was read.
                None => {}
            },
        });
        filled
    }

    /// A line of code, which has braces of its own: only what is a
    /// placeholder is filled in.
    fn fill_code(&mut self, line: &str) -> String {
        let mut filled = String::with_capacity(line.len());
        let mut rest = line;
        while let Some(at) = rest.find('{') {
            filled.push_str(&rest[..at]);
            rest = &rest[at..];
            let end = rest.find('}').map_or(0, |end| end + 1);
            if end > 0 && placeholder(&rest[1..end - 1]).is_some() {
                filled.push_str(&self.fill(&rest[..end]));
                rest = &rest[end..];
            } else {
                filled.push('{');
                rest = &rest[1..];
            }
        }
        filled.push_str(rest);
        filled
    }
}

/// Mixes `all`, each order as likely as any other.
pub fn shuffle<T>(all: &mut [T], seed: &mut u64) {
    for n in (1..all.len()).rev() {
        let other = (random_from(seed) % (n as u64 + 1)) as usize;
        all.swap(n, other);
    }
}

/// The steps in the order they are played: those joined stay together.
fn order<'a>(steps: &'a [Step], shuffled: bool, seed: &mut u64) -> Vec<&'a Step> {
    let mut groups: Vec<Vec<&'a Step>> = Vec::new();
    for step in steps {
        match groups.last_mut() {
            Some(group) if step.joined => group.push(step),
            _ => groups.push(vec![step]),
        }
    }
    if shuffled {
        shuffle(&mut groups, seed);
    }
    groups.concat()
}

/// The rows of one round of `collection`; another `seed` gives other names
/// and another order.
pub fn round(collection: &Collection, shuffled: bool, now: &Now, seed: u64) -> Vec<Row> {
    let mut names = Names {
        collection,
        now,
        seed,
        made: HashMap::new(),
    };
    let steps = order(&collection.steps, shuffled, &mut names.seed);
    let mut rows = Vec::with_capacity(steps.len() * 8);
    for step in steps {
        let run = names.fill(&step.run);
        let mut row = Row::new(RowKind::Command, String::new());
        row.spans = command(&run);
        row.text = run;
        row.label = names.fill(&collection.prompt);
        row.seconds = step.wait.unwrap_or(-1.0);
        rows.push(row);
        for said in &step.answer {
            answer(said, &mut names, &mut rows);
        }
    }
    let mut end = Row::new(RowKind::End, String::new());
    end.label = names.fill(&collection.prompt);
    rows.push(end);
    rows
}

fn answer(said: &Say, names: &mut Names, rows: &mut Vec<Row>) {
    let timed = |kind, text, seconds| {
        let mut row = Row::new(kind, text);
        row.seconds = seconds;
        row
    };
    match said {
        Say::Line(text, shade) | Say::Banner(text, shade) => {
            let kind = match said {
                Say::Banner(..) => RowKind::Banner,
                _ => RowKind::Line,
            };
            let mut row = Row::new(kind, names.fill(text));
            row.shade = *shade;
            rows.push(row);
        }
        Say::Progress(label, seconds) => {
            rows.push(timed(RowKind::Progress, names.fill(label), *seconds));
        }
        Say::Spinner(label, seconds, done) => {
            let mut row = timed(RowKind::Spinner, names.fill(label), *seconds);
            row.label = names.fill(done);
            rows.push(row);
        }
        Say::Counter {
            label,
            from,
            to,
            seconds,
        } => {
            let mut row = timed(RowKind::Counter, names.fill(label), *seconds);
            (row.from, row.to) = (*from as f64, *to as f64);
            rows.push(row);
        }
        Say::Rain(seconds) => rows.push(timed(RowKind::Rain, String::new(), *seconds)),
        Say::Wait(seconds) => rows.push(timed(RowKind::Wait, String::new(), *seconds)),
        Say::Hex(lines) => {
            let mut at = names.pick(0xFFFF) * 16;
            for _ in 0..*lines {
                rows.push(dump(at, names));
                at += 16;
            }
        }
        Say::Table(cells) => {
            let cells: Vec<Vec<String>> = cells
                .iter()
                .map(|row| row.iter().map(|cell| names.fill(cell)).collect())
                .collect();
            let wide = |n: usize| {
                let cells = cells.iter().filter_map(|row| row.get(n));
                cells.map(|cell| cell.chars().count()).max().unwrap_or(0)
            };
            for (n, row) in cells.iter().enumerate() {
                let mut line = String::new();
                for (n, cell) in row.iter().enumerate() {
                    let _ = write!(line, "{cell:<0$}  ", wide(n));
                }
                let mut row = Row::new(RowKind::Line, line.trim_end().to_owned());
                // The first row says what the columns are.
                if n == 0 && cells.len() > 1 {
                    row.shade = Shade::Accent;
                }
                rows.push(row);
            }
        }
        Say::Code(lines, language) => {
            let mut open = Open::default();
            for line in lines {
                let line = names.fill_code(line);
                let mut row = Row::new(RowKind::Line, String::new());
                if let Some(language) = language {
                    for (len, class) in language.read(&line, &mut open) {
                        let _ = write!(row.spans, "{len}{}", class.code());
                    }
                }
                row.text = line;
                rows.push(row);
            }
        }
    }
}

/// A line of a hex dump of bytes nobody has.
fn dump(at: usize, names: &mut Names) -> Row {
    let bytes: [u8; 16] = std::array::from_fn(|_| names.pick(256) as u8);
    let mut text = format!("{at:08x}  ");
    let address = text.len();
    for byte in bytes {
        let _ = write!(text, "{byte:02x} ");
    }
    let middle = text.len() - address;
    text.push(' ');
    let sign = |byte: &u8| {
        let sign = char::from(*byte);
        if sign.is_ascii_graphic() { sign } else { '.' }
    };
    text.extend(bytes.iter().map(sign));
    let mut row = Row::new(RowKind::Line, text);
    row.spans = format!("{address}c{middle}n17s");
    row
}

/// What each part of a command is, for the eye.
fn command(line: &str) -> String {
    let mut spans = String::new();
    let mut push = |len: usize, class: char| {
        if len > 0 {
            let _ = write!(spans, "{len}{class}");
        }
    };
    // The next word is a command.
    let mut first = true;
    let mut rest = line;
    while let Some(c) = rest.chars().next() {
        let blank = rest.len() - rest.trim_start().len();
        if blank > 0 {
            push(blank, 'p');
            rest = &rest[blank..];
            continue;
        }
        if c == '"' || c == '\'' {
            let end = rest[1..].find(c).map_or(rest.len(), |end| end + 2);
            push(end, 's');
            (rest, first) = (&rest[end..], false);
            continue;
        }
        let marks = rest.len() - rest.trim_start_matches(['|', '&', ';', '>', '<']).len();
        if marks > 0 {
            push(marks, 'd');
            // What a file's name follows is no new command.
            first = !matches!(c, '>' | '<');
            rest = &rest[marks..];
            continue;
        }
        let end = rest
            .find(|c: char| c.is_whitespace() || "|&;<>\"'".contains(c))
            .unwrap_or(rest.len());
        let word = &rest[..end];
        let class = if first {
            'f'
        } else if word.starts_with('-') {
            'k'
        } else if word.chars().all(|c| c.is_ascii_digit()) {
            'n'
        } else if is_address(word) {
            'i'
        } else if word.contains('/') || word.starts_with('~') {
            't'
        } else {
            'p'
        };
        push(end, class);
        first = first && matches!(word, "sudo" | "time" | "watch" | "nohup");
        rest = &rest[end..];
    }
    spans
}

/// `192.0.2.7`, with a port, a network's size or a user's name or without,
/// or a machine's name kept for examples.
fn is_address(word: &str) -> bool {
    let word = word.rsplit('@').next().unwrap_or(word);
    let word = word.split([':', '/']).next().unwrap_or(word);
    let four = word.split('.').count() == 4 && word.split('.').all(|n| n.parse::<u8>().is_ok());
    let named = word
        .rsplit_once('.')
        .is_some_and(|(_, end)| ENDS.contains(&end));
    four || named
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::read;

    fn collection(steps: &str) -> Collection {
        let text = format!("format = 1\nname = \"T\"\nuser = \"neo\"\nhost = \"ship\"\n{steps}");
        read(&text).unwrap().0
    }

    fn played(steps: &str, shuffled: bool, seed: u64) -> Vec<Row> {
        let now = Now {
            time: "12:34:56".into(),
            date: "2026-12-29".into(),
        };
        round(&collection(steps), shuffled, &now, seed)
    }

    /// What each span of a row holds.
    fn cut(row: &Row) -> Vec<(char, &str)> {
        let (mut at, mut len) = (0, 0);
        let mut out = Vec::new();
        for c in row.spans.chars() {
            match c.to_digit(10) {
                Some(digit) => len = len * 10 + digit as usize,
                None => {
                    out.push((c, &row.text[at..at + len]));
                    (at, len) = (at + len, 0);
                }
            }
        }
        assert_eq!(at, row.text.len(), "the spans are as long as the text");
        out
    }

    #[test]
    fn a_placeholder_is_the_same_all_through_a_round_and_not_in_the_next() {
        let steps = r#"[[step]]
run = "ping {ip}"
answer = ["{ip} {ip:2} {name} {port} {number:4} {hex:8} {{x}", "{time} {date}"]"#;
        let rows = played(steps, false, 7);
        assert_eq!(rows[0].label, "neo@ship:~$ ");
        assert_eq!(rows[0].seconds, -1.0);
        let ip = rows[0].text.strip_prefix("ping ").unwrap();
        let words: Vec<&str> = rows[1].text.split(' ').collect();
        assert_eq!(words[0], ip);
        assert_ne!(words[1], ip);
        assert!(is_address(words[1]) && is_address(words[2]), "{words:?}");
        assert!(words[3].parse::<u16>().is_ok());
        assert_eq!((words[4].len(), words[5].len(), words[6]), (4, 8, "{x}"));
        assert_eq!(rows[2].text, "12:34:56 2026-12-29");
        assert_eq!(rows, played(steps, false, 7));
        assert_ne!(rows[1], played(steps, false, 8)[1]);
    }

    #[test]
    fn shuffled_steps_keep_those_joined_together_and_none_is_lost() {
        let steps: String = (0..12)
            .map(|n| format!("[[step]]\nrun = \"{n}\"\njoined = {}\n", n % 3 == 1))
            .collect();
        let runs = |shuffled, seed| -> Vec<usize> {
            let mut rows = played(&steps, shuffled, seed);
            // The prompt that is left standing.
            assert!(rows.pop().is_some_and(|row| row.kind == RowKind::End));
            rows.iter().map(|row| row.text.parse().unwrap()).collect()
        };
        let written: Vec<usize> = (0..12).collect();
        assert_eq!(runs(false, 3), written);
        assert!((1..9).any(|seed| runs(true, seed) != written));
        for seed in 1..9 {
            let mut order = runs(true, seed);
            for n in (1..12).step_by(3) {
                let at = order.iter().position(|step| *step == n).unwrap();
                assert_eq!(order[at - 1], n - 1);
            }
            order.sort_unstable();
            assert_eq!(order, written);
        }
    }

    #[test]
    fn a_command_is_coloured_by_its_parts() {
        let rows = played(
            "[[step]]\nrun = \"sudo scan -p 22 192.0.2.7 | grep 'a b' > /tmp/out\"",
            false,
            1,
        );
        let parts = cut(&rows[0]);
        let shown: Vec<_> = parts.iter().filter(|(c, _)| *c != 'p').copied().collect();
        assert_eq!(
            shown,
            [
                ('f', "sudo"),
                ('f', "scan"),
                ('k', "-p"),
                ('n', "22"),
                ('i', "192.0.2.7"),
                ('d', "|"),
                ('f', "grep"),
                ('s', "'a b'"),
                ('d', ">"),
                ('t', "/tmp/out"),
            ]
        );
    }

    #[test]
    fn dumps_tables_and_code_become_lines() {
        let rows = played(
            r#"[[step]]
run = "a"
answer = [
    { hex = 2 },
    { table = [["Port", "State"], ["22", "open"]] },
    { code = "let a = {{ {number:3} }; // {x", language = "rust" },
    { counter = "Left", from = 9, to = 0, seconds = 2 },
]"#,
            false,
            5,
        );
        assert_eq!(rows.len(), 8);
        assert_eq!(rows[7].kind, RowKind::End);
        assert_eq!(cut(&rows[1]).len(), 3);
        assert_eq!(rows[3].text, "Port  State");
        assert_eq!(rows[3].shade, Shade::Accent);
        assert_eq!(rows[4].text, "22    open");
        assert_eq!(cut(&rows[5])[0], ('k', "let"));
        // Braces of the code's own stay; what is a placeholder is filled in.
        let code = rows[5].text.strip_prefix("let a = {{ ").unwrap();
        let (number, rest) = code.split_at(3);
        assert!(number.parse::<u16>().is_ok(), "{code}");
        assert_eq!(rest, " }; // {x");
        assert_eq!((rows[6].from, rows[6].to, rows[6].seconds), (9.0, 0.0, 2.0));
        let table = table(&rows);
        assert!(
            table
                .rows
                .iter()
                .all(|row| row.len() == table.columns.len())
        );
    }

    #[test]
    fn a_command_with_an_open_quote_or_other_letters_is_no_trouble() {
        for run in ["echo 'open", "é ü -ñ 日本", "|||", "a'b'c", "x>"] {
            let rows = played(&format!("[[step]]\nrun = \"{run}\""), false, 1);
            cut(&rows[0]);
        }
    }
}
