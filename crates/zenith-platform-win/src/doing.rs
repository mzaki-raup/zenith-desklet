//! What the host is working on, for the supervisor to read once the host is
//! gone (DESIGN §11.3, ADR-052): a widget that crashes or freezes the
//! process can't be named by the process itself. A small piece of memory
//! the two share: the host's UI thread writes, and the supervisor reads
//! only after the host has ended.

use std::cell::Cell;
use std::io;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::ptr::NonNull;

use windows::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP_WRITE, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile,
    OpenFileMappingW, PAGE_READWRITE, UnmapViewOfFile,
};
use windows::core::HSTRING;

/// The environment variable that gives a host the name of its supervisor's
/// memory.
pub const ENV: &str = "ZENITH_DOING";

/// The text's length in the first byte, then the text.
const SIZE: usize = 256;
type Note = [u8; SIZE];
const NOTHING: Note = [0; SIZE];

/// The name a supervisor with process id `pid` gives it.
pub fn name(pid: u32) -> String {
    format!(r"Local\ZenithDesklet.Doing.{pid}")
}

/// The memory as this process sees it, until dropped.
struct View {
    at: NonNull<Note>,
    _mapping: OwnedHandle,
}

impl View {
    /// `mapping` is one of at least [`SIZE`] bytes.
    fn new(mapping: OwnedHandle) -> io::Result<Self> {
        let handle = std::os::windows::io::AsRawHandle::as_raw_handle(&mapping);
        let handle = windows::Win32::Foundation::HANDLE(handle);
        // SAFETY: our own handle; Windows refuses a view larger than the
        // mapping, and the address is checked.
        let view = unsafe { MapViewOfFile(handle, FILE_MAP_WRITE, 0, 0, SIZE) };
        let at = NonNull::new(view.Value.cast()).ok_or_else(io::Error::last_os_error)?;
        Ok(Self {
            at,
            _mapping: mapping,
        })
    }

    fn read(&self) -> Note {
        // SAFETY: a mapped view of this size and no alignment to keep.
        // Volatile, since another process may have written it.
        unsafe { self.at.as_ptr().read_volatile() }
    }

    fn write(&self, note: &Note) {
        // SAFETY: as in `read`; only this process writes while it runs.
        unsafe { self.at.as_ptr().write_volatile(*note) }
    }
}

impl Drop for View {
    fn drop(&mut self) {
        let view = MEMORY_MAPPED_VIEW_ADDRESS {
            Value: self.at.as_ptr().cast(),
        };
        // SAFETY: the view made in `new`, which nothing uses any more.
        let _ = unsafe { UnmapViewOfFile(view) };
    }
}

/// The supervisor's end.
pub struct Board(View);

impl Board {
    pub fn create(name: &str) -> io::Result<Self> {
        // SAFETY: memory backed by no file, with the default security, which
        // lets in this user only; the handle is checked and then owned.
        let mapping = unsafe {
            CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                None,
                PAGE_READWRITE,
                0,
                SIZE as u32,
                &HSTRING::from(name),
            )
        }
        .map_err(crate::watch::os_error)?;
        // SAFETY: a valid handle that nothing else owns.
        let mapping = unsafe { OwnedHandle::from_raw_handle(mapping.0) };
        View::new(mapping).map(Self)
    }

    /// What the host was working on when it ended, if anything.
    pub fn read(&self) -> Option<String> {
        text_of(&self.0.read())
    }

    /// For the next host to start with.
    pub fn clear(&self) {
        self.0.write(&NOTHING);
    }
}

thread_local! {
    /// The host's end; only its UI thread has one.
    static VIEW: Cell<Option<&'static View>> = const { Cell::new(None) };
}

/// Lets [`note`] on this thread reach the supervisor the environment names,
/// if it names one. Called once, by the UI thread.
pub fn connect() {
    let Ok(name) = std::env::var(ENV) else {
        return;
    };
    // SAFETY: a lookup by name; the handle is checked and then owned.
    let view = unsafe { OpenFileMappingW(FILE_MAP_WRITE.0, false, &HSTRING::from(name)) }
        .map_err(crate::watch::os_error)
        .and_then(|handle| {
            // SAFETY: a valid handle that nothing else owns.
            View::new(unsafe { OwnedHandle::from_raw_handle(handle.0) })
        });
    match view {
        // Kept until the process ends, which is when it is read.
        Ok(view) => VIEW.set(Some(Box::leak(Box::new(view)))),
        Err(e) => {
            tracing::warn!(target: "activity", "a crash will not say which widget it was in: {e}");
        }
    }
}

/// Says this thread is working on `what`, until the guard goes.
pub fn note(what: &str) -> Noted {
    let Some(view) = VIEW.get() else {
        return Noted(None);
    };
    let before = view.read();
    view.write(&note_of(what));
    Noted(Some((view, before)))
}

/// Puts back what was noted before, unless the thread is falling over: then
/// the note is what the supervisor is to find.
pub struct Noted(Option<(&'static View, Note)>);

impl Drop for Noted {
    fn drop(&mut self) {
        if let Some((view, before)) = &self.0
            && !std::thread::panicking()
        {
            view.write(before);
        }
    }
}

/// `what`, cut to fit at a whole character.
fn note_of(what: &str) -> Note {
    let mut end = what.len().min(SIZE - 1);
    while !what.is_char_boundary(end) {
        end -= 1;
    }
    let mut note = NOTHING;
    note[0] = end as u8;
    note[1..=end].copy_from_slice(&what.as_bytes()[..end]);
    note
}

fn text_of(note: &Note) -> Option<String> {
    let text = note.get(1..=usize::from(note[0]))?;
    (!text.is_empty()).then(|| String::from_utf8_lossy(text).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_note_is_cut_at_a_whole_character() {
        assert_eq!(text_of(&note_of("")), None);
        assert_eq!(text_of(&note_of("clock#1")).as_deref(), Some("clock#1"));
        let long = "é".repeat(200);
        assert_eq!(text_of(&note_of(&long)), Some("é".repeat(127)));
    }

    #[test]
    fn the_supervisor_reads_what_is_noted_and_what_a_panic_left() {
        let name = format!("{}.test", name(std::process::id()));
        let board = Board::create(&name).unwrap();
        assert_eq!(board.read(), None);
        // The host's end, as `connect` opens it; this test has a thread, and
        // so a view, of its own.
        // SAFETY: a lookup by name; the handle is checked and then owned.
        let handle =
            unsafe { OpenFileMappingW(FILE_MAP_WRITE.0, false, &HSTRING::from(&name)) }.unwrap();
        // SAFETY: a valid handle that nothing else owns.
        let view = View::new(unsafe { OwnedHandle::from_raw_handle(handle.0) }).unwrap();
        VIEW.set(Some(Box::leak(Box::new(view))));
        let outer = note("clock#1");
        {
            let _inner = note("dock#1");
            assert_eq!(board.read().as_deref(), Some("dock#1"));
        }
        assert_eq!(board.read().as_deref(), Some("clock#1"));
        drop(outer);
        assert_eq!(board.read(), None);
        let fell = std::panic::catch_unwind(|| {
            let _falls = note("cube#1");
            panic!("on purpose, for this test");
        });
        assert!(fell.is_err());
        assert_eq!(board.read().as_deref(), Some("cube#1"));
        board.clear();
        assert_eq!(board.read(), None);
    }
}
