//! The settings pipe (docs/specs/settings-app.md §4.1): the host serves it,
//! the settings window connects. Duplex and overlapped, so one thread can
//! wait for a frame while another writes one; local clients only; only
//! this user and SYSTEM may open it; and each end checks that the other is
//! this same exe before it trusts a byte.
//!
//! What crosses it is `zenith_core::ipc`.

use std::ffi::c_void;
use std::io::{self, Read, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use windows::Win32::Foundation::{
    ERROR_BROKEN_PIPE, ERROR_IO_PENDING, ERROR_NO_DATA, ERROR_PIPE_CONNECTED,
    ERROR_PIPE_NOT_CONNECTED, GENERIC_READ, GENERIC_WRITE, HANDLE, HLOCAL, INVALID_HANDLE_VALUE,
    LocalFree,
};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{
    GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER,
    TokenUser,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, FILE_FLAGS_AND_ATTRIBUTES,
    FILE_SHARE_NONE, OPEN_EXISTING, PIPE_ACCESS_DUPLEX, ReadFile, SECURITY_IDENTIFICATION,
    SECURITY_SQOS_PRESENT, WriteFile,
};
use windows::Win32::System::IO::{GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, GetNamedPipeClientProcessId,
    GetNamedPipeServerProcessId, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE,
    PIPE_WAIT,
};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{
    CreateEventW, GetCurrentProcess, GetCurrentProcessId, OpenProcess, OpenProcessToken,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::core::{HSTRING, PCWSTR, PWSTR};

/// What each direction of the pipe buffers.
const BUFFER: u32 = 64 * 1024;

/// The Windows session this process runs in, for the pipe's name.
pub fn session_id() -> u32 {
    let mut session = 0;
    // SAFETY: our own process id; `session` receives the answer.
    if unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session) }.is_err() {
        return 0;
    }
    session
}

/// One end of the pipe. Reads and writes go through `&Pipe`, from one
/// thread each at a time.
pub struct Pipe {
    handle: OwnedHandle,
    reading: Io,
    writing: Io,
    server: bool,
}

/// A manual-reset event for one direction's overlapped calls, and a lock
/// so only one call at a time uses it.
struct Io {
    event: OwnedHandle,
    lock: Mutex<()>,
}

impl Io {
    fn new() -> io::Result<Self> {
        // SAFETY: an unnamed manual-reset event, owned once checked.
        let event = unsafe { CreateEventW(None, true, false, PCWSTR::null()) }.map_err(os_error)?;
        // SAFETY: a valid handle that nothing else owns.
        let event = unsafe { OwnedHandle::from_raw_handle(event.0) };
        Ok(Self {
            event,
            lock: Mutex::new(()),
        })
    }
}

impl Pipe {
    /// The host's end of the pipe `name`. Refused if a pipe of that name
    /// exists already, so nobody can stand in for the host.
    pub fn create(name: &str) -> io::Result<Self> {
        let security = OwnOnly::new()?;
        // SAFETY: a NUL-terminated name and security attributes that live
        // through the call; the handle returned is checked and then owned.
        let handle = unsafe {
            CreateNamedPipeW(
                &HSTRING::from(path(name)),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                BUFFER,
                BUFFER,
                0,
                Some(&security.attributes),
            )
        };
        if handle == INVALID_HANDLE_VALUE || handle.is_invalid() {
            return Err(io::Error::last_os_error());
        }
        Self::wrap(handle, true)
    }

    /// The settings window's end. Fails while the host has no pipe, or has
    /// a window connected already (`ERROR_PIPE_BUSY`).
    pub fn connect(name: &str) -> io::Result<Self> {
        // SAFETY: a NUL-terminated name; the handle returned is checked and
        // then owned. Identification only: the server can't act as us.
        let handle = unsafe {
            CreateFileW(
                &HSTRING::from(path(name)),
                (GENERIC_READ | GENERIC_WRITE).0,
                FILE_SHARE_NONE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_OVERLAPPED
                    | FILE_FLAGS_AND_ATTRIBUTES(
                        SECURITY_SQOS_PRESENT.0 | SECURITY_IDENTIFICATION.0,
                    ),
                None,
            )
        }
        .map_err(os_error)?;
        Self::wrap(handle, false)
    }

    fn wrap(handle: HANDLE, server: bool) -> io::Result<Self> {
        // SAFETY: a valid handle that nothing else owns.
        let handle = unsafe { OwnedHandle::from_raw_handle(handle.0) };
        Ok(Self {
            handle,
            reading: Io::new()?,
            writing: Io::new()?,
            server,
        })
    }

    fn raw(&self) -> HANDLE {
        HANDLE(self.handle.as_raw_handle())
    }

    /// The host waits here for a settings window to connect. A window
    /// that came and went before the host was waiting is skipped.
    pub fn accept(&self) -> io::Result<()> {
        loop {
            let result = self.overlapped(&self.reading, |ov| {
                // SAFETY: our own pipe; `ov` lives until the call completes.
                unsafe { ConnectNamedPipe(self.raw(), Some(ov)) }
            });
            match result {
                Err(e) if e.raw_os_error() == Some(ERROR_PIPE_CONNECTED.0 as i32) => return Ok(()),
                Err(e) if e.raw_os_error() == Some(ERROR_NO_DATA.0 as i32) => self.disconnect(),
                other => return other.map(|_| ()),
            }
        }
    }

    /// The host lets the window go, failing any read or write still
    /// waiting, and frees the pipe for the next one.
    pub fn disconnect(&self) {
        // SAFETY: our own pipe.
        let _ = unsafe { DisconnectNamedPipe(self.raw()) };
    }

    /// Whether the process at the other end runs `exe`. A process that
    /// can't be asked, or has gone, is not.
    pub fn peer_runs(&self, exe: &Path) -> bool {
        let mut pid = 0;
        // SAFETY: our own pipe; `pid` receives the answer.
        let asked = unsafe {
            if self.server {
                GetNamedPipeClientProcessId(self.raw(), &mut pid)
            } else {
                GetNamedPipeServerProcessId(self.raw(), &mut pid)
            }
        };
        if asked.is_err() {
            return false;
        }
        process_image(pid).is_some_and(|image| same_file_name(&image, exe))
    }

    /// Runs one overlapped call and waits for it: the bytes it moved.
    fn overlapped(
        &self,
        io: &Io,
        call: impl FnOnce(*mut OVERLAPPED) -> windows::core::Result<()>,
    ) -> io::Result<usize> {
        let _only = io.lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut ov = OVERLAPPED {
            hEvent: HANDLE(io.event.as_raw_handle()),
            ..Default::default()
        };
        if let Err(e) = call(&mut ov)
            && e.code() != ERROR_IO_PENDING.to_hresult()
        {
            return Err(os_error(e));
        }
        let mut moved = 0;
        // SAFETY: the OVERLAPPED the call was given, waited for here before
        // it goes out of scope.
        unsafe { GetOverlappedResult(self.raw(), &ov, &mut moved, true) }.map_err(os_error)?;
        Ok(moved as usize)
    }
}

impl Read for &Pipe {
    /// `Ok(0)` once the other end has gone or is going (Windows says
    /// "broken", "being closed" or "not connected" for it).
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let result = self.overlapped(&self.reading, |ov| {
            // SAFETY: `buf` outlives the call, which is waited for.
            unsafe { ReadFile(self.raw(), Some(buf), None, Some(ov)) }
        });
        match result {
            Err(e)
                if [
                    ERROR_BROKEN_PIPE.0,
                    ERROR_NO_DATA.0,
                    ERROR_PIPE_NOT_CONNECTED.0,
                ]
                .map(|c| Some(c as i32))
                .contains(&e.raw_os_error()) =>
            {
                Ok(0)
            }
            other => other,
        }
    }
}

impl Write for &Pipe {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.overlapped(&self.writing, |ov| {
            // SAFETY: `buf` outlives the call, which is waited for.
            unsafe { WriteFile(self.raw(), Some(buf), None, Some(ov)) }
        })
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// `\\.\pipe\<name>`.
fn path(name: &str) -> String {
    format!(r"\\.\pipe\{name}")
}

/// The full path of the exe process `pid` runs.
fn process_image(pid: u32) -> Option<PathBuf> {
    // SAFETY: a query-only handle, closed when the guard drops; the buffer
    // and its length go to the call together.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let process = OwnedHandle::from_raw_handle(process.0);
        let mut buf = vec![0u16; 1024];
        let mut len = buf.len() as u32;
        QueryFullProcessImageNameW(
            HANDLE(process.as_raw_handle()),
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .ok()?;
        Some(PathBuf::from(String::from_utf16_lossy(
            &buf[..len as usize],
        )))
    }
}

/// The same file, as Windows compares paths: case ignored.
fn same_file_name(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

/// Security attributes that let only this user and SYSTEM open the pipe.
/// A pipe's default lets everyone read it.
struct OwnOnly {
    attributes: SECURITY_ATTRIBUTES,
    descriptor: PSECURITY_DESCRIPTOR,
}

impl OwnOnly {
    fn new() -> io::Result<Self> {
        let sid = current_user_sid()?;
        let sddl = HSTRING::from(format!("D:P(A;;GA;;;{sid})(A;;GA;;;SY)"));
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // SAFETY: a NUL-terminated SDDL string; the descriptor is freed in
        // Drop with LocalFree, as the call requires.
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                &sddl,
                SDDL_REVISION_1,
                &mut descriptor,
                None,
            )
        }
        .map_err(os_error)?;
        Ok(Self {
            attributes: SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: descriptor.0,
                bInheritHandle: false.into(),
            },
            descriptor,
        })
    }
}

impl Drop for OwnOnly {
    fn drop(&mut self) {
        // SAFETY: allocated by ConvertStringSecurityDescriptorToSecurityDescriptorW,
        // freed once.
        let _ = unsafe { LocalFree(Some(HLOCAL(self.descriptor.0))) };
    }
}

/// This process's user, as an SDDL SID string (`S-1-5-21-…`).
fn current_user_sid() -> io::Result<String> {
    // SAFETY: our own process's token, closed by the guard; the buffer is
    // sized by the first call and holds a TOKEN_USER after the second; the
    // string the SID becomes is freed with LocalFree.
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).map_err(os_error)?;
        let token = OwnedHandle::from_raw_handle(token.0);
        let token = HANDLE(token.as_raw_handle());
        let mut len = 0;
        let _ = GetTokenInformation(token, TokenUser, None, 0, &mut len);
        // u64s, so the buffer is aligned for TOKEN_USER.
        let mut buf = vec![0u64; (len as usize).div_ceil(8)];
        GetTokenInformation(
            token,
            TokenUser,
            Some(buf.as_mut_ptr().cast::<c_void>()),
            len,
            &mut len,
        )
        .map_err(os_error)?;
        let user = &*buf.as_ptr().cast::<TOKEN_USER>();
        let mut text = PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &mut text).map_err(os_error)?;
        let sid = text
            .to_string()
            .map_err(|e| io::Error::other(e.to_string()));
        let _ = LocalFree(Some(HLOCAL(text.0.cast())));
        sid
    }
}

/// A Windows error as the `io::Error` of its Win32 code, so
/// `raw_os_error` and `kind` work.
fn os_error(e: windows::core::Error) -> io::Error {
    let hr = e.code().0 as u32;
    if hr & 0xFFFF_0000 == 0x8007_0000 {
        io::Error::from_raw_os_error((hr & 0xFFFF) as i32)
    } else {
        io::Error::other(e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::time::Duration;

    fn name(test: &str) -> String {
        format!("ZenithDesklet.Test.{}.{test}", std::process::id())
    }

    /// Connects, retrying while the server is still freeing the pipe.
    fn connect(name: &str) -> Pipe {
        for _ in 0..100 {
            if let Ok(pipe) = Pipe::connect(name) {
                return pipe;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("could not connect to {name}");
    }

    #[test]
    fn bytes_cross_both_ways_while_a_read_is_waiting() {
        let name = name("duplex");
        let server = Arc::new(Pipe::create(&name).unwrap());
        // Only one host can have the name.
        assert!(Pipe::create(&name).is_err());
        let host = Arc::clone(&server);
        let accepted = std::thread::spawn(move || {
            host.accept().unwrap();
            let mut got = [0u8; 5];
            (&*host).read_exact(&mut got).unwrap();
            got
        });
        let client = connect(&name);
        // The server is blocked reading; the client reads too, and the
        // server's write still goes through.
        let reader = std::thread::scope(|s| {
            let reading = s.spawn(|| {
                let mut got = [0u8; 3];
                (&client).read_exact(&mut got).unwrap();
                got
            });
            std::thread::sleep(Duration::from_millis(50));
            (&*server).write_all(b"abc").unwrap();
            reading.join().unwrap()
        });
        assert_eq!(&reader, b"abc");
        (&client).write_all(b"hello").unwrap();
        assert_eq!(&accepted.join().unwrap(), b"hello");
    }

    #[test]
    fn a_second_window_is_refused_and_the_next_one_is_served() {
        let name = name("second");
        let server = Arc::new(Pipe::create(&name).unwrap());
        let host = Arc::clone(&server);
        let serve = std::thread::spawn(move || {
            // Each window that goes is let go; the first to send a byte is
            // the answer.
            loop {
                host.accept().unwrap();
                let mut byte = [0u8; 1];
                if (&*host).read(&mut byte).unwrap() == 1 {
                    return byte[0];
                }
                host.disconnect();
            }
        });
        let first = connect(&name);
        assert!(Pipe::connect(&name).is_err(), "one window at a time");
        drop(first);
        let next = connect(&name);
        (&next).write_all(&[7]).unwrap();
        assert_eq!(serve.join().unwrap(), 7);
    }

    #[test]
    fn each_end_knows_whether_the_other_runs_this_exe() {
        let name = name("peer");
        let server = Arc::new(Pipe::create(&name).unwrap());
        let host = Arc::clone(&server);
        let accepted = std::thread::spawn(move || host.accept());
        let client = connect(&name);
        accepted.join().unwrap().unwrap();
        let exe = std::env::current_exe().unwrap();
        assert!(server.peer_runs(&exe));
        assert!(client.peer_runs(&exe));
        let other = exe.with_file_name("someone-else.exe");
        assert!(!server.peer_runs(&other));
        assert!(!client.peer_runs(&other));
    }

    #[test]
    fn the_session_is_known() {
        // Tests run in a user's session or in session 0 under a service;
        // either way the call answers, and agrees with itself.
        assert_eq!(session_id(), session_id());
    }
}
