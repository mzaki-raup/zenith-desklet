//! Logging by category with rotation, and the crash report written on panic
//! (DESIGN §12, §11.3).
//!
//! Events pick their category with the `tracing` target:
//! `tracing::info!(target: "activity", "widget moved")`. Every warning and
//! error, whatever its target, is also copied to `error.log`. Lines are
//! formatted on the calling thread and written by one background thread, so
//! a slow disk never slows a widget down.

mod crash;
mod export;
mod time;
mod view;
mod writer;

use std::collections::VecDeque;
use std::fmt::{self, Write as _};
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::mpsc::{self, SyncSender, TrySendError};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use tracing::field::{Field, Visit};
use tracing::level_filters::LevelFilter;
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Level, Metadata, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::{Context, SubscriberExt};
use tracing_subscriber::registry::LookupSpan;

pub use crash::{
    CrashContext, KEEP_REPORTS, ReportInfo, SupervisorReport, install_panic_hook,
    keep_newest_reports, list_reports, redact, write_supervisor_report,
};
pub use export::{ExportFrom, export_logs, redact_line};
pub use time::LocalTime;
pub use view::{Follower, Line, START_LINES, parse_line};

/// The local time's offset from UTC in minutes, asked for each line. The
/// platform layer supplies it, so this crate makes no Windows calls.
pub type OffsetSource = Arc<dyn Fn() -> i32 + Send + Sync>;

/// How many recent lines a crash report carries (DESIGN §11.3).
pub const CRASH_TAIL_LINES: usize = 200;

/// The log categories written so far (DESIGN §12.1). Each has its own file and
/// its own level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Activity,
    Error,
    Render,
    Config,
    Supervisor,
    Perf,
    Provider,
    Animation,
    /// A skin's files: what is wrong with one, and what was ignored.
    Skin,
    /// Each request to the internet: who asked, the host, what came of it.
    Fetch,
    /// The updater: each check, download and refusal.
    Update,
}

impl Category {
    pub const COUNT: usize = 11;
    pub const ALL: [Category; Self::COUNT] = [
        Category::Activity,
        Category::Error,
        Category::Render,
        Category::Config,
        Category::Supervisor,
        Category::Perf,
        Category::Provider,
        Category::Animation,
        Category::Skin,
        Category::Fetch,
        Category::Update,
    ];

    /// The file stem and the `tracing` target: `activity` → `activity.log`.
    pub fn name(self) -> &'static str {
        match self {
            Category::Activity => "activity",
            Category::Error => "error",
            Category::Render => "render",
            Category::Config => "config",
            Category::Supervisor => "supervisor",
            Category::Perf => "perf",
            Category::Provider => "provider",
            Category::Animation => "animation",
            Category::Skin => "skin",
            Category::Fetch => "fetch",
            Category::Update => "update",
        }
    }

    /// The category a `tracing` target names, if any.
    pub fn from_target(target: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.name() == target)
    }

    /// The default level from DESIGN §12.1.
    pub fn default_level(self) -> LevelFilter {
        match self {
            Category::Error | Category::Render => LevelFilter::WARN,
            Category::Animation => LevelFilter::OFF,
            _ => LevelFilter::INFO,
        }
    }

    /// Every category's level from `config.toml`'s `[logging]`: the level
    /// `named` for it, else `all` (`level`, when it was written), else its
    /// default. `all` never turns the animation log on, which is too
    /// chatty to come on with the rest; it needs its own entry. Names of
    /// categories not built yet (`ipc`...) are left out of the
    /// answer and returned, to be ignored until they exist.
    pub fn levels<'a>(
        all: Option<LevelFilter>,
        named: impl IntoIterator<Item = (&'a str, LevelFilter)>,
    ) -> ([LevelFilter; Self::COUNT], Vec<&'a str>) {
        let mut levels = Self::ALL.map(|c| match (c, all) {
            (Category::Animation, _) | (_, None) => c.default_level(),
            (_, Some(all)) => all,
        });
        let mut unknown = Vec::new();
        for (name, level) in named {
            match Self::from_target(name) {
                Some(c) => levels[c as usize] = level,
                None => unknown.push(name),
            }
        }
        (levels, unknown)
    }
}

/// The levels in use, changed while the logger runs (DESIGN §12.5).
struct Levels([AtomicU8; Category::COUNT]);

impl Levels {
    fn new(levels: &[LevelFilter; Category::COUNT]) -> Self {
        Self(levels.map(|l| AtomicU8::new(level_code(l))))
    }

    fn get(&self, category: Category) -> LevelFilter {
        match self.0[category as usize].load(Ordering::Relaxed) {
            0 => LevelFilter::OFF,
            1 => LevelFilter::ERROR,
            2 => LevelFilter::WARN,
            3 => LevelFilter::INFO,
            4 => LevelFilter::DEBUG,
            _ => LevelFilter::TRACE,
        }
    }
}

fn level_code(level: LevelFilter) -> u8 {
    match level.into_level() {
        None => 0,
        Some(Level::ERROR) => 1,
        Some(Level::WARN) => 2,
        Some(Level::INFO) => 3,
        Some(Level::DEBUG) => 4,
        Some(Level::TRACE) => 5,
    }
}

/// Logging settings at start: the defaults of DESIGN §12. The levels in
/// `config.toml` are applied once it is read, with [`LogHandle::set_levels`].
#[derive(Debug, Clone)]
pub struct LogConfig {
    pub levels: [LevelFilter; Category::COUNT],
    /// Bytes before a file rolls over.
    pub max_file: u64,
    /// Old files kept per category.
    pub keep_files: usize,
    /// Files older than this are deleted at startup.
    pub keep_days: u64,
    /// Lines that may wait for the log thread before new ones are dropped.
    pub channel_capacity: usize,
}

impl Default for LogConfig {
    fn default() -> Self {
        Self {
            levels: Category::ALL.map(Category::default_level),
            max_file: 2 * 1024 * 1024,
            keep_files: 5,
            keep_days: 14,
            channel_capacity: 4096,
        }
    }
}

impl LogConfig {
    pub fn level(&self, category: Category) -> LevelFilter {
        self.levels[category as usize]
    }
}

/// Who is told each line as it is logged ([`LogHandle::listen`]).
type Listeners = Arc<Mutex<Vec<SyncSender<(Category, String)>>>>;

/// How many lines wait for a listener: past them it misses some, and
/// logging never waits.
const LISTENER_LINES: usize = 1024;

/// The last lines logged, kept in memory for a crash report.
#[derive(Clone)]
pub struct Tail {
    lines: Arc<Mutex<VecDeque<String>>>,
    /// Whether [`Tail::lines`] masks them, as the log files are.
    redact: Arc<AtomicBool>,
}

impl Default for Tail {
    fn default() -> Self {
        Self {
            lines: Arc::default(),
            redact: Arc::new(AtomicBool::new(true)),
        }
    }
}

impl Tail {
    fn push(&self, line: &str) {
        let mut lines = self.lines.lock().unwrap_or_else(PoisonError::into_inner);
        if lines.len() == CRASH_TAIL_LINES {
            lines.pop_front();
        }
        lines.push_back(line.to_owned());
    }

    /// The lines, oldest first, masked while `[logging] redact` is on
    /// (DESIGN §12.4): they are kept as they were logged and masked here,
    /// when a report asks for them.
    pub fn lines(&self) -> Vec<String> {
        let lines = self.lines.lock().unwrap_or_else(PoisonError::into_inner);
        if self.redact.load(Ordering::Relaxed) {
            lines.iter().map(|line| redact_line(line)).collect()
        } else {
            lines.iter().cloned().collect()
        }
    }
}

/// A handle on the running log thread.
#[derive(Clone)]
pub struct LogHandle {
    tx: SyncSender<writer::Msg>,
    tail: Tail,
    levels: Arc<Levels>,
    listeners: Listeners,
}

impl LogHandle {
    /// Waits until every line logged before this call is written, or until
    /// `timeout` passes. Returns whether it got there. Dropping a guard is
    /// not a flush to rely on (docs/GOTCHAS.md, "Logging").
    pub fn flush(&self, timeout: Duration) -> bool {
        let (ack_tx, ack_rx) = mpsc::sync_channel(1);
        if self.tx.send(writer::Msg::Flush(ack_tx)).is_err() {
            return false;
        }
        ack_rx.recv_timeout(timeout).is_ok()
    }

    /// The recent lines a crash report would carry.
    pub fn tail(&self) -> Tail {
        self.tail.clone()
    }

    /// Every line logged from now on, with its category, until the receiver
    /// is dropped. The lines come as they were logged: one who shows them
    /// masks them with [`redact_line`] while [`LogHandle::redacts`].
    pub fn listen(&self) -> mpsc::Receiver<(Category, String)> {
        let (tx, rx) = mpsc::sync_channel(LISTENER_LINES);
        self.listeners
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(tx);
        rx
    }

    /// Uses `levels` from now on. `tracing` remembers whether each log
    /// call is wanted, so it is asked again (docs/GOTCHAS.md, "Logging").
    pub fn set_levels(&self, levels: &[LevelFilter; Category::COUNT]) {
        for c in Category::ALL {
            self.levels.0[c as usize].store(level_code(levels[c as usize]), Ordering::Relaxed);
        }
        tracing::callsite::rebuild_interest_cache();
    }

    /// Masks what DESIGN §12.4 names in every line written from now on, or
    /// stops doing so (`[logging] redact`). On until told otherwise.
    pub fn set_redact(&self, on: bool) {
        self.tail.redact.store(on, Ordering::Relaxed);
    }

    /// Whether lines are masked on their way into the files.
    pub fn redacts(&self) -> bool {
        self.tail.redact.load(Ordering::Relaxed)
    }

    /// The level `category` is written at now.
    pub fn level(&self, category: Category) -> LevelFilter {
        self.levels.get(category)
    }
}

/// Why logging could not start.
#[derive(Debug, thiserror::Error)]
pub enum LogError {
    #[error("can't open the log folder: {0}")]
    Io(#[from] io::Error),
    #[error("a global logger is already installed")]
    AlreadyInstalled,
}

/// The `tracing` layer that formats lines and hands them to the log thread.
pub struct CategoryLayer {
    levels: Arc<Levels>,
    tx: SyncSender<writer::Msg>,
    tail: Tail,
    dropped: Arc<AtomicU64>,
    offset: OffsetSource,
    listeners: Listeners,
}

/// Starts the log thread writing into `logs_dir` and returns the layer that
/// feeds it. Use [`init`] for the process-wide logger; tests install the
/// layer locally with `tracing::subscriber::with_default`.
pub fn build(
    logs_dir: &Path,
    config: LogConfig,
    offset: OffsetSource,
) -> io::Result<(CategoryLayer, LogHandle)> {
    std::fs::create_dir_all(logs_dir)?;
    writer::delete_old_logs(logs_dir, config.keep_days)?;
    let (tx, rx) = mpsc::sync_channel(config.channel_capacity);
    let dropped = Arc::new(AtomicU64::new(0));
    let tail = Tail::default();
    let w = writer::Writer::new(
        logs_dir.to_path_buf(),
        config.max_file,
        config.keep_files,
        Arc::clone(&dropped),
        Arc::clone(&offset),
        Arc::clone(&tail.redact),
    );
    std::thread::Builder::new()
        .name("zenith-log".into())
        .spawn(move || w.run(rx))?;
    let levels = Arc::new(Levels::new(&config.levels));
    let handle = LogHandle {
        tx: tx.clone(),
        tail: tail.clone(),
        levels: Arc::clone(&levels),
        listeners: Listeners::default(),
    };
    let layer = CategoryLayer {
        levels,
        tx,
        tail,
        dropped,
        offset,
        listeners: Arc::clone(&handle.listeners),
    };
    Ok((layer, handle))
}

/// Installs the process-wide logger writing into `logs_dir`.
pub fn init(
    logs_dir: &Path,
    config: LogConfig,
    offset: OffsetSource,
) -> Result<LogHandle, LogError> {
    let (layer, handle) = build(logs_dir, config, offset)?;
    let subscriber = tracing_subscriber::registry().with(layer);
    tracing::subscriber::set_global_default(subscriber).map_err(|_| LogError::AlreadyInstalled)?;
    Ok(handle)
}

impl CategoryLayer {
    /// The files an event at `level` with `target` goes to.
    fn destinations(&self, target: &str, level: &Level) -> (Option<Category>, bool) {
        let own = Category::from_target(target).filter(|&c| self.levels.get(c) >= *level);
        let to_error = own != Some(Category::Error)
            && self.levels.get(Category::Error) >= *level
            && *level <= Level::WARN;
        (own, to_error)
    }

    fn send(&self, category: Category, text: String) {
        self.listeners
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|to| {
                !matches!(
                    to.try_send((category, text.clone())),
                    Err(TrySendError::Disconnected(_))
                )
            });
        if let Err(TrySendError::Full(_)) = self.tx.try_send(writer::Msg::Line { category, text }) {
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// The fields of a span, formatted once when the span is created.
struct SpanFields(String);

impl<S> Layer<S> for CategoryLayer
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    fn enabled(&self, metadata: &Metadata<'_>, _ctx: Context<'_, S>) -> bool {
        if metadata.is_span() {
            return true;
        }
        let (own, to_error) = self.destinations(metadata.target(), metadata.level());
        own.is_some() || to_error
    }

    fn on_new_span(&self, attrs: &Attributes<'_>, id: &Id, ctx: Context<'_, S>) {
        let mut fields = FieldText::default();
        attrs.record(&mut fields);
        if let Some(span) = ctx.span(id) {
            span.extensions_mut().insert(SpanFields(fields.rest));
        }
    }

    fn on_record(&self, id: &Id, values: &Record<'_>, ctx: Context<'_, S>) {
        let mut fields = FieldText::default();
        values.record(&mut fields);
        if let Some(span) = ctx.span(id)
            && let Some(existing) = span.extensions_mut().get_mut::<SpanFields>()
        {
            existing.0.push_str(&fields.rest);
        }
    }

    fn on_event(&self, event: &Event<'_>, ctx: Context<'_, S>) {
        let meta = event.metadata();
        let (own, to_error) = self.destinations(meta.target(), meta.level());
        if own.is_none() && !to_error {
            return;
        }
        let mut fields = FieldText::default();
        event.record(&mut fields);
        let mut spans = String::new();
        if let Some(scope) = ctx.event_scope(event) {
            for span in scope.from_root() {
                if let Some(f) = span.extensions().get::<SpanFields>() {
                    spans.push_str(f.0.trim_start());
                    spans.push(' ');
                }
            }
        }
        let ts = LocalTime::new(SystemTime::now(), (self.offset)()).rfc3339();
        let category = own.map_or(meta.target(), Category::name);
        let mut line = format!("{ts} {:<5} {category} ", meta.level());
        if !spans.is_empty() {
            let _ = write!(line, "[{}] ", spans.trim_end());
        }
        line.push_str(&fields.message);
        line.push_str(&fields.rest);
        self.tail.push(&line);
        match (own, to_error) {
            (Some(c), true) => {
                self.send(c, line.clone());
                self.send(Category::Error, line);
            }
            (Some(c), false) => self.send(c, line),
            (None, _) => self.send(Category::Error, line),
        }
    }
}

/// An event's or span's fields as text: the message, then ` key=value` for
/// the rest.
#[derive(Default)]
struct FieldText {
    message: String,
    rest: String,
}

impl Visit for FieldText {
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.message.push_str(value);
        } else {
            let _ = write!(self.rest, " {}={value}", field.name());
        }
    }

    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        if field.name() == "message" {
            let _ = write!(self.message, "{value:?}");
        } else {
            let _ = write!(self.rest, " {}={value:?}", field.name());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use tracing::{error, info, info_span, warn};

    const SCRATCH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/test-scratch");

    fn scratch(name: &str) -> PathBuf {
        let dir = std::path::absolute(Path::new(SCRATCH))
            .unwrap()
            .join(format!("log-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    fn utc() -> OffsetSource {
        Arc::new(|| 0)
    }

    /// Runs `f` with a logger local to this thread writing into `dir`.
    fn with_logger(dir: &Path, config: LogConfig, f: impl FnOnce()) -> LogHandle {
        let (layer, handle) = build(dir, config, utc()).unwrap();
        let subscriber = tracing_subscriber::registry().with(layer);
        tracing::subscriber::with_default(subscriber, f);
        assert!(
            handle.flush(Duration::from_secs(5)),
            "the log thread never answered"
        );
        handle
    }

    fn read(dir: &Path, name: &str) -> String {
        fs::read_to_string(dir.join(name)).unwrap_or_default()
    }

    #[test]
    fn a_listener_is_told_each_line_and_one_that_is_full_never_holds_up_logging() {
        let dir = scratch("listen");
        let (layer, handle) = build(&dir, LogConfig::default(), utc()).unwrap();
        let heard = handle.listen();
        let subscriber = tracing_subscriber::registry().with(layer);
        tracing::subscriber::with_default(subscriber, || {
            for n in 0..LISTENER_LINES + 10 {
                info!(target: "activity", "line {n}");
            }
        });
        let lines: Vec<_> = heard.try_iter().collect();
        assert_eq!(lines.len(), LISTENER_LINES);
        assert_eq!(lines[0].0, Category::Activity);
        assert!(lines[0].1.ends_with("line 0"), "{}", lines[0].1);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_animation_log_is_off_until_its_level_is_set_and_then_written() {
        let dir = scratch("animation");
        let (layer, handle) = build(&dir, LogConfig::default(), utc()).unwrap();
        assert_eq!(handle.level(Category::Animation), LevelFilter::OFF);
        let subscriber = tracing_subscriber::registry().with(layer);
        tracing::subscriber::with_default(subscriber, || {
            let frame = |n: u32| tracing::debug!(target: "animation", "frame {n}");
            frame(1);
            info!(target: "provider", "cpu started");
            let mut levels = LogConfig::default().levels;
            levels[Category::Animation as usize] = LevelFilter::DEBUG;
            handle.set_levels(&levels);
            // The same call, asked again after the change.
            frame(2);
            levels[Category::Animation as usize] = LevelFilter::OFF;
            handle.set_levels(&levels);
            frame(3);
        });
        assert!(handle.flush(Duration::from_secs(5)));
        let animation = read(&dir, "animation.log");
        assert!(animation.contains("DEBUG animation frame 2"), "{animation}");
        assert!(
            !animation.contains("frame 1") && !animation.contains("frame 3"),
            "{animation}"
        );
        assert!(read(&dir, "provider.log").contains("INFO  provider cpu started"));
    }

    #[test]
    fn with_the_animation_log_off_its_file_never_appears() {
        let dir = scratch("animation-off");
        with_logger(&dir, LogConfig::default(), || {
            tracing::info!(target: "animation", "frame clock started");
            tracing::debug!(target: "animation", "frame 1 drawn in 2 ms");
            info!(target: "activity", "app started");
        });
        assert!(dir.join("activity.log").is_file(), "the logger wrote");
        assert!(!dir.join("animation.log").exists());
    }

    #[test]
    fn config_levels_name_a_category_or_fall_back_to_level_then_the_default() {
        use LevelFilter as L;
        let level = |levels: &[L; Category::COUNT], c: Category| levels[c as usize];
        // Nothing written: DESIGN's defaults, animation off.
        let (levels, unknown) = Category::levels(None, []);
        assert_eq!(levels, LogConfig::default().levels);
        assert!(unknown.is_empty());
        // `level` for everything not named, except animation.
        let (levels, _) = Category::levels(Some(L::DEBUG), [("render", L::ERROR)]);
        assert_eq!(level(&levels, Category::Activity), L::DEBUG);
        assert_eq!(level(&levels, Category::Error), L::DEBUG);
        assert_eq!(level(&levels, Category::Render), L::ERROR);
        assert_eq!(level(&levels, Category::Animation), L::OFF);
        // Animation by name; a category not built yet is handed back.
        let (levels, unknown) = Category::levels(None, [("animation", L::DEBUG), ("ipc", L::INFO)]);
        assert_eq!(level(&levels, Category::Animation), L::DEBUG);
        assert_eq!(level(&levels, Category::Render), L::WARN);
        assert_eq!(unknown, ["ipc"]);
    }

    #[test]
    fn lines_go_to_their_category_and_warnings_also_to_error() {
        let dir = scratch("routing");
        with_logger(&dir, LogConfig::default(), || {
            info!(target: "activity", "app started");
            info!(target: "render", "below render's warn level");
            warn!(target: "render", "backdrop fell back");
            error!(target: "config", "layout.toml is broken");
            info!(target: "some_crate::module", "not a category");
        });
        let activity = read(&dir, "activity.log");
        assert!(
            activity.contains(" INFO  activity app started"),
            "{activity}"
        );
        let render = read(&dir, "render.log");
        assert!(render.contains("backdrop fell back"), "{render}");
        assert!(!render.contains("below render"), "{render}");
        let error = read(&dir, "error.log");
        assert!(error.contains("WARN  render backdrop fell back"), "{error}");
        assert!(
            error.contains("ERROR config layout.toml is broken"),
            "{error}"
        );
        assert!(!error.contains("app started"), "{error}");
        assert!(!dir.join("supervisor.log").exists());
        assert!(!activity.contains("not a category") && !error.contains("not a category"));
    }

    #[test]
    fn the_line_has_the_timestamp_level_category_span_fields_and_fields() {
        let dir = scratch("format");
        with_logger(&dir, LogConfig::default(), || {
            let span = info_span!("widget", widget = "clock#1");
            let _entered = span.enter();
            info!(target: "activity", moved_to = "monitor 1", "widget moved");
        });
        let line = read(&dir, "activity.log");
        let line = line.trim_end();
        // 2026-12-14T01:02:03.456+00:00 INFO  activity [widget=clock#1] widget moved moved_to=monitor 1
        assert_eq!(&line[23..29], "+00:00", "{line}");
        assert!(
            line[29..]
                .starts_with(" INFO  activity [widget=clock#1] widget moved moved_to=monitor 1"),
            "{line}"
        );
    }

    #[test]
    fn a_full_file_rolls_over_and_old_files_are_capped() {
        let dir = scratch("rotate");
        let config = LogConfig {
            max_file: 300,
            keep_files: 2,
            ..LogConfig::default()
        };
        with_logger(&dir, config, || {
            for i in 0..40 {
                info!(target: "activity", "line number {i:03} with some padding text");
            }
        });
        assert!(dir.join("activity.log").is_file());
        assert!(dir.join("activity.1.log").is_file());
        assert!(dir.join("activity.2.log").is_file());
        assert!(!dir.join("activity.3.log").exists());
        for name in ["activity.log", "activity.1.log", "activity.2.log"] {
            let len = fs::metadata(dir.join(name)).unwrap().len();
            assert!(len <= 300, "{name} is {len} bytes");
        }
        // The newest line is in the live file.
        assert!(read(&dir, "activity.log").contains("line number 039"));
    }

    #[test]
    fn the_files_mask_addresses_coordinates_and_queries_while_redact_is_on() {
        let dir = scratch("redact");
        with_logger(&dir, LogConfig::default(), || {
            info!(target: "activity", "public ip 203.0.113.7 at 3.1390, 101.6869");
            warn!(target: "provider", "GET https://example.com/feed?token=abc123 failed");
        });
        let all =
            read(&dir, "activity.log") + &read(&dir, "provider.log") + &read(&dir, "error.log");
        assert!(all.contains("public ip <ip> at 3.1, 101.7"), "{all}");
        assert!(
            all.contains("https://example.com/feed?<redacted> failed"),
            "{all}"
        );
        for secret in ["203.0.113.7", "3.1390", "101.6869", "abc123"] {
            assert!(!all.contains(secret), "{secret} is in the files: {all}");
        }
    }

    #[test]
    fn with_redact_off_lines_are_written_as_they_were_logged() {
        let dir = scratch("redact-off");
        let (layer, handle) = build(&dir, LogConfig::default(), utc()).unwrap();
        assert!(handle.redacts());
        handle.set_redact(false);
        let subscriber = tracing_subscriber::registry().with(layer);
        tracing::subscriber::with_default(subscriber, || {
            info!(target: "activity", "public ip 203.0.113.7 at 3.1390, 101.6869");
        });
        assert!(handle.flush(Duration::from_secs(5)));
        let line = "public ip 203.0.113.7 at 3.1390, 101.6869";
        assert!(read(&dir, "activity.log").contains(line));
        assert!(handle.tail().lines()[0].ends_with(line));
    }

    #[test]
    fn dropped_lines_are_noted_in_the_error_log() {
        let dir = scratch("dropped");
        let (layer, handle) = build(&dir, LogConfig::default(), utc()).unwrap();
        // The layer counts lines it could not queue; pretend three were lost.
        layer.dropped.store(3, Ordering::Relaxed);
        assert!(handle.flush(Duration::from_secs(5)));
        let error = read(&dir, "error.log");
        assert!(error.contains("WARN  error 3 log lines dropped"), "{error}");
    }

    #[test]
    fn flush_returns_only_after_the_line_is_on_disk() {
        let dir = scratch("flush");
        let (layer, handle) = build(&dir, LogConfig::default(), utc()).unwrap();
        let subscriber = tracing_subscriber::registry().with(layer);
        tracing::subscriber::with_default(subscriber, || {
            for i in 0..500 {
                info!(target: "perf", "sample {i}");
            }
        });
        assert!(handle.flush(Duration::from_secs(5)));
        // No sleep, no retry: the flush is the wait.
        assert!(read(&dir, "perf.log").contains("sample 499"));
    }

    #[test]
    fn the_tail_keeps_the_last_200_lines() {
        let dir = scratch("tail");
        let handle = with_logger(&dir, LogConfig::default(), || {
            for i in 0..250 {
                info!(target: "activity", "event {i}");
            }
        });
        let tail = handle.tail().lines();
        assert_eq!(tail.len(), CRASH_TAIL_LINES);
        assert!(tail[0].ends_with("event 50"), "{}", tail[0]);
        assert!(tail[199].ends_with("event 249"), "{}", tail[199]);
    }

    #[test]
    fn old_logs_are_deleted_at_startup() {
        let dir = scratch("old");
        fs::create_dir_all(&dir).unwrap();
        let old = dir.join("activity.3.log");
        fs::write(&old, "old").unwrap();
        let file = fs::File::options().write(true).open(&old).unwrap();
        file.set_modified(SystemTime::now() - Duration::from_secs(15 * 86_400))
            .unwrap();
        drop(file);
        fs::write(dir.join("notes.txt"), "not a log").unwrap();
        let _ = build(&dir, LogConfig::default(), utc()).unwrap();
        assert!(!old.exists());
        assert!(dir.join("notes.txt").exists());
    }
}
