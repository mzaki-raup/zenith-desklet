//! What a Code Scroller plays (docs/specs/code-scroller.md §3): files, a
//! folder of them, pasted text or the sample, a line at a time and never a
//! whole file at once.

mod lang;

use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Cursor, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use zenith_core::value::{Key, Value};
use zenith_core::widget::{Setting, Settings};

pub use lang::{Class, Language, Open};

use crate::logs::{absolute, matches};

const SAMPLE: &str = include_str!("sample.rs.txt");
/// The longest line shown, in characters.
const MAX_LINE: usize = 1000;
/// The longest line read whole, in bytes; the rest is lines of its own.
const LONGEST: usize = 64 * 1024;
/// How much of a file says whether it is text, and in what language.
const HEAD: usize = 8 * 1024;
/// The most files of one folder, and how deep they are looked for.
const MAX_FILES: usize = 5000;
const MAX_DEPTH: usize = 16;
/// The largest file whose lines are counted for a random start.
const COUNTED: u64 = 64 * 1024 * 1024;
/// Blank lines between one pass and the next.
const GAP: usize = 3;
/// The longest pasted text, in bytes.
pub const MAX_TEXT: usize = 48 * 1024;

/// Where the text comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Sample,
    /// Pasted text: the name of its file in `widgets/`.
    Text(String),
    File(PathBuf),
    Folder {
        path: PathBuf,
        /// Lower-case patterns with `;` between them.
        pattern: String,
        recursive: bool,
        random: bool,
    },
}

impl Source {
    /// Reads an instance's `source`; without one, the sample.
    pub fn read(settings: &Settings) -> Result<Self, String> {
        let table = match settings.get("source") {
            None => return Ok(Self::Sample),
            Some(Setting::Table(table)) => table,
            Some(_) => return Err("source must be a table".into()),
        };
        let text = |key: &str| match table.get(key) {
            Some(Setting::Text(text)) if !text.trim().is_empty() => Ok(text.trim()),
            _ => Err(format!("the source needs {key}")),
        };
        let on = |key: &str| table.get(key) == Some(&Setting::Bool(true));
        let path = || absolute(text("path")?.to_owned()).map(PathBuf::from);
        match text("kind")? {
            "sample" => Ok(Self::Sample),
            "text" => {
                let name = text("file")?;
                let hash = name.strip_suffix(".txt").unwrap_or_default();
                if hash.len() == 16 && hash.bytes().all(|b| b.is_ascii_hexdigit()) {
                    Ok(Self::Text(name.to_owned()))
                } else {
                    Err("file is not the name of a pasted text".into())
                }
            }
            "file" => Ok(Self::File(path()?)),
            "folder" => Ok(Self::Folder {
                path: path()?,
                pattern: text("pattern").unwrap_or("*").to_lowercase(),
                recursive: on("recursive"),
                random: on("random"),
            }),
            other => Err(format!("{other} is not a kind of source")),
        }
    }

    /// What its approval is kept under: a Log Scroller's name for the same
    /// file or folder. `None` needs none.
    pub fn identity(&self) -> Option<String> {
        match self {
            Self::Sample | Self::Text(_) => None,
            Self::File(path) => Some(format!("file:{}", path.display())),
            Self::Folder {
                path,
                pattern,
                recursive,
                ..
            } => {
                let deep = if *recursive { "**/" } else { "" };
                Some(format!("folder:{}|{deep}{pattern}", path.display()))
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Hex {
    #[default]
    Auto,
    Always,
    Never,
}

/// Where a place in the text is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Place {
    /// The file's path inside the folder; empty for the only one.
    pub file: String,
    pub byte: u64,
    /// The line's number, from 1; 0 when it is not known.
    pub line: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Start {
    Top,
    Random,
    At(Place),
}

/// How it is read.
#[derive(Clone, Debug)]
pub struct Options {
    pub start: Start,
    pub once: bool,
    pub hex: Hex,
    /// `None` finds it; `Some(None)` is plain text.
    pub language: Option<Option<&'static Language>>,
    pub tab: usize,
    /// What a random start and a random order come from.
    pub seed: u64,
}

/// What a row is, as the `kind` column writes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    Line,
    /// A file's name, before its lines.
    Header,
    /// Something Zenith has to say.
    Note,
    /// Nothing comes after it.
    End,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub kind: RowKind,
    pub number: Option<u64>,
    pub text: String,
    pub spans: Vec<(usize, Class)>,
    pub place: Place,
}

impl Row {
    /// One that is not a line of a text.
    pub fn plain(kind: RowKind, text: impl Into<String>) -> Self {
        Self {
            kind,
            number: None,
            text: text.into(),
            spans: Vec::new(),
            place: Place::default(),
        }
    }

    /// Its cells, for [`COLUMNS`], as the row numbered `seq`.
    pub fn cells(&self, seq: u64) -> Vec<Value> {
        let mut spans = String::new();
        for (len, class) in &self.spans {
            spans.push_str(&len.to_string());
            spans.push(class.code());
        }
        let kind = match self.kind {
            RowKind::Line => "",
            RowKind::Header => "header",
            RowKind::Note => "note",
            RowKind::End => "end",
        };
        vec![
            Value::Number(seq as f64),
            match self.number {
                Some(n) => Value::Number(n as f64),
                None => Value::Text(Arc::from("")),
            },
            Value::Text(Arc::from(self.text.as_str())),
            Value::Text(Arc::from(spans)),
            Value::Text(Arc::from(kind)),
        ]
    }
}

const NAMES: [&str; 5] = ["seq", "number", "text", "spans", "kind"];

/// The columns of the table a `code` element is given.
pub fn columns() -> Vec<Key> {
    NAMES.iter().map(|name| Key::from(*name)).collect()
}

/// The sample's rows, as the pictures of a widget show them.
pub fn sample(lines: usize) -> Vec<Row> {
    let options = Options {
        start: Start::Top,
        once: true,
        hex: Hex::Never,
        language: None,
        tab: 4,
        seed: 1,
    };
    let mut player = Player::new(Source::Sample, options, PathBuf::new());
    std::iter::from_fn(|| player.next_row())
        .take(lines)
        .collect()
}

/// Bytes of a text, from a file or from memory.
trait Input: BufRead + Seek + Send {}
impl<T: BufRead + Seek + Send> Input for T {}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Encoding {
    Utf8,
    Utf16 {
        big: bool,
    },
    /// Not text: shown as a hex dump.
    Hex,
}

/// One text being read.
struct Reading {
    input: Box<dyn Input>,
    encoding: Encoding,
    language: Option<&'static Language>,
    open: Open,
    file: String,
    byte: u64,
    /// The number of the next line; `None` when nobody counted.
    line: Option<u64>,
}

/// Plays a [`Source`] row by row.
pub struct Player {
    source: Source,
    options: Options,
    /// Where pasted texts are.
    texts: PathBuf,
    /// The files of this pass still to come, the next one last.
    files: Vec<(PathBuf, String)>,
    reading: Option<Reading>,
    /// Rows made and not given yet, the next one last.
    ready: Vec<Row>,
    passes: u64,
    /// This pass gave a line.
    said: bool,
    ended: bool,
}

impl Player {
    pub fn new(source: Source, options: Options, texts: PathBuf) -> Self {
        Self {
            source,
            options,
            texts,
            files: Vec::new(),
            reading: None,
            ready: Vec::new(),
            passes: 0,
            said: false,
            ended: false,
        }
    }

    /// The next row; `None` once an [`RowKind::End`] was given.
    pub fn next_row(&mut self) -> Option<Row> {
        loop {
            if let Some(row) = self.ready.pop() {
                self.ended |= row.kind == RowKind::End;
                return Some(row);
            }
            if self.ended {
                return None;
            }
            if let Some(reading) = &mut self.reading {
                match reading.next_row(self.options.tab) {
                    Ok(Some(row)) => {
                        self.said = true;
                        return Some(row);
                    }
                    Ok(None) => self.reading = None,
                    Err(e) => {
                        self.reading = None;
                        self.ready.push(Row::plain(RowKind::Note, unreadable(&e)));
                    }
                }
                continue;
            }
            match self.files.pop() {
                Some((path, name)) => self.open(&path, name),
                None if self.passes == 0 => self.begin(),
                None => self.over(),
            }
        }
    }

    /// The end of a pass: another one, or the end.
    fn over(&mut self) {
        if self.said && !self.options.once {
            // Given in turn, and then the next pass begins.
            let blank = Row::plain(RowKind::Line, "");
            self.begin();
            self.ready.extend(std::iter::repeat_n(blank, GAP));
        } else {
            let text = match (self.said, &self.source) {
                (true, _) => "-- end of file --",
                (false, Source::Folder { .. }) => "-- no file to show --",
                (false, _) => "-- nothing to show --",
            };
            self.ready.push(Row::plain(RowKind::End, text));
        }
    }

    fn begin(&mut self) {
        self.passes += 1;
        self.said = false;
        self.files = match &self.source {
            Source::Sample => vec![(PathBuf::new(), String::new())],
            Source::Text(name) => vec![(self.texts.join(name), String::new())],
            Source::File(path) => vec![(path.clone(), String::new())],
            Source::Folder {
                path,
                pattern,
                recursive,
                random,
            } => {
                let mut found = Vec::new();
                if let Err(e) = list(path, "", pattern, *recursive, 0, &mut found) {
                    self.ready.push(Row::plain(RowKind::Note, unreadable(&e)));
                }
                found.sort_by_cached_key(|(_, name)| name.to_lowercase());
                if *random {
                    let mut seed = self.options.seed.wrapping_add(self.passes);
                    for i in (1..found.len()).rev() {
                        found.swap(i, (random_from(&mut seed) % (i as u64 + 1)) as usize);
                    }
                }
                found.reverse();
                found
            }
        };
        if self.passes > 1 {
            return;
        }
        // Where the first pass starts: at a file, for a folder.
        let at = match &self.options.start {
            Start::At(place) => self.files.iter().position(|(_, name)| *name == place.file),
            Start::Random if self.files.len() > 1 => {
                let mut seed = self.options.seed;
                Some((random_from(&mut seed) % self.files.len() as u64) as usize)
            }
            _ => None,
        };
        if let Some(at) = at {
            self.files.truncate(at + 1);
        }
    }

    fn open(&mut self, path: &Path, name: String) {
        // Only the first file of the first pass starts anywhere else.
        let start = if self.passes == 1 && !self.said {
            std::mem::replace(&mut self.options.start, Start::Top)
        } else {
            Start::Top
        };
        let folder = matches!(self.source, Source::Folder { .. });
        if folder {
            let mut header = Row::plain(RowKind::Header, name.clone());
            header.place.file.clone_from(&name);
            self.ready.push(header);
        }
        match Reading::open(&self.source, path, name, &self.options, start) {
            Ok(Some(reading)) => self.reading = Some(reading),
            Ok(None) if folder => {
                // Passed over, and its name with it.
                self.ready.pop();
            }
            Ok(None) => self
                .ready
                .push(Row::plain(RowKind::Note, "Not a text file")),
            Err(e) if folder => {
                self.ready
                    .insert(0, Row::plain(RowKind::Note, unreadable(&e)));
            }
            Err(e) => self.ready.push(Row::plain(RowKind::Note, unreadable(&e))),
        }
    }
}

/// Why it could not be read, without its path.
fn unreadable(e: &io::Error) -> String {
    match e.kind() {
        io::ErrorKind::NotFound => "The file or folder is not there".into(),
        io::ErrorKind::PermissionDenied => "Windows does not allow this to be read".into(),
        _ => format!("It could not be read: {e}"),
    }
}

/// xorshift: enough to pick a line by.
pub(crate) fn random_from(seed: &mut u64) -> u64 {
    let mut x = *seed | 1;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *seed = x;
    x >> 8
}

/// The files under `folder` that `pattern` names, by their path in it.
/// Links are not followed.
fn list(
    folder: &Path,
    inside: &str,
    pattern: &str,
    recursive: bool,
    depth: usize,
    out: &mut Vec<(PathBuf, String)>,
) -> io::Result<()> {
    for entry in fs::read_dir(folder)?.filter_map(Result::ok) {
        if out.len() >= MAX_FILES {
            break;
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let own = entry.file_name().to_string_lossy().into_owned();
        let name = if inside.is_empty() {
            own.clone()
        } else {
            format!("{inside}/{own}")
        };
        if kind.is_dir() {
            if recursive && depth < MAX_DEPTH {
                // One that can't be read is passed over.
                let _ = list(&entry.path(), &name, pattern, true, depth + 1, out);
            }
        } else if kind.is_file() {
            let own = own.to_lowercase();
            if pattern.split(';').any(|p| matches(p.trim(), &own)) {
                out.push((entry.path(), name));
            }
        }
    }
    Ok(())
}

/// Whether a file that starts with `head` is not text.
fn is_binary(head: &[u8]) -> bool {
    const MAGIC: &[&[u8]] = &[
        b"%PDF-",
        b"\x89PNG",
        b"\xFF\xD8\xFF",
        b"PK\x03\x04",
        b"GIF8",
        b"\x1F\x8B",
    ];
    head.contains(&0) || MAGIC.iter().any(|magic| head.starts_with(magic))
}

impl Reading {
    /// `None` for one that is not text, when those are not shown.
    fn open(
        source: &Source,
        path: &Path,
        name: String,
        options: &Options,
        start: Start,
    ) -> io::Result<Option<Self>> {
        let mut input: Box<dyn Input> = if *source == Source::Sample {
            Box::new(Cursor::new(SAMPLE.as_bytes()))
        } else {
            let file = File::open(path)?;
            if !file.metadata()?.is_file() {
                return Err(io::Error::other("it is not a file"));
            }
            Box::new(BufReader::new(file))
        };
        let mut head = Vec::with_capacity(HEAD);
        (&mut input).take(HEAD as u64).read_to_end(&mut head)?;
        let (mut encoding, mut from) = match head.as_slice() {
            [0xFF, 0xFE, ..] => (Encoding::Utf16 { big: false }, 2),
            [0xFE, 0xFF, ..] => (Encoding::Utf16 { big: true }, 2),
            [0xEF, 0xBB, 0xBF, ..] => (Encoding::Utf8, 3),
            _ => (Encoding::Utf8, 0),
        };
        let binary = encoding == Encoding::Utf8 && is_binary(&head);
        if binary && options.hex == Hex::Never {
            return Ok(None);
        }
        if binary || options.hex == Hex::Always {
            (encoding, from) = (Encoding::Hex, 0);
        }
        let language = options.language.unwrap_or_else(|| {
            let file = match source {
                Source::Sample => Some("sample.rs".into()),
                Source::Text(_) => None,
                _ => path.file_name().map(|n| n.to_string_lossy()),
            };
            let by_name = file.and_then(|file| Language::of_file(&file));
            by_name.or_else(|| {
                let text = decode(&head[(from as usize).min(head.len())..], encoding);
                let end = text.char_indices().filter(|(_, c)| *c == '\n').nth(49);
                Language::of_text(end.map_or(&*text, |(i, _)| &text[..i]))
            })
        });
        let mut reading = Self {
            input,
            encoding,
            language: language.filter(|_| encoding != Encoding::Hex),
            open: Open::Nothing,
            file: name,
            byte: from,
            line: Some(1),
        };
        let len = reading.input.seek(SeekFrom::End(0))?;
        reading.input.seek(SeekFrom::Start(from))?;
        match start {
            Start::Top => {}
            Start::Random => {
                let mut seed = options.seed;
                reading.near(from + random_from(&mut seed) % (len - from).max(1), len)?;
            }
            Start::At(place)
                if place.file == reading.file && (from + 1..len).contains(&place.byte) =>
            {
                reading.input.seek(SeekFrom::Start(place.byte))?;
                reading.byte = place.byte;
                reading.line = (place.line > 0).then_some(place.line);
            }
            Start::At(_) => {}
        }
        Ok(Some(reading))
    }

    /// Goes on at the start of the line after `byte`, or stays at the top
    /// when there is none.
    fn near(&mut self, byte: u64, len: u64) -> io::Result<()> {
        let top = self.byte;
        if self.encoding == Encoding::Hex {
            self.byte = byte / 16 * 16;
            self.input.seek(SeekFrom::Start(self.byte))?;
            return Ok(());
        }
        let counted = len <= COUNTED;
        if !counted {
            // Two bytes to a character stay two.
            self.byte = top + (byte - top) / 2 * 2;
            self.input.seek(SeekFrom::Start(self.byte))?;
        }
        let mut line = 1;
        loop {
            let was = self.byte;
            if self.raw()?.is_none() || self.byte >= len {
                (self.byte, self.line) = (top, Some(1));
                self.input.seek(SeekFrom::Start(top))?;
                return Ok(());
            }
            line += 1;
            if was >= byte || !counted {
                self.line = counted.then_some(line);
                return Ok(());
            }
        }
    }

    /// The bytes of the next line and its end, at most [`LONGEST`].
    fn raw(&mut self) -> io::Result<Option<Vec<u8>>> {
        let mut bytes = Vec::new();
        let most = match self.encoding {
            Encoding::Hex => 16,
            _ => LONGEST,
        };
        match self.encoding {
            Encoding::Hex => {
                (&mut self.input).take(16).read_to_end(&mut bytes)?;
            }
            Encoding::Utf8 => {
                (&mut self.input)
                    .take(most as u64)
                    .read_until(b'\n', &mut bytes)?;
                // A cut one ends with a whole character.
                if bytes.len() == most && !bytes.ends_with(b"\n") {
                    let over = bytes.iter().rev().take(3).position(|b| b & 0xC0 != 0x80);
                    if let Some(over) = over
                        && bytes[bytes.len() - 1 - over] >= 0xC0
                    {
                        bytes.truncate(bytes.len() - 1 - over);
                        self.input
                            .seek(SeekFrom::Start(self.byte + bytes.len() as u64))?;
                    }
                }
            }
            Encoding::Utf16 { big } => {
                let end = if big { [0, b'\n'] } else { [b'\n', 0] };
                let mut pair = [0; 2];
                while bytes.len() < most && self.input.read_exact(&mut pair).is_ok() {
                    bytes.extend_from_slice(&pair);
                    if pair == end {
                        break;
                    }
                }
            }
        }
        self.byte += bytes.len() as u64;
        Ok((!bytes.is_empty()).then_some(bytes))
    }

    fn next_row(&mut self, tab: usize) -> io::Result<Option<Row>> {
        let place = Place {
            file: self.file.clone(),
            byte: self.byte,
            line: self.line.unwrap_or(0),
        };
        let at = self.byte;
        let Some(bytes) = self.raw()? else {
            return Ok(None);
        };
        if self.encoding == Encoding::Hex {
            let (text, spans) = hex(at, &bytes);
            return Ok(Some(Row {
                kind: RowKind::Line,
                number: None,
                text,
                spans,
                place,
            }));
        }
        let text = tidy(&decode(&bytes, self.encoding), tab);
        let spans = match self.language {
            Some(language) => language.read(&text, &mut self.open),
            None => Vec::new(),
        };
        let number = self.line;
        self.line = self.line.map(|line| line + 1);
        let (text, spans) = cut(text, spans);
        Ok(Some(Row {
            kind: RowKind::Line,
            number,
            text,
            spans,
            place,
        }))
    }
}

fn decode(bytes: &[u8], encoding: Encoding) -> String {
    match encoding {
        Encoding::Utf16 { big } => {
            let units = bytes.as_chunks::<2>().0.iter().map(|&pair| {
                if big {
                    u16::from_be_bytes(pair)
                } else {
                    u16::from_le_bytes(pair)
                }
            });
            char::decode_utf16(units)
                .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
                .collect()
        }
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

/// `line` without its end and control characters, its tabs as spaces.
fn tidy(line: &str, tab: usize) -> String {
    let line = line.trim_end();
    let mut out = String::with_capacity(line.len());
    let mut column = 0;
    for c in line.chars() {
        if c == '\t' {
            let wide = tab.max(1) - column % tab.max(1);
            out.extend(std::iter::repeat_n(' ', wide));
            column += wide;
        } else if !c.is_control() {
            out.push(c);
            column += 1;
        }
    }
    out
}

/// Cut at [`MAX_LINE`] characters, with an ellipsis.
fn cut(mut text: String, mut spans: Vec<(usize, Class)>) -> (String, Vec<(usize, Class)>) {
    let Some((end, _)) = text.char_indices().nth(MAX_LINE) else {
        return (text, spans);
    };
    text.truncate(end);
    let mut left = end;
    spans.retain_mut(|(len, _)| {
        *len = (*len).min(left);
        left -= *len;
        *len > 0
    });
    text.push('…');
    (text, spans)
}

/// A line of a hex dump: where it is, 16 bytes, and what they say.
fn hex(at: u64, bytes: &[u8]) -> (String, Vec<(usize, Class)>) {
    use std::fmt::Write;
    let mut text = format!("{at:08x}: ");
    let offset = text.len();
    for n in 0..16 {
        match bytes.get(n) {
            Some(b) => {
                let _ = write!(text, "{b:02x}");
            }
            None => text.push_str("  "),
        }
        if n % 2 == 1 {
            text.push(' ');
        }
    }
    text.push(' ');
    let middle = text.len();
    text.extend(bytes.iter().map(|b| match b {
        0x20..=0x7E => char::from(*b),
        _ => '.',
    }));
    let end = text.len();
    let spans = vec![
        (offset, Class::Comment),
        (middle - offset, Class::Number),
        (end - middle, Class::Text),
    ];
    (text, spans)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("zenith-code-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn options() -> Options {
        Options {
            start: Start::Top,
            once: true,
            hex: Hex::Auto,
            language: None,
            tab: 4,
            seed: 7,
        }
    }

    fn play(source: Source, options: Options, most: usize) -> Vec<Row> {
        let mut player = Player::new(source, options, PathBuf::new());
        std::iter::from_fn(|| player.next_row())
            .take(most)
            .collect()
    }

    fn texts(rows: &[Row]) -> Vec<&str> {
        rows.iter().map(|r| r.text.as_str()).collect()
    }

    #[test]
    fn a_file_is_played_once_or_again_and_again() {
        let folder = scratch("file");
        let path = folder.join("a.rs");
        fs::write(&path, "\u{feff}let a;\r\n\tb\n\nlast").unwrap();
        let rows = play(Source::File(path.clone()), options(), 100);
        assert_eq!(
            texts(&rows),
            ["let a;", "    b", "", "last", "-- end of file --"]
        );
        assert_eq!(rows[4].kind, RowKind::End);
        assert_eq!((rows[0].number, rows[3].number), (Some(1), Some(4)));
        assert_eq!(rows[0].spans[0], (3, Class::Keyword));
        // Written again while it plays: the next pass reads what is there.
        let again = Options {
            once: false,
            ..options()
        };
        let mut player = Player::new(Source::File(path.clone()), again, PathBuf::new());
        for _ in 0..4 {
            player.next_row();
        }
        fs::write(&path, "new").unwrap();
        let rows: Vec<Row> = (0..4).filter_map(|_| player.next_row()).collect();
        assert_eq!(texts(&rows), ["", "", "", "new"]);
        // Its owner can still take it away.
        fs::remove_file(&path).unwrap();
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn nothing_to_play_ends_and_does_not_go_round() {
        let folder = scratch("nothing");
        let empty = folder.join("empty.txt");
        fs::write(&empty, "").unwrap();
        for once in [true, false] {
            let options = Options { once, ..options() };
            let rows = play(Source::File(empty.clone()), options.clone(), 100);
            assert_eq!(texts(&rows), ["-- nothing to show --"]);
            let rows = play(Source::File(folder.join("no.txt")), options.clone(), 100);
            assert_eq!(rows.last().unwrap().kind, RowKind::End);
            assert_eq!(texts(&rows[..1]), ["The file or folder is not there"]);
            let none = Source::Folder {
                path: folder.clone(),
                pattern: "*.rs".into(),
                recursive: true,
                random: false,
            };
            assert_eq!(texts(&play(none, options, 100)), ["-- no file to show --"]);
        }
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_folder_plays_the_files_its_pattern_names() {
        let folder = scratch("folder");
        fs::create_dir(folder.join("sub")).unwrap();
        for (name, text) in [
            ("b.rs", "b"),
            ("A.TOML", "a"),
            ("sub/c.rs", "c"),
            ("no.txt", "n"),
        ] {
            fs::write(folder.join(name), text).unwrap();
        }
        fs::write(folder.join("d.rs"), b"\0\x01").unwrap();
        let source = |recursive, random| Source::Folder {
            path: folder.clone(),
            pattern: "*.rs; *.toml".into(),
            recursive,
            random,
        };
        let never = Options {
            hex: Hex::Never,
            ..options()
        };
        // The one that is not text is passed over, with its name.
        let rows = play(source(true, false), never.clone(), 100);
        assert_eq!(
            texts(&rows),
            [
                "A.TOML",
                "a",
                "b.rs",
                "b",
                "sub/c.rs",
                "c",
                "-- end of file --"
            ]
        );
        assert_eq!(rows[0].kind, RowKind::Header);
        assert_eq!(play(source(false, false), never.clone(), 100).len(), 5);
        assert_eq!(play(source(false, false), options(), 100).len(), 7);
        let mut shuffled = play(source(true, true), never.clone(), 100);
        shuffled.sort_by(|a, b| a.text.cmp(&b.text));
        let mut sorted = rows.clone();
        sorted.sort_by(|a, b| a.text.cmp(&b.text));
        assert_eq!(shuffled, sorted);
        // It goes on in the file it stopped in.
        let at = Options {
            start: Start::At(Place {
                file: "b.rs".into(),
                byte: 0,
                line: 1,
            }),
            ..never
        };
        assert_eq!(texts(&play(source(true, false), at, 2)), ["b.rs", "b"]);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_huge_line_and_what_is_not_text_stay_small() {
        let folder = scratch("huge");
        let long = folder.join("long.txt");
        // Two bytes a character, cut inside one if nobody looked.
        fs::write(&long, "a".to_owned() + &"é".repeat(LONGEST)).unwrap();
        let rows = play(Source::File(long), options(), 100);
        assert_eq!(rows.len(), 4);
        for row in &rows[..3] {
            assert!(row.text.chars().count() <= MAX_LINE + 1);
            assert!(!row.text.contains('\u{FFFD}'));
        }
        let binary = folder.join("a.bin");
        fs::write(&binary, b"\0Hello, Zenith!!\xFF").unwrap();
        let rows = play(Source::File(binary.clone()), options(), 100);
        assert_eq!(
            texts(&rows)[..2],
            [
                "00000000: 0048 656c 6c6f 2c20 5a65 6e69 7468 2121  .Hello, Zenith!!",
                "00000010: ff                                       .",
            ]
        );
        let never = Options {
            hex: Hex::Never,
            ..options()
        };
        assert_eq!(
            texts(&play(Source::File(binary), never, 1)),
            ["Not a text file"]
        );
        // UTF-16, as Notepad once wrote it.
        let wide = folder.join("w.txt");
        let bytes: Vec<u8> = "\u{feff}hé\r\n😀"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        fs::write(&wide, bytes).unwrap();
        let rows = play(Source::File(wide), options(), 100);
        assert_eq!(texts(&rows)[..2], ["hé", "😀"]);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn it_starts_at_a_line_and_goes_on_where_it_stopped() {
        let folder = scratch("start");
        let path = folder.join("n.txt");
        let lines: Vec<String> = (1..=200).map(|n| format!("line {n}")).collect();
        fs::write(&path, lines.join("\n")).unwrap();
        let source = Source::File(path);
        let from = |start, seed| {
            let options = Options {
                start,
                seed,
                ..options()
            };
            play(source.clone(), options, 3)
        };
        let mut firsts = Vec::new();
        for seed in 1..30 {
            let rows = from(Start::Random, 0x9E37_79B9_7F4A_7C15_u64.wrapping_mul(seed));
            let number = rows[0].number.unwrap();
            // Whole lines, each with its own number.
            assert_eq!(rows[0].text, format!("line {number}"));
            firsts.push(number);
        }
        firsts.sort_unstable();
        firsts.dedup();
        assert!(firsts.len() > 10, "{firsts:?}");
        let place = from(Start::Top, 1)[2].place.clone();
        assert_eq!(texts(&from(Start::At(place), 1))[0], "line 3");
        // A file that is shorter now is played from its top.
        let past = Place {
            byte: 1 << 40,
            line: 9,
            ..Place::default()
        };
        assert_eq!(texts(&from(Start::At(past), 1))[0], "line 1");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_source_is_read_from_its_settings() {
        let read = |fields: &[(&str, &str)]| {
            let table = fields
                .iter()
                .map(|(k, v)| ((*k).to_owned(), Setting::Text((*v).to_owned())))
                .collect();
            Source::read(&Settings::from([(
                "source".to_owned(),
                Setting::Table(table),
            )]))
        };
        assert_eq!(Source::read(&Settings::new()), Ok(Source::Sample));
        let here = std::env::temp_dir().display().to_string();
        assert!(read(&[("kind", "file"), ("path", &here)]).is_ok());
        for wrong in [
            &[("kind", "file")][..],
            &[("kind", "file"), ("path", "a.txt")],
            &[("kind", "file"), ("path", r"\\.\PhysicalDrive0")],
            &[("kind", "ssh"), ("path", "/a")],
            &[("kind", "text"), ("file", "../config.toml")],
            &[("kind", "text"), ("file", "0123456789abcde/.txt")],
        ] {
            assert!(read(wrong).is_err(), "{wrong:?}");
        }
        assert!(read(&[("kind", "text"), ("file", "0123456789abcdef.txt")]).is_ok());
    }

    #[test]
    fn a_row_writes_what_an_element_reads() {
        let rows = sample(400);
        assert_eq!(rows.last().unwrap().kind, RowKind::End);
        let cells = rows[1].cells(9);
        assert_eq!(cells.len(), columns().len());
        assert_eq!(cells[0], Value::Number(9.0));
        assert!(matches!(&cells[3], Value::Text(spans) if spans.starts_with("3k")));
    }
}
