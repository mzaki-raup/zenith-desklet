//! Change notifications on folders (docs/specs/hot-reload.md): Windows
//! says when something in a folder changes, so nothing polls. A [`Watch`]
//! lives on the thread that waits on it; a [`Stopper`] ends that wait from
//! any other.

use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use windows::Win32::Foundation::{ERROR_IO_PENDING, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ACTION_MODIFIED, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OVERLAPPED,
    FILE_LIST_DIRECTORY, FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME,
    FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE, FILE_SHARE_DELETE, FILE_SHARE_READ,
    FILE_SHARE_WRITE, OPEN_EXISTING, ReadDirectoryChangesW,
};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Threading::{
    CreateEventW, INFINITE, ResetEvent, SetEvent, WaitForMultipleObjects,
};
use windows::core::{HSTRING, PCWSTR};

/// The notification buffer, in 32-bit words: 16 KB. A burst that does not
/// fit is reported as "everything may have changed".
const BUFFER_WORDS: usize = 4096;

pub(crate) fn os_error(e: windows::core::Error) -> io::Error {
    let hr = e.code().0 as u32;
    if hr & 0xFFFF_0000 == 0x8007_0000 {
        io::Error::from_raw_os_error((hr & 0xFFFF) as i32)
    } else {
        io::Error::other(e)
    }
}

pub(crate) fn event() -> io::Result<OwnedHandle> {
    // SAFETY: an unnamed manual-reset event, owned once checked.
    let event = unsafe { CreateEventW(None, true, false, PCWSTR::null()) }.map_err(os_error)?;
    // SAFETY: a valid handle that nothing else owns.
    Ok(unsafe { OwnedHandle::from_raw_handle(event.0) })
}

/// Ends a [`Watch::wait`], now and from then on, from any thread.
#[derive(Clone)]
pub struct Stopper(Arc<OwnedHandle>);

impl Stopper {
    pub fn new() -> io::Result<Self> {
        Ok(Self(Arc::new(event()?)))
    }

    /// For a wait on more than folders.
    pub(crate) fn raw(&self) -> HANDLE {
        HANDLE(self.0.as_raw_handle())
    }

    pub fn stop(&self) {
        // SAFETY: our own event handle, alive as long as `self`.
        let _ = unsafe { SetEvent(HANDLE(self.0.as_raw_handle())) };
    }
}

/// Something that changed in a watched folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    /// Its path, relative to that folder.
    pub path: PathBuf,
    /// It was there before and still is: written to, or for a folder,
    /// something in it changed. `false` for one that came, went or was
    /// given its name.
    pub modified: bool,
}

/// What a [`Watch::wait`] ended with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Seen {
    /// Something changed in the folder numbered `folder` (its place in
    /// what [`Watch::open`] was given). `names` are what
    /// changed in it; `all` says there were more than
    /// could be told, so anything in it may have changed.
    Changed {
        folder: usize,
        names: Vec<Change>,
        all: bool,
    },
    /// The time passed with no change.
    Quiet,
    /// The [`Stopper`] was used.
    Stopped,
}

/// One folder being watched. Boxed, so what Windows writes into while a
/// read is pending never moves.
struct Folder {
    handle: OwnedHandle,
    event: OwnedHandle,
    subtree: bool,
    overlapped: OVERLAPPED,
    buffer: Vec<u32>,
    /// A read is pending: Windows may write into `buffer` and `overlapped`.
    pending: bool,
}

impl Folder {
    fn raw(&self) -> HANDLE {
        HANDLE(self.handle.as_raw_handle())
    }

    /// Asks Windows for the next changes.
    fn arm(&mut self) -> io::Result<()> {
        // SAFETY: our own event handle.
        let _ = unsafe { ResetEvent(HANDLE(self.event.as_raw_handle())) };
        self.overlapped = OVERLAPPED {
            hEvent: HANDLE(self.event.as_raw_handle()),
            ..Default::default()
        };
        // SAFETY: `buffer` and `overlapped` are in a Box that outlives the
        // read: `Drop` cancels a pending read and waits for it to end
        // before either is freed. The length is the buffer's, in bytes.
        let asked = unsafe {
            ReadDirectoryChangesW(
                self.raw(),
                self.buffer.as_mut_ptr().cast(),
                (self.buffer.len() * 4) as u32,
                self.subtree,
                FILE_NOTIFY_CHANGE_FILE_NAME
                    | FILE_NOTIFY_CHANGE_DIR_NAME
                    | FILE_NOTIFY_CHANGE_LAST_WRITE
                    | FILE_NOTIFY_CHANGE_SIZE,
                None,
                Some(&mut self.overlapped),
                None,
            )
        };
        match asked {
            Ok(()) => {}
            Err(e) if e.code() == ERROR_IO_PENDING.to_hresult() => {}
            Err(e) => return Err(os_error(e)),
        }
        self.pending = true;
        Ok(())
    }

    /// What the read that just ended said, and asks for the next.
    fn take(&mut self) -> io::Result<(Vec<Change>, bool)> {
        let mut bytes = 0;
        // SAFETY: the OVERLAPPED of the read whose event is set.
        let ended = unsafe { GetOverlappedResult(self.raw(), &self.overlapped, &mut bytes, false) };
        self.pending = false;
        // A failed read (the buffer overflowed) and an empty one both mean
        // changes that could not be told.
        let names = match ended {
            Ok(()) if bytes > 0 => names(&self.buffer, bytes as usize),
            _ => None,
        };
        self.arm()?;
        Ok(match names {
            Some(names) => (names, false),
            None => (Vec::new(), true),
        })
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        if !self.pending {
            return;
        }
        let mut bytes = 0;
        // SAFETY: our own handle and the OVERLAPPED of its pending read;
        // waiting for the cancelled read to end is what makes freeing the
        // buffer afterwards sound.
        unsafe {
            let _ = CancelIoEx(self.raw(), Some(&self.overlapped));
            let _ = GetOverlappedResult(self.raw(), &self.overlapped, &mut bytes, true);
        }
    }
}

/// The changes in the first `bytes` of a notification buffer: a chain of
/// `FILE_NOTIFY_INFORMATION` (next entry's offset, action, name's length
/// in bytes, then the name in UTF-16). `None` if it is not one.
fn names(buffer: &[u32], bytes: usize) -> Option<Vec<Change>> {
    let words = bytes.div_ceil(4).min(buffer.len());
    let mut found = Vec::new();
    let mut at = 0;
    loop {
        // Entries are aligned to 32 bits.
        let next = *buffer.get(at)? as usize;
        let action = *buffer.get(at + 1)?;
        let length = *buffer.get(at + 2)? as usize;
        if next % 4 != 0 || length % 2 != 0 {
            return None;
        }
        let name_words = buffer.get(at + 3..words)?;
        let units: Vec<u16> = name_words
            .iter()
            .flat_map(|word| [*word as u16, (*word >> 16) as u16])
            .take(length / 2)
            .collect();
        if units.len() != length / 2 {
            return None;
        }
        found.push(Change {
            path: PathBuf::from(String::from_utf16_lossy(&units)),
            modified: action == FILE_ACTION_MODIFIED.0,
        });
        if next == 0 {
            return Some(found);
        }
        at += next / 4;
    }
}

/// Folders watched together, on the thread that made this.
pub struct Watch {
    #[allow(
        clippy::vec_box,
        reason = "a pending read holds each folder's address, which a Vec growing would move"
    )]
    folders: Vec<Box<Folder>>,
    stop: Stopper,
}

impl Watch {
    /// Watches each folder, with everything under it where its flag says
    /// so. Fails if one cannot be opened: a folder must exist.
    pub fn open(folders: &[(&Path, bool)], stop: &Stopper) -> io::Result<Self> {
        let mut opened = Vec::with_capacity(folders.len());
        for (path, subtree) in folders {
            // SAFETY: a NUL-terminated path; the handle returned is checked
            // and then owned. Shared in every way, so the folder and what
            // is in it can still be written, renamed and deleted.
            let handle = unsafe {
                CreateFileW(
                    &HSTRING::from(path.as_os_str()),
                    FILE_LIST_DIRECTORY.0,
                    FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                    None,
                    OPEN_EXISTING,
                    FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED,
                    None,
                )
            }
            .map_err(os_error)?;
            // SAFETY: a valid handle that nothing else owns.
            let handle = unsafe { OwnedHandle::from_raw_handle(handle.0) };
            let mut folder = Box::new(Folder {
                handle,
                event: event()?,
                subtree: *subtree,
                overlapped: OVERLAPPED::default(),
                buffer: vec![0; BUFFER_WORDS],
                pending: false,
            });
            folder.arm()?;
            opened.push(folder);
        }
        Ok(Self {
            folders: opened,
            stop: stop.clone(),
        })
    }

    /// Waits for a change in one of the folders, for at most `timeout`
    /// (for ever, without one), or until the [`Stopper`] is used.
    pub fn wait(&mut self, timeout: Option<Duration>) -> io::Result<Seen> {
        let mut handles = Vec::with_capacity(self.folders.len() + 1);
        handles.push(HANDLE(self.stop.0.as_raw_handle()));
        handles.extend(
            self.folders
                .iter()
                .map(|folder| HANDLE(folder.event.as_raw_handle())),
        );
        let ms = timeout.map_or(INFINITE, |t| {
            u32::try_from(t.as_millis()).map_or(INFINITE - 1, |ms| ms.min(INFINITE - 1))
        });
        // SAFETY: handles of our own that live through the call.
        let woke = unsafe { WaitForMultipleObjects(&handles, false, ms) };
        if woke == WAIT_TIMEOUT {
            return Ok(Seen::Quiet);
        }
        let index = woke.0.wrapping_sub(WAIT_OBJECT_0.0) as usize;
        match index {
            0 => Ok(Seen::Stopped),
            n if n <= self.folders.len() => {
                let (names, all) = self.folders[n - 1].take()?;
                Ok(Seen::Changed {
                    folder: n - 1,
                    names,
                    all,
                })
            }
            _ => Err(io::Error::last_os_error()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("zenith-watch-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("inner")).expect("made");
        dir
    }

    /// Every name reported until the folders have been quiet for a moment.
    fn drain(watch: &mut Watch) -> Vec<(usize, PathBuf)> {
        let mut seen = Vec::new();
        loop {
            match watch.wait(Some(Duration::from_millis(300))).expect("waits") {
                Seen::Changed { folder, names, all } => {
                    assert!(!all);
                    seen.extend(names.into_iter().map(|name| (folder, name.path)));
                }
                Seen::Quiet => return seen,
                Seen::Stopped => panic!("nobody stopped it"),
            }
        }
    }

    #[test]
    fn a_change_is_reported_with_its_name_and_nothing_is_said_of_a_quiet_folder() {
        let dir = scratch("names");
        let stop = Stopper::new().expect("an event");
        let mut watch =
            Watch::open(&[(&dir, false), (&dir.join("inner"), true)], &stop).expect("opens");
        assert_eq!(
            watch.wait(Some(Duration::from_millis(50))).expect("waits"),
            Seen::Quiet
        );
        std::fs::write(dir.join("config.toml"), "a").expect("written");
        let seen = drain(&mut watch);
        assert!(
            seen.contains(&(0, PathBuf::from("config.toml"))),
            "{seen:?}"
        );
        // The first folder is not watched below itself; the second is.
        std::fs::create_dir_all(dir.join("inner").join("deep")).expect("made");
        std::fs::write(dir.join("inner").join("deep").join("x.toml"), "b").expect("written");
        let seen = drain(&mut watch);
        assert!(
            seen.contains(&(1, PathBuf::from("deep").join("x.toml"))),
            "{seen:?}"
        );
        assert!(
            seen.iter()
                .all(|(folder, name)| *folder == 1 || name == Path::new("inner")),
            "{seen:?}"
        );
        drop(watch);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_stopper_ends_a_wait_from_another_thread_and_keeps_it_ended() {
        let dir = scratch("stop");
        let stop = Stopper::new().expect("an event");
        let mut watch = Watch::open(&[(&dir, true)], &stop).expect("opens");
        let other = stop.clone();
        let stopping = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            other.stop();
        });
        assert_eq!(watch.wait(None).expect("waits"), Seen::Stopped);
        stopping.join().expect("joined");
        assert_eq!(watch.wait(None).expect("waits"), Seen::Stopped);
        drop(watch);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_folder_that_is_not_there_cannot_be_watched() {
        let stop = Stopper::new().expect("an event");
        let gone = std::env::temp_dir().join("zenith-watch-no-such-folder");
        assert!(Watch::open(&[(&gone, true)], &stop).is_err());
    }

    #[test]
    fn a_notification_buffer_is_read_entry_by_entry_and_a_broken_one_is_refused() {
        // "ab" then "c": next offset, action, length in bytes, UTF-16.
        let a = u32::from(b'a') | (u32::from(b'b') << 16);
        let buffer = [16, 1, 4, a, 0, 3, 2, u32::from(b'c')];
        let change = |path: &str, modified| Change {
            path: PathBuf::from(path),
            modified,
        };
        assert_eq!(
            names(&buffer, 32),
            Some(vec![change("ab", false), change("c", true)])
        );
        // A name longer than what was written, and an offset off the end.
        assert_eq!(names(&[0, 1, 400, a], 16), None);
        assert_eq!(names(&[64, 1, 2, a], 16), None);
        assert_eq!(names(&[], 0), None);
    }
}
