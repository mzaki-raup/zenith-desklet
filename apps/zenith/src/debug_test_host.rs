//! Debug builds only: a host that misbehaves on command, so the supervisor
//! can be tested against a real process without opening a window (testing
//! rules). `ZENITH_DEBUG_HOST` lists what each start does, comma-separated,
//! the last repeated: `exit-clean`, `again`, `exit:<code>`, `panic`, `hang`.
//! `<step>@<what>` notes that it is working on `<what>` first.

use std::process::ExitCode;
use std::time::Duration;

use zenith_platform_win::heartbeat::Client;

/// What each start of the test host does.
pub const ENV: &str = "ZENITH_DEBUG_HOST";
/// Makes the supervisor fast and quiet for tests: short backoff, a 1.5 s
/// hang timeout, no dialog.
pub const FAST_ENV: &str = "ZENITH_DEBUG_SUPERVISOR_FAST";
/// A mutex name of its own, so tests don't meet a running Zenith or each
/// other.
pub const MUTEX_ENV: &str = "ZENITH_DEBUG_MUTEX";

/// The single-instance mutex's name: the test's own in a debug build that
/// asks for one.
pub fn mutex_name() -> String {
    std::env::var(MUTEX_ENV)
        .unwrap_or_else(|_| zenith_platform_win::instance::MUTEX_NAME.to_string())
}

/// How many starts came before this one, whatever they were for.
pub const STARTS_ENV: &str = "ZENITH_DEBUG_STARTS";

/// What this start does, if the environment asks for the test host.
pub fn step() -> Option<String> {
    let steps = std::env::var(ENV).ok()?;
    let start: usize = std::env::var(STARTS_ENV)
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(0);
    let steps: Vec<&str> = steps.split(',').map(str::trim).collect();
    steps
        .get(start.min(steps.len() - 1))
        .map(|s| (*s).to_string())
}

/// Does `step`, beating every 200 ms meanwhile if it lasts.
pub fn run(step: &str, safe_mode: bool) -> ExitCode {
    let suspect = std::env::var(crate::safe_mode::SUSPECT_ENV).unwrap_or_default();
    let mode = if safe_mode { " in safe mode" } else { "" };
    tracing::warn!(target: "activity", "debug: test host doing \"{step}\"{mode} <{suspect}>");
    let (step, on) = step.split_once('@').unwrap_or((step, ""));
    zenith_platform_win::doing::connect();
    // Left as it is, as a crash leaves it.
    std::mem::forget(zenith_platform_win::doing::note(on));
    let mut client = match Client::from_env() {
        Some(Ok(client)) => Some(client),
        _ => None,
    };
    if let Some(c) = &mut client {
        let _ = c.beat();
    }
    match step {
        "exit-clean" => {
            if let Some(c) = &mut client {
                let _ = c.clean_exit();
            }
            ExitCode::SUCCESS
        }
        "again" => {
            if let Some(c) = &mut client {
                let _ = c.again();
            }
            ExitCode::SUCCESS
        }
        "panic" => panic!("forced by the debug test host"),
        "hang" => loop {
            // Beats once (above), then never again: a frozen host.
            std::thread::sleep(Duration::from_secs(3600));
        },
        other => match other
            .strip_prefix("exit:")
            .and_then(|c| c.parse::<u8>().ok())
        {
            Some(code) => ExitCode::from(code),
            None => {
                tracing::error!(target: "error", "debug: unknown test host step \"{other}\"");
                ExitCode::from(2)
            }
        },
    }
}
