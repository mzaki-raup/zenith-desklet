//! What Console Runners play (docs/specs/console-runner.md): one thread for
//! all of them reads a collection, makes a round of it and sleeps until the
//! next one is asked for. The UI thread never opens a file, and nothing in
//! a collection is ever run.

use std::cell::{Cell, RefCell};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use crossbeam_channel::{Receiver, Sender, unbounded};
use zenith_core::bus::Bus;
use zenith_core::ipc::{ConsoleInfo, RunnerInfo};
use zenith_core::value::{Key, Table, Value};
use zenith_core::widget::{Setting, Settings};
use zenith_platform_win::widget;
use zenith_providers::runner::{
    BUILT_IN, Collection, MAX_FILE, Mistake, Now, Row, RowKind, Shade, read, round, table,
};
use zenith_render::Definition;
use zenith_skin::pack::{USER_CONSOLE, is_console};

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

/// What `settings` say a widget plays.
fn chosen(settings: &Settings) -> &str {
    match settings.get(COLLECTION) {
        Some(Setting::Text(id)) => id,
        _ => BUILT_IN[0].0,
    }
}

/// Which collection the round after one plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Next {
    /// The chosen one: a first round.
    Chosen,
    Same,
    InOrder,
    Any,
}

struct Ask {
    key: Key,
    /// What the widget plays now, and whether it could not be played.
    now: Arc<Mutex<String>>,
    failed: Arc<AtomicBool>,
    next: Next,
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
    now: Arc<Mutex<String>>,
    failed: Arc<AtomicBool>,
    /// A round is on its way.
    asked: Cell<bool>,
    /// How many were asked for since the first.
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

    /// Plays what `settings` say from its first round.
    pub fn play(&self, settings: &Settings) {
        *self.now.lock().unwrap_or_else(PoisonError::into_inner) = chosen(settings).to_owned();
        self.rounds.set(0);
        self.ask(settings, Next::Chosen);
    }

    /// Plays again what could not be played, now that the files are others.
    pub fn retry(&self, settings: &Settings) {
        if self.failed.load(Ordering::Acquire) {
            self.play(settings);
        }
    }

    fn ask(&self, settings: &Settings, next: Next) {
        let (Some(key), Some(jobs)) = (&self.key, &self.jobs) else {
            return;
        };
        self.asked.set(true);
        self.failed.store(false, Ordering::Release);
        self.rounds.set(self.rounds.get() + 1);
        let _ = jobs.send(Job::Round(Ask {
            key: key.clone(),
            now: Arc::clone(&self.now),
            failed: Arc::clone(&self.failed),
            next,
            shuffled: is(settings, "order", "shuffled"),
        }));
    }

    /// Whether the round on the screen has `ended`, as each draw says: the
    /// next one is asked for if `settings` want one.
    pub fn at(&self, ended: bool, settings: &Settings) {
        if !ended {
            self.asked.set(false);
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
        if more && !self.asked.get() && !self.failed.load(Ordering::Acquire) {
            let next = if is(settings, "next", "list") {
                Next::InOrder
            } else if is(settings, "next", "any") {
                Next::Any
            } else {
                Next::Same
            };
            self.ask(settings, next);
        }
    }

    /// What can be played, for the menu: each one's name, and which of them
    /// `settings` have.
    pub fn names(&self, settings: &Settings) -> (Vec<String>, usize) {
        let info = self.info(settings);
        let current = usize::from(info.current);
        let names = info.collections.into_iter().map(|c| c.name);
        (names.collect(), current)
    }

    /// The id of the collection numbered `n` in that list.
    pub fn id(&self, n: usize, settings: &Settings) -> Option<String> {
        let mut info = self.info(settings);
        (n < info.collections.len()).then(|| info.collections.swap_remove(n).id)
    }

    /// The same for the settings window, with what is wrong with each.
    pub fn info(&self, settings: &Settings) -> RunnerInfo {
        let list = self.list.lock().unwrap_or_else(PoisonError::into_inner);
        let mut collections = list.clone();
        drop(list);
        let now = chosen(settings);
        let at = collections.iter().position(|c| c.id == now);
        // One that is not there, or not any more, is still what it has.
        let current = at.unwrap_or_else(|| {
            let file = now.strip_prefix(USER_CONSOLE).unwrap_or(now);
            collections.push(ConsoleInfo {
                id: now.to_owned(),
                name: file.to_owned(),
                description: String::new(),
                wrong: Some(NOT_FOUND.into()),
            });
            collections.len() - 1
        });
        RunnerInfo {
            current: current as u8,
            collections,
        }
    }
}

const NOT_FOUND: &str = "Collection not found";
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

    /// The collection after `now` in the list, or any other.
    fn next(&mut self, now: &str, any: bool) -> String {
        let list = self.list.lock().unwrap_or_else(PoisonError::into_inner);
        let ids: Vec<&str> = list.iter().map(|c| c.id.as_str()).collect();
        let at = ids.iter().position(|id| *id == now).unwrap_or(0);
        let step = if any && ids.len() > 1 {
            1 + (self.seed >> 8) as usize % (ids.len() - 1)
        } else {
            1
        };
        ids[(at + step) % ids.len()].to_owned()
    }

    fn make(&mut self, ask: &Ask) {
        // Another seed for each round (splitmix64).
        self.seed = self.seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mixed = (self.seed ^ (self.seed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        self.seed = mixed ^ (mixed >> 27);
        let mut now = ask.now.lock().unwrap_or_else(PoisonError::into_inner);
        if matches!(ask.next, Next::InOrder | Next::Any) {
            *now = self.next(&now, ask.next == Next::Any);
        }
        let id = now.clone();
        drop(now);
        let made = match load(&self.folder, &id) {
            Ok((collection, _)) => table(&round(&collection, ask.shuffled, &clock(), self.seed)),
            Err(wrong) => {
                let which = if id.starts_with(USER_CONSOLE) {
                    "a collection of the user's"
                } else {
                    "a collection"
                };
                let said = match wrong {
                    Wrong::Unreadable => {
                        tracing::warn!(target: "render", "{}: {which} is not there or can't be read", ask.key);
                        NOT_FOUND
                    }
                    Wrong::Mistake(Mistake { line, .. }) => {
                        tracing::warn!(target: "render", "{}: {which} has a mistake in line {line}", ask.key);
                        "This collection has a mistake: look in Settings, Desktop"
                    }
                };
                ask.failed.store(true, Ordering::Release);
                message(said)
            }
        };
        self.bus
            .publish(vec![(ask.key.clone(), Value::Table(Arc::new(made)))]);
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
        assert_eq!(asked(&jobs).map(|a| a.next), Some(Next::Chosen));
        // Asked for once, however often it is drawn before it is there.
        feed.at(true, &settings);
        assert!(asked(&jobs).is_none());
        feed.at(false, &settings);
        feed.at(true, &settings);
        feed.at(true, &settings);
        assert_eq!(asked(&jobs).map(|a| a.next), Some(Next::Same));
        assert!(asked(&jobs).is_none());
        // Two were played: with three there is one more.
        settings.insert("mode".into(), text("rounds"));
        settings.insert("next".into(), text("list"));
        feed.at(false, &settings);
        feed.at(true, &settings);
        assert_eq!(asked(&jobs).map(|a| a.next), Some(Next::InOrder));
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
        feed.play(&settings);
        maker.make(&asked(&jobs).unwrap());
        assert_eq!(first_line(&bus), "whoami");
        let info = feed.info(&settings);
        let (all, now) = (&info.collections, usize::from(info.current));
        assert_eq!((all.len(), all[now].name.as_str()), (11, "My Collection"));
        assert_eq!(all[10].name, "My Collection 2");

        std::fs::write(&path, "format = 1\nname = \"a\"\nuser = 4\n").unwrap();
        feed.play(&settings);
        maker.make(&asked(&jobs).unwrap());
        assert!(first_line(&bus).contains("mistake"));
        // It is not asked for again and again.
        feed.at(false, &settings);
        feed.at(true, &settings);
        assert!(asked(&jobs).is_none());
        maker.look();
        let wrong = feed.info(&settings).collections[now].wrong.clone();
        assert!(wrong.is_some_and(|why| why.starts_with("Line 3:")));

        std::fs::remove_file(&path).unwrap();
        feed.retry(&settings);
        maker.make(&asked(&jobs).unwrap());
        assert_eq!(first_line(&bus), NOT_FOUND);
        maker.look();
        let info = feed.info(&settings);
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

    #[test]
    fn the_next_in_the_list_follows_and_any_is_another() {
        let data = scratch("consoles-next");
        let (mut maker, _) = maker(&data);
        assert_eq!(maker.next("network-scan", false), "mainframe");
        assert_eq!(maker.next("cyberjaya", false), "network-scan");
        for seed in 0..50 {
            maker.seed = seed << 8;
            assert_ne!(maker.next("vault", true), "vault");
        }
        std::fs::remove_dir_all(data).unwrap();
    }
}
