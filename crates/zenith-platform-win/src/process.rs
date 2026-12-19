//! Child processes (threads-and-scheduling rules): every internal child is
//! started here, with `CREATE_NO_WINDOW` so no console flashes.

use std::ffi::OsStr;
use std::io;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{CREATE_NO_WINDOW, WaitForSingleObject};

/// A child started by [`spawn_hidden`].
pub struct Child(std::process::Child);

/// Starts `exe` with `args`, the environment of this process plus `env`, and
/// no console window.
pub fn spawn_hidden(exe: &Path, args: &[&OsStr], env: &[(&str, &OsStr)]) -> io::Result<Child> {
    let mut command = Command::new(exe);
    command.args(args).creation_flags(CREATE_NO_WINDOW.0);
    for (key, value) in env {
        command.env(key, value);
    }
    command.spawn().map(Child)
}

impl Child {
    pub fn id(&self) -> u32 {
        self.0.id()
    }

    /// Waits up to `timeout` for the child to exit: its exit code if it
    /// has (an NTSTATUS such as 0xC0000005 for a hard crash).
    pub fn wait_timeout(&mut self, timeout: Duration) -> Option<u32> {
        let ms = timeout.as_millis().min(u128::from(u32::MAX - 1)) as u32;
        // SAFETY: the child's own process handle, alive while `self` is.
        let woke = unsafe { WaitForSingleObject(HANDLE(self.0.as_raw_handle()), ms) };
        if woke != WAIT_OBJECT_0 {
            return None;
        }
        match self.0.try_wait() {
            Ok(Some(status)) => Some(status.code().map_or(1, |c| c as u32)),
            _ => None,
        }
    }

    /// Ends the child and waits for it to be gone.
    pub fn terminate(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_exit_code_is_read_and_a_running_child_is_ended() {
        let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        let cmd = &Path::new(&root).join(r"System32\cmd.exe");
        let mut quick = spawn_hidden(cmd, &[OsStr::new("/c"), OsStr::new("exit 7")], &[]).unwrap();
        assert_eq!(quick.wait_timeout(Duration::from_secs(10)), Some(7));
        let mut slow = spawn_hidden(
            cmd,
            &[OsStr::new("/c"), OsStr::new("ping -n 30 127.0.0.1 >nul")],
            &[],
        )
        .unwrap();
        assert_eq!(slow.wait_timeout(Duration::from_millis(50)), None);
        slow.terminate();
        assert!(slow.wait_timeout(Duration::ZERO).is_some());
    }
}
