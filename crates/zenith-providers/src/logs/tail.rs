//! A file followed as it grows, is emptied, or is replaced. Opened to read
//! only and shared, so its owner can still write, rename and delete it.

use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// How much of the end of a file is read at first, and the most read in
/// one go after that: a writer faster than this loses the middle, not the
/// widget its turn.
const START_BYTES: u64 = 256 * 1024;
const MOST_BYTES: u64 = 1024 * 1024;
/// A line longer than this is given in pieces.
const LONGEST: usize = 64 * 1024;

pub struct Tail {
    path: PathBuf,
    file: Option<File>,
    pos: u64,
    /// The start of a line whose end is not written yet.
    partial: Vec<u8>,
    /// Reading began inside a line: drop up to the first line break.
    cut_first: bool,
    /// The first open starts near the end; a file that replaces another is
    /// read from its start.
    opened: bool,
}

impl Tail {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            file: None,
            pos: 0,
            partial: Vec::new(),
            cut_first: false,
            opened: false,
        }
    }

    /// One that follows another in its folder: nothing of it was seen, so
    /// it is read from its start.
    pub fn from_start(path: PathBuf) -> Self {
        Self {
            opened: true,
            ..Self::new(path)
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether there may be something to read: the cheap question asked
    /// twice a second, because Windows says nothing of a write to a file
    /// its writer keeps open (ADR-040).
    pub fn changed(&self) -> bool {
        let Some(file) = &self.file else {
            return true;
        };
        file.metadata().map_or(true, |m| m.len() != self.pos)
            || fs::metadata(&self.path).map_or(true, |m| m.len() < self.pos)
    }

    /// The whole lines written since the last read. A file that is not
    /// there is an error of its kind, and is looked for again next time.
    pub fn read(&mut self) -> io::Result<Vec<String>> {
        let mut out = Vec::new();
        if self.file.is_none() {
            self.open()?;
        }
        self.take(&mut out)?;
        if self.replaced() {
            // The old file is read to its end; now the one in its place.
            self.file = None;
            self.partial.clear();
            match self.open() {
                Ok(()) => self.take(&mut out)?,
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                Err(e) => return Err(e),
            }
        }
        Ok(out)
    }

    fn open(&mut self) -> io::Result<()> {
        let mut file = File::open(&self.path)?;
        let meta = file.metadata()?;
        if !meta.is_file() {
            return Err(io::Error::other("it is not a file"));
        }
        self.pos = if self.opened {
            0
        } else {
            meta.len().saturating_sub(START_BYTES)
        };
        file.seek(SeekFrom::Start(self.pos))?;
        self.cut_first = self.pos > 0;
        self.opened = true;
        self.file = Some(file);
        Ok(())
    }

    /// Whether `path` names another file than the one held.
    fn replaced(&self) -> bool {
        let Some(held) = self.file.as_ref().and_then(|f| f.metadata().ok()) else {
            return true;
        };
        match fs::metadata(&self.path) {
            Ok(there) => {
                there.len() < self.pos
                    || (there.len() != held.len() && held.len() == self.pos)
                    || matches!((there.created(), held.created()), (Ok(a), Ok(b)) if a != b)
            }
            Err(_) => true,
        }
    }

    fn take(&mut self, out: &mut Vec<String>) -> io::Result<()> {
        let Some(file) = &mut self.file else {
            return Ok(());
        };
        let len = file.metadata()?.len();
        if len < self.pos {
            // Emptied and written again.
            self.pos = 0;
            self.partial.clear();
            self.cut_first = false;
        }
        if len - self.pos > MOST_BYTES {
            self.pos = len - MOST_BYTES;
            self.partial.clear();
            self.cut_first = true;
        }
        file.seek(SeekFrom::Start(self.pos))?;
        let mut bytes = Vec::with_capacity((len - self.pos) as usize);
        self.pos += file.take(len - self.pos).read_to_end(&mut bytes)? as u64;
        for piece in bytes.split_inclusive(|b| *b == b'\n') {
            self.partial.extend_from_slice(piece);
            let whole = piece.ends_with(b"\n");
            if !whole && self.partial.len() < LONGEST {
                break;
            }
            let line = std::mem::take(&mut self.partial);
            if std::mem::replace(&mut self.cut_first, false) {
                continue;
            }
            out.push(String::from_utf8_lossy(&line).trim_end().to_owned());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    const SCRATCH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/test-scratch");

    fn scratch(name: &str) -> PathBuf {
        let dir = Path::new(SCRATCH).join(format!("tail-{name}-{}", std::process::id()));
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

    #[test]
    fn it_gives_whole_lines_as_they_are_written() {
        let dir = scratch("grow");
        let path = dir.join("a.log");
        let mut tail = Tail::new(path.clone());
        assert_eq!(tail.read().unwrap_err().kind(), io::ErrorKind::NotFound);
        append(&path, "one\r\ntw");
        assert_eq!(tail.read().unwrap(), ["one"]);
        assert!(!tail.changed());
        append(&path, "o\nthree\n");
        assert!(tail.changed());
        assert_eq!(tail.read().unwrap(), ["two", "three"]);
        assert!(tail.read().unwrap().is_empty());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_writer_that_keeps_the_file_open_is_followed() {
        let dir = scratch("held");
        let path = dir.join("a.log");
        let mut held = File::create(&path).unwrap();
        let mut tail = Tail::new(path);
        assert!(tail.read().unwrap().is_empty());
        held.write_all(b"live\n").unwrap();
        assert!(tail.changed());
        assert_eq!(tail.read().unwrap(), ["live"]);
        drop(held);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn its_owner_can_still_write_rename_and_delete_it() {
        let dir = scratch("rotate");
        let path = dir.join("a.log");
        append(&path, "old\n");
        let mut tail = Tail::new(path.clone());
        assert_eq!(tail.read().unwrap(), ["old"]);
        // Rotated with a last line in the old file.
        append(&path, "last\n");
        fs::rename(&path, dir.join("a.1.log")).unwrap();
        append(&path, "new\n");
        assert!(tail.changed());
        assert_eq!(tail.read().unwrap(), ["last", "new"]);
        // Emptied in place.
        File::create(&path).unwrap().write_all(b"x\n").unwrap();
        assert_eq!(tail.read().unwrap(), ["x"]);
        fs::remove_file(&path).unwrap();
        assert!(tail.read().unwrap().is_empty());
        append(&path, "back\n");
        assert_eq!(tail.read().unwrap(), ["back"]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_long_file_starts_near_its_end_on_a_whole_line() {
        let dir = scratch("long");
        let path = dir.join("a.log");
        let text: String = (0..60_000).map(|n| format!("line {n}\n")).collect();
        append(&path, &text);
        let lines = Tail::new(path).read().unwrap();
        assert!(lines.len() < 60_000 && lines.len() > 1000);
        assert!(lines.iter().all(|line| line.starts_with("line ")));
        assert_eq!(lines.last().unwrap(), "line 59999");
        fs::remove_dir_all(&dir).unwrap();
    }
}
