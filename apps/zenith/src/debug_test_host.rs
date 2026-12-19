//! Debug builds only: a host that misbehaves on command, so the supervisor
//! can be tested against a real process without opening a window (testing
//! rules). `ZENITH_DEBUG_HOST` lists what each start does, comma-separated,
//! the last repeated: `exit-clean`, `exit:<code>`, `panic`, `hang`.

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

/// What this start does, if the environment asks for the test host.
pub fn step() -> Option<String> {
    let steps = std::env::var(ENV).ok()?;
    let restart: usize = std::env::var(crate::supervise::RESTARTED_ENV)
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(0);
    let steps: Vec<&str> = steps.split(',').map(str::trim).collect();
    steps
        .get(restart.min(steps.len() - 1))
        .map(|s| (*s).to_string())
}

/// Does `step`, beating every 200 ms meanwhile if it lasts.
pub fn run(step: &str) -> ExitCode {
    tracing::warn!(target: "activity", "debug: test host doing \"{step}\"");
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
