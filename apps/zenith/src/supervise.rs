//! The supervisor role (DESIGN §11.3): a plain run. It starts `--host`,
//! watches its process and heartbeat, starts it again after a crash or a
//! hang, in safe mode after a crash loop, and stops after one in safe mode. No window, no tray, no providers;
//! it reads only `[recovery]` and `start_delay` from `config.toml`. It logs
//! under `supervisor`, which the host never writes; the only lines it adds
//! to a file the host also writes are "Zenith started" and "Zenith stopped"
//! in `activity.log`.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use zenith_core::config;
use zenith_log::LogHandle;
use zenith_platform_win::doing::{self, Board};
use zenith_platform_win::heartbeat::{self, Signal};
use zenith_platform_win::process::{self, Child};
use zenith_platform_win::{console, system};
use zenith_supervisor::{Ended, Event, Host, Outcome, Policy, Start, update};

use crate::safe_mode::{SUSPECT_ENV, Suspect};

/// The environment variable that tells a restarted host how many restarts
/// came before it, so it can tell the user (DESIGN §11.3).
pub const RESTARTED_ENV: &str = "ZENITH_RESTARTED";

/// What the heartbeat thread has heard from the host now running.
struct Heard {
    last_beat: Instant,
    clean_exit: bool,
    again: bool,
    update: bool,
}

impl Heard {
    fn now() -> Self {
        Self {
            last_beat: Instant::now(),
            clean_exit: false,
            again: false,
            update: false,
        }
    }
}

/// The host process, through `zenith-platform-win`.
struct HostProcess {
    exe: PathBuf,
    data_dir: Option<PathBuf>,
    pipe: String,
    heard: Arc<Mutex<Heard>>,
    /// Its name, and where the host says what it is working on; without it
    /// (logged) a crash names no suspect.
    board: (String, Option<Board>),
    /// How many hosts were started before.
    #[cfg(debug_assertions)]
    starts: u32,
    child: Option<Child>,
}

impl HostProcess {
    fn heard(&self) -> std::sync::MutexGuard<'_, Heard> {
        self.heard.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Host for HostProcess {
    fn spawn(&mut self, start: &Start) -> Result<(), String> {
        *self.heard() = Heard::now();
        if let Some(board) = &self.board.1 {
            board.clear();
        }
        let mut args: Vec<&OsStr> = vec![OsStr::new("--host")];
        if let Some(dir) = &self.data_dir {
            args.extend([OsStr::new("--data-dir"), dir.as_os_str()]);
        }
        let restarts = OsString::from(start.restart.to_string());
        let mut env = vec![
            (heartbeat::PIPE_ENV, OsStr::new(&self.pipe)),
            (doing::ENV, OsStr::new(&self.board.0)),
        ];
        if start.restart > 0 {
            env.push((RESTARTED_ENV, restarts.as_os_str()));
        }
        if let Some(safe) = &start.safe_mode {
            args.push(OsStr::new("--safe-mode"));
            if let Some(suspect) = &safe.suspect {
                env.push((SUSPECT_ENV, OsStr::new(suspect)));
            }
        }
        #[cfg(debug_assertions)]
        let starts = OsString::from(self.starts.to_string());
        #[cfg(debug_assertions)]
        {
            env.push((crate::debug_test_host::STARTS_ENV, starts.as_os_str()));
            self.starts += 1;
        }
        let child = process::spawn_hidden(&self.exe, &args, &env)
            .map_err(|e| format!("the widgets could not be started: {e}"))?;
        tracing::info!(target: "supervisor", "host started (process {})", child.id());
        self.child = Some(child);
        Ok(())
    }

    fn wait(&mut self, timeout: Duration) -> Option<u32> {
        let code = self.child.as_mut()?.wait_timeout(timeout)?;
        self.child = None;
        Some(code)
    }

    fn last_beat(&self) -> Instant {
        self.heard().last_beat
    }

    fn said_clean_exit(&self) -> bool {
        self.heard().clean_exit
    }

    fn said_again(&self) -> bool {
        self.heard().again
    }

    fn said_update(&self) -> bool {
        self.heard().update
    }

    fn doing(&self) -> Option<String> {
        self.board.1.as_ref()?.read()
    }

    fn terminate(&mut self) {
        if let Some(mut child) = self.child.take() {
            child.terminate();
        }
    }
}

/// How long the host of a new version must run before the old exe is let go.
const TRIAL: Duration = Duration::from_secs(30);

/// The environment variable that tells the host an update was taken back,
/// and which version it was.
pub const ROLLED_BACK_ENV: &str = "ZENITH_ROLLED_BACK";

/// Starts the exe again as the supervisor it is and leaves it to itself.
/// `--post-update` has it wait for this supervisor to be gone.
fn hand_on(exe: &Path, data_dir: Option<&Path>, env: &[(&str, &OsStr)]) -> Result<(), String> {
    let mut args = vec![OsStr::new("--post-update")];
    if let Some(dir) = data_dir {
        args.extend([OsStr::new("--data-dir"), dir.as_os_str()]);
    }
    process::spawn_hidden(exe, &args, env)
        .map(drop)
        .map_err(|e| format!("the other version could not be started: {e}"))
}

/// Supervises the host until it exits on purpose. `data_dir` is
/// `--data-dir`, passed on to the host; `how` is `--autostart` and
/// `--post-update`.
pub fn run(
    data: &Path,
    data_dir: Option<&Path>,
    (autostart, post_update): (bool, bool),
    log: &LogHandle,
) -> ExitCode {
    let config_file = data.join(config::CONFIG_FILE);
    let loaded = match config::load(&config_file) {
        Ok(loaded) => loaded,
        Err(e) => {
            // The host reports it to the user; the supervisor carries on
            // with the defaults.
            tracing::warn!(target: "supervisor", "{e}; using the default [recovery]");
            config::Loaded::default()
        }
    };
    // The host reports what config.toml asked for.
    crate::startup::apply_log_levels(log, &loaded.logging, false);
    let r = loaded.recovery;
    #[allow(unused_mut, reason = "a debug build can make it fast for tests")]
    let mut policy = Policy::new(
        r.auto_restart,
        r.max_restarts,
        r.crash_window,
        r.hang_timeout,
    );
    #[allow(unused_mut, reason = "a debug build's tests can keep it quiet")]
    let mut dialog = true;
    #[cfg(debug_assertions)]
    if std::env::var_os(crate::debug_test_host::FAST_ENV).is_some() {
        policy.backoff = [100, 200, 300].map(Duration::from_millis).to_vec();
        policy.hang_timeout = Duration::from_millis(1500);
        dialog = false;
        tracing::warn!(target: "supervisor", "debug: fast backoff, 1.5 s hang timeout, no dialog");
    }
    if autostart {
        let delay = loaded.startup.start_delay;
        tracing::info!(target: "supervisor", "started by Windows at logon; waiting {} ms first", delay.as_millis());
        std::thread::sleep(delay);
    }
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(e) => {
            return crate::startup::refuse(&format!(
                "can't find ZenithDesklet.exe's own path: {e}"
            ));
        }
    };
    // An exe that was taken back could not be deleted while it ran.
    match update::tidy(&exe) {
        Ok(true) => {
            tracing::info!(target: "supervisor", "the exe of the update that was taken back is deleted")
        }
        Ok(false) => {}
        Err(e) => {
            tracing::warn!(target: "supervisor", "the exe of the update that was taken back is still there: {e}")
        }
    }
    // The exe before an update is kept until the new one has run.
    if update::on_trial(&exe) {
        #[allow(unused_mut, reason = "a debug build's tests make it short")]
        let mut trial = TRIAL;
        #[cfg(debug_assertions)]
        if std::env::var_os(crate::debug_test_host::FAST_ENV).is_some() {
            trial = Duration::from_secs(1);
        }
        policy.trial = Some(trial);
        tracing::info!(
            target: "supervisor",
            "version {} is on trial{}: the exe before it is kept until the widgets have run {} s",
            crate::VERSION,
            if post_update { ", started by the supervisor before it" } else { "" },
            trial.as_secs()
        );
    }
    let pipe = heartbeat::pipe_name(std::process::id());
    let heard = Arc::new(Mutex::new(Heard::now()));
    let served = heartbeat::Server::create(&pipe).and_then(|server| {
        let heard = Arc::clone(&heard);
        server.serve(move |signal| {
            let mut heard = heard.lock().unwrap_or_else(|e| e.into_inner());
            match signal {
                Signal::Beat => heard.last_beat = Instant::now(),
                Signal::CleanExit => heard.clean_exit = true,
                Signal::Again => heard.again = true,
                Signal::Update => heard.update = true,
            }
        })
    });
    if let Err(e) = served {
        return crate::startup::refuse(&format!("can't open the supervisor's pipe: {e}"));
    }
    let name = doing::name(std::process::id());
    let board = Board::create(&name)
        .inspect_err(|e| {
            tracing::warn!(target: "supervisor", "a crash will not say which widget it was in: {e}");
        })
        .ok();
    let mut host = HostProcess {
        exe: exe.clone(),
        data_dir: data_dir.map(Path::to_path_buf),
        pipe,
        heard,
        board: (name, board),
        #[cfg(debug_assertions)]
        starts: 0,
        child: None,
    };
    let reports = Reports {
        data,
        app: crate::startup::exe_dir().ok(),
    };
    let mut started_at = Instant::now();
    let outcome = zenith_supervisor::supervise(
        &mut host,
        &policy,
        &mut |wait| std::thread::sleep(wait),
        &mut |event| match event {
            Event::Started(start) => {
                started_at = Instant::now();
                if start.restart > 0 {
                    tracing::info!(target: "supervisor", "restart {}", start.restart);
                }
            }
            Event::Ended(ended, doing) => {
                tracing::info!(target: "supervisor", "host ended: {}", describe(ended));
                if !matches!(ended, Ended::Clean | Ended::Again | Ended::Update) {
                    let on = on(doing.as_deref());
                    tracing::info!(target: "supervisor", "it was working on {on}");
                    reports.ended(ended, started_at.elapsed(), &on);
                }
            }
            Event::Loop { ends, suspect } => {
                let window = policy.crash_window.as_secs();
                let what = format!(
                    "Crash loop: the widgets ended {ends} times within {window} s, so Zenith started safe mode.\nSuspect: {}",
                    on(suspect.as_deref())
                );
                tracing::error!(target: "supervisor", "{what}");
                reports.write(
                    &format!("{what}\nThe reports before this one say how each ended."),
                    Duration::ZERO,
                );
            }
            Event::Backoff(wait) => {
                tracing::info!(target: "supervisor", "starting it again in {} ms", wait.as_millis());
            }
            Event::Proven => match update::settle(&exe) {
                Ok(()) => {
                    tracing::info!(target: "supervisor", "version {} ran its trial: the exe before it is deleted", crate::VERSION)
                }
                Err(e) => {
                    tracing::warn!(target: "supervisor", "version {} ran its trial, but the exe before it could not be deleted: {e}", crate::VERSION)
                }
            },
        },
    );
    match outcome {
        Outcome::Clean => {
            tracing::info!(target: "supervisor", "the host exited on purpose; the supervisor exits too");
            ExitCode::SUCCESS
        }
        Outcome::NotRestarted(ended) => {
            tracing::warn!(
                target: "supervisor",
                "auto_restart is off: the host is not started again after it {}",
                describe(ended)
            );
            ExitCode::FAILURE
        }
        Outcome::CrashLoop { ends } => {
            let window = policy.crash_window.as_secs();
            let what = format!(
                "Crash loop: the widgets ended {ends} times within {window} s in safe mode too, so Zenith stopped starting them."
            );
            tracing::error!(target: "supervisor", "{what}");
            let file = reports.write(
                &format!("{what}\nThe reports before this one say how each ended."),
                Duration::ZERO,
            );
            if dialog {
                let place = file.as_deref().map_or_else(
                    || "the crash folder".to_string(),
                    |name| format!("crash\\{name}"),
                );
                console::show_error(
                    "Zenith Desklet stopped",
                    &format!(
                        "The widgets crashed {ends} times in {}, in safe mode too, so Zenith stopped starting them. The report is in {place}.",
                        span(policy.crash_window)
                    ),
                );
            }
            ExitCode::FAILURE
        }
        Outcome::SpawnFailed(e) => crate::startup::refuse(&e),
        Outcome::Update => {
            let dir = data.join(update::FOLDER);
            let swapped = update::staged(&dir)
                .ok_or_else(|| "the download is not in the update folder".to_owned())
                .and_then(|staged| {
                    update::swap(&exe, &staged)
                        .map(|()| staged.version)
                        .map_err(|e| e.to_string())
                });
            // Said with no version: the update never ran.
            let said = match &swapped {
                Ok(version) => {
                    tracing::info!(target: "supervisor", "version {version} is in place, and {} is kept beside it; starting it", crate::VERSION);
                    None
                }
                Err(e) => {
                    tracing::error!(target: "supervisor", "the update was not put in place: {e}; starting the widgets again as they were");
                    update::clear(&dir);
                    Some(OsString::new())
                }
            };
            let env: Vec<(&str, &OsStr)> = said
                .iter()
                .map(|v| (ROLLED_BACK_ENV, v.as_os_str()))
                .collect();
            match hand_on(&exe, data_dir, &env) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => crate::startup::refuse(&e),
            }
        }
        Outcome::RollBack(ended) => {
            tracing::error!(
                target: "supervisor",
                "version {} {} on trial: taking the update back",
                crate::VERSION,
                describe(ended)
            );
            if let Err(e) = update::roll_back(&exe) {
                tracing::error!(target: "supervisor", "the update could not be taken back: {e}");
                return crate::startup::refuse(&format!(
                    "The new version does not run, and the one before it could not be put back: {e}"
                ));
            }
            if let Ok(version) = update::Version::parse(crate::VERSION) {
                if let Err(e) = update::add_failed(&data.join(update::FOLDER), &version) {
                    tracing::warn!(target: "supervisor", "version {version} could not be noted as failed, so it may be offered again: {e}");
                }
                // The settings, and the layout each skin of the user's holds.
                let mut files = vec![data.join(config::CONFIG_FILE)];
                let skins = std::fs::read_dir(data.join(zenith_skin::store::SKINS_FOLDER));
                let layouts = skins.into_iter().flatten().flatten();
                files
                    .extend(layouts.map(|skin| skin.path().join(zenith_core::layout::LAYOUT_FILE)));
                for file in update::restore(&files, &version) {
                    tracing::info!(target: "supervisor", "{} is as it was before the update", file.display());
                }
            }
            let version = OsString::from(crate::VERSION);
            match hand_on(&exe, data_dir, &[(ROLLED_BACK_ENV, version.as_os_str())]) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => crate::startup::refuse(&e),
            }
        }
    }
}

/// Where the supervisor's reports go, and what they redact.
struct Reports<'a> {
    data: &'a Path,
    app: Option<PathBuf>,
}

impl Reports<'_> {
    /// A report for an end the host could not report itself: a hang or a
    /// hard crash. A panic's report is the host's own.
    fn ended(&self, ended: Ended, uptime: Duration, on: &str) {
        if ended.reported_by_host() {
            tracing::info!(target: "supervisor", "the host panicked; its own report is in the crash folder");
            self.keep_newest();
            return;
        }
        let what = match ended {
            Ended::Hung => {
                "Host: hung (no heartbeat for the hang timeout); the supervisor ended it"
                    .to_string()
            }
            Ended::Crashed(code) => {
                format!("Host: exited with code {code:#010X} without saying it was exiting")
            }
            Ended::Clean | Ended::Again | Ended::Update => return,
        };
        self.write(&format!("{what}\nIt was working on {on}"), uptime);
    }

    /// Writes a report saying `what`; its file name, if it was written.
    fn write(&self, what: &str, uptime: Duration) -> Option<String> {
        let app = self.app.clone().unwrap_or_default();
        let result = zenith_log::write_supervisor_report(&zenith_log::SupervisorReport {
            version: crate::VERSION,
            windows: &system::windows_version(),
            what,
            host_uptime: uptime,
            crash_dir: &self.data.join("crash"),
            logs_dir: &self.data.join("logs"),
            data_dir: self.data,
            app_dir: &app,
            offset: system::utc_offset_minutes(),
        });
        self.keep_newest();
        match result {
            Ok(path) => {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned());
                tracing::info!(target: "supervisor", "report written: crash\\{}", name.as_deref().unwrap_or("?"));
                name
            }
            Err(e) => {
                tracing::error!(target: "supervisor", "the report could not be written: {e}");
                None
            }
        }
    }

    fn keep_newest(&self) {
        if let Err(e) =
            zenith_log::keep_newest_reports(&self.data.join("crash"), zenith_log::KEEP_REPORTS)
        {
            tracing::warn!(target: "supervisor", "old reports could not be removed: {e}");
        }
    }
}

/// What the host noted it was working on, in words.
fn on(doing: Option<&str>) -> String {
    match doing {
        Some(note) => Suspect::parse(note).map_or_else(|| note.to_owned(), |s| s.describe()),
        None => "no widget in particular".to_owned(),
    }
}

fn describe(ended: Ended) -> String {
    match ended {
        Ended::Again => "exited to be started again as usual".into(),
        Ended::Clean => "exited on purpose".into(),
        Ended::Update => "exited for its update to be put in place".into(),
        Ended::Crashed(code) => format!("crashed (exit code {code:#010X})"),
        Ended::Hung => "hung".into(),
    }
}

/// "2 minutes", "90 seconds".
fn span(d: Duration) -> String {
    let s = d.as_secs();
    if s.is_multiple_of(60) && s >= 60 {
        let m = s / 60;
        format!("{m} minute{}", if m == 1 { "" } else { "s" })
    } else {
        format!("{s} seconds")
    }
}
