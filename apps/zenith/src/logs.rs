//! What Log Scrollers follow (docs/specs/log-scroller.md §6): a thread a
//! source that reads its lines, and one `log-feed` thread that merges them
//! into each widget's timeline and publishes it, at most ten times a
//! second. Nothing here runs for a widget that is hidden.

use std::collections::BTreeMap;
use std::io::{self, BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, bounded, unbounded};
use zenith_core::bus::Bus;
use zenith_core::ipc::{LogLists, LogsInfo, SourceState};
use zenith_core::value::{Key, Value};
use zenith_core::widget::{Setting, Settings};
use zenith_platform_win::watch::Stopper;
use zenith_platform_win::{eventlog, process, system};
use zenith_providers::logs::{
    Format, Kind, Level, Line, LineReader, MAX_SOURCES, Rule, Source, Tail, Timeline, View,
};

/// The least time between two redraws of one widget's lines.
const PUBLISH_EVERY: Duration = Duration::from_millis(100);
/// The most lines taken in one [`PUBLISH_EVERY`], of all widgets together.
const MOST_AT_ONCE: usize = 500;
/// How often a followed file is asked its size (ADR-040).
const FILE_CHECK: Duration = Duration::from_millis(500);
/// A folder is looked through for a newer file at every tenth check.
const FOLDER_CHECKS: u32 = 10;
/// What waits for the feed: past it a source's thread waits too.
const WAITING: usize = 4096;
/// How long until a program that ended is started again; the last for
/// every time after.
const AGAIN: [Duration; 4] = [
    Duration::from_secs(5),
    Duration::from_secs(30),
    Duration::from_secs(120),
    Duration::from_secs(600),
];
/// A program that ran this long ended for another reason than the last
/// one.
const RAN_WELL: Duration = Duration::from_secs(60);
/// The longest line read whole.
const LONGEST: u64 = 64 * 1024;

/// What every key of log lines starts with: `log.lines` in a definition,
/// which is its instance's own.
pub const PREFIX: &str = "log.";

/// The key a widget's lines are under.
pub fn key(instance: &str) -> Key {
    Key::from(format!("log.{instance}"))
}

/// How a source is doing, for the dialog to say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Starting,
    Following,
    /// Its widget is hidden.
    Paused,
    /// Nobody approved it: it is not opened.
    NeedsApproval,
    /// Why there is nothing from it now.
    Problem(String),
}

/// What one widget follows.
pub struct Config {
    sources: Vec<(Source, bool)>,
    filters: Vec<Rule>,
    highlights: Vec<Rule>,
    lines: usize,
    /// What of its settings could not be read.
    pub problems: Vec<String>,
}

impl Config {
    /// Reads a widget's settings; `approved` says whether the user allowed
    /// a source by its identity. Without `sources`, Zenith's own log.
    pub fn read(settings: &Settings, approved: &dyn Fn(&str) -> bool) -> Self {
        let mut problems = Vec::new();
        let list = listed(settings);
        if list.len() > MAX_SOURCES {
            problems.push(format!("only the first {MAX_SOURCES} sources are followed"));
        }
        let mut sources = Vec::new();
        for (n, item) in list.iter().take(MAX_SOURCES).enumerate() {
            let read = match item {
                Setting::Table(table) => Source::read(table),
                _ => Err("it must be a table".into()),
            };
            match read {
                Ok(source) => {
                    let allowed = source.kind.identity().is_none_or(|id| approved(&id));
                    sources.push((source, allowed));
                }
                Err(why) => problems.push(format!("source {}: {why}", n + 1)),
            }
        }
        let mut rules = |key: &str, highlight| {
            Rule::read_all(settings.get(key), highlight).unwrap_or_else(|why| {
                problems.push(format!("{key}: {why}"));
                Vec::new()
            })
        };
        let filters = rules("filters", false);
        let highlights = rules("highlights", true);
        let lines = match settings.get("lines") {
            Some(Setting::Integer(n)) => (*n).clamp(50, 1000) as usize,
            _ => 500,
        };
        Self {
            sources,
            filters,
            highlights,
            lines,
            problems,
        }
    }
}

enum Ask {
    Set(String, Box<Config>, bool),
    Show(String, bool),
    Remove(String),
}

/// The lists of a widget's settings that say what it follows.
pub const LISTS: [&str; 3] = ["sources", "filters", "highlights"];

/// A widget's `sources` as they are listed: Zenith's own log without any.
fn listed(settings: &Settings) -> Vec<Setting> {
    match settings.get("sources") {
        Some(Setting::List(list)) => list.clone(),
        None => vec![Setting::Table(Settings::from([(
            "kind".to_owned(),
            Setting::Text("zenith".into()),
        )]))],
        Some(_) => Vec::new(),
    }
}

/// What the dialog shows of the widget `id`: its lists and, for each source,
/// how it is doing, given the `states` of those that could be read.
pub fn told(id: &str, settings: &Settings, states: Vec<State>) -> LogsInfo {
    let mut states = states.into_iter();
    let sources = listed(settings);
    let states = sources
        .iter()
        .map(|item| {
            let read = match item {
                Setting::Table(table) => Source::read(table),
                _ => Err("it must be a table".into()),
            };
            match read.map(|_| states.next()) {
                Err(why) => SourceState::Problem(why),
                Ok(Some(State::Problem(why))) => SourceState::Problem(why),
                Ok(Some(State::NeedsApproval)) => SourceState::NeedsApproval,
                Ok(Some(State::Paused)) => SourceState::Paused,
                Ok(Some(State::Starting | State::Following) | None) => SourceState::Following,
            }
        })
        .collect();
    let mut lists: Settings = LISTS[1..]
        .iter()
        .filter_map(|key| Some(((*key).to_owned(), settings.get(*key)?.clone())))
        .collect();
    lists.insert(LISTS[0].to_owned(), Setting::List(sources));
    LogsInfo {
        id: id.to_owned(),
        lists: LogLists(lists),
        states,
    }
}

/// Reads what the dialog sent: the lists to keep, and the identities of the
/// sources the user chose or approved in it. All of it must be right.
pub fn chosen(mut lists: Settings) -> Result<(Settings, Vec<String>), String> {
    lists.retain(|key, _| LISTS.contains(&key.as_str()));
    let mut approved = Vec::new();
    let Some(Setting::List(sources)) = lists.get_mut("sources") else {
        return Err("the sources must be a list".into());
    };
    if sources.len() > MAX_SOURCES {
        return Err(format!("a Log Scroller has at most {MAX_SOURCES} sources"));
    }
    for item in sources {
        let Setting::Table(table) = item else {
            return Err("a source must be a table".into());
        };
        let approve = table.remove("approve") == Some(Setting::Bool(true));
        // One that can't be read stays as it is, never opened.
        match Source::read(table) {
            Ok(source) if approve => approved.extend(source.kind.identity()),
            Err(why) if approve => return Err(why),
            _ => {}
        }
    }
    Rule::read_all(lists.get("filters"), false)?;
    Rule::read_all(lists.get("highlights"), true)?;
    Ok((lists, approved))
}

/// What a source's thread says.
enum Said {
    /// A line as it was written.
    Raw(String),
    /// One already taken apart.
    Whole(Line),
    State(State),
}

struct Heard {
    /// Which start of which widget: what an old one still says is dropped.
    run: u64,
    source: usize,
    said: Said,
}

type States = Arc<Mutex<BTreeMap<String, Vec<State>>>>;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The feed, for the UI thread: every call returns at once.
pub struct Feeds {
    asks: Option<Sender<Ask>>,
    states: States,
}

impl Feeds {
    /// Starts the thread. `changed` is called when a source's state is
    /// another.
    pub fn start(
        bus: Arc<Bus>,
        log: zenith_log::LogHandle,
        changed: Box<dyn Fn() + Send>,
    ) -> io::Result<Self> {
        let (asks, asked) = unbounded();
        let states = States::default();
        let feed = Feed {
            bus,
            log,
            states: Arc::clone(&states),
            changed,
            widgets: BTreeMap::new(),
            runs: 0,
        };
        std::thread::Builder::new()
            .name("log-feed".into())
            .spawn(move || feed.run(&asked))?;
        Ok(Self {
            asks: Some(asks),
            states,
        })
    }

    fn ask(&self, ask: Ask) {
        // Fails only once the thread is gone, with nothing left to tell.
        if let Some(asks) = &self.asks {
            let _ = asks.send(ask);
        }
    }

    /// `instance` follows `config` from now on, while it is `shown`.
    pub fn set(&self, instance: &str, config: Config, shown: bool) {
        self.ask(Ask::Set(instance.to_owned(), Box::new(config), shown));
    }

    pub fn show(&self, instance: &str, shown: bool) {
        self.ask(Ask::Show(instance.to_owned(), shown));
    }

    pub fn remove(&self, instance: &str) {
        self.ask(Ask::Remove(instance.to_owned()));
    }

    /// How each source of `instance` is doing, in their order.
    pub fn states(&self, instance: &str) -> Vec<State> {
        lock(&self.states)
            .get(instance)
            .cloned()
            .unwrap_or_default()
    }
}

/// One widget's lines and the threads that bring them.
struct Following {
    config: Config,
    shown: bool,
    run: u64,
    timeline: Option<Timeline>,
    readers: Vec<LineReader>,
    stops: Vec<Stop>,
    /// There are lines nobody was shown yet.
    dirty: bool,
    published: Option<Instant>,
}

struct Feed {
    bus: Arc<Bus>,
    log: zenith_log::LogHandle,
    states: States,
    changed: Box<dyn Fn() + Send>,
    widgets: BTreeMap<String, Following>,
    runs: u64,
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

impl Feed {
    fn run(mut self, asked: &Receiver<Ask>) {
        let (said, heard) = bounded::<Heard>(WAITING);
        let nothing = crossbeam_channel::never::<Heard>();
        // How many lines were taken since when: a program that prints
        // without end waits for the next period (docs/specs/log-scroller.md §6).
        let (mut taken, mut since) = (0, Instant::now());
        loop {
            if since.elapsed() >= PUBLISH_EVERY {
                (taken, since) = (0, Instant::now());
            }
            let full = taken >= MOST_AT_ONCE;
            let lines = if full { &nothing } else { &heard };
            // Nothing to publish: wait for as long as it takes.
            let due = self
                .widgets
                .values()
                .filter(|w| w.dirty)
                .map(|w| {
                    w.published
                        .map_or_else(Instant::now, |at| at + PUBLISH_EVERY)
                })
                .chain(full.then(|| since + PUBLISH_EVERY))
                .min();
            let timer = due.map_or_else(crossbeam_channel::never, crossbeam_channel::at);
            crossbeam_channel::select! {
                recv(asked) -> ask => match ask {
                    Ok(ask) => self.do_ask(ask, &said),
                    // The host is going: dropping the stops ends the rest.
                    Err(_) => return,
                },
                recv(lines) -> one => {
                    if let Ok(one) = one {
                        taken += 1;
                        self.hear(one);
                    }
                }
                recv(timer) -> _ => {}
            }
            self.publish();
        }
    }

    fn do_ask(&mut self, ask: Ask, said: &Sender<Heard>) {
        match ask {
            Ask::Set(id, config, shown) => {
                self.widgets.insert(
                    id.clone(),
                    Following {
                        config: *config,
                        shown,
                        run: 0,
                        timeline: None,
                        readers: Vec::new(),
                        stops: Vec::new(),
                        dirty: false,
                        published: None,
                    },
                );
                if shown {
                    self.start(&id, said);
                } else {
                    self.paused(&id);
                }
            }
            Ask::Show(id, shown) => {
                let Some(widget) = self.widgets.get_mut(&id) else {
                    return;
                };
                if std::mem::replace(&mut widget.shown, shown) == shown {
                    return;
                }
                if shown {
                    self.start(&id, said);
                } else {
                    // The lines stay as they are until it is shown again.
                    widget.run = 0;
                    widget.stops.clear();
                    self.paused(&id);
                }
            }
            Ask::Remove(id) => {
                self.widgets.remove(&id);
                lock(&self.states).remove(&id);
                self.bus
                    .publish(vec![(key(&id), Value::Unavailable("".into()))]);
            }
        }
    }

    /// Says that nothing of `id` is read now.
    fn paused(&self, id: &str) {
        if let Some(widget) = self.widgets.get(id) {
            let states = widget
                .config
                .sources
                .iter()
                .map(|(_, allowed)| match allowed {
                    true => State::Paused,
                    false => State::NeedsApproval,
                });
            lock(&self.states).insert(id.to_owned(), states.collect());
            (self.changed)();
        }
    }

    /// Reads every source of `id` afresh.
    fn start(&mut self, id: &str, said: &Sender<Heard>) {
        let Some(widget) = self.widgets.get_mut(id) else {
            return;
        };
        self.runs += 1;
        widget.run = self.runs;
        widget.stops.clear();
        let config = &widget.config;
        let sources: Vec<Source> = config.sources.iter().map(|(s, _)| s.clone()).collect();
        widget.timeline = Some(Timeline::new(
            &sources,
            config.filters.clone(),
            config.highlights.clone(),
            View {
                lines: config.lines,
            },
        ));
        widget.readers = sources
            .iter()
            .map(|s| LineReader::new(Format::new(&s.format).unwrap_or(Format::Auto)))
            .collect();
        widget.dirty = true;
        let mut states = Vec::new();
        for (n, (source, allowed)) in config.sources.iter().enumerate() {
            if !allowed {
                states.push(State::NeedsApproval);
                continue;
            }
            let out = Out {
                run: widget.run,
                source: n,
                said: said.clone(),
            };
            // Never its path, its host or its command (§7).
            tracing::info!(
                target: "provider",
                "{id} follows a {} source named \"{}\"",
                source.kind.name(),
                source.label
            );
            match follow(&source.kind, config.lines, out, &self.log) {
                Ok(stop) => {
                    widget.stops.push(stop);
                    states.push(State::Starting);
                }
                Err(e) => states.push(State::Problem(e.to_string())),
            }
        }
        lock(&self.states).insert(id.to_owned(), states);
        (self.changed)();
    }

    fn hear(&mut self, heard: Heard) {
        let Some((id, widget)) = self
            .widgets
            .iter_mut()
            .find(|(_, w)| w.run == heard.run && heard.run != 0)
        else {
            return;
        };
        let Some(timeline) = &mut widget.timeline else {
            return;
        };
        let at = heard.source;
        let shown = match heard.said {
            Said::Raw(raw) => widget.readers[at]
                .read(&raw, now_ms(), system::utc_offset_minutes())
                .is_some_and(|line| timeline.push(at, line)),
            Said::Whole(line) => timeline.push(at, line),
            Said::State(state) => {
                let mut states = lock(&self.states);
                let Some(slot) = states.get_mut(id).and_then(|s| s.get_mut(at)) else {
                    return;
                };
                if *slot == state {
                    return;
                }
                *slot = state.clone();
                drop(states);
                (self.changed)();
                let State::Problem(why) = state else {
                    return;
                };
                let label = widget.config.sources[at].0.label.as_str();
                tracing::warn!(target: "provider", "{id}: the source \"{label}\" has a problem");
                timeline.push(
                    at,
                    Line {
                        ms: now_ms(),
                        level: Some(Level::Warn),
                        source: String::new(),
                        text: why,
                    },
                )
            }
        };
        widget.dirty |= shown;
    }

    /// Publishes what is due.
    fn publish(&mut self) {
        let now = Instant::now();
        let mut batch = Vec::new();
        for (id, widget) in &mut self.widgets {
            if !widget.dirty || widget.published.is_some_and(|at| now < at + PUBLISH_EVERY) {
                continue;
            }
            let Some(timeline) = &widget.timeline else {
                continue;
            };
            widget.dirty = false;
            widget.published = Some(now);
            let table = timeline.table(system::utc_offset_minutes());
            batch.push((key(id), Value::Table(Arc::new(table))));
        }
        if !batch.is_empty() {
            self.bus.publish(batch);
        }
    }
}

/// Where a source's thread says what it has.
#[derive(Clone)]
struct Out {
    run: u64,
    source: usize,
    said: Sender<Heard>,
}

impl Out {
    /// Waits while the feed is behind; false once it is gone.
    fn say(&self, said: Said) -> bool {
        self.said
            .send(Heard {
                run: self.run,
                source: self.source,
                said,
            })
            .is_ok()
    }
}

/// Ends a source's thread when dropped.
struct Stop {
    /// Dropped with this: the thread's wait ends.
    _wake: Sender<()>,
    event_log: Option<Stopper>,
    child: Option<Arc<Mutex<Running>>>,
}

impl Drop for Stop {
    fn drop(&mut self) {
        if let Some(stopper) = &self.event_log {
            stopper.stop();
        }
        if let Some(child) = &self.child {
            let mut child = lock(child);
            child.stopped = true;
            if let Some(program) = child.program.take() {
                program.end();
            }
        }
    }
}

/// A program a source runs now, if it does.
#[derive(Default)]
struct Running {
    program: Option<process::Piped>,
    stopped: bool,
}

/// Starts the thread that follows `kind`, from its last `lines` lines.
fn follow(kind: &Kind, lines: usize, out: Out, log: &zenith_log::LogHandle) -> io::Result<Stop> {
    let (wake, woken) = bounded::<()>(0);
    let mut stop = Stop {
        _wake: wake,
        event_log: None,
        child: None,
    };
    let thread = std::thread::Builder::new().name(format!("log-{}", kind.name()));
    match kind.clone() {
        Kind::Zenith { category } => {
            let heard = log.listen();
            thread.spawn(move || follow_zenith(category.as_deref(), &heard, &woken, &out))?;
        }
        Kind::EventLog { channel } => {
            let stopper = Stopper::new()?;
            stop.event_log = Some(stopper.clone());
            thread.spawn(move || follow_event_log(&channel, lines, &stopper, &out))?;
        }
        Kind::File { path } => {
            thread.spawn(move || follow_file(PathBuf::from(path), None, &woken, &out))?;
        }
        Kind::Folder { path, pattern } => {
            thread.spawn(move || follow_file(PathBuf::from(path), Some(&pattern), &woken, &out))?;
        }
        kind @ (Kind::Wsl { .. } | Kind::Ssh { .. } | Kind::Command { .. }) => {
            let running = Arc::<Mutex<Running>>::default();
            stop.child = Some(Arc::clone(&running));
            thread.spawn(move || follow_program(&kind, lines, &running, &woken, &out))?;
        }
    }
    Ok(stop)
}

/// Zenith's own lines, as the log thread is given them.
fn follow_zenith(
    category: Option<&str>,
    heard: &std::sync::mpsc::Receiver<(zenith_log::Category, String)>,
    woken: &Receiver<()>,
    out: &Out,
) {
    out.say(Said::State(State::Following));
    loop {
        match heard.recv_timeout(Duration::from_secs(1)) {
            Ok((from, line)) => {
                let wanted = match category {
                    Some(name) => from.name() == name,
                    // One line a frame would keep the widget drawing itself.
                    None => from != zenith_log::Category::Animation,
                };
                if !wanted {
                    continue;
                }
                let Some(line) = zenith_log::parse_line(&line) else {
                    continue;
                };
                // A warning goes to its own log and to the error log.
                if category.is_none() && line.category != from.name() {
                    continue;
                }
                let text = format!("{} {} {}", line.stamp, line.level, line.text);
                if !out.say(Said::Raw(text)) {
                    return;
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                if ended(woken, Duration::ZERO) {
                    return;
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// Waits `time`, or less if the source is stopped; says whether it is.
fn ended(woken: &Receiver<()>, time: Duration) -> bool {
    !matches!(woken.recv_timeout(time), Err(RecvTimeoutError::Timeout))
}

fn follow_event_log(channel: &str, lines: usize, stop: &Stopper, out: &Out) {
    out.say(Said::State(State::Following));
    let done = eventlog::follow(channel, lines, stop, &mut |event| {
        let level = match event.level {
            1 => Level::Fatal,
            2 => Level::Error,
            3 => Level::Warn,
            5 => Level::Debug,
            _ => Level::Info,
        };
        let message = if event.message.is_empty() {
            "(its message is not on this PC)"
        } else {
            &event.message
        };
        out.say(Said::Whole(Line {
            ms: event.ms,
            level: Some(level),
            source: format!("[{}] {}", event.id, event.provider),
            text: message.to_owned(),
        }))
    });
    if let Err(why) = done {
        out.say(Said::State(State::Problem(why)));
    }
}

/// The file at `path`, or the newest one in it that matches `pattern`.
fn follow_file(path: PathBuf, pattern: Option<&str>, woken: &Receiver<()>, out: &Out) {
    let find = |path: &Path| match pattern {
        None => Ok(Some(path.to_owned())),
        Some(pattern) => newest(path, pattern),
    };
    let mut tail: Option<Tail> = None;
    let mut first = true;
    for check in 0_u32.. {
        if tail.is_none() || (pattern.is_some() && check.is_multiple_of(FOLDER_CHECKS)) {
            match find(&path) {
                Ok(Some(found)) if tail.as_ref().is_none_or(|t| t.path() != found) => {
                    // What the old one still had is read before it goes.
                    if let Some(Ok(lines)) = tail.as_mut().map(Tail::read)
                        && !lines.into_iter().all(|line| out.say(Said::Raw(line)))
                    {
                        return;
                    }
                    tail = Some(if first {
                        Tail::new(found)
                    } else {
                        Tail::from_start(found)
                    });
                    first = false;
                }
                Ok(Some(_)) => {}
                Ok(None) => {
                    let why = "no file in the folder matches yet";
                    out.say(Said::State(State::Problem(why.into())));
                }
                Err(e) => {
                    out.say(Said::State(State::Problem(file_problem(&e))));
                }
            }
        }
        if let Some(tail) = tail.as_mut().filter(|t| t.changed()) {
            match tail.read() {
                Ok(lines) => {
                    out.say(Said::State(State::Following));
                    if !lines.into_iter().all(|line| out.say(Said::Raw(line))) {
                        return;
                    }
                }
                Err(e) => {
                    out.say(Said::State(State::Problem(file_problem(&e))));
                }
            }
        }
        if ended(woken, FILE_CHECK) {
            return;
        }
    }
}

fn file_problem(e: &io::Error) -> String {
    match e.kind() {
        io::ErrorKind::NotFound => "the file is not there; waiting for it".into(),
        io::ErrorKind::PermissionDenied => "Windows doesn't allow it to be read".into(),
        _ => format!("it can't be read: {e}"),
    }
}

/// The newest file directly in `folder` whose name matches `pattern`.
fn newest(folder: &Path, pattern: &str) -> io::Result<Option<PathBuf>> {
    let pattern = pattern.to_lowercase();
    let mut best: Option<(SystemTime, PathBuf)> = None;
    for entry in std::fs::read_dir(folder)?.filter_map(Result::ok) {
        let name = entry.file_name().to_string_lossy().to_lowercase();
        if !matches(&pattern, &name) {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        let Ok(at) = meta.modified() else { continue };
        if meta.is_file() && best.as_ref().is_none_or(|(newest, _)| at > *newest) {
            best = Some((at, entry.path()));
        }
    }
    Ok(best.map(|(_, path)| path))
}

/// `*` for any text and `?` for one character, as in Explorer.
fn matches(pattern: &str, name: &str) -> bool {
    let (p, n): (Vec<char>, Vec<char>) = (pattern.chars().collect(), name.chars().collect());
    let (mut i, mut j) = (0, 0);
    // Where the last `*` was, and how much of the name it has taken.
    let mut star: Option<(usize, usize)> = None;
    while j < n.len() {
        if p.get(i) == Some(&'*') {
            star = Some((i, j));
            i += 1;
        } else if p.get(i).is_some_and(|c| *c == '?' || *c == n[j]) {
            i += 1;
            j += 1;
        } else if let Some((at, taken)) = star {
            star = Some((at, taken + 1));
            i = at + 1;
            j = taken + 1;
        } else {
            return false;
        }
    }
    p[i..].iter().all(|c| *c == '*')
}

/// Runs the program that prints `kind`'s lines, again and again.
fn follow_program(
    kind: &Kind,
    lines: usize,
    running: &Mutex<Running>,
    woken: &Receiver<()>,
    out: &Out,
) {
    let mut failed = 0;
    let mut had_lines = false;
    loop {
        let began = Instant::now();
        // Started again, `tail` would give the same last lines again.
        let first_lines = if had_lines { 0 } else { lines };
        let why = match run_once(kind, first_lines, running, out, &mut had_lines) {
            Ok(Some(why)) => why,
            Ok(None) => return,
            Err(e) => format!("it can't be started: {e}"),
        };
        if began.elapsed() >= RAN_WELL {
            failed = 0;
        }
        let wait = AGAIN[failed.min(AGAIN.len() - 1)];
        failed += 1;
        let why = format!("{why}; trying again in {} s", wait.as_secs());
        if !out.say(Said::State(State::Problem(why))) || ended(woken, wait) {
            return;
        }
    }
}

/// Runs it to its end: why it ended, or `None` when it was stopped.
fn run_once(
    kind: &Kind,
    lines: usize,
    running: &Mutex<Running>,
    out: &Out,
    had_lines: &mut bool,
) -> io::Result<Option<String>> {
    let Some(program) = kind.program(lines) else {
        return Ok(None);
    };
    // Windows' own, never a program of that name found elsewhere.
    let missing = |what: &str| io::Error::new(io::ErrorKind::NotFound, what.to_owned());
    let exe = match kind {
        Kind::Wsl { .. } => {
            process::system_program("wsl.exe").ok_or_else(|| missing("WSL is not installed"))?
        }
        Kind::Ssh { .. } => process::system_program(r"OpenSSH\ssh.exe")
            .ok_or_else(|| missing("Windows' OpenSSH Client is not installed"))?,
        _ => PathBuf::from(&program.exe),
    };
    let (stdout, stderr) = {
        let mut slot = lock(running);
        if slot.stopped {
            return Ok(None);
        }
        // `WSL_UTF8`: its own messages are UTF-16 otherwise.
        let (piped, stdout, stderr) =
            process::spawn_piped(&exe, &program.args, &[("WSL_UTF8", "1")])?;
        slot.program = Some(piped);
        (stdout, stderr)
    };
    out.say(Said::State(State::Following));
    let errors = out.clone();
    let errors = std::thread::Builder::new()
        .name("log-errors".into())
        .spawn(move || {
            let mut last = None;
            each_line(stderr, |line| {
                last = Some(line.clone());
                errors.say(Said::Raw(line))
            });
            last
        })?;
    each_line(stdout, |line| {
        *had_lines = true;
        out.say(Said::Raw(line))
    });
    let last_error = errors.join().ok().flatten();
    let mut slot = lock(running);
    let Some(mut program) = slot.program.take() else {
        return Ok(None);
    };
    drop(slot);
    // Its output is closed; what is left of it goes too.
    program.end();
    let code = program.wait();
    Ok(Some(match last_error {
        Some(line) if line.contains("Host key verification failed") => {
            "the host is not known yet: connect to it once with ssh in a terminal".into()
        }
        Some(line) if line.contains("Permission denied") => {
            "the host refused the sign-in: it needs an SSH key that asks for no password".into()
        }
        _ => format!("the program ended with code {}", code.unwrap_or(-1)),
    }))
}

/// The distributions WSL has, the default one first.
pub fn distros() -> Result<Vec<String>, String> {
    let exe = process::system_program("wsl.exe").ok_or("WSL is not installed")?;
    let args = ["--list".to_owned(), "--quiet".to_owned()];
    let (mut wsl, out, errors) = process::spawn_piped(&exe, &args, &[("WSL_UTF8", "1")])
        .map_err(|e| format!("WSL can't be started: {e}"))?;
    drop(errors);
    let mut names = Vec::new();
    each_line(out, |line| {
        names.push(line);
        true
    });
    match wsl.wait() {
        Some(0) => Ok(names),
        // How it answers when nothing is installed.
        _ => Ok(Vec::new()),
    }
}

/// Gives `each` every line `from` has until it ends or `each` says false.
/// One too long comes in pieces.
fn each_line(from: impl Read, mut each: impl FnMut(String) -> bool) {
    let mut from = BufReader::new(from);
    let mut line = Vec::new();
    loop {
        line.clear();
        match from.by_ref().take(LONGEST).read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) => {
                let text = String::from_utf8_lossy(&line).trim_end().to_owned();
                if !text.is_empty() && !each(text) {
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(pairs: &[(&str, &str)]) -> Setting {
        Setting::Table(
            pairs
                .iter()
                .map(|(k, v)| ((*k).to_owned(), Setting::Text((*v).to_owned())))
                .collect(),
        )
    }

    fn config(sources: Vec<Setting>, approved: bool) -> Config {
        let settings = Settings::from([("sources".to_owned(), Setting::List(sources))]);
        Config::read(&settings, &|_| approved)
    }

    fn feeds(name: &str) -> (Feeds, Arc<Bus>, PathBuf) {
        let dir = std::env::temp_dir().join(format!("zenith-feed-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("made");
        let bus = Arc::new(Bus::new(Box::new(|| true)));
        let (_layer, log) = zenith_log::build(
            &dir.join("logs"),
            zenith_log::LogConfig::default(),
            Arc::new(|| 0),
        )
        .expect("a log");
        let feeds = Feeds::start(Arc::clone(&bus), log, Box::new(|| {})).expect("started");
        (feeds, bus, dir)
    }

    /// The texts shown, once `done` is happy with them or 10 s went by.
    fn texts(bus: &Bus, done: impl Fn(&[String]) -> bool) -> Vec<String> {
        let began = Instant::now();
        loop {
            let mut texts = Vec::new();
            if let Some(Value::Table(table)) = bus.get("log.a") {
                let at = table.column("text").expect("a text column");
                texts = table
                    .rows
                    .iter()
                    .map(|row| match &row[at] {
                        Value::Text(text) => text.to_string(),
                        _ => String::new(),
                    })
                    .collect();
            }
            if done(&texts) || began.elapsed() > Duration::from_secs(10) {
                return texts;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn files_and_a_program_make_one_timeline() {
        let (feeds, bus, dir) = feeds("merge");
        let file = dir.join("a.log");
        std::fs::write(&file, "2026-01-01T00:00:02Z second\n").expect("written");
        let path = file.to_string_lossy().into_owned();
        feeds.set(
            "a",
            config(
                vec![
                    table(&[("kind", "file"), ("path", &path)]),
                    table(&[
                        ("kind", "command"),
                        ("command", "cmd /c echo 2026-01-01T00:00:01Z first"),
                    ]),
                ],
                true,
            ),
            true,
        );
        let seen = texts(&bus, |t| t.len() >= 2);
        assert_eq!(seen[..2], ["first", "second"]);
        // The program ended, which is said; the file goes on.
        std::fs::write(
            &file,
            "2026-01-01T00:00:02Z second\n2026-01-01T00:00:03Z third\n",
        )
        .expect("written");
        assert!(texts(&bus, |t| t.iter().any(|t| t == "third")).contains(&"third".to_owned()));
        assert!(matches!(&feeds.states("a")[1], State::Problem(why) if why.contains("code 0")));
        drop(feeds);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_source_nobody_approved_is_never_opened() {
        let (feeds, bus, dir) = feeds("approve");
        let made = dir.join("made.txt");
        let command = format!("cmd /c echo x > \"{}\"", made.display());
        feeds.set(
            "a",
            config(
                vec![table(&[("kind", "command"), ("command", &command)])],
                false,
            ),
            true,
        );
        let _ = texts(&bus, |_| bus.get("log.a").is_some());
        assert_eq!(feeds.states("a"), [State::NeedsApproval]);
        std::thread::sleep(Duration::from_millis(500));
        assert!(!made.exists());
        drop(feeds);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_burst_is_published_at_most_ten_times_a_second() {
        let (feeds, bus, dir) = feeds("burst");
        let widget = zenith_core::bus::WidgetId(1);
        bus.subscribe(widget, key("a"), 0.0);
        let _ = bus.take_dirty();
        feeds.set(
            "a",
            config(
                vec![table(&[
                    ("kind", "command"),
                    ("command", "cmd /c for /L %i in (1,1,3000) do @echo %i"),
                ])],
                true,
            ),
            true,
        );
        let (began, mut redraws, mut last) = (Instant::now(), 0_u32, false);
        while !last && began.elapsed() < Duration::from_secs(20) {
            redraws += bus.take_dirty().len() as u32;
            last = texts(&bus, |_| true).iter().any(|t| t == "3000");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(last, "the last line never came");
        let most = began.elapsed().as_millis() as u32 / 100 + 2;
        assert!(redraws <= most, "{redraws} redraws, at most {most}");
        drop(feeds);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hidden_it_stops_and_shown_it_reads_the_last_lines_again() {
        let (feeds, bus, dir) = feeds("hide");
        let file = dir.join("a.log");
        std::fs::write(&file, "one\n").expect("written");
        let path = file.to_string_lossy().into_owned();
        feeds.set(
            "a",
            config(vec![table(&[("kind", "file"), ("path", &path)])], true),
            true,
        );
        assert_eq!(texts(&bus, |t| t == ["one"]), ["one"]);
        feeds.show("a", false);
        std::thread::sleep(Duration::from_millis(100));
        std::fs::write(&file, "one\ntwo\n").expect("written");
        std::thread::sleep(FILE_CHECK * 2);
        assert_eq!(texts(&bus, |_| true), ["one"]);
        feeds.show("a", true);
        assert_eq!(texts(&bus, |t| t.len() == 2), ["one", "two"]);
        drop(feeds);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_a_source_marked_in_the_dialog_is_approved() {
        let mut marked = Settings::from([
            ("kind".to_owned(), Setting::Text("file".into())),
            ("path".to_owned(), Setting::Text(r"D:\a.log".into())),
            ("approve".to_owned(), Setting::Bool(true)),
        ]);
        let waiting = table(&[("kind", "command"), ("command", "calc")]);
        let lists = |sources: Vec<Setting>| {
            Settings::from([
                ("sources".to_owned(), Setting::List(sources)),
                ("lines".to_owned(), Setting::Integer(1)),
            ])
        };
        let (kept, approved) =
            chosen(lists(vec![Setting::Table(marked.clone()), waiting.clone()])).expect("right");
        assert_eq!(approved, [r"file:D:\a.log"]);
        marked.remove("approve");
        assert_eq!(
            kept,
            Settings::from([(
                "sources".to_owned(),
                Setting::List(vec![Setting::Table(marked), waiting])
            )])
        );
        // One that is wrong is refused whole.
        let wrong = Setting::Table(Settings::from([
            ("kind".to_owned(), Setting::Text("ssh".into())),
            (
                "host".to_owned(),
                Setting::Text("-oProxyCommand=calc".into()),
            ),
            ("path".to_owned(), Setting::Text("/a".into())),
            ("approve".to_owned(), Setting::Bool(true)),
        ]));
        assert!(chosen(lists(vec![wrong])).is_err());
        // Each source is told with its own state, the unreadable one too.
        let shown = Settings::from([(
            "sources".to_owned(),
            Setting::List(vec![
                table(&[("kind", "ftp")]),
                table(&[("kind", "zenith")]),
            ]),
        )]);
        // What the lists hold never reaches a log.
        assert_eq!(format!("{:?}", LogLists(kept)), "LogLists(..)");
        let info = told("a", &shown, vec![State::Paused]);
        assert!(matches!(info.states[0], SourceState::Problem(_)));
        assert_eq!(info.states[1], SourceState::Paused);
    }

    #[test]
    fn a_pattern_picks_files_as_explorer_does() {
        for (pattern, name, is) in [
            ("*.log", "a.log", true),
            ("*.log", "a.log.1", false),
            ("web-??.*", "web-01.txt", true),
            ("*a*b", "xaxxb", true),
            ("*a*b", "xaxxbc", false),
            ("*", "", true),
            ("a", "", false),
        ] {
            assert_eq!(matches(pattern, name), is, "{pattern} {name}");
        }
    }

    #[test]
    fn what_can_not_be_read_is_said_and_the_rest_is_followed() {
        let config = config(
            vec![table(&[("kind", "ftp")]), table(&[("kind", "zenith")])],
            false,
        );
        assert_eq!(config.sources.len(), 1);
        assert!(config.problems[0].starts_with("source 1: "));
        // None at all is Zenith's own log, and needs no approval.
        let none = Config::read(&Settings::new(), &|_| false);
        assert!(none.sources[0].1);
    }
}
