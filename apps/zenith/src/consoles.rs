//! What Console Runners play (docs/specs/console-runner.md): one thread for
//! all of them reads a collection, makes a round of it and sleeps until the
//! next one is asked for. The UI thread never opens a file, and nothing in
//! a collection is ever run.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use crossbeam_channel::{Receiver, Sender, unbounded};
use zenith_core::bus::Bus;
use zenith_core::ipc::{ConsoleInfo, Kinds, RunnerInfo};
use zenith_core::value::{Key, Table, Value};
use zenith_core::widget::{Setting, Settings};
use zenith_platform_win::widget;
use zenith_providers::runner::{
    BUILT_IN, Collection, MAX_FILE, Mistake, Now, Row, RowKind, Shade, read, round, shuffle, table,
};
use zenith_render::Definition;
use zenith_skin::pack::{CONSOLE_LIST, CONSOLE_OFF, USER_CONSOLE, is_console};

/// Where the user's collections are, in the data folder; the setting that
/// says which one a widget plays.
pub use zenith_skin::pack::{CONSOLE_SETTING as COLLECTION, CONSOLES as FOLDER};

/// What the key of a widget's round starts with: `terminal.lines` in a
/// definition, which is its instance's own.
pub const PREFIX: &str = "terminal.";
/// The most collections of the user's that are listed.
const MAX_LISTED: usize = 100;

/// The place of Next Command in a widget's menu, behind the four it shares
/// with a Code Scroller.
pub const NEXT: usize = 4;

/// The key a widget's round is under.
pub fn key(instance: &str) -> Key {
    Key::from(format!("{PREFIX}{instance}"))
}

/// Whether `definition` plays a collection.
pub fn plays(definition: &Definition) -> bool {
    let mut sources = definition.sources.iter();
    sources.any(|s| s.kind == zenith_skin::TERMINAL_SOURCE)
}

/// Whether `id` can be what a widget plays: a built-in collection, or the
/// name of a file directly in `consoles/`.
pub fn is_id(id: &str) -> bool {
    match id.strip_prefix(USER_CONSOLE) {
        Some(file) => is_console(file),
        None => BUILT_IN.iter().any(|(built_in, _)| *built_in == id),
    }
}

/// What a widget's settings say it plays (docs/specs/console-runner.md §8).
#[derive(Clone, Default)]
struct Plays {
    /// The one, if it is not a list.
    one: String,
    list: bool,
    from: Kinds,
    random: bool,
    /// The list's order as it was left, and whether each is on. One that it
    /// doesn't name comes after them.
    named: Vec<(String, bool)>,
}

impl Plays {
    fn of(settings: &Settings) -> Self {
        let text = |key: &str| match settings.get(key) {
            Some(Setting::Text(text)) => Some(text.as_str()),
            _ => None,
        };
        let named = match settings.get(CONSOLE_LIST) {
            Some(Setting::List(list)) => list.as_slice(),
            _ => &[],
        };
        let named = named.iter().filter_map(|one| match one {
            Setting::Text(id) => Some(match id.strip_prefix(CONSOLE_OFF) {
                Some(id) => (id.to_owned(), false),
                None => (id.clone(), true),
            }),
            _ => None,
        });
        Self {
            one: text(COLLECTION).unwrap_or(BUILT_IN[0].0).to_owned(),
            list: text("plays") == Some("list"),
            from: text("from").and_then(Kinds::parse).unwrap_or_default(),
            random: settings.get("random") == Some(&Setting::Bool(true)),
            named: named.collect(),
        }
    }

    /// All of `list` in this order, by their numbers, and whether each is on.
    fn order(&self, list: &[ConsoleInfo]) -> Vec<(usize, bool)> {
        let mut order: Vec<(usize, bool)> = Vec::with_capacity(list.len());
        for (id, on) in &self.named {
            let at = list.iter().position(|c| c.id == *id);
            if let Some(at) = at.filter(|at| !order.iter().any(|(n, _)| n == at)) {
                order.push((at, *on));
            }
        }
        for at in 0..list.len() {
            if !order.iter().any(|(n, _)| *n == at) {
                order.push((at, true));
            }
        }
        order
    }

    /// Those of `list` its list plays, in its order.
    fn of_list<'a>(&self, list: &'a [ConsoleInfo]) -> Vec<&'a ConsoleInfo> {
        let order = self.order(list).into_iter();
        order
            .filter(|(_, on)| *on)
            .map(|(at, _)| &list[at])
            .filter(|c| self.from.has(c.id.starts_with(USER_CONSOLE)))
            .collect()
    }
}

/// What of `lists`, which the settings window sent, a widget can have.
pub fn chosen(mut lists: Settings) -> Settings {
    lists.retain(|key, value| match (key.as_str(), value) {
        ("plays", Setting::Text(plays)) => matches!(plays.as_str(), "one" | "list"),
        ("from", Setting::Text(from)) => Kinds::parse(from).is_some(),
        ("random", Setting::Bool(_)) => true,
        (CONSOLE_LIST, Setting::List(list)) => {
            list.retain(|one| {
                matches!(one, Setting::Text(id) if is_id(id.strip_prefix(CONSOLE_OFF).unwrap_or(id)))
            });
            list.truncate(BUILT_IN.len() + MAX_LISTED);
            true
        }
        _ => false,
    });
    lists
}

/// Where a widget is in its round. Only the thread changes it.
#[derive(Default)]
struct At {
    /// The collection it plays now.
    now: String,
    /// Those that follow in this round.
    left: VecDeque<String>,
}

/// A new round.
struct Begin {
    plays: Plays,
    /// The one of the list it goes to.
    to: Option<String>,
}

struct Ask {
    key: Key,
    at: Arc<Mutex<At>>,
    /// Whether it could not be played.
    failed: Arc<AtomicBool>,
    /// Without it, the next in the round.
    begin: Option<Begin>,
    /// The commands in each.
    shuffled: bool,
}

enum Job {
    Round(Ask),
    /// Look at the folder again.
    List,
    /// The widget with this key is gone.
    Gone(Key),
}

/// The feed of all of them. The thread starts with the first round asked
/// for and ends with this.
pub struct Consoles {
    folder: PathBuf,
    bus: Arc<Bus>,
    jobs: RefCell<Option<Sender<Job>>>,
    list: Arc<Mutex<Vec<ConsoleInfo>>>,
    changed: Arc<AtomicBool>,
}

impl Consoles {
    pub fn new(data: &Path, bus: &Arc<Bus>) -> Self {
        Self {
            folder: data.join(FOLDER),
            bus: Arc::clone(bus),
            jobs: RefCell::default(),
            list: Arc::new(Mutex::new(built_in())),
            changed: Arc::default(),
        }
    }

    /// The feed of the widget `instance`.
    pub fn feed(&self, instance: &str) -> Feed {
        let mut jobs = self.jobs.borrow_mut();
        if jobs.is_none() {
            let (send, asked) = unbounded();
            let maker = Maker {
                folder: self.folder.clone(),
                bus: Arc::clone(&self.bus),
                list: Arc::clone(&self.list),
                changed: Arc::clone(&self.changed),
                seed: SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(1, |d| d.as_nanos() as u64),
            };
            let started = std::thread::Builder::new()
                .name("consoles".into())
                .spawn(move || maker.run(&asked));
            match started {
                Ok(_) => *jobs = Some(send),
                Err(e) => {
                    tracing::error!(target: "error", "{instance}: nothing to play, no thread could start: {e}");
                }
            }
        }
        Feed::new(instance, jobs.clone(), &self.list)
    }

    /// A file in the folder changed.
    pub fn look_again(&self) {
        if let Some(jobs) = &*self.jobs.borrow() {
            // Fails only once the thread is gone, with nothing left to tell.
            let _ = jobs.send(Job::List);
        }
    }

    /// Whether the list became another since the last call.
    pub fn take_changed(&self) -> bool {
        self.changed.swap(false, Ordering::AcqRel)
    }
}

/// One widget's part of it, shared by the widget and the host. One of
/// another type has the default, which does nothing.
#[derive(Default)]
pub struct Feed {
    key: Option<Key>,
    jobs: Option<Sender<Job>>,
    list: Arc<Mutex<Vec<ConsoleInfo>>>,
    plays: RefCell<Plays>,
    at: Arc<Mutex<At>>,
    failed: Arc<AtomicBool>,
    /// A collection is on its way.
    asked: Cell<bool>,
    /// How many rounds were begun.
    rounds: Cell<i64>,
}

impl Drop for Feed {
    fn drop(&mut self) {
        if let (Some(jobs), Some(key)) = (&self.jobs, self.key.take()) {
            let _ = jobs.send(Job::Gone(key));
        }
    }
}

impl Feed {
    fn new(instance: &str, jobs: Option<Sender<Job>>, list: &Arc<Mutex<Vec<ConsoleInfo>>>) -> Self {
        let mut feed = Self::default();
        feed.key = Some(key(instance));
        feed.jobs = jobs;
        feed.list = Arc::clone(list);
        feed
    }

    pub fn is_on(&self) -> bool {
        self.key.is_some()
    }

    /// From now on it plays what `settings` say, once it is asked to.
    pub fn tell(&self, settings: &Settings) {
        *self.plays.borrow_mut() = Plays::of(settings);
    }

    /// Plays what it was told, from its first round.
    pub fn play(&self, settings: &Settings) {
        self.rounds.set(0);
        self.begin(settings, None);
    }

    /// Plays again what could not be played, now that the files are others.
    pub fn retry(&self, settings: &Settings) {
        if self.failed.load(Ordering::Acquire) {
            self.play(settings);
        }
    }

    /// Begins a round, at `to` if the list is to go there.
    fn begin(&self, settings: &Settings, to: Option<String>) {
        self.rounds.set(self.rounds.get() + 1);
        let plays = self.plays.borrow().clone();
        self.ask(settings, Some(Begin { plays, to }));
    }

    fn ask(&self, settings: &Settings, begin: Option<Begin>) {
        let (Some(key), Some(jobs)) = (&self.key, &self.jobs) else {
            return;
        };
        self.asked.set(true);
        self.failed.store(false, Ordering::Release);
        let _ = jobs.send(Job::Round(Ask {
            key: key.clone(),
            at: Arc::clone(&self.at),
            failed: Arc::clone(&self.failed),
            begin,
            shuffled: is(settings, "order", "shuffled"),
        }));
    }

    /// Whether the collection on the screen has `ended`, as each draw says:
    /// the next one of the round is asked for, or another round if
    /// `settings` want one.
    pub fn at(&self, ended: bool, settings: &Settings) {
        if !ended {
            self.asked.set(false);
            return;
        }
        if self.asked.get() || self.failed.load(Ordering::Acquire) {
            return;
        }
        let at = self.at.lock().unwrap_or_else(PoisonError::into_inner);
        let left = !at.left.is_empty();
        drop(at);
        if left {
            self.ask(settings, None);
            return;
        }
        let more = match settings.get("mode") {
            Some(Setting::Text(mode)) if mode == "once" => false,
            Some(Setting::Text(mode)) if mode == "rounds" => {
                let most = match settings.get("rounds") {
                    Some(Setting::Integer(n)) => *n,
                    _ => ROUNDS,
                };
                self.rounds.get() < most
            }
            _ => true,
        };
        if more {
            self.begin(settings, None);
        }
    }

    /// The one it plays, if it doesn't play a list.
    pub fn one(&self) -> Option<String> {
        let plays = self.plays.borrow();
        (!plays.list).then(|| plays.one.clone())
    }

    /// The one it would play without its list.
    pub fn plays_one(&self) -> String {
        self.plays.borrow().one.clone()
    }

    /// What its menu has: all there is, or what is in its list; and the
    /// number of the one it plays.
    fn offered(&self) -> (Vec<ConsoleInfo>, usize) {
        if !self.plays.borrow().list {
            let info = self.info();
            return (info.collections, usize::from(info.current));
        }
        let list = self.list.lock().unwrap_or_else(PoisonError::into_inner);
        let offered = self.plays.borrow().of_list(&list);
        let offered: Vec<ConsoleInfo> = offered.into_iter().cloned().collect();
        drop(list);
        let at = self.at.lock().unwrap_or_else(PoisonError::into_inner);
        let current = offered.iter().position(|c| c.id == at.now);
        (offered, current.unwrap_or(0))
    }

    /// The names of what its menu has, and which of them it plays.
    pub fn names(&self) -> (Vec<String>, usize) {
        let (offered, current) = self.offered();
        (offered.into_iter().map(|c| c.name).collect(), current)
    }

    /// Plays the one numbered `n` in its menu from now on, or goes to it in
    /// its list, which goes on from there.
    pub fn choose(&self, n: usize, settings: &Settings) {
        let (mut offered, _) = self.offered();
        if n >= offered.len() {
            return;
        }
        let id = offered.swap_remove(n).id;
        if self.plays.borrow().list {
            // The same round, not one more.
            self.rounds.set((self.rounds.get() - 1).max(0));
            self.begin(settings, Some(id));
        } else {
            self.plays.borrow_mut().one = id;
            self.play(settings);
        }
    }

    /// What it plays and could, with what is wrong with each, for the
    /// settings window.
    pub fn info(&self) -> RunnerInfo {
        let plays = self.plays.borrow();
        let list = self.list.lock().unwrap_or_else(PoisonError::into_inner);
        let mut collections = list.clone();
        drop(list);
        let order = plays.order(&collections);
        let at = collections.iter().position(|c| c.id == plays.one);
        // One that is not there, or not any more, is still what it has.
        let current = at.unwrap_or_else(|| {
            let file = plays.one.strip_prefix(USER_CONSOLE).unwrap_or(&plays.one);
            collections.push(ConsoleInfo {
                id: plays.one.clone(),
                name: file.to_owned(),
                description: String::new(),
                wrong: Some(NOT_FOUND.into()),
            });
            collections.len() - 1
        });
        RunnerInfo {
            current: current as u8,
            collections,
            list: plays.list,
            from: plays.from,
            random: plays.random,
            order: order.into_iter().map(|(n, on)| (n as u8, on)).collect(),
        }
    }
}

const NOT_FOUND: &str = "Collection not found";
const NOTHING: &str = "Nothing in the list can be played: look in Settings, Desktop";
/// How many rounds Number of Rounds is without a setting of its own: the
/// default in the widget's file.
const ROUNDS: i64 = 3;

fn is(settings: &Settings, key: &str, value: &str) -> bool {
    matches!(settings.get(key), Some(Setting::Text(now)) if now == value)
}

fn built_in() -> Vec<ConsoleInfo> {
    BUILT_IN
        .iter()
        .filter_map(|(id, text)| {
            let (made, _) = read(text).ok()?;
            Some(ConsoleInfo {
                id: (*id).to_owned(),
                name: made.name,
                description: made.description,
                wrong: None,
            })
        })
        .collect()
}

/// Why a collection can't be played.
enum Wrong {
    Unreadable,
    Mistake(Mistake),
}

/// Reads the collection `id`, with a warning if there is one.
fn load(folder: &Path, id: &str) -> Result<(Collection, Option<String>), Wrong> {
    let own;
    let text = match id.strip_prefix(USER_CONSOLE) {
        Some(file) => {
            own = open(folder, file).ok_or(Wrong::Unreadable)?;
            own.as_str()
        }
        None => {
            let found = BUILT_IN.iter().find(|(built_in, _)| *built_in == id);
            found.ok_or(Wrong::Unreadable)?.1
        }
    };
    let (made, warnings) = read(text).map_err(Wrong::Mistake)?;
    Ok((made, warnings.into_iter().next()))
}

/// The text of the file `file` in `folder`: only a regular one, no link,
/// and never more of it than a collection may be.
fn open(folder: &Path, file: &str) -> Option<String> {
    if !is_console(file) {
        return None;
    }
    let path = folder.join(file);
    if !std::fs::symlink_metadata(&path).ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    let file = std::fs::File::open(path).ok()?;
    file.take(MAX_FILE as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    // Cut in the middle of a letter it is still too large, which is said.
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// The thread of all of them.
struct Maker {
    folder: PathBuf,
    bus: Arc<Bus>,
    list: Arc<Mutex<Vec<ConsoleInfo>>>,
    changed: Arc<AtomicBool>,
    seed: u64,
}

impl Maker {
    fn run(mut self, jobs: &Receiver<Job>) {
        self.look();
        while let Ok(job) = jobs.recv() {
            match job {
                Job::Round(ask) => self.make(&ask),
                Job::List => self.look(),
                Job::Gone(key) => {
                    let gone = Value::Unavailable("".into());
                    self.bus.publish(vec![(key, gone)]);
                }
            }
        }
    }

    /// Reads every collection in the folder.
    fn look(&self) {
        let mut files: Vec<String> = std::fs::read_dir(&self.folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|file| is_console(file))
            .collect();
        // By the name alone: with its ending, `a-2.toml` is before `a.toml`.
        files.sort_by_cached_key(|file| {
            Path::new(file)
                .with_extension("")
                .to_string_lossy()
                .to_lowercase()
        });
        files.truncate(MAX_LISTED);
        let mut found = built_in();
        found.extend(files.into_iter().map(|file| {
            let id = format!("{USER_CONSOLE}{file}");
            let (name, description, wrong) = match load(&self.folder, &id) {
                Ok((made, warning)) => (made.name, made.description, warning),
                Err(Wrong::Mistake(mistake)) => (file, String::new(), Some(mistake.to_string())),
                Err(Wrong::Unreadable) => (file, String::new(), Some("It can't be read".into())),
            };
            ConsoleInfo {
                id,
                name,
                description,
                wrong,
            }
        }));
        let mut list = self.list.lock().unwrap_or_else(PoisonError::into_inner);
        if *list != found {
            *list = found;
            drop(list);
            self.changed.store(true, Ordering::Release);
            widget::notify_settings();
        }
    }

    /// What a round that begins now plays, one after the other.
    fn round_of(&mut self, key: &Key, begin: &Begin, last: &str) -> VecDeque<String> {
        let Begin { plays, to } = begin;
        if !plays.list {
            return [plays.one.clone()].into();
        }
        let list = self.list.lock().unwrap_or_else(PoisonError::into_inner);
        let offered = plays.of_list(&list);
        let mut ids: Vec<String> = offered.into_iter().map(|c| c.id.clone()).collect();
        drop(list);
        ids.retain(|id| match load(&self.folder, id) {
            Ok(_) => true,
            Err(wrong) => {
                say(key, id, &wrong);
                false
            }
        });
        if plays.random {
            shuffle(&mut ids, &mut self.seed);
            // Not the same twice, one after the other.
            if ids.len() > 1 && ids[0] == last {
                ids.rotate_left(1);
            }
        }
        if let Some(at) = to
            .as_ref()
            .and_then(|to| ids.iter().position(|id| id == to))
        {
            if plays.random {
                ids.swap(0, at);
            } else {
                ids.drain(..at);
            }
        }
        ids.into()
    }

    fn make(&mut self, ask: &Ask) {
        // Another seed for each round (splitmix64).
        self.seed = self.seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mixed = (self.seed ^ (self.seed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        self.seed = mixed ^ (mixed >> 27);
        let at = || ask.at.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(begin) = &ask.begin {
            let last = at().now.clone();
            let round = self.round_of(&ask.key, begin, &last);
            at().left = round;
        }
        // One that broke since the round began is passed over; the only one
        // says what is wrong with it.
        let mut said = NOTHING;
        let made = loop {
            let mut at = at();
            let Some(id) = at.left.pop_front() else {
                ask.failed.store(true, Ordering::Release);
                break message(said);
            };
            at.now.clone_from(&id);
            drop(at);
            match load(&self.folder, &id) {
                Ok((collection, _)) => {
                    break table(&round(&collection, ask.shuffled, &clock(), self.seed));
                }
                Err(wrong) => said = say(&ask.key, &id, &wrong),
            }
        };
        self.bus
            .publish(vec![(ask.key.clone(), Value::Table(Arc::new(made)))]);
    }
}

/// Logs why the widget with this `key` can't play `id`, and gives what the
/// widget says.
fn say(key: &Key, id: &str, wrong: &Wrong) -> &'static str {
    let which = if id.starts_with(USER_CONSOLE) {
        "a collection of the user's"
    } else {
        "a collection"
    };
    match wrong {
        Wrong::Unreadable => {
            tracing::warn!(target: "render", "{key}: {which} is not there or can't be read");
            NOT_FOUND
        }
        Wrong::Mistake(Mistake { line, .. }) => {
            tracing::warn!(target: "render", "{key}: {which} has a mistake in line {line}");
            "This collection has a mistake: look in Settings, Desktop"
        }
    }
}

/// A round that only says `text`.
fn message(text: &str) -> Table {
    table(&[Row {
        kind: RowKind::Line,
        text: text.to_owned(),
        spans: String::new(),
        shade: Shade::Warn,
        seconds: 0.0,
        from: 0.0,
        to: 0.0,
        label: String::new(),
    }])
}

/// The time and the date now, as a console writes them.
fn clock() -> Now {
    let now = zenith_log::LocalTime::new(SystemTime::now(), (crate::startup::offset_source())());
    let now = now.rfc3339();
    Now {
        date: now.chars().take(10).collect(),
        time: now.chars().skip(11).take(8).collect(),
    }
}

/// Writes the commented template under the first free name in `folder`, and
/// says what it is called: for the settings window, not for the host.
pub fn new_from_template(data: &Path) -> std::io::Result<String> {
    let folder = data.join(FOLDER);
    std::fs::create_dir_all(&folder)?;
    let mut last = std::io::Error::from(std::io::ErrorKind::AlreadyExists);
    for n in 1..=MAX_LISTED {
        let (file, name) = match n {
            1 => ("my-collection.toml".to_owned(), "My Collection".to_owned()),
            n => (
                format!("my-collection-{n}.toml"),
                format!("My Collection {n}"),
            ),
        };
        let text = zenith_providers::runner::TEMPLATE.replacen("My Collection", &name, 1);
        let made = std::fs::File::create_new(folder.join(&file))
            .and_then(|mut made| std::io::Write::write_all(&mut made, text.as_bytes()));
        match made {
            Ok(()) => return Ok(file),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => last = e,
            Err(e) => return Err(e),
        }
    }
    Err(last)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let data = std::env::temp_dir().join(format!("zenith-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        std::fs::create_dir_all(data.join(FOLDER)).unwrap();
        data
    }

    fn maker(data: &Path) -> (Maker, Arc<Bus>) {
        let bus = Arc::new(Bus::new(Box::new(|| true)));
        let maker = Maker {
            folder: data.join(FOLDER),
            bus: Arc::clone(&bus),
            list: Arc::new(Mutex::new(built_in())),
            changed: Arc::default(),
            seed: 7,
        };
        (maker, bus)
    }

    fn text(value: &str) -> Setting {
        Setting::Text(value.into())
    }

    /// A feed whose jobs are looked at by the test itself.
    fn feed(list: &Arc<Mutex<Vec<ConsoleInfo>>>) -> (Feed, Receiver<Job>) {
        let (send, jobs) = unbounded();
        (Feed::new("console-runner#1", Some(send), list), jobs)
    }

    fn asked(jobs: &Receiver<Job>) -> Option<Ask> {
        match jobs.try_recv().ok()? {
            Job::Round(ask) => Some(ask),
            _ => None,
        }
    }

    fn first_line(bus: &Bus) -> String {
        let Some(Value::Table(table)) = bus.get("terminal.console-runner#1") else {
            return String::new();
        };
        match &table.rows[0][1] {
            Value::Text(text) => text.to_string(),
            _ => String::new(),
        }
    }

    #[test]
    fn rounds_go_on_as_the_mode_says() {
        let (feed, jobs) = feed(&Arc::default());
        let mut settings = Settings::new();
        feed.play(&settings);
        assert!(asked(&jobs).is_some());
        // Asked for once, however often it is drawn before it is there.
        feed.at(true, &settings);
        assert!(asked(&jobs).is_none());
        feed.at(false, &settings);
        feed.at(true, &settings);
        feed.at(true, &settings);
        assert!(asked(&jobs).is_some_and(|a| a.begin.is_some()));
        assert!(asked(&jobs).is_none());
        // Two were played: with three there is one more.
        settings.insert("mode".into(), text("rounds"));
        feed.at(false, &settings);
        feed.at(true, &settings);
        assert!(asked(&jobs).is_some());
        feed.at(false, &settings);
        feed.at(true, &settings);
        assert!(asked(&jobs).is_none());
        // One Round stops, and another mode goes on from there.
        settings.insert("mode".into(), text("once"));
        feed.play(&settings);
        assert!(asked(&jobs).is_some());
        feed.at(false, &settings);
        feed.at(true, &settings);
        assert!(asked(&jobs).is_none());
        settings.insert("mode".into(), text("continuous"));
        feed.at(true, &settings);
        assert!(asked(&jobs).is_some());
    }

    #[test]
    fn a_collection_of_the_users_is_played_and_a_mistake_is_said_once() {
        let data = scratch("consoles-user");
        let file = new_from_template(&data).unwrap();
        assert_eq!(file, "my-collection.toml");
        assert_eq!(new_from_template(&data).unwrap(), "my-collection-2.toml");
        let path = data.join(FOLDER).join(&file);
        assert!(path.is_file());
        let (mut maker, bus) = maker(&data);
        maker.look();
        let (feed, jobs) = feed(&maker.list);
        let settings = Settings::from([(
            COLLECTION.to_owned(),
            text(&format!("{USER_CONSOLE}{file}")),
        )]);
        feed.tell(&settings);
        feed.play(&settings);
        maker.make(&asked(&jobs).unwrap());
        assert_eq!(first_line(&bus), "whoami");
        let info = feed.info();
        let (all, now) = (&info.collections, usize::from(info.current));
        assert_eq!((all.len(), all[now].name.as_str()), (11, "My Collection"));
        assert_eq!(all[10].name, "My Collection 2");

        std::fs::write(&path, "format = 1\nname = \"a\"\nuser = 4\n").unwrap();
        feed.tell(&settings);
        feed.play(&settings);
        maker.make(&asked(&jobs).unwrap());
        assert!(first_line(&bus).contains("mistake"));
        // It is not asked for again and again.
        feed.at(false, &settings);
        feed.at(true, &settings);
        assert!(asked(&jobs).is_none());
        maker.look();
        let wrong = feed.info().collections[now].wrong.clone();
        assert!(wrong.is_some_and(|why| why.starts_with("Line 3:")));

        std::fs::remove_file(&path).unwrap();
        feed.retry(&settings);
        maker.make(&asked(&jobs).unwrap());
        assert_eq!(first_line(&bus), NOT_FOUND);
        maker.look();
        let info = feed.info();
        let now = &info.collections[usize::from(info.current)];
        assert_eq!(now.wrong.as_deref(), Some(NOT_FOUND));
        std::fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn nothing_outside_its_folder_is_ever_opened() {
        let data = scratch("consoles-out");
        std::fs::write(data.join("out.toml"), "format = 1").unwrap();
        std::fs::create_dir_all(data.join(FOLDER).join("folder.toml")).unwrap();
        let folder = data.join(FOLDER);
        let above = data.join("out.toml").display().to_string();
        for file in [
            "../out.toml",
            "..\\out.toml",
            above.as_str(),
            "folder.toml",
            "nul.toml",
            "a:b.toml",
        ] {
            assert!(open(&folder, file).is_none(), "{file}");
        }
        assert!(!is_id("user:../out.toml") && !is_id("nothing") && is_id("vault"));
        std::fs::remove_dir_all(data).unwrap();
    }

    /// What `feed` plays until it asks for nothing more, at most `most`.
    fn played(
        feed: &Feed,
        jobs: &Receiver<Job>,
        maker: &mut Maker,
        settings: &Settings,
        most: usize,
    ) -> Vec<String> {
        let mut played = Vec::new();
        while played.len() < most
            && let Some(ask) = asked(jobs)
        {
            maker.make(&ask);
            if !ask.failed.load(Ordering::Acquire) {
                played.push(ask.at.lock().unwrap().now.clone());
            }
            feed.at(false, settings);
            feed.at(true, settings);
        }
        played
    }

    fn list_of(from: &str, playlist: &[&str]) -> Settings {
        let playlist = playlist.iter().map(|id| text(id)).collect();
        Settings::from([
            ("plays".to_owned(), text("list")),
            ("from".to_owned(), text(from)),
            ("mode".to_owned(), text("once")),
            (CONSOLE_LIST.to_owned(), Setting::List(playlist)),
        ])
    }

    #[test]
    fn a_round_of_a_list_is_all_of_it_once() {
        let data = scratch("consoles-list");
        for name in ["a", "b", "broken"] {
            let step = "[[step]]\nrun = \"x\"\nanswer = [\"y\"]\n";
            let text = match name {
                "broken" => "format = 1\nname = 4\n".to_owned(),
                _ => format!("format = 1\nname = \"{name}\"\n{step}"),
            };
            std::fs::write(data.join(FOLDER).join(format!("{name}.toml")), text).unwrap();
        }
        let (mut maker, bus) = maker(&data);
        maker.look();
        let (feed, jobs) = feed(&maker.list);
        let mut play = |settings: &Settings, most| {
            feed.tell(settings);
            feed.play(settings);
            played(&feed, &jobs, &mut maker, settings, most)
        };

        // In its order without what is off or broken; what it doesn't name
        // comes after.
        let mine = list_of("mine", &["vault", "user:b.toml"]);
        assert_eq!(play(&mine, 99), ["user:b.toml", "user:a.toml"]);
        let mut both = list_of("both", &["user:b.toml", "vault", "-trace", "-user:a.toml"]);
        let once = play(&both, 99);
        assert_eq!(once[..3], ["user:b.toml", "vault", "network-scan"]);
        assert_eq!(once.len(), BUILT_IN.len());
        let built_in = play(&list_of("built-in", &["user:b.toml"]), 99);
        assert!(built_in.iter().eq(BUILT_IN.iter().map(|(id, _)| id)));

        // Two rounds are the list twice, and for ever goes on.
        both.insert("mode".into(), text("rounds"));
        both.insert("rounds".into(), Setting::Integer(2));
        assert_eq!(play(&both, 99), [once.clone(), once.clone()].concat());
        both.insert("mode".into(), text("continuous"));
        assert_eq!(play(&both, 50).len(), 50);
        while asked(&jobs).is_some() {}

        // At random each is played once a round, in another order, and none
        // twice running.
        both.insert("random".into(), Setting::Bool(true));
        both.insert("mode".into(), text("rounds"));
        both.insert("rounds".into(), Setting::Integer(30));
        let mixed = play(&both, 999);
        assert_eq!(mixed.len(), 30 * once.len());
        assert!(mixed.windows(2).all(|two| two[0] != two[1]));
        let sorted = |round: &[String]| {
            let mut round = round.to_vec();
            round.sort();
            round
        };
        let mut rounds = mixed.chunks(once.len());
        assert!(rounds.all(|round| sorted(round) == sorted(&once)));
        assert_ne!(mixed[..once.len()], mixed[once.len()..2 * once.len()]);

        // With nothing left it says so, once.
        let nothing = list_of("mine", &["-user:a.toml", "-user:b.toml"]);
        assert!(play(&nothing, 99).is_empty());
        assert_eq!(first_line(&bus), NOTHING);
        assert!(asked(&jobs).is_none());
        std::fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn the_menu_goes_to_one_in_the_list() {
        let data = scratch("consoles-menu");
        let (mut maker, _) = maker(&data);
        let (feed, jobs) = feed(&maker.list);
        let mut settings = list_of("built-in", &["vault", "trace", "admin", "-exploit"]);
        feed.tell(&settings);
        assert_eq!(feed.one(), None);
        let (names, _) = feed.names();
        assert_eq!(names.len(), BUILT_IN.len() - 1);
        // The list goes on from there, and the round is the same one.
        feed.play(&settings);
        maker.make(&asked(&jobs).unwrap());
        feed.choose(2, &settings);
        let rest = played(&feed, &jobs, &mut maker, &settings, 99);
        assert_eq!((rest[0].as_str(), rest.len()), ("admin", names.len() - 2));
        settings.insert("random".into(), Setting::Bool(true));
        feed.tell(&settings);
        feed.choose(1, &settings);
        let rest = played(&feed, &jobs, &mut maker, &settings, 99);
        assert_eq!((rest[0].as_str(), rest.len()), ("trace", names.len()));
        // Without a list it is the one from now on.
        feed.tell(&Settings::new());
        feed.choose(3, &Settings::new());
        assert_eq!(feed.one().as_deref(), Some("vault"));
        std::fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn only_a_list_a_widget_can_have_is_taken() {
        let mut sent = list_of(
            "mine",
            &["-vault", "user:a.toml", "user:../a.toml", "-", "x"],
        );
        sent.insert("random".into(), text("yes"));
        let taken = chosen(sent);
        let list = vec![text("-vault"), text("user:a.toml")];
        assert_eq!(taken.get(CONSOLE_LIST), Some(&Setting::List(list)));
        assert!(!taken.contains_key("random") && !taken.contains_key("mode"));
        assert_eq!(taken.get("from"), Some(&text("mine")));
        assert!(!chosen(list_of("all", &[])).contains_key("from"));
    }
}
