//! Reading the logs back for the Logs page (DESIGN §12.5,
//! docs/specs/settings-app.md §4.8): a line taken apart, and the files
//! under `logs/` followed as they grow and roll over. Files are opened to
//! read only and shared, so the writer is never in the way of.

use std::collections::HashSet;
use std::fs::{self, File};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use tracing::Level;

use crate::Category;

/// How many of the newest lines the view starts with.
pub const START_LINES: usize = 500;
/// How much of the end of each file is read to find them.
const START_BYTES: u64 = 256 * 1024;
/// How many warnings are remembered to tell a line's second copy by.
const SEEN: usize = 4096;

/// One log line (DESIGN §12.2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// `2026-12-13T21:04:05.123+08:00`.
    pub stamp: String,
    pub level: Level,
    /// `activity`, `render`…: the category the line was logged to.
    pub category: String,
    /// The rest: the spans in brackets, if any, and the message.
    pub text: String,
}

/// A line as the log thread writes it — time, level, category, the rest —
/// or `None` for one that isn't: the second line of a message that had a
/// line break in it.
pub fn parse_line(line: &str) -> Option<Line> {
    let (stamp, rest) = line.split_once(' ')?;
    let b = stamp.as_bytes();
    if b.len() < 20 || b[4] != b'-' || b[10] != b'T' || !b[0].is_ascii_digit() {
        return None;
    }
    let (level, rest) = rest.trim_start().split_once(' ')?;
    let level = match level {
        "ERROR" => Level::ERROR,
        "WARN" => Level::WARN,
        "INFO" => Level::INFO,
        "DEBUG" => Level::DEBUG,
        "TRACE" => Level::TRACE,
        _ => return None,
    };
    let rest = rest.trim_start();
    let (category, text) = rest.split_once(' ').unwrap_or((rest, ""));
    if category.is_empty() {
        return None;
    }
    Some(Line {
        stamp: stamp.to_string(),
        level,
        category: category.to_string(),
        text: text.trim_start().to_string(),
    })
}

/// One category's file, read as far as `pos`.
struct Followed {
    category: Category,
    path: PathBuf,
    file: Option<File>,
    pos: u64,
    /// The start of a line whose end has not been written yet.
    partial: Vec<u8>,
    /// The time and level of the last whole line, for one that follows
    /// without its own.
    last: Option<(String, Level)>,
    /// Reading began mid-file: drop what comes before the first line
    /// break.
    cut_first: bool,
}

impl Followed {
    fn new(dir: &Path, category: Category) -> Self {
        Self {
            category,
            path: dir.join(format!("{}.log", category.name())),
            file: None,
            pos: 0,
            partial: Vec::new(),
            last: None,
            cut_first: false,
        }
    }

    /// Opens the file at its last [`START_BYTES`], from the start of a
    /// line.
    fn open_at_end(&mut self) {
        let Ok(mut file) = File::open(&self.path) else {
            return;
        };
        let len = file.metadata().map_or(0, |m| m.len());
        let start = len.saturating_sub(START_BYTES);
        if file.seek(SeekFrom::Start(start)).is_err() {
            return;
        }
        self.pos = start;
        self.file = Some(file);
        // Mid-line: what is before the first line break belongs to a line
        // that began earlier.
        self.cut_first = start > 0;
    }

    /// Appends the whole lines written since the last read to `out`.
    /// Follows a file that rolled over into its successor: the old one is
    /// read to its end first, through the handle still held on it.
    fn read_new(&mut self, out: &mut Vec<Line>) {
        // Twice at most: the end of the old file, then the new one.
        for _ in 0..2 {
            if self.file.is_none() {
                match File::open(&self.path) {
                    Ok(file) => {
                        self.file = Some(file);
                        self.pos = 0;
                        self.partial.clear();
                        self.cut_first = false;
                    }
                    Err(_) => return,
                }
            }
            let read = self.take(out);
            // Shorter than what was read, or longer with nothing new on
            // this handle: `path` is another file now.
            let moved = match fs::metadata(&self.path) {
                Ok(m) => m.len() < self.pos || (read == 0 && m.len() > self.pos),
                Err(_) => true,
            };
            if !moved {
                return;
            }
            self.file = None;
        }
    }

    /// Reads to the end of the open file; how many bytes there were.
    fn take(&mut self, out: &mut Vec<Line>) -> usize {
        let Some(file) = self.file.as_mut() else {
            return 0;
        };
        let mut bytes = std::mem::take(&mut self.partial);
        let read = file.read_to_end(&mut bytes).unwrap_or(0);
        self.pos += read as u64;
        if self.cut_first {
            match bytes.iter().position(|&b| b == b'\n') {
                Some(at) => {
                    bytes.drain(..=at);
                    self.cut_first = false;
                }
                None => return read,
            }
        }
        let whole = bytes
            .iter()
            .rposition(|&b| b == b'\n')
            .map_or(0, |at| at + 1);
        self.partial = bytes.split_off(whole);
        for raw in String::from_utf8_lossy(&bytes).lines() {
            let raw = raw.trim_end_matches('\r');
            if raw.is_empty() {
                continue;
            }
            let line = match parse_line(raw) {
                Some(line) => line,
                None => {
                    let (stamp, level) = self
                        .last
                        .clone()
                        .unwrap_or_else(|| (String::new(), Level::INFO));
                    Line {
                        stamp,
                        level,
                        category: self.category.name().to_string(),
                        text: raw.to_string(),
                    }
                }
            };
            self.last = Some((line.stamp.clone(), line.level));
            out.push(line);
        }
        read
    }
}

/// Every category's file under `logs/`, followed.
pub struct Follower {
    files: Vec<Followed>,
    /// Warnings and errors seen once: each is written to its category's
    /// file and to `error.log`, and shown once.
    seen: HashSet<u64>,
}

impl Follower {
    /// Starts following the logs in `dir`, and gives the newest
    /// [`START_LINES`] lines there are, oldest first.
    pub fn open(dir: &Path) -> (Self, Vec<Line>) {
        // `error.log` last, so a warning's own category is read first.
        let mut order: Vec<Category> = Category::ALL.into();
        order.sort_by_key(|&c| c == Category::Error);
        let mut this = Self {
            files: order.into_iter().map(|c| Followed::new(dir, c)).collect(),
            seen: HashSet::new(),
        };
        let mut lines = Vec::new();
        for file in &mut this.files {
            file.open_at_end();
            file.take(&mut lines);
        }
        let mut lines = this.in_order(lines);
        let skip = lines.len().saturating_sub(START_LINES);
        lines.drain(..skip);
        (this, lines)
    }

    /// The lines written since the last call, oldest first.
    pub fn poll(&mut self) -> Vec<Line> {
        let mut lines = Vec::new();
        for file in &mut self.files {
            file.read_new(&mut lines);
        }
        self.in_order(lines)
    }

    /// `lines` by time, each warning once.
    fn in_order(&mut self, mut lines: Vec<Line>) -> Vec<Line> {
        // Stable: lines of one file keep their order within a millisecond.
        lines.sort_by(|a, b| a.stamp.cmp(&b.stamp));
        lines.retain(|line| self.first_copy(line));
        lines
    }

    /// False for the second copy of a warning or an error.
    fn first_copy(&mut self, line: &Line) -> bool {
        if line.level > Level::WARN {
            return true;
        }
        let mut hasher = DefaultHasher::new();
        (&line.stamp, &line.category, &line.text).hash(&mut hasher);
        let key = hasher.finish();
        if self.seen.remove(&key) {
            return false;
        }
        if self.seen.len() >= SEEN {
            self.seen.clear();
        }
        self.seen.insert(key);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::path::absolute(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../target/test-scratch"
        ))
        .unwrap()
        .join(format!("view-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn append(path: &Path, text: &str) {
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .unwrap();
        file.write_all(text.as_bytes()).unwrap();
    }

    fn texts(lines: &[Line]) -> Vec<&str> {
        lines.iter().map(|l| l.text.as_str()).collect()
    }

    #[test]
    fn a_line_is_taken_apart_and_one_that_is_not_a_line_is_not() {
        let line = parse_line(
            "2026-12-13T21:04:05.123+08:00 INFO  fetch [widget=weather#1 provider=weather] GET api.open-meteo.com 200",
        )
        .unwrap();
        assert_eq!(line.stamp, "2026-12-13T21:04:05.123+08:00");
        assert_eq!(line.level, Level::INFO);
        assert_eq!(line.category, "fetch");
        assert_eq!(
            line.text,
            "[widget=weather#1 provider=weather] GET api.open-meteo.com 200"
        );
        let line =
            parse_line("2026-12-13T21:04:07.441+08:00 ERROR error the file is gone").unwrap();
        assert_eq!(
            (line.level, line.category.as_str()),
            (Level::ERROR, "error")
        );
        assert_eq!(line.text, "the file is gone");
        for not in [
            "",
            "   at zenith::host::run",
            "stack backtrace:",
            "2026-12-13T21:04:07.441+08:00 LOUD error x",
            "2026-12-13T21:04:07.441+08:00",
            "21:04:07 INFO activity x",
        ] {
            assert_eq!(parse_line(not), None, "{not}");
        }
    }

    #[test]
    fn the_view_starts_with_the_newest_lines_of_every_file_in_time_order() {
        let dir = scratch("start");
        let mut activity = String::new();
        for n in 0..600 {
            activity.push_str(&format!(
                "2026-12-13T21:{:02}:{:02}.000+08:00 INFO  activity line {n}\n",
                n / 60,
                n % 60
            ));
        }
        append(&dir.join("activity.log"), &activity);
        append(
            &dir.join("config.log"),
            "2026-12-13T21:09:58.500+08:00 INFO  config saved\n",
        );
        let (_follower, lines) = Follower::open(&dir);
        assert_eq!(lines.len(), START_LINES);
        assert_eq!(lines.last().unwrap().text, "line 599");
        // 21:09:58.000 is line 598: the config line lands after it.
        let at = lines.iter().position(|l| l.category == "config").unwrap();
        assert_eq!(lines[at - 1].text, "line 598");
        assert_eq!(lines[at + 1].text, "line 599");
    }

    #[test]
    fn new_lines_are_followed_and_a_half_written_one_waits_for_its_end() {
        let dir = scratch("follow");
        let file = dir.join("activity.log");
        append(&file, "2026-12-13T21:00:00.000+08:00 INFO  activity one\n");
        let (mut follower, lines) = Follower::open(&dir);
        assert_eq!(texts(&lines), ["one"]);
        assert!(follower.poll().is_empty());
        append(
            &file,
            "2026-12-13T21:00:01.000+08:00 INFO  activity two\n2026-12-13T21:00:02.000+08:00 INFO  acti",
        );
        assert_eq!(texts(&follower.poll()), ["two"]);
        append(&file, "vity three\n  and its second line\n");
        let lines = follower.poll();
        assert_eq!(texts(&lines), ["three", "  and its second line"]);
        // A line without its own time takes the one before it.
        assert_eq!(lines[1].stamp, "2026-12-13T21:00:02.000+08:00");
        // A file that appears later is followed from its start.
        append(
            &dir.join("perf.log"),
            "2026-12-13T21:00:03.000+08:00 INFO  perf ram 30 MB\n",
        );
        assert_eq!(texts(&follower.poll()), ["ram 30 MB"]);
    }

    #[test]
    fn a_file_that_rolls_over_is_followed_into_its_successor() {
        let dir = scratch("rotate");
        let file = dir.join("activity.log");
        append(&file, "2026-12-13T21:00:00.000+08:00 INFO  activity one\n");
        let (mut follower, _) = Follower::open(&dir);
        // Written, rolled over as the log thread does it, and written
        // again, all between two looks.
        append(
            &file,
            "2026-12-13T21:00:01.000+08:00 INFO  activity last of the old\n",
        );
        fs::rename(&file, dir.join("activity.1.log")).unwrap();
        append(
            &file,
            "2026-12-13T21:00:02.000+08:00 INFO  activity first of the new\n",
        );
        assert_eq!(
            texts(&follower.poll()),
            ["last of the old", "first of the new"]
        );
        append(
            &file,
            "2026-12-13T21:00:03.000+08:00 INFO  activity second of the new\n",
        );
        assert_eq!(texts(&follower.poll()), ["second of the new"]);
        // Rolled over with the new file already longer than the old was.
        fs::rename(&file, dir.join("activity.2.log")).unwrap();
        let mut long = String::new();
        for n in 0..10 {
            long.push_str(&format!(
                "2026-12-13T21:00:1{n}.000+08:00 INFO  activity long {n}\n"
            ));
        }
        append(&file, &long);
        let lines = follower.poll();
        assert_eq!(lines.len(), 10);
        assert_eq!(lines[0].text, "long 0");
    }

    #[test]
    fn a_warning_in_its_own_file_and_in_error_log_is_shown_once() {
        let dir = scratch("once");
        let warning = "2026-12-13T21:00:00.000+08:00 WARN  render the crop failed\n";
        append(&dir.join("render.log"), warning);
        append(&dir.join("error.log"), warning);
        append(
            &dir.join("error.log"),
            "2026-12-13T21:00:01.000+08:00 ERROR error only here\n",
        );
        let (mut follower, lines) = Follower::open(&dir);
        assert_eq!(texts(&lines), ["the crop failed", "only here"]);
        // The two copies may arrive in either order, one look apart.
        let again = "2026-12-13T21:00:02.000+08:00 WARN  render again\n";
        append(&dir.join("error.log"), again);
        assert_eq!(texts(&follower.poll()), ["again"]);
        append(&dir.join("render.log"), again);
        assert!(follower.poll().is_empty());
    }
}
