//! The supervisor against a real host process (FEAT-0028): the debug
//! build's test host panics, hangs or exits on command and never opens a
//! window. Each test has its own data folder and mutex name, so they run
//! side by side and never meet a running Zenith.
#![cfg(debug_assertions)]

use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

const EXE: &str = env!("CARGO_BIN_EXE_ZenithDesklet");

/// A scratch data folder under target/test-scratch.
fn data(name: &str) -> PathBuf {
    let dir = std::path::absolute(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../target/test-scratch"
    ))
    .expect("the scratch folder has an absolute path")
    .join(format!("supervisor-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the scratch folder can be created");
    dir
}

/// Runs the supervisor with the test host doing `steps`, and waits for it
/// (killed after 60 s, which fails the test).
fn supervise(name: &str, steps: &str) -> (ExitStatus, PathBuf) {
    let dir = data(name);
    let mut child = Command::new(EXE)
        .args(["--data-dir".as_ref(), dir.as_os_str()])
        .env("ZENITH_DEBUG_HOST", steps)
        .env("ZENITH_DEBUG_SUPERVISOR_FAST", "1")
        .env(
            "ZENITH_DEBUG_MUTEX",
            format!(r"Local\ZenithDesklet.Test.{name}.{}", std::process::id()),
        )
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("ZenithDesklet.exe starts");
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait().expect("the supervisor can be waited for") {
            return (status, dir);
        }
        if started.elapsed() > Duration::from_secs(60) {
            let _ = child.kill();
            panic!("the supervisor ran over 60 s");
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The supervisor log's lines, read until `want` shows up (the log thread
/// may still be writing as the process exits; GOTCHAS).
fn supervisor_log(dir: &Path, want: &str) -> String {
    let file = dir.join("logs").join("supervisor.log");
    for _ in 0..40 {
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        if text.contains(want) {
            return text;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    std::fs::read_to_string(&file).unwrap_or_default()
}

fn reports(dir: &Path) -> Vec<String> {
    let mut texts: Vec<String> = std::fs::read_dir(dir.join("crash"))
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|e| std::fs::read_to_string(e.path()).expect("a report can be read"))
                .collect()
        })
        .unwrap_or_default();
    texts.sort();
    texts
}

fn count(text: &str, needle: &str) -> usize {
    text.matches(needle).count()
}

#[test]
fn a_clean_exit_ends_the_supervisor_after_one_start() {
    let (status, dir) = supervise("clean", "exit-clean");
    assert!(status.success(), "{status}");
    let log = supervisor_log(&dir, "exits too");
    assert_eq!(count(&log, "host started"), 1, "{log}");
    assert!(reports(&dir).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_crash_is_reported_and_the_host_started_again() {
    let (status, dir) = supervise("crash", "exit:3,exit-clean");
    assert!(status.success(), "{status}");
    let log = supervisor_log(&dir, "exits too");
    assert_eq!(count(&log, "host started"), 2, "{log}");
    assert!(log.contains("crashed (exit code 0x00000003)"), "{log}");
    assert!(log.contains("starting it again in 100 ms"), "{log}");
    let reports = reports(&dir);
    assert_eq!(reports.len(), 1);
    assert!(
        reports[0].contains("exited with code 0x00000003"),
        "{}",
        reports[0]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_hang_is_ended_reported_and_restarted() {
    let (status, dir) = supervise("hang", "hang,exit-clean");
    assert!(status.success(), "{status}");
    let log = supervisor_log(&dir, "exits too");
    assert!(log.contains("host ended: hung"), "{log}");
    assert_eq!(count(&log, "host started"), 2, "{log}");
    assert!(reports(&dir).iter().any(|r| r.contains("Host: hung")));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_panic_has_the_hosts_report_and_no_second_one() {
    let (status, dir) = supervise("panic", "panic,exit-clean");
    assert!(status.success(), "{status}");
    let log = supervisor_log(&dir, "exits too");
    assert!(log.contains("its own report"), "{log}");
    let reports = reports(&dir);
    assert_eq!(reports.len(), 1, "{reports:?}");
    assert!(reports[0].contains("forced by the debug test host"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The debug test host's lines, which say how it was started.
fn hosts(dir: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(dir.join("logs").join("activity.log")).unwrap_or_default();
    text.lines()
        .filter(|line| line.contains("test host doing"))
        .map(str::to_owned)
        .collect()
}

#[test]
fn a_crash_loop_starts_safe_mode_with_a_report_naming_the_suspect() {
    let clock = "exit:5@clock#1\tzenith-nova/clock\tClock";
    let steps = format!("{clock},exit:5,{clock},exit-clean");
    let (status, dir) = supervise("safe", &steps);
    assert!(status.success(), "{status}");
    let log = supervisor_log(&dir, "exits too");
    assert_eq!(count(&log, "host started"), 4, "{log}");
    assert!(
        log.contains("starting it again in 100 ms") && log.contains("starting it again in 200 ms"),
        "{log}"
    );
    let hosts = hosts(&dir);
    assert_eq!(hosts.len(), 4, "{hosts:?}");
    assert!(hosts[..3].iter().all(|h| !h.contains("in safe mode")));
    assert!(
        hosts[3].contains("in safe mode")
            && hosts[3].contains("<clock#1\tzenith-nova/clock\tClock>"),
        "{hosts:?}"
    );
    let reports = reports(&dir);
    assert_eq!(reports.len(), 4, "three crashes and the loop");
    let suspect = "the widget Clock (clock#1, zenith-nova/clock)";
    let said = |text: &str| reports.iter().filter(|r| r.contains(text)).count();
    assert_eq!(said("Crash loop: the widgets ended 3 times"), 1);
    assert_eq!(said(&format!("Suspect: {suspect}")), 1);
    assert_eq!(said(&format!("It was working on {suspect}")), 2);
    assert_eq!(said("It was working on no widget in particular"), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_panicking_and_a_hung_host_say_what_they_were_on() {
    for (name, step) in [("panic-on", "panic"), ("hang-on", "hang")] {
        let (_, dir) = supervise(name, &format!("{step}@a\tb/c\tD,exit-clean"));
        let log = supervisor_log(&dir, "exits too");
        assert!(
            log.contains("it was working on the widget D (a, b/c)"),
            "{log}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn a_choice_in_safe_mode_starts_as_usual() {
    let (status, dir) = supervise("again", "exit:5,exit:5,exit:5,again,exit:5,exit-clean");
    assert!(status.success(), "{status}");
    let log = supervisor_log(&dir, "exits too");
    assert_eq!(count(&log, "host started"), 6, "{log}");
    let safe: Vec<bool> = hosts(&dir)
        .iter()
        .map(|h| h.contains("in safe mode"))
        .collect();
    assert_eq!(safe, [false, false, false, true, false, false]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_crash_loop_in_safe_mode_stops_the_supervisor() {
    let (status, dir) = supervise("loop", "exit:5");
    assert!(!status.success());
    let log = supervisor_log(&dir, "in safe mode too");
    assert_eq!(count(&log, "host started"), 6, "{log}");
    assert_eq!(reports(&dir).len(), 8, "six crashes and two loops");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A copy of the exe in a folder of its own, a data folder beside it, and
/// "version 9.9.9" kept in `update/` as a download that was checked: the
/// same exe and one more byte. Gives the copy, the data folder and the two
/// exes' bytes.
fn with_an_update(name: &str) -> (PathBuf, PathBuf, Vec<u8>, Vec<u8>) {
    use zenith_supervisor::update;
    let dir = data(name);
    let exe = dir.join("app").join("ZenithDesklet.exe");
    std::fs::create_dir_all(dir.join("app")).expect("the scratch file is there");
    let old = std::fs::read(EXE).expect("the scratch file is there");
    std::fs::write(&exe, &old).expect("the scratch file is there");
    let mut new = old.clone();
    new.push(0);
    use sha2::Digest;
    let sha256: String = sha2::Sha256::digest(&new)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let manifest = update::Manifest {
        version: update::Version::new(9, 9, 9),
        channel: "stable".into(),
        notes_url: String::new(),
        min_supported: update::Version::new(0, 0, 0),
        url: String::new(),
        size: new.len() as u64,
        sha256,
    };
    let data = dir.join("data");
    update::stage(&data.join(update::FOLDER), &manifest, &new).expect("the update is kept");
    (exe, data, old, new)
}

/// Starts the copy's supervisor with a host that asks for the update, and
/// `trial` as what the new exe's hosts do; waits until the supervisor log
/// says `until` (the supervisors follow one another, so the first one
/// ending says nothing) and gives the log.
fn update_with(name: &str, exe: &Path, data: &Path, trial: &str, until: &str) -> String {
    let status = Command::new(exe)
        .args(["--data-dir".as_ref(), data.as_os_str()])
        .env("ZENITH_DEBUG_HOST", "update")
        .env("ZENITH_DEBUG_HOST_TRIAL", trial)
        .env("ZENITH_DEBUG_SUPERVISOR_FAST", "1")
        .env(
            "ZENITH_DEBUG_MUTEX",
            format!(r"Local\ZenithDesklet.Test.{name}.{}", std::process::id()),
        )
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .expect("ZenithDesklet.exe starts");
    assert!(status.success(), "{status}");
    let file = data.join("logs").join("supervisor.log");
    let started = Instant::now();
    loop {
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        let after = text.split_once(until).map(|(_, after)| after);
        // The last supervisor's host exits cleanly, and so does it.
        if after.is_some_and(|after| after.contains("exits too")) {
            // Its process may take a moment more to be gone.
            std::thread::sleep(Duration::from_millis(500));
            return text;
        }
        assert!(
            started.elapsed() < Duration::from_secs(90),
            "never said \"{until}\":\n{text}"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn an_update_is_put_in_place_and_kept_once_it_has_run() {
    let (exe, data, _, new) = with_an_update("update-kept");
    let log = update_with("update-kept", &exe, &data, "runs:2500", "ran its trial");
    assert!(log.contains("version 9.9.9 is in place"), "{log}");
    assert!(
        std::fs::read(&exe).expect("the scratch file is there") == new,
        "the exe is the new one"
    );
    // Nothing of the update is left beside the exe or in the data folder.
    let beside: Vec<_> = std::fs::read_dir(exe.parent().expect("the scratch file is there"))
        .expect("the scratch file is there")
        .map(|entry| entry.expect("the scratch file is there").file_name())
        .collect();
    assert_eq!(beside, ["ZenithDesklet.exe"], "{log}");
    let kept = std::fs::read_dir(data.join("update")).map_or(0, Iterator::count);
    assert_eq!(kept, 0, "{log}");
    assert!(!log.contains("taking the update back"), "{log}");
    let _ = std::fs::remove_dir_all(data.parent().expect("the scratch file is there"));
}

#[test]
fn an_update_that_crash_loops_is_taken_back_with_the_settings_before_it() {
    let (exe, data, old, _) = with_an_update("update-back");
    // What a migration by this version would have left.
    let version = env!("CARGO_PKG_VERSION");
    std::fs::write(data.join("config.toml"), "format = 2\n").expect("the scratch file is there");
    std::fs::write(
        data.join(format!("config.toml.bak-{version}")),
        "# before\n",
    )
    .expect("the scratch file is there");
    let log = update_with(
        "update-back",
        &exe,
        &data,
        "exit:3",
        "taking the update back",
    );
    assert!(log.contains("version 9.9.9 is in place"), "{log}");
    assert!(
        std::fs::read(&exe).expect("the scratch file is there") == old,
        "the exe is the one before"
    );
    assert!(!exe.with_extension("exe.old").exists(), "{log}");
    assert_eq!(
        std::fs::read_to_string(data.join("config.toml")).expect("the scratch file is there"),
        "# before\n"
    );
    // The version that ran and failed is the one not offered again.
    let failed = std::fs::read_to_string(data.join("update").join("failed.txt"))
        .expect("the scratch file is there");
    assert_eq!(failed.trim(), version, "{log}");
    // No safe mode for a version that is gone.
    assert!(!log.contains("safe mode"), "{log}");
    let _ = std::fs::remove_dir_all(data.parent().expect("the scratch file is there"));
}
