//! The crash report written by the panic hook (DESIGN §11.3).
//!
//! It stays on this machine. The data folder and the exe's folder are
//! replaced with `<data>` and `<app>`, because the exe's folder is the data
//! folder's parent and names the user (docs/GOTCHAS.md, "Tray, Startup and
//! Supervisor").

use std::backtrace::Backtrace;
use std::fmt::Write as _;
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::panic::PanicHookInfo;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use crate::time::LocalTime;
use crate::{OffsetSource, Tail};

/// What the panic hook needs to know, gathered at startup so the hook asks
/// nothing of the system while the process is falling over.
pub struct CrashContext {
    /// The app version, `[workspace.package] version`.
    pub version: String,
    /// The Windows version and build, from the platform layer.
    pub windows: String,
    /// Where reports go: `<data>/crash`.
    pub crash_dir: PathBuf,
    /// The data folder, replaced with `<data>`.
    pub data_dir: PathBuf,
    /// The exe's folder, replaced with `<app>`.
    pub app_dir: PathBuf,
    pub offset: OffsetSource,
    pub started: Instant,
    pub tail: Tail,
    /// True while the panicking thread will catch the panic itself (a
    /// provider's `sample()`, DESIGN §3): no report then, a `provider` log
    /// line instead, since nothing crashed.
    pub caught: fn() -> bool,
}

/// Installs a panic hook that writes a crash report, then runs the hook that
/// was there before (which prints the panic in a debug build).
pub fn install_panic_hook(ctx: CrashContext) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if (ctx.caught)() {
            let location = info
                .location()
                .map_or_else(|| "unknown".to_string(), ToString::to_string);
            let message = info.payload_as_str().unwrap_or("(no message)");
            // Redacted as a crash report would be: a panic message can hold
            // a path.
            let line = redact(
                &format!("a provider panicked at {location}: {message}"),
                &[(&ctx.data_dir, "<data>"), (&ctx.app_dir, "<app>")],
            );
            tracing::error!(target: "provider", "{line}");
        } else {
            let _ = write_report(&ctx, info);
        }
        previous(info);
    }));
}

fn write_report(ctx: &CrashContext, info: &PanicHookInfo<'_>) -> io::Result<PathBuf> {
    let message = info
        .payload_as_str()
        .unwrap_or("(a panic without a message)");
    let location = info
        .location()
        .map_or_else(|| "unknown".to_string(), ToString::to_string);
    let thread = std::thread::current();
    let text = report_text(
        ctx,
        message,
        &location,
        thread.name().unwrap_or("unnamed"),
        &Backtrace::force_capture().to_string(),
    );
    fs::create_dir_all(&ctx.crash_dir)?;
    let now = LocalTime::new(SystemTime::now(), (ctx.offset)());
    write_new(&ctx.crash_dir, &now.file_stamp(), text.as_bytes())
}

/// The report, redacted.
pub(crate) fn report_text(
    ctx: &CrashContext,
    message: &str,
    location: &str,
    thread: &str,
    backtrace: &str,
) -> String {
    let now = LocalTime::new(SystemTime::now(), (ctx.offset)());
    let mut text = String::with_capacity(16 * 1024);
    let _ = writeln!(text, "Zenith Desklet crash report");
    let _ = writeln!(text, "Version: {}", ctx.version);
    let _ = writeln!(text, "Windows: {}", ctx.windows);
    let _ = writeln!(text, "Time: {}", now.rfc3339());
    let _ = writeln!(text, "Uptime: {:.1} s", ctx.started.elapsed().as_secs_f64());
    let _ = writeln!(text, "Thread: {thread}");
    let _ = writeln!(text, "Panic: {message}");
    let _ = writeln!(text, "Location: {location}");
    let _ = writeln!(text, "\nBacktrace:\n{backtrace}");
    let lines = ctx.tail.lines();
    let _ = writeln!(text, "\nLast {} log lines:", lines.len());
    for line in &lines {
        let _ = writeln!(text, "{line}");
    }
    redact(&text, &[(&ctx.data_dir, "<data>"), (&ctx.app_dir, "<app>")])
}

/// The reports kept in `crash/` (DESIGN §11.3).
pub const KEEP_REPORTS: usize = 20;
/// How many lines of each log a supervisor report carries.
const TAIL_LINES: usize = 200;

/// A report the supervisor writes about the host: a hang, an exit with no
/// panic report of its own (a hard crash), or a crash loop.
pub struct SupervisorReport<'a> {
    pub version: &'a str,
    pub windows: &'a str,
    /// What happened, one or two lines: "Host: hung …".
    pub what: &'a str,
    /// How long the host had been running.
    pub host_uptime: Duration,
    pub crash_dir: &'a Path,
    /// `<data>/logs`, for the last lines of `error.log` and `activity.log`.
    pub logs_dir: &'a Path,
    pub data_dir: &'a Path,
    pub app_dir: &'a Path,
    pub offset: i32,
}

/// Writes `report` as a new file in its crash folder, redacted, and returns
/// where it went.
pub fn write_supervisor_report(report: &SupervisorReport<'_>) -> io::Result<PathBuf> {
    let now = LocalTime::new(SystemTime::now(), report.offset);
    let mut text = String::with_capacity(32 * 1024);
    let _ = writeln!(text, "Zenith Desklet crash report (from the supervisor)");
    let _ = writeln!(text, "Version: {}", report.version);
    let _ = writeln!(text, "Windows: {}", report.windows);
    let _ = writeln!(text, "Time: {}", now.rfc3339());
    let _ = writeln!(
        text,
        "Host uptime: {:.1} s",
        report.host_uptime.as_secs_f64()
    );
    let _ = writeln!(text, "{}", report.what);
    for name in ["error.log", "activity.log"] {
        let lines = last_lines(&report.logs_dir.join(name), TAIL_LINES);
        let _ = writeln!(text, "\nLast {} lines of {name}:", lines.len());
        for line in lines {
            let _ = writeln!(text, "{line}");
        }
    }
    let text = redact(
        &text,
        &[(report.data_dir, "<data>"), (report.app_dir, "<app>")],
    );
    fs::create_dir_all(report.crash_dir)?;
    write_new(report.crash_dir, &now.file_stamp(), text.as_bytes())
}

/// Deletes all but the newest `keep` reports in `dir`.
pub fn keep_newest_reports(dir: &Path, keep: usize) -> io::Result<()> {
    let mut reports: Vec<(SystemTime, PathBuf)> = fs::read_dir(dir)?
        .filter_map(Result::ok)
        .filter(|e| e.path().extension().is_some_and(|x| x == "txt"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    reports.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
    for (_, path) in reports.into_iter().skip(keep) {
        fs::remove_file(path)?;
    }
    Ok(())
}

/// One report in `crash/`, as the Startup & Recovery page lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportInfo {
    /// The file's name in the crash folder.
    pub name: String,
    /// When it was written: `2026-12-20 18:37:37`, from the report itself,
    /// or the file's name without `.txt` if the report doesn't say.
    pub time: String,
    /// What happened, one line: the panic's message, or what the supervisor
    /// saw.
    pub what: String,
}

/// How much of a report is read to list it: its header is a few lines.
const REPORT_HEAD: u64 = 4096;

/// The reports in `dir`, newest first. A folder that isn't there has none.
/// Reads the head of each file: call it off the UI thread.
pub fn list_reports(dir: &Path) -> io::Result<Vec<ReportInfo>> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        .filter(|e| e.path().extension().is_some_and(|x| x == "txt"))
        .filter_map(|e| e.file_name().into_string().ok())
        .collect();
    names.sort_by(|a, b| report_order(b).cmp(&report_order(a)));
    Ok(names
        .into_iter()
        .map(|name| {
            let mut head = Vec::new();
            // A report that can't be read is still listed, by its name.
            let _ = fs::File::open(dir.join(&name))
                .and_then(|file| file.take(REPORT_HEAD).read_to_end(&mut head));
            let (time, what) = report_summary(&String::from_utf8_lossy(&head));
            ReportInfo {
                time: time.unwrap_or_else(|| name.trim_end_matches(".txt").to_string()),
                what,
                name,
            }
        })
        .collect())
}

/// What a report's file name sorts by: its stamp (`2026-12-20-183737`),
/// then the number [`write_new`] gave a second report in the same second.
fn report_order(name: &str) -> (&str, u32) {
    let stem = name.trim_end_matches(".txt");
    match stem.char_indices().nth(17) {
        Some((at, '-')) => (&stem[..at], stem[at + 1..].parse().unwrap_or(u32::MAX)),
        _ => (stem, 1),
    }
}

/// A report's time, if it says, and the line that says what happened.
fn report_summary(head: &str) -> (Option<String>, String) {
    const HEADER: [&str; 6] = [
        "Version:",
        "Windows:",
        "Time:",
        "Uptime:",
        "Host uptime:",
        "Thread:",
    ];
    let time = head
        .lines()
        .find_map(|line| line.strip_prefix("Time: "))
        .and_then(|stamp| stamp.get(..19))
        .map(|stamp| stamp.replace('T', " "));
    let what = head
        .lines()
        .skip(1)
        .map(str::trim)
        .take_while(|line| !line.is_empty())
        .find(|line| !HEADER.iter().any(|h| line.starts_with(h)))
        .map_or_else(
            || "The report doesn't say what happened".to_string(),
            str::to_string,
        );
    (time, what)
}

/// The last `n` lines of a text file; none if it can't be read.
fn last_lines(path: &Path, n: usize) -> Vec<String> {
    let text = fs::read(path)
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(n)..]
        .iter()
        .map(|l| (*l).to_string())
        .collect()
}

/// Writes `crash/<stamp>.txt`, or `<stamp>-2.txt` and so on if two panics
/// land in the same second. Never overwrites a report.
fn write_new(dir: &Path, stamp: &str, bytes: &[u8]) -> io::Result<PathBuf> {
    for n in 1..100 {
        let name = if n == 1 {
            format!("{stamp}.txt")
        } else {
            format!("{stamp}-{n}.txt")
        };
        let path = dir.join(name);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                file.write_all(bytes)?;
                return Ok(path);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("100 crash reports in one second"))
}

/// Replaces every occurrence of each path with its placeholder, ignoring
/// ASCII case (Windows paths are case-insensitive). Longer paths go first,
/// so a data folder inside the exe's folder becomes `<data>`, not
/// `<app>\ZenithDeskletData`.
pub fn redact(text: &str, paths: &[(&Path, &str)]) -> String {
    let mut sorted: Vec<(String, &str)> = paths
        .iter()
        .map(|(p, placeholder)| {
            (
                p.to_string_lossy()
                    .trim_end_matches(['\\', '/'])
                    .to_string(),
                *placeholder,
            )
        })
        .filter(|(p, _)| !p.is_empty())
        .collect();
    sorted.sort_by_key(|(p, _)| std::cmp::Reverse(p.len()));
    let mut out = text.to_string();
    for (path, placeholder) in sorted {
        out = replace_ignore_ascii_case(&out, &path, placeholder);
    }
    out
}

fn replace_ignore_ascii_case(haystack: &str, needle: &str, with: &str) -> String {
    let (h, n) = (haystack.as_bytes(), needle.as_bytes());
    let mut out = String::with_capacity(haystack.len());
    let mut start = 0;
    let mut i = 0;
    while i + n.len() <= h.len() {
        if h[i..i + n.len()].eq_ignore_ascii_case(n) {
            out.push_str(&haystack[start..i]);
            out.push_str(with);
            i += n.len();
            start = i;
        } else {
            i += 1;
        }
    }
    out.push_str(&haystack[start..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn ctx(data: &str, app: &str) -> CrashContext {
        CrashContext {
            version: "0.0.0".into(),
            windows: "Windows 10.0.26300".into(),
            crash_dir: PathBuf::from(data).join("crash"),
            data_dir: PathBuf::from(data),
            app_dir: PathBuf::from(app),
            offset: Arc::new(|| 480),
            started: Instant::now(),
            tail: Tail::default(),
            caught: || false,
        }
    }

    #[test]
    fn the_data_folder_and_the_exe_folder_are_redacted() {
        let text = r"opened C:\Users\Siti\Tools\Zenith\ZenithDeskletData\layout.toml from c:\users\siti\tools\zenith\ZenithDesklet.exe";
        let out = redact(
            text,
            &[
                (Path::new(r"C:\Users\Siti\Tools\Zenith"), "<app>"),
                (
                    Path::new(r"C:\Users\Siti\Tools\Zenith\ZenithDeskletData\"),
                    "<data>",
                ),
            ],
        );
        assert_eq!(
            out,
            r"opened <data>\layout.toml from <app>\ZenithDesklet.exe"
        );
        assert!(!out.to_lowercase().contains("siti"));
    }

    #[test]
    fn the_tail_in_a_report_is_masked_as_the_log_files_are() {
        let c = ctx(r"D:\Apps\Zenith\ZenithDeskletData", r"D:\Apps\Zenith");
        c.tail.push(
            "2026-12-14T10:00:00.000+08:00 INFO  fetch public ip 203.0.113.7 at 3.1390, 101.6869",
        );
        let text = report_text(&c, "boom", "main.rs:1:1", "main", "");
        assert!(text.contains("public ip <ip> at 3.1, 101.7"), "{text}");
        assert!(
            !text.contains("203.0.113.7") && !text.contains("101.6869"),
            "{text}"
        );
    }

    #[test]
    fn the_report_carries_the_facts_and_the_tail_redacted() {
        let c = ctx(r"D:\Apps\Zenith\ZenithDeskletData", r"D:\Apps\Zenith");
        c.tail.push(r"2026-12-14T10:00:00.000+08:00 INFO  activity loaded D:\Apps\Zenith\ZenithDeskletData\config.toml");
        let text = report_text(
            &c,
            r"can't open D:\Apps\Zenith\ZenithDeskletData\x",
            "apps/zenith/src/main.rs:10:5",
            "main",
            r"   0: zenith::main at D:\Apps\Zenith\src\main.rs",
        );
        for expected in [
            "Version: 0.0.0",
            "Windows: Windows 10.0.26300",
            "+08:00",
            "Thread: main",
            r"Panic: can't open <data>\x",
            "Location: apps/zenith/src/main.rs:10:5",
            r"zenith::main at <app>\src\main.rs",
            "Last 1 log lines:",
            r"loaded <data>\config.toml",
        ] {
            assert!(text.contains(expected), "missing {expected:?} in:\n{text}");
        }
        assert!(!text.contains(r"D:\Apps"), "{text}");
    }

    #[test]
    fn two_reports_in_one_second_do_not_overwrite_each_other() {
        let dir = Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../target/test-scratch"
        ))
        .join(format!("crash-same-second-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let a = write_new(&dir, "2026-12-14-100000", b"one").unwrap();
        let b = write_new(&dir, "2026-12-14-100000", b"two").unwrap();
        assert_eq!(a, dir.join("2026-12-14-100000.txt"));
        assert_eq!(b, dir.join("2026-12-14-100000-2.txt"));
        assert_eq!(fs::read_to_string(a).unwrap(), "one");
    }

    #[test]
    fn reports_are_listed_newest_first_with_their_time_and_what_happened() {
        let dir = scratch("list-reports");
        let panic = "Zenith Desklet crash report\nVersion: 0.0.0\nWindows: Windows 10\nTime: 2026-12-20T18:37:37.133+08:00\nUptime: 3.0 s\nThread: main\nPanic: index out of bounds\nLocation: src/a.rs:1:1\n\nBacktrace:\n";
        let hang = "Zenith Desklet crash report (from the supervisor)\nVersion: 0.0.0\nWindows: Windows 10\nTime: 2026-12-19T20:00:48.001+08:00\nHost uptime: 18.8 s\nHost: hung for 30 s and was ended\n\nLast 0 lines of error.log:\n";
        fs::write(dir.join("2026-12-19-200048.txt"), hang).unwrap();
        fs::write(dir.join("2026-12-19-200048-2.txt"), hang).unwrap();
        fs::write(dir.join("2026-12-20-183737.txt"), panic).unwrap();
        fs::write(dir.join("2026-12-18-090000.txt"), "not a report at all").unwrap();
        fs::write(dir.join("notes.md"), "not listed").unwrap();
        let reports = list_reports(&dir).unwrap();
        let names: Vec<&str> = reports.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "2026-12-20-183737.txt",
                "2026-12-19-200048-2.txt",
                "2026-12-19-200048.txt",
                "2026-12-18-090000.txt",
            ]
        );
        assert_eq!(reports[0].time, "2026-12-20 18:37:37");
        assert_eq!(reports[0].what, "Panic: index out of bounds");
        assert_eq!(reports[1].what, "Host: hung for 30 s and was ended");
        // One that isn't a report is still listed, by its name.
        assert_eq!(reports[3].time, "2026-12-18-090000");
        assert_eq!(reports[3].what, "The report doesn't say what happened");
    }

    #[test]
    fn no_crash_folder_or_an_empty_one_lists_nothing() {
        let dir = scratch("list-none");
        assert_eq!(list_reports(&dir).unwrap(), []);
        assert_eq!(list_reports(&dir.join("not-there")).unwrap(), []);
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::path::absolute(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../target/test-scratch"
        ))
        .unwrap()
        .join(format!("{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_supervisor_report_carries_the_log_tails_redacted_where_asked() {
        let root = scratch("supervisor-report");
        let data = root.join("ZenithDeskletData");
        let logs = data.join("logs");
        fs::create_dir_all(&logs).unwrap();
        let many: String = (0..250).map(|i| format!("activity line {i}\n")).collect();
        fs::write(logs.join("activity.log"), many).unwrap();
        fs::write(
            logs.join("error.log"),
            format!("opened {}\\layout.toml\n", data.display()),
        )
        .unwrap();
        let path = write_supervisor_report(&SupervisorReport {
            version: "0.0.0",
            windows: "Windows 10.0.26300",
            what: "Host: hung (no heartbeat for 30 s); the supervisor ended it",
            host_uptime: Duration::from_secs(42),
            crash_dir: &data.join("crash"),
            logs_dir: &logs,
            data_dir: &data,
            app_dir: &root,
            offset: 480,
        })
        .unwrap();
        assert_eq!(path.parent().unwrap(), data.join("crash"));
        let text = fs::read_to_string(&path).unwrap();
        for expected in [
            "Host uptime: 42.0 s",
            "Host: hung",
            "Last 1 lines of error.log:",
            r"opened <data>\layout.toml",
            "Last 200 lines of activity.log:",
            "activity line 249",
        ] {
            assert!(text.contains(expected), "missing {expected:?} in:\n{text}");
        }
        assert!(
            !text.contains("activity line 49\n"),
            "only the last 200 lines"
        );
        assert!(!text.contains(&root.display().to_string()), "{text}");
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn only_the_newest_reports_are_kept() {
        let dir = scratch("keep-newest");
        for i in 0..5 {
            fs::write(dir.join(format!("2026-12-19-10000{i}.txt")), "r").unwrap();
            std::thread::sleep(Duration::from_millis(20));
        }
        fs::write(dir.join("notes.md"), "not a report").unwrap();
        keep_newest_reports(&dir, 2).unwrap();
        let mut left: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(
            left,
            ["2026-12-19-100003.txt", "2026-12-19-100004.txt", "notes.md"]
        );
        fs::remove_dir_all(&dir).unwrap();
    }
}
