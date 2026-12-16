//! What every running role does first: find the data folder, start logging,
//! install the crash report.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};

use zenith_core::DataDir;
use zenith_log::{CrashContext, LogConfig, LogHandle, OffsetSource};
use zenith_platform_win::{console, system};

/// A process that got its data folder and its logs.
pub struct Started {
    pub log: LogHandle,
    /// The data folder (`ZenithDeskletData/` or `--data-dir`).
    pub data: PathBuf,
}

impl Started {
    /// Writes every pending log line before the process exits.
    pub fn finish(self) {
        tracing::info!(target: "activity", "Zenith stopped");
        self.log.flush(Duration::from_secs(2));
    }
}

/// The folder the exe is in.
pub fn exe_dir() -> Result<PathBuf, String> {
    let exe = std::env::current_exe()
        .map_err(|e| format!("can't find ZenithDesklet.exe's own path: {e}"))?;
    exe.parent()
        .map(Path::to_path_buf)
        .ok_or_else(|| format!("{} has no parent folder", exe.display()))
}

pub fn offset_source() -> OffsetSource {
    Arc::new(system::utc_offset_minutes)
}

/// Resolves the data folder, starts logging and installs the panic hook.
pub fn start(data_dir: Option<&Path>) -> Result<Started, String> {
    let started_at = Instant::now();
    let app_dir = exe_dir()?;
    let data = DataDir::resolve(&app_dir, data_dir).map_err(|e| e.to_string())?;
    let logs = data
        .subdir("logs")
        .map_err(|e| format!("can't create {}: {e}", data.root().join("logs").display()))?;
    let log = zenith_log::init(&logs, LogConfig::default(), offset_source())
        .map_err(|e| format!("can't start logging in {}: {e}", logs.display()))?;
    zenith_log::install_panic_hook(CrashContext {
        version: crate::VERSION.to_string(),
        windows: system::windows_version(),
        crash_dir: data.root().join("crash"),
        data_dir: data.root().to_path_buf(),
        app_dir,
        offset: offset_source(),
        started: started_at,
        tail: log.tail(),
        caught: zenith_core::scheduler::sampling,
    });
    tracing::info!(
        target: "activity",
        version = crate::VERSION,
        data = %data.root().display(),
        "Zenith started"
    );
    Ok(Started {
        log,
        data: data.root().to_path_buf(),
    })
}

/// Tells the user why Zenith can't start, then exits non-zero. A release
/// build has no console, so this is a dialog; a debug build also prints it.
pub fn refuse(message: &str) -> ExitCode {
    eprintln!("ZenithDesklet: {message}");
    console::show_error("Zenith Desklet can't start", message);
    ExitCode::FAILURE
}
