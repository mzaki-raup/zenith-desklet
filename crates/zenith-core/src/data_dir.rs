//! Finding the portable data folder, proving it writable, or refusing
//! (DESIGN §8.1).
//!
//! There is no fallback location: a folder Zenith can't write to is an error
//! the user sees, never a quiet move to `%LOCALAPPDATA%` (ADR-004).

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::atomic::{AtomicU64, Ordering};

/// The folder beside the exe that holds everything Zenith writes.
pub const DATA_FOLDER_NAME: &str = "ZenithDeskletData";

/// Windows' classic path limit; longer paths keep their `\\?\` prefix.
const MAX_PATH: usize = 260;

/// Why the data folder can't be used. Every message names the folder.
#[derive(Debug, thiserror::Error)]
pub enum DataDirError {
    #[error(
        "Zenith can't create its data folder {folder}: {source}. Move Zenith to a folder you can write to (not Program Files), or start it with --data-dir <folder>."
    )]
    CannotCreate { folder: PathBuf, source: io::Error },
    #[error(
        "Zenith can't write to its data folder {folder}: {source}. Move Zenith to a folder you can write to (not Program Files), or start it with --data-dir <folder>."
    )]
    NotWritable { folder: PathBuf, source: io::Error },
    #[error("Zenith can't work out the absolute path of {folder}: {source}")]
    BadPath { folder: PathBuf, source: io::Error },
}

/// A data folder that existed or was created, and was proven writable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataDir {
    root: PathBuf,
}

impl DataDir {
    /// Resolves the data folder: `override_dir` when given (`--data-dir`),
    /// otherwise `ZenithDeskletData` inside `exe_dir`. Creates it if missing
    /// and proves it writable. On any failure, nothing this call created is
    /// left behind.
    pub fn resolve(exe_dir: &Path, override_dir: Option<&Path>) -> Result<Self, DataDirError> {
        let wanted = match override_dir {
            Some(dir) => dir.to_path_buf(),
            None => exe_dir.join(DATA_FOLDER_NAME),
        };
        let folder = std::path::absolute(&wanted).map_err(|source| DataDirError::BadPath {
            folder: wanted.clone(),
            source,
        })?;
        let folder = display_path(&folder);

        let created = create_missing(&folder).map_err(|source| DataDirError::CannotCreate {
            folder: folder.clone(),
            source,
        })?;
        if let Err(source) = probe_writable(&folder) {
            remove_created(&created);
            return Err(DataDirError::NotWritable { folder, source });
        }
        Ok(Self { root: folder })
    }

    /// The folder itself, without a `\\?\` prefix unless it is too long to
    /// work without one.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// A subfolder of the data folder (`logs`, `crash`, ...), created if
    /// missing.
    pub fn subdir(&self, name: &str) -> io::Result<PathBuf> {
        let dir = self.root.join(name);
        fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    /// Whether `path` lies inside the data folder, whether or not it exists
    /// yet.
    pub fn contains(&self, path: &Path) -> bool {
        is_within(&self.root, path)
    }
}

/// Creates `folder` and any missing ancestors, one level at a time, and
/// returns the folders it created (outermost first). If a level fails, the
/// ones already created are removed again before the error is returned.
fn create_missing(folder: &Path) -> io::Result<Vec<PathBuf>> {
    let mut missing: Vec<&Path> = folder.ancestors().take_while(|p| !p.exists()).collect();
    missing.reverse();
    let mut created = Vec::with_capacity(missing.len());
    for dir in missing {
        match fs::create_dir(dir) {
            Ok(()) => created.push(dir.to_path_buf()),
            // Another thread or process created it first: fine, but not ours.
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && dir.is_dir() => {}
            Err(e) => {
                remove_created(&created);
                return Err(e);
            }
        }
    }
    Ok(created)
}

/// Removes folders this process created, innermost first. Best effort: a
/// folder something else wrote into in the meantime is left alone.
fn remove_created(created: &[PathBuf]) {
    for dir in created.iter().rev() {
        let _ = fs::remove_dir(dir);
    }
}

/// Proves `folder` writable by writing a probe file and deleting it. The
/// name is unique per process and per call, so several threads or processes
/// probing one folder at once never collide (docs/GOTCHAS.md, "Storage and
/// Config").
fn probe_writable(folder: &Path) -> io::Result<()> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let probe = folder.join(format!(".zenith-write-probe-{}-{n}", std::process::id()));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)?;
    let written = file.write_all(b"zenith");
    drop(file);
    let removed = fs::remove_file(&probe);
    written?;
    removed
}

/// `path` without a verbatim `\\?\` (or `\\?\UNC\`) prefix, for comparing
/// paths. Strip both sides of a comparison or neither.
pub fn strip_verbatim(path: &Path) -> PathBuf {
    let mut components = path.components();
    let Some(Component::Prefix(prefix)) = components.next() else {
        return path.to_path_buf();
    };
    let rest: PathBuf = components.collect();
    let head = match prefix.kind() {
        Prefix::VerbatimDisk(letter) => format!("{}:\\", char::from(letter)),
        Prefix::VerbatimUNC(server, share) => format!(
            "\\\\{}\\{}\\",
            server.to_string_lossy(),
            share.to_string_lossy()
        ),
        _ => return path.to_path_buf(),
    };
    // `rest` begins with the root separator component; skip it, `head` ends
    // with one.
    let rest: PathBuf = rest
        .components()
        .filter(|c| !matches!(c, Component::RootDir))
        .collect();
    PathBuf::from(head).join(rest)
}

/// `path` as it is stored and shown: the `\\?\` prefix removed unless the
/// path needs it to get past the 260-character limit.
pub fn display_path(path: &Path) -> PathBuf {
    let stripped = strip_verbatim(path);
    if stripped.as_os_str().len() < MAX_PATH {
        stripped
    } else {
        path.to_path_buf()
    }
}

/// The comparable form of `path`: absolute, its existing part resolved on
/// disk (case and links), and no verbatim prefix.
fn comparable(path: &Path) -> PathBuf {
    let abs = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    // Canonicalize the longest prefix that exists, then append the rest.
    let mut existing = abs.as_path();
    let mut tail = Vec::new();
    loop {
        if let Ok(canon) = fs::canonicalize(existing) {
            let mut out = strip_verbatim(&canon);
            out.extend(tail.iter().rev());
            return out;
        }
        match (existing.parent(), existing.file_name()) {
            (Some(parent), Some(name)) => {
                tail.push(name.to_os_string());
                existing = parent;
            }
            _ => return strip_verbatim(&abs),
        }
    }
}

/// Whether `path` is `root` or inside it. Both sides are compared in the
/// same form, so a `\\?\` path is never compared against a plain one.
pub fn is_within(root: &Path, path: &Path) -> bool {
    let root = comparable(root);
    let path = comparable(path);
    path.starts_with(&root)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Barrier};

    /// The workspace's `target/test-scratch`, so tests never touch the
    /// user's profile or %TEMP%.
    const SCRATCH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/test-scratch");

    /// A fresh scratch folder for one test.
    fn scratch(name: &str) -> PathBuf {
        let dir = std::path::absolute(Path::new(SCRATCH))
            .unwrap()
            .join(format!("data-dir-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn creates_the_folder_beside_the_exe() {
        let exe_dir = scratch("beside");
        let data = DataDir::resolve(&exe_dir, None).unwrap();
        assert_eq!(data.root(), exe_dir.join(DATA_FOLDER_NAME));
        assert!(data.root().is_dir());
        // The probe file is gone.
        assert_eq!(fs::read_dir(data.root()).unwrap().count(), 0);
    }

    #[test]
    fn uses_an_existing_folder() {
        let exe_dir = scratch("existing");
        fs::create_dir(exe_dir.join(DATA_FOLDER_NAME)).unwrap();
        fs::write(exe_dir.join(DATA_FOLDER_NAME).join("config.toml"), "").unwrap();
        let data = DataDir::resolve(&exe_dir, None).unwrap();
        assert!(data.root().join("config.toml").is_file());
    }

    #[test]
    fn the_override_wins_and_nested_folders_are_created() {
        let exe_dir = scratch("override");
        let wanted = exe_dir.join("a").join("b").join("data");
        let data = DataDir::resolve(&exe_dir, Some(&wanted)).unwrap();
        assert_eq!(data.root(), wanted);
        assert!(wanted.is_dir());
        assert!(!exe_dir.join(DATA_FOLDER_NAME).exists());
    }

    #[test]
    fn a_relative_override_becomes_absolute() {
        // Tests run in the crate's folder; this lands in the workspace's
        // target/test-scratch.
        let relative = Path::new("../../target/test-scratch/rel-data-dir");
        let data = DataDir::resolve(Path::new("."), Some(relative)).unwrap();
        assert!(data.root().is_absolute());
        assert!(data.root().ends_with("test-scratch/rel-data-dir"));
        assert!(!data.root().to_string_lossy().contains(".."));
    }

    #[test]
    fn refuses_when_a_file_is_in_the_way_and_creates_nothing() {
        let exe_dir = scratch("refuse");
        // A file where a folder level should be: nothing can be created
        // under it.
        fs::write(exe_dir.join("blocker"), "").unwrap();
        let blocked = exe_dir.join("blocker").join("data");
        let err = DataDir::resolve(&exe_dir, Some(&blocked)).unwrap_err();
        assert!(matches!(err, DataDirError::CannotCreate { .. }), "{err}");
        assert!(err.to_string().contains("blocker"), "{err}");
        assert!(err.to_string().contains("--data-dir"), "{err}");
        // Only the blocker file is there; no data folder anywhere.
        let names: Vec<_> = fs::read_dir(&exe_dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, ["blocker"]);
    }

    #[test]
    fn eight_threads_resolve_the_same_folder_at_once() {
        let exe_dir = Arc::new(scratch("threads"));
        let barrier = Arc::new(Barrier::new(8));
        let handles: Vec<_> = (0..8)
            .map(|_| {
                let exe_dir = Arc::clone(&exe_dir);
                let barrier = Arc::clone(&barrier);
                std::thread::spawn(move || {
                    barrier.wait();
                    DataDir::resolve(&exe_dir, None)
                })
            })
            .collect();
        for h in handles {
            let data = h.join().unwrap().unwrap();
            assert_eq!(data.root(), exe_dir.join(DATA_FOLDER_NAME));
        }
        assert_eq!(
            fs::read_dir(exe_dir.join(DATA_FOLDER_NAME))
                .unwrap()
                .count(),
            0,
            "a probe file was left behind"
        );
    }

    #[test]
    fn subdir_lands_inside_the_data_folder() {
        let exe_dir = scratch("subdir");
        let data = DataDir::resolve(&exe_dir, None).unwrap();
        let logs = data.subdir("logs").unwrap();
        assert_eq!(logs, exe_dir.join(DATA_FOLDER_NAME).join("logs"));
        assert!(logs.is_dir());
    }

    #[test]
    fn containment_for_existing_and_missing_paths() {
        let exe_dir = scratch("contains");
        let data = DataDir::resolve(&exe_dir, None).unwrap();
        let existing = data.subdir("logs").unwrap();
        assert!(data.contains(&existing));
        assert!(data.contains(&existing.join("not-yet").join("file.log")));
        assert!(data.contains(data.root()));
        assert!(!data.contains(&exe_dir));
        assert!(!data.contains(&exe_dir.join("ZenithDeskletData-other")));
        // A path that climbs out with `..` is not inside.
        assert!(!data.contains(&existing.join("..").join("..").join("elsewhere")));
    }

    #[cfg(windows)]
    #[test]
    fn a_verbatim_existing_path_compares_equal_to_its_plain_form() {
        let exe_dir = scratch("verbatim");
        let data = DataDir::resolve(&exe_dir, None).unwrap();
        let logs = data.subdir("logs").unwrap();
        let canon = fs::canonicalize(&logs).unwrap();
        assert!(canon.as_os_str().to_string_lossy().starts_with(r"\\?\"));
        assert!(data.contains(&canon));
        assert!(is_within(&canon, &logs));
    }

    #[cfg(windows)]
    #[test]
    fn verbatim_prefixes_are_stripped_and_kept_when_long() {
        assert_eq!(
            strip_verbatim(Path::new(r"\\?\C:\Tools\Zenith")),
            Path::new(r"C:\Tools\Zenith")
        );
        assert_eq!(
            strip_verbatim(Path::new(r"\\?\UNC\server\share\Zenith")),
            Path::new(r"\\server\share\Zenith")
        );
        assert_eq!(
            strip_verbatim(Path::new(r"C:\Tools\Zenith")),
            Path::new(r"C:\Tools\Zenith")
        );
        let long = format!(r"\\?\C:\{}", "x".repeat(300));
        assert_eq!(display_path(Path::new(&long)), Path::new(&long));
        assert_eq!(
            display_path(Path::new(r"\\?\C:\Tools")),
            Path::new(r"C:\Tools")
        );
    }
}
