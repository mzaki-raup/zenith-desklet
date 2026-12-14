//! `--self-test`: the headless smoke check the gate and CI run (DESIGN §3).
//! No window, no tray icon, no single-instance mutex, and no dialog: it may
//! run where nobody can click.

use std::io::Write;
use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

use zenith_core::DataDir;
use zenith_log::LogConfig;

use crate::startup;

/// Prints the check's name, flushed, before running it, so a hang shows
/// which check hung; then its verdict on the same line.
fn check<T>(name: &str, f: impl FnOnce() -> Result<T, String>) -> Option<T> {
    print!("self-test: {name} ... ");
    let _ = std::io::stdout().flush();
    match f() {
        Ok(value) => {
            println!("ok");
            Some(value)
        }
        Err(message) => {
            println!("FAILED: {message}");
            None
        }
    }
}

pub fn run(data_dir: Option<&Path>) -> ExitCode {
    let Some(data) = check("data folder", || {
        let app_dir = startup::exe_dir()?;
        DataDir::resolve(&app_dir, data_dir).map_err(|e| e.to_string())
    }) else {
        return ExitCode::FAILURE;
    };
    let mut ok = true;
    ok &= check("logging", || {
        let logs = data.subdir("logs").map_err(|e| e.to_string())?;
        let log = zenith_log::init(&logs, LogConfig::default(), startup::offset_source())
            .map_err(|e| e.to_string())?;
        let marker = format!("self-test marker {}", std::process::id());
        tracing::info!(target: "activity", "{marker}");
        if !log.flush(Duration::from_secs(5)) {
            return Err("the log thread did not answer within 5 s".into());
        }
        let written =
            std::fs::read_to_string(logs.join("activity.log")).map_err(|e| e.to_string())?;
        if written.contains(&marker) {
            Ok(())
        } else {
            Err(format!(
                "{} has no self-test line",
                logs.join("activity.log").display()
            ))
        }
    })
    .is_some();
    ok &= check("crash folder", || {
        data.subdir("crash").map(|_| ()).map_err(|e| e.to_string())
    })
    .is_some();
    println!(
        "self-test: {} ({})",
        if ok { "passed" } else { "FAILED" },
        data.root().display()
    );
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
