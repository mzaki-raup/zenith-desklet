//! Child processes (threads-and-scheduling rules): every internal child is
//! started here, with `CREATE_NO_WINDOW` so no console flashes.

use std::ffi::OsStr;
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{ChildStderr, ChildStdout, Command, Stdio};
use std::time::Duration;

use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject, TerminateJobObject,
};
use windows::Win32::System::Threading::{CREATE_NO_WINDOW, WaitForSingleObject};
use windows::core::PCWSTR;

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

/// A program whose output is read (docs/specs/log-scroller.md §4): hidden,
/// with nothing to read itself, in a job that ends it and everything it
/// started when this is dropped or Zenith ends, however it ends.
pub struct Piped {
    child: std::process::Child,
    job: OwnedHandle,
}

/// Starts `exe` with `args`, each passed whole and through no shell.
pub fn spawn_piped(
    exe: &Path,
    args: &[String],
    env: &[(&str, &str)],
) -> io::Result<(Piped, ChildStdout, ChildStderr)> {
    // SAFETY: an unnamed job with default security; checked, then owned.
    let job = unsafe { CreateJobObjectW(None, PCWSTR::null()) }.map_err(crate::watch::os_error)?;
    // SAFETY: a valid handle that nothing else owns.
    let job = unsafe { OwnedHandle::from_raw_handle(job.0) };
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    // SAFETY: the structure this class takes, with its size.
    unsafe {
        SetInformationJobObject(
            HANDLE(job.as_raw_handle()),
            JobObjectExtendedLimitInformation,
            std::ptr::from_ref(&limits).cast(),
            size_of_val(&limits) as u32,
        )
    }
    .map_err(crate::watch::os_error)?;
    let mut command = Command::new(exe);
    command
        .args(args)
        .creation_flags(CREATE_NO_WINDOW.0)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (key, value) in env {
        command.env(key, value);
    }
    let mut child = command.spawn()?;
    // SAFETY: our own job and the child just started.
    let joined = unsafe {
        AssignProcessToJobObject(HANDLE(job.as_raw_handle()), HANDLE(child.as_raw_handle()))
    };
    let pipes = (child.stdout.take(), child.stderr.take());
    match (joined, pipes) {
        (Ok(()), (Some(out), Some(err))) => Ok((Piped { child, job }, out, err)),
        (joined, _) => {
            // Never left running where nothing would end it.
            let _ = child.kill();
            let _ = child.wait();
            Err(joined.map_or_else(crate::watch::os_error, |()| {
                io::Error::other("it has no output to read")
            }))
        }
    }
}

impl Piped {
    /// Ends it and everything it started, which closes its output.
    pub fn end(&self) {
        // SAFETY: our own job.
        let _ = unsafe { TerminateJobObject(HANDLE(self.job.as_raw_handle()), 1) };
    }

    /// Waits for it to be gone: its exit code.
    pub fn wait(&mut self) -> Option<i32> {
        self.child.wait().ok()?.code()
    }
}

/// `name` in Windows' own folder (`wsl.exe`, `OpenSSH\ssh.exe`), never one
/// of that name found elsewhere; `None` if it is not there.
pub fn system_program(name: &str) -> Option<PathBuf> {
    let root = std::env::var_os("SystemRoot")?;
    let path = Path::new(&root).join("System32").join(name);
    path.is_file().then_some(path)
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use super::*;

    #[test]
    fn a_piped_program_is_read_and_its_whole_tree_is_ended() {
        let cmd = system_program("cmd.exe").unwrap();
        let args = |line: &str| vec!["/c".to_owned(), line.to_owned()];
        let (mut quick, mut out, _err) =
            spawn_piped(&cmd, &args("echo %ZENITH_T%"), &[("ZENITH_T", "hi")]).unwrap();
        let mut text = String::new();
        out.read_to_string(&mut text).unwrap();
        assert_eq!((text.trim(), quick.wait()), ("hi", Some(0)));
        // `ping` is cmd's child: its output closes only when both are gone.
        let began = std::time::Instant::now();
        let (slow, mut out, _err) = spawn_piped(&cmd, &args("ping -n 60 127.0.0.1"), &[]).unwrap();
        slow.end();
        out.read_to_string(&mut text).unwrap();
        assert!(began.elapsed() < Duration::from_secs(20));
        assert_eq!(system_program("no-such-program.exe"), None);
    }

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
