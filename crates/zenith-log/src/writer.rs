//! The background log thread: one file per category, size-based rotation,
//! and a note when lines had to be dropped (DESIGN §12.3).

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender};
use std::time::{Duration, SystemTime};

use crate::time::LocalTime;
use crate::{Category, OffsetSource};

/// What the logging layer sends to the log thread.
pub(crate) enum Msg {
    Line {
        category: Category,
        text: String,
    },
    /// Answered once every line sent before it is written.
    Flush(SyncSender<()>),
}

pub(crate) struct Writer {
    dir: PathBuf,
    max_file: u64,
    keep_files: usize,
    files: [Option<(File, u64)>; Category::COUNT],
    dropped: Arc<AtomicU64>,
    offset: OffsetSource,
    /// Whether each line is masked on its way into its file (DESIGN §12.4).
    redact: Arc<AtomicBool>,
}

impl Writer {
    pub(crate) fn new(
        dir: PathBuf,
        max_file: u64,
        keep_files: usize,
        dropped: Arc<AtomicU64>,
        offset: OffsetSource,
        redact: Arc<AtomicBool>,
    ) -> Self {
        Self {
            dir,
            max_file,
            keep_files,
            files: Default::default(),
            dropped,
            offset,
            redact,
        }
    }

    /// Runs until every sender is gone.
    pub(crate) fn run(mut self, rx: Receiver<Msg>) {
        while let Ok(msg) = rx.recv() {
            match msg {
                Msg::Line { category, text } => {
                    self.note_dropped();
                    // A log file that can't be written has nowhere to report
                    // it; the next line tries again.
                    let _ = if self.redact.load(Ordering::Relaxed) {
                        self.write(category, &crate::redact_line(&text))
                    } else {
                        self.write(category, &text)
                    };
                }
                Msg::Flush(ack) => {
                    self.note_dropped();
                    let _ = ack.send(());
                }
            }
        }
    }

    /// Writes "N lines dropped" to the error log if the channel overflowed
    /// since the last line.
    fn note_dropped(&mut self) {
        let n = self.dropped.swap(0, Ordering::Relaxed);
        if n > 0 {
            let ts = LocalTime::new(SystemTime::now(), (self.offset)()).rfc3339();
            let text = format!("{ts} WARN  error {n} log lines dropped: logging could not keep up");
            let _ = self.write(Category::Error, &text);
        }
    }

    fn write(&mut self, category: Category, text: &str) -> io::Result<()> {
        let len = text.len() as u64 + 1;
        let slot = category as usize;
        if let Some((_, size)) = &self.files[slot]
            && *size > 0
            && *size + len > self.max_file
        {
            self.files[slot] = None;
            rotate(&self.dir, category.name(), self.keep_files)?;
        }
        if self.files[slot].is_none() {
            let path = self.dir.join(format!("{}.log", category.name()));
            let file = OpenOptions::new().create(true).append(true).open(&path)?;
            let size = file.metadata()?.len();
            self.files[slot] = Some((file, size));
        }
        if let Some((file, size)) = &mut self.files[slot] {
            file.write_all(text.as_bytes())?;
            file.write_all(b"\n")?;
            *size += len;
        }
        Ok(())
    }
}

/// `name.log` becomes `name.1.log`, `name.1.log` becomes `name.2.log`, and so
/// on; `name.<keep>.log` is deleted.
fn rotate(dir: &Path, name: &str, keep: usize) -> io::Result<()> {
    let numbered = |i: usize| dir.join(format!("{name}.{i}.log"));
    if keep == 0 {
        return remove_if_present(&dir.join(format!("{name}.log")));
    }
    remove_if_present(&numbered(keep))?;
    for i in (1..keep).rev() {
        rename_if_present(&numbered(i), &numbered(i + 1))?;
    }
    rename_if_present(&dir.join(format!("{name}.log")), &numbered(1))
}

fn remove_if_present(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

fn rename_if_present(from: &Path, to: &Path) -> io::Result<()> {
    match fs::rename(from, to) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Deletes `*.log` files in `dir` last written more than `keep_days` ago.
pub(crate) fn delete_old_logs(dir: &Path, keep_days: u64) -> io::Result<()> {
    let limit = Duration::from_secs(keep_days * 86_400);
    let now = SystemTime::now();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "log") {
            continue;
        }
        let modified = entry.metadata()?.modified()?;
        if now.duration_since(modified).unwrap_or_default() > limit {
            remove_if_present(&path)?;
        }
    }
    Ok(())
}
