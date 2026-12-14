//! Every flag through the real exe. None of these opens a window: each mode
//! tested here stops before the host would create one.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const EXE: &str = env!("CARGO_BIN_EXE_ZenithDesklet");

fn run(args: &[&str]) -> Output {
    Command::new(EXE)
        .args(args)
        .output()
        .expect("ZenithDesklet.exe starts")
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

/// A fresh folder in the workspace's target/test-scratch.
fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("cli-{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("the scratch folder can be created");
    dir
}

#[test]
fn version_prints_the_workspace_version() {
    let o = run(&["--version"]);
    assert!(o.status.success());
    assert_eq!(
        stdout(&o).trim(),
        format!("Zenith Desklet {}", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn help_lists_every_flag() {
    let o = run(&["--help"]);
    assert!(o.status.success());
    let text = stdout(&o);
    for flag in ["--host", "--data-dir", "--self-test", "--version", "--help"] {
        assert!(text.contains(flag), "{flag} missing from:\n{text}");
    }
}

#[test]
fn an_unknown_flag_is_named_and_exits_2() {
    let o = run(&["--self-tset"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(
        stderr(&o).contains("unknown argument --self-tset"),
        "{}",
        stderr(&o)
    );
}

#[test]
fn self_test_passes_and_writes_only_into_the_data_folder() {
    let dir = scratch("self-test");
    let data = dir.join("data");
    let o = run(&["--self-test", "--data-dir", data.to_str().unwrap()]);
    let out = stdout(&o);
    assert!(o.status.success(), "{out}{}", stderr(&o));
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines[0], "self-test: data folder ... ok");
    assert_eq!(lines[1], "self-test: logging ... ok");
    assert!(
        lines.last().unwrap().starts_with("self-test: passed"),
        "{out}"
    );
    assert!(data.join("logs").join("activity.log").is_file());
    assert!(data.join("crash").is_dir());
    // Nothing but the data folder appeared beside it.
    let names: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names, ["data"]);
}

#[test]
fn self_test_fails_when_the_data_folder_is_refused() {
    let dir = scratch("refused");
    fs::write(dir.join("blocker"), "").unwrap();
    let data = dir.join("blocker").join("data");
    let o = run(&["--self-test", "--data-dir", data.to_str().unwrap()]);
    let out = stdout(&o);
    assert_eq!(o.status.code(), Some(1), "{out}");
    assert!(
        out.starts_with("self-test: data folder ... FAILED"),
        "{out}"
    );
    assert!(
        out.contains("blocker"),
        "the message must name the folder: {out}"
    );
    assert!(!out.contains("logging"), "later checks must not run: {out}");
}

#[cfg(debug_assertions)]
#[test]
fn a_panic_writes_a_redacted_crash_report() {
    let dir = scratch("panic");
    let data = dir.join("data");
    let o = run(&["--debug-panic", "--data-dir", data.to_str().unwrap()]);
    assert_eq!(o.status.code(), Some(101), "{}", stderr(&o));
    let reports: Vec<PathBuf> = fs::read_dir(data.join("crash"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(reports.len(), 1, "{reports:?}");
    let name = reports[0]
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    // crash/<date>-<time>.txt: 2026-12-14-210405.txt
    assert!(
        name.ends_with(".txt") && name.len() == "2026-12-14-210405.txt".len(),
        "{name}"
    );
    let text = fs::read_to_string(&reports[0]).unwrap();
    for expected in [
        "Zenith Desklet crash report",
        "Windows: Windows 10.0.",
        "Panic: forced by --debug-panic",
        "Backtrace:",
        "Zenith started",
        "data=<data>",
    ] {
        assert!(text.contains(expected), "missing {expected:?} in:\n{text}");
    }
    let plain = data.to_string_lossy().to_lowercase();
    assert!(
        !text.to_lowercase().contains(&plain),
        "the data folder leaked:\n{text}"
    );
}
