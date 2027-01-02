//! Debug builds only: a host that misbehaves on command, so the supervisor
//! can be tested against a real process without opening a window (testing
//! rules). `ZENITH_DEBUG_HOST` lists what each start does, comma-separated,
//! the last repeated: `exit-clean`, `again`, `exit:<code>`, `panic`, `hang`,
//! `update` (exit for the supervisor to put the staged update in place) and
//! `runs:<ms>` (beat that long, then exit cleanly).
//! `<step>@<what>` notes that it is working on `<what>` first.
//! `ZENITH_DEBUG_HOST_TRIAL` lists the steps of an exe that is on trial
//! after an update; a host started after an update was taken back, or could
//! not be put in place, exits cleanly.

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

/// What each start of an exe on trial after an update does.
pub const TRIAL_ENV: &str = "ZENITH_DEBUG_HOST_TRIAL";

/// What this start does, if the environment asks for the test host.
pub fn step() -> Option<String> {
    let steps = std::env::var(ENV).ok()?;
    if std::env::var_os(crate::supervise::ROLLED_BACK_ENV).is_some() {
        return Some("exit-clean".into());
    }
    let on_trial =
        std::env::current_exe().is_ok_and(|exe| zenith_supervisor::update::on_trial(&exe));
    let steps = match std::env::var(TRIAL_ENV) {
        Ok(trial) if on_trial => trial,
        _ => steps,
    };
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
        "update" => {
            if let Some(c) = &mut client {
                let _ = c.update();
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
                if let Some(ms) = other.strip_prefix("runs:").and_then(|ms| ms.parse().ok()) {
                    let until = std::time::Instant::now() + Duration::from_millis(ms);
                    while std::time::Instant::now() < until {
                        std::thread::sleep(Duration::from_millis(200));
                        if let Some(c) = &mut client {
                            let _ = c.beat();
                        }
                    }
                    if let Some(c) = &mut client {
                        let _ = c.clean_exit();
                    }
                    return ExitCode::SUCCESS;
                }
                tracing::error!(target: "error", "debug: unknown test host step \"{other}\"");
                ExitCode::from(2)
            }
        },
    }
}
