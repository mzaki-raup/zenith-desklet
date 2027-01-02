//! The supervisor's named pipe (DESIGN §11.3): the host writes one byte per
//! heartbeat, and one more just before it exits on purpose or to be started
//! again. The pipe takes
//! local clients only, and its default security lets only this user (and
//! SYSTEM and administrators) write to it.

use std::fs::File;
use std::io::{self, Write};
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::time::Duration;

use windows::Win32::Foundation::{ERROR_PIPE_CONNECTED, HANDLE, INVALID_HANDLE_VALUE};
use windows::Win32::Storage::FileSystem::{
    FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND, ReadFile,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows::core::HSTRING;

/// The environment variable that gives a host its supervisor's pipe. A host
/// started with it is the supervisor's and doesn't claim the single-instance
/// mutex.
pub const PIPE_ENV: &str = "ZENITH_SUPERVISOR_PIPE";
/// How often the host's UI thread beats.
pub const BEAT_EVERY: Duration = Duration::from_secs(5);
const BEAT: u8 = b'H';
const CLEAN_EXIT: u8 = b'X';
const AGAIN: u8 = b'R';
const UPDATE: u8 = b'U';

/// What came down the pipe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal {
    Beat,
    /// The host is about to exit on purpose.
    CleanExit,
    /// It is about to exit, to be started again as usual: the user chose
    /// what to do in safe mode.
    Again,
    /// It is about to exit for its downloaded update to be put in place.
    Update,
}

/// `\\.\pipe\<name>`.
pub fn pipe_path(name: &str) -> String {
    format!(r"\\.\pipe\{name}")
}

/// The pipe name a supervisor with process id `pid` serves.
pub fn pipe_name(pid: u32) -> String {
    format!("ZenithDesklet.Supervisor.{pid}")
}

/// The supervisor's end.
pub struct Server {
    pipe: OwnedHandle,
}

impl Server {
    /// Makes the pipe `name`. Refused if one of that name exists already
    /// (another process got there first).
    pub fn create(name: &str) -> io::Result<Self> {
        // SAFETY: a NUL-terminated name; the handle returned is checked and
        // then owned.
        let handle = unsafe {
            CreateNamedPipeW(
                &HSTRING::from(pipe_path(name)),
                PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                0,
                512,
                0,
                None,
            )
        };
        if handle == INVALID_HANDLE_VALUE || handle.is_invalid() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: a valid handle that nothing else owns.
        let pipe = unsafe { OwnedHandle::from_raw_handle(handle.0) };
        Ok(Self { pipe })
    }

    /// Serves one host after another on a thread of its own, calling `on`
    /// for every signal. Each host connects, writes, and is gone when it
    /// exits; the pipe then waits for the next.
    pub fn serve(self, mut on: impl FnMut(Signal) + Send + 'static) -> io::Result<()> {
        std::thread::Builder::new()
            .name("heartbeat".into())
            .spawn(move || {
                let handle = HANDLE(std::os::windows::io::AsRawHandle::as_raw_handle(&self.pipe));
                loop {
                    // SAFETY: our own pipe, served on this thread only.
                    let connected = unsafe { ConnectNamedPipe(handle, None) };
                    if let Err(e) = connected
                        && e.code() != ERROR_PIPE_CONNECTED.to_hresult()
                    {
                        tracing::error!(target: "supervisor", "the heartbeat pipe stopped: {e}");
                        return;
                    }
                    let mut buf = [0u8; 64];
                    loop {
                        let mut read = 0u32;
                        // SAFETY: `buf` outlives the call; `read` receives
                        // its count.
                        if unsafe { ReadFile(handle, Some(&mut buf), Some(&mut read), None) }
                            .is_err()
                            || read == 0
                        {
                            break;
                        }
                        for &byte in &buf[..read as usize] {
                            match byte {
                                BEAT => on(Signal::Beat),
                                CLEAN_EXIT => on(Signal::CleanExit),
                                AGAIN => on(Signal::Again),
                                UPDATE => on(Signal::Update),
                                _ => {}
                            }
                        }
                    }
                    // SAFETY: our own pipe; frees it for the next host.
                    let _ = unsafe { DisconnectNamedPipe(handle) };
                }
            })
            .map(|_| ())
    }
}

/// The host's end.
pub struct Client(File);

impl Client {
    /// Connects to the pipe the environment names, if it names one.
    pub fn from_env() -> Option<io::Result<Self>> {
        let name = std::env::var(PIPE_ENV).ok()?;
        Some(Self::connect(&name))
    }

    pub fn connect(name: &str) -> io::Result<Self> {
        std::fs::OpenOptions::new()
            .write(true)
            .open(pipe_path(name))
            .map(Self)
    }

    /// One heartbeat. The pipe has room, since the supervisor reads all
    /// the time, so this doesn't wait.
    pub fn beat(&mut self) -> io::Result<()> {
        self.0.write_all(&[BEAT])
    }

    /// Says the host is exiting on purpose, so the supervisor doesn't start
    /// it again.
    pub fn clean_exit(&mut self) -> io::Result<()> {
        self.0.write_all(&[CLEAN_EXIT])
    }

    /// Says the host is exiting to be started again as usual.
    pub fn again(&mut self) -> io::Result<()> {
        self.0.write_all(&[AGAIN])
    }

    /// Says the host is exiting for the supervisor to put its update in
    /// place.
    pub fn update(&mut self) -> io::Result<()> {
        self.0.write_all(&[UPDATE])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn beats_and_the_clean_exit_arrive_from_one_host_after_another() {
        let name = format!("ZenithDesklet.Test.{}", std::process::id());
        let server = Server::create(&name).unwrap();
        // Only one supervisor can have the name.
        assert!(Server::create(&name).is_err());
        let (tx, rx) = mpsc::channel();
        server.serve(move |s| tx.send(s).unwrap()).unwrap();
        let wait = || rx.recv_timeout(Duration::from_secs(5)).unwrap();
        {
            let mut host = Client::connect(&name).unwrap();
            host.beat().unwrap();
            host.clean_exit().unwrap();
            assert_eq!(wait(), Signal::Beat);
            assert_eq!(wait(), Signal::CleanExit);
        }
        // The first host is gone; the next connects to the same pipe. The
        // server may still be freeing it.
        let mut next = None;
        for _ in 0..50 {
            match Client::connect(&name) {
                Ok(c) => {
                    next = Some(c);
                    break;
                }
                Err(_) => std::thread::sleep(Duration::from_millis(20)),
            }
        }
        next.expect("the second host connects").beat().unwrap();
        assert_eq!(wait(), Signal::Beat);
    }
}
