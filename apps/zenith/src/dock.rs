//! What is on a dock (docs/specs/dock.md): its items read and checked, the
//! first ones copied from the taskbar, their icons fetched on a thread of
//! its own, and what a click on one opens.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use zenith_core::bus::Bus;
use zenith_core::value::{ImageRef, Key, Value};
use zenith_core::widget::{Setting, Settings};
use zenith_platform_win::shell::{self, Launch, Launched};
use zenith_platform_win::{icons, image, widget};
use zenith_render::Definition;

/// What the key of a dock's items starts with: `dock.items` in a
/// definition, which is its instance's own.
pub const PREFIX: &str = "dock.";
/// Where fetched icons are kept, in the data folder.
const CACHE: &str = "cache/icons";
/// More icons than this and the cache starts again.
const MAX_CACHED: usize = 500;
/// The most items on one dock.
pub const MAX_ITEMS: usize = 60;
const QUEUE: usize = 32;
const RECYCLE_BIN: &str = "shell:RecycleBinFolder";
const SHOW_DESKTOP: &str = "shell:::{3080F90D-D7AD-11D9-BD98-0000947B0257}";

/// The key a dock's items are under.
pub fn key(instance: &str) -> Key {
    Key::from(format!("{PREFIX}{instance}"))
}

/// Whether `definition` shows items the user chooses.
pub fn is_dock(definition: &Definition) -> bool {
    let mut sources = definition.sources.iter();
    sources.any(|s| s.kind == zenith_skin::DOCK_SOURCE)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    App,
    Folder,
    File,
    Url,
    Action,
    Separator,
}

const KINDS: [(&str, Kind); 6] = [
    ("app", Kind::App),
    ("folder", Kind::Folder),
    ("file", Kind::File),
    ("url", Kind::Url),
    ("action", Kind::Action),
    ("separator", Kind::Separator),
];

const ACTIONS: [(&str, &str); 5] = [
    ("show-desktop", "Show Desktop"),
    ("lock", "Lock"),
    ("sleep", "Sleep"),
    ("recycle-bin", "Recycle Bin"),
    ("settings", "Zenith Settings"),
];

/// One item. Its `Debug` says nothing of what it opens: that never reaches
/// a log.
#[derive(Clone, PartialEq, Eq)]
pub struct Item {
    pub kind: Kind,
    pub target: String,
    pub args: String,
    pub folder: String,
    pub label: String,
}

impl std::fmt::Debug for Item {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?} \"{}\"", self.kind, self.label)
    }
}

impl Item {
    fn new(kind: Kind, target: &str, label: &str) -> Self {
        Self {
            kind,
            target: target.into(),
            args: String::new(),
            folder: String::new(),
            label: label.into(),
        }
    }

    /// Reads one entry of `items`, or says what is wrong with it.
    pub fn read(from: &Setting) -> Result<Self, String> {
        let Setting::Table(table) = from else {
            return Err("an item is not a table".into());
        };
        let text = |key: &str| match table.get(key) {
            Some(Setting::Text(text)) => text.trim().to_owned(),
            _ => String::new(),
        };
        let name = text("kind");
        let kind = KINDS
            .iter()
            .find(|(known, _)| *known == name)
            .ok_or_else(|| format!("there is no item kind \"{name}\""))?
            .1;
        let mut item = Self {
            kind,
            target: text("target"),
            args: text("args"),
            folder: text("folder"),
            label: text("label"),
        };
        // One line each: what is asked about is what is opened.
        let all = [&item.target, &item.args, &item.folder, &item.label];
        if all.iter().any(|t| t.contains(|c: char| c.is_control())) {
            return Err(format!("an item of kind {name} has a line break in it"));
        }
        let web = |target: &str| {
            let start = target.to_ascii_lowercase();
            start.starts_with("https://") || start.starts_with("http://")
        };
        let good = match kind {
            Kind::Separator => true,
            Kind::Url => web(&item.target),
            Kind::Action => ACTIONS.iter().any(|(known, _)| *known == item.target),
            Kind::App => is_path(&item.target) || is_store_app(&item.target),
            Kind::Folder | Kind::File => is_path(&item.target),
        };
        if !good {
            return Err(format!("an item of kind {name} has a target it can't have"));
        }
        if kind != Kind::App {
            item.args.clear();
            item.folder.clear();
        }
        if item.label.is_empty() {
            item.label = item.own_label();
        }
        Ok(item)
    }

    /// What it is called when the user gave it no name.
    fn own_label(&self) -> String {
        match self.kind {
            Kind::Separator => String::new(),
            Kind::Url => {
                let rest = self.target.split_once("://").map_or("", |(_, rest)| rest);
                rest.split('/').next().unwrap_or(rest).to_owned()
            }
            Kind::Action => ACTIONS
                .iter()
                .find(|(known, _)| *known == self.target)
                .map_or(String::new(), |(_, label)| (*label).to_owned()),
            _ => {
                let path = Path::new(&self.target);
                let name = if self.kind == Kind::App {
                    path.file_stem()
                } else {
                    path.file_name()
                };
                name.map_or_else(
                    || self.target.clone(),
                    |name| name.to_string_lossy().into_owned(),
                )
            }
        }
    }

    /// As `items` holds it.
    pub fn setting(&self) -> Setting {
        let kind = KINDS.iter().find(|(_, kind)| *kind == self.kind);
        let mut table = Settings::from([(
            "kind".to_owned(),
            Setting::Text(kind.map_or("", |(name, _)| name).into()),
        )]);
        for (key, text) in [
            ("target", &self.target),
            ("args", &self.args),
            ("folder", &self.folder),
            ("label", &self.label),
        ] {
            if !text.is_empty() {
                table.insert(key.into(), Setting::Text(text.clone()));
            }
        }
        Setting::Table(table)
    }

    /// What `approvals.toml` knows it by: everything that says what runs.
    /// `None` for what needs no approval.
    pub fn identity(&self) -> Option<String> {
        (!matches!(self.kind, Kind::Action | Kind::Separator))
            .then(|| format!("dock|{}|{}|{}", self.target, self.args, self.folder))
    }

    fn launch(&self, admin: bool) -> Launch {
        Launch {
            target: self.target.clone(),
            args: self.args.clone(),
            folder: self.folder.clone(),
            admin,
        }
    }

    /// The file or folder it opens, if that is one.
    fn path(&self) -> Option<&Path> {
        let file = matches!(self.kind, Kind::App | Kind::Folder | Kind::File);
        (file && !is_store_app(&self.target)).then(|| Path::new(&self.target))
    }

    /// What Windows is asked for the icon of.
    fn pictured(&self) -> Option<String> {
        match self.kind {
            Kind::App | Kind::Folder | Kind::File => Some(self.target.clone()),
            Kind::Action => match self.target.as_str() {
                "recycle-bin" => Some(RECYCLE_BIN.into()),
                "show-desktop" => Some(SHOW_DESKTOP.into()),
                "settings" => std::env::current_exe()
                    .ok()
                    .map(|exe| exe.display().to_string()),
                _ => None,
            },
            Kind::Url | Kind::Separator => None,
        }
    }
}

/// A whole path on a drive or a share, never a device or a bare name that
/// Windows would look for.
fn is_path(target: &str) -> bool {
    let path = Path::new(target);
    path.is_absolute() && !target.starts_with(r"\\.\") && !target.starts_with(r"\\?\")
}

fn is_store_app(target: &str) -> bool {
    let name = target.strip_prefix(r"shell:AppsFolder\");
    name.is_some_and(|name| {
        !name.is_empty()
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-!{}\\".contains(&b))
    })
}

/// The items `settings` have, and what is wrong with those left out. `None`
/// if it has never had any.
pub fn items(settings: &Settings) -> Option<(Vec<Item>, Vec<String>)> {
    let Some(Setting::List(list)) = settings.get("items") else {
        return None;
    };
    let mut problems = Vec::new();
    if list.len() > MAX_ITEMS {
        problems.push(format!("only the first {MAX_ITEMS} items are shown"));
    }
    let items = list
        .iter()
        .take(MAX_ITEMS)
        .filter_map(|item| Item::read(item).map_err(|why| problems.push(why)).ok())
        .collect();
    Some((items, problems))
}

/// `items` as the settings hold them.
pub fn setting(items: &[Item]) -> Setting {
    Setting::List(items.iter().map(Item::setting).collect())
}

/// `items` of `settings` without the one shown `at`th. One that can't be
/// read is not shown, and stays.
pub fn without(settings: &Settings, at: usize) -> Option<Setting> {
    let Some(Setting::List(list)) = settings.get("items") else {
        return None;
    };
    let mut shown = list
        .iter()
        .enumerate()
        .filter(|(_, i)| Item::read(i).is_ok());
    let (gone, _) = shown.nth(at)?;
    let mut list = list.clone();
    list.remove(gone);
    Some(Setting::List(list))
}

/// `items` of `settings` with the one shown at `from` moved to `to`.
pub fn rearranged(settings: &Settings, from: usize, to: usize) -> Option<Setting> {
    let Some(Setting::List(list)) = settings.get("items") else {
        return None;
    };
    let shown = |list: &[Setting]| -> Vec<usize> {
        let readable = |n: &usize| Item::read(&list[*n]).is_ok();
        (0..list.len()).filter(readable).collect()
    };
    let mut list = list.clone();
    let item = list.remove(*shown(&list).get(from)?);
    let left = shown(&list);
    let last = left.last().map_or(0, |n| n + 1);
    list.insert(left.get(to).copied().unwrap_or(last), item);
    Some(Setting::List(list))
}

/// What the dialog put on a dock that `had` other items: the list, and the
/// items the user added or changed. One that was there before is no choice
/// made now: it may be a pack's.
pub fn chosen(
    items: Option<Setting>,
    had: Option<&Setting>,
) -> Result<(Setting, Vec<Item>), String> {
    let Some(Setting::List(list)) = items else {
        return Err("There are no items in that.".into());
    };
    if list.len() > MAX_ITEMS {
        return Err(format!("There can be at most {MAX_ITEMS} items on a dock."));
    }
    let had = match had {
        Some(Setting::List(had)) => had.as_slice(),
        _ => &[],
    };
    let opens = |item: &Setting| Item::read(item).ok().and_then(|i| i.identity());
    let known: Vec<Option<String>> = had.iter().map(opens).collect();
    let mut new = Vec::new();
    for item in list.iter().filter(|item| !had.contains(item)) {
        let item = Item::read(item).map_err(|why| format!("That can't be on a dock: {why}."))?;
        // A new name does not make what it opens a new choice.
        if !known.contains(&item.identity()) {
            new.push(item);
        }
    }
    Ok((Setting::List(list), new))
}

/// What a new dock has on it: the taskbar's pins, and the Recycle Bin.
fn first_items() -> Vec<Item> {
    let mut items: Vec<Item> = shell::taskbar_pins()
        .iter()
        .filter_map(|pin| {
            let opens = shell::shortcut(pin)?;
            let label = pin.file_stem()?.to_string_lossy().into_owned();
            let mut item = Item::new(Kind::App, &opens.target, &label);
            item.args = opens.args;
            item.folder = opens.folder;
            // Held to what an item may be, like any other.
            Item::read(&item.setting()).ok()
        })
        .take(MAX_ITEMS - 2)
        .collect();
    if !items.is_empty() {
        items.push(Item::new(Kind::Separator, "", ""));
    }
    items.push(Item::new(Kind::Action, "recycle-bin", "Recycle Bin"));
    items
}

/// What an item's menu has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Open,
    OpenAsAdministrator,
    ShowInFolder,
    Remove,
}

impl Command {
    fn title(self) -> &'static str {
        match self {
            Self::Open => "Open",
            Self::OpenAsAdministrator => "Open as Administrator",
            Self::ShowInFolder => "Show in Folder",
            Self::Remove => "Remove from Dock",
        }
    }
}

/// What the dock's content and the host both know of it.
#[derive(Default)]
pub struct Shared {
    pub items: RefCell<Vec<Item>>,
    /// The item last clicked, or under the menu.
    picked: Cell<Option<usize>>,
}

impl Shared {
    pub fn pick(&self, item: Option<usize>) {
        self.picked.set(item);
    }

    /// Its place, and the item.
    pub fn picked(&self) -> Option<(usize, Item)> {
        let n = self.picked.get()?;
        Some((n, self.items.borrow().get(n)?.clone()))
    }

    /// What can be done with the picked item, in its menu's order.
    pub fn commands(&self) -> Vec<Command> {
        let Some((_, item)) = self.picked() else {
            return Vec::new();
        };
        let mut all = vec![Command::Open];
        if item.kind == Kind::App && item.path().is_some() {
            all.push(Command::OpenAsAdministrator);
        }
        if item.path().is_some() {
            all.push(Command::ShowInFolder);
        }
        all.push(Command::Remove);
        all
    }

    pub fn titles(&self) -> Vec<String> {
        let all = self.commands();
        all.into_iter().map(|c| c.title().to_owned()).collect()
    }
}

/// What a thread has to tell the host.
pub enum Answer {
    /// The first items of the dock with this id.
    First(String, Vec<Item>),
    /// The user let this item open.
    Approved(String),
    Notice(String),
}

pub type Answers = Arc<Mutex<Vec<Answer>>>;

fn answer(answers: &Answers, what: Answer) {
    let mut all = answers.lock().unwrap_or_else(PoisonError::into_inner);
    all.push(what);
    drop(all);
    widget::notify_settings();
}

enum Job {
    First(String),
    Show {
        id: String,
        items: Vec<Item>,
        side: u32,
    },
}

/// The thread that fetches icons.
pub struct Docks {
    jobs: Option<SyncSender<Job>>,
    pub answers: Answers,
}

impl Docks {
    /// Starts it; it publishes on `bus` and keeps icons under `data`.
    /// Without a thread a dock shows letters, logged.
    pub fn start(bus: Arc<Bus>, data: &Path) -> Self {
        let answers = Answers::default();
        let (tx, rx) = sync_channel(QUEUE);
        let told = Arc::clone(&answers);
        let cache = data.join(CACHE);
        let jobs = std::thread::Builder::new()
            .name("dock".into())
            .spawn(move || serve(&rx, &bus, &cache, &told))
            .map_err(|e| {
                tracing::error!(target: "render", "the dock's thread could not start: {e}; it has no icons");
            })
            .ok()
            .map(|_| tx);
        Self { jobs, answers }
    }

    fn ask(&self, job: Job) {
        if let Some(jobs) = &self.jobs
            && jobs.try_send(job).is_err()
        {
            tracing::warn!(target: "render", "a dock's icons are not made: earlier ones still are");
        }
    }

    /// Finds the first items of the dock `id`; [`Answer::First`] has them.
    pub fn first(&self, id: &str) {
        self.ask(Job::First(id.to_owned()));
    }

    /// Shows `items` on the dock `id`, with icons `side` pixels square.
    pub fn show(&self, id: &str, items: Vec<Item>, side: u32) {
        self.ask(Job::Show {
            id: id.to_owned(),
            items,
            side,
        });
    }
}

type Icons = HashMap<u64, Value>;

fn serve(jobs: &Receiver<Job>, bus: &Bus, cache: &Path, answers: &Answers) {
    start_again_if_full(cache);
    let mut icons = Icons::new();
    while let Ok(job) = jobs.recv() {
        match job {
            Job::First(id) => answer(answers, Answer::First(id, first_items())),
            Job::Show { id, items, side } => {
                // Its letters at once, so a slow disk leaves no gap.
                if !matches!(bus.get(&key(&id)), Some(Value::Table(_))) {
                    bus.publish(vec![(key(&id), rows(&items, |_| None))]);
                }
                let shown = rows(&items, |item| icon(item, side, cache, &mut icons));
                bus.publish(vec![(key(&id), shown)]);
            }
        }
    }
}

fn rows(items: &[Item], mut icon: impl FnMut(&Item) -> Option<Value>) -> Value {
    zenith_render::dock_rows(items.iter().map(|item| {
        let gone = item.path().is_some_and(|path| !path.exists());
        let picture = if gone { None } else { icon(item) };
        (
            item.label.as_str().into(),
            item.kind == Kind::Separator,
            picture,
            gone,
        )
    }))
}

/// What a kept icon is known by: another version of an app, or another
/// size, is another icon.
fn stamp(target: &str, changed: Option<SystemTime>, side: u32) -> u64 {
    let mut hasher = DefaultHasher::new();
    (target, changed, side).hash(&mut hasher);
    hasher.finish()
}

fn icon(item: &Item, side: u32, cache: &Path, icons: &mut Icons) -> Option<Value> {
    let target = item.pictured()?;
    // The bin's icon says whether it is empty: asked for every time.
    let keep = target != RECYCLE_BIN;
    let changed = std::fs::metadata(&target).and_then(|m| m.modified()).ok();
    let stamp = stamp(&target, changed, side);
    if let Some(known) = icons.get(&stamp).filter(|_| keep) {
        return Some(known.clone());
    }
    let file = cache.join(format!("{stamp:016x}.png"));
    let kept = keep.then(|| image::decode(&file).ok()).flatten();
    let fresh = kept.is_none();
    let made = match kept {
        Some(made) => made,
        None => match icons::extract(&target, side) {
            Ok(made) => made,
            Err(e) => {
                tracing::warn!(target: "render", "no icon for {item:?}: {}", e.code());
                return None;
            }
        },
    };
    if keep
        && fresh
        && let Err(e) = store(&file, &made)
    {
        tracing::warn!(target: "render", "an icon was not kept: {e}");
    }
    let picture = ImageRef::new(made.width, made.height, made.rgba.into())?;
    let value = Value::Image(Arc::new(picture));
    if keep {
        icons.insert(stamp, value.clone());
    }
    Some(value)
}

fn store(file: &Path, icon: &image::Decoded) -> std::io::Result<()> {
    let size = tiny_skia::IntSize::from_wh(icon.width, icon.height);
    let pixmap = size
        .and_then(|size| tiny_skia::Pixmap::from_vec(icon.rgba.clone(), size))
        .ok_or_else(|| std::io::Error::other("it has no size"))?;
    let png = pixmap.encode_png().map_err(std::io::Error::other)?;
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    std::fs::write(file, png)
}

/// Icons of apps long gone are let go by starting over.
fn start_again_if_full(cache: &Path) {
    let kept: Vec<PathBuf> = std::fs::read_dir(cache)
        .into_iter()
        .flatten()
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| path.extension().is_some_and(|e| e == "png"))
        .collect();
    if kept.len() > MAX_CACHED {
        for file in kept {
            let _ = std::fs::remove_file(file);
        }
    }
}

/// Opens `item` on a thread of its own, as administrator with `admin`. One
/// that was not `approved` asks first, once.
pub fn open(item: Item, admin: bool, approved: bool, answers: &Answers) {
    let told = Arc::clone(answers);
    let started = std::thread::Builder::new()
        .name("launch".into())
        .spawn(move || {
            if !approved && let Some(identity) = item.identity() {
                let mut question = format!("Open this from the dock?\n\n{}", item.target);
                if !item.args.is_empty() {
                    question = format!("{question}\n\nWith: {}", item.args);
                }
                if !widget::ask(&question) {
                    return;
                }
                answer(&told, Answer::Approved(identity));
            }
            let done = match (item.kind, item.target.as_str()) {
                (Kind::Separator, _) => return,
                (Kind::Action, "lock") => shell::lock().map(|()| Launched::Started),
                (Kind::Action, "sleep") => shell::sleep().map(|()| Launched::Started),
                (Kind::Action, target) => shell::launch(&Launch {
                    target: match target {
                        "show-desktop" => SHOW_DESKTOP,
                        _ => RECYCLE_BIN,
                    }
                    .into(),
                    ..Launch::default()
                }),
                _ => shell::launch(&item.launch(admin)),
            };
            match done {
                Ok(how) => tracing::info!(target: "activity", "dock: {item:?} {how:?}"),
                Err(e) => {
                    let code = e.raw_os_error();
                    tracing::error!(target: "error", "dock: {item:?} did not open ({code:?})");
                    let gone = item.path().is_some_and(|path| !path.exists());
                    let why = if gone {
                        "it is not there any more".to_owned()
                    } else {
                        e.to_string()
                    };
                    let notice = format!("{} did not open: {why}", item.label);
                    answer(&told, Answer::Notice(notice));
                }
            }
        });
    if let Err(e) = started {
        tracing::error!(target: "error", "the dock can't open anything, no thread could start: {e}");
    }
}

/// Shows the file `item` opens in its folder.
pub fn show_in_folder(item: &Item) {
    let Some(path) = item.path().map(Path::to_owned) else {
        return;
    };
    let started = std::thread::Builder::new()
        .name("show-in-folder".into())
        .spawn(move || {
            if let Err(e) = shell::show_in_folder(&path) {
                tracing::error!(target: "error", "dock: the folder did not open: {e}");
            }
        });
    if let Err(e) = started {
        tracing::error!(target: "error", "the folder can't be shown, no thread could start: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(fields: &[(&str, &str)]) -> Result<Item, String> {
        Item::read(&Setting::Table(
            fields
                .iter()
                .map(|(key, text)| ((*key).to_owned(), Setting::Text((*text).into())))
                .collect(),
        ))
    }

    #[test]
    fn an_item_reads_as_it_was_written() {
        let app = item(&[
            ("kind", "app"),
            ("target", r"C:\Tools\Some App.exe"),
            ("args", "--new"),
            ("folder", r"C:\Tools"),
        ])
        .unwrap();
        assert_eq!(app.label, "Some App");
        assert_eq!(Item::read(&app.setting()), Ok(app));
        let link = item(&[("kind", "url"), ("target", "https://example.com/a?b")]).unwrap();
        assert_eq!(link.label, "example.com");
        let bin = item(&[("kind", "action"), ("target", "recycle-bin")]).unwrap();
        assert_eq!(bin.label, "Recycle Bin");
        assert_eq!(bin.identity(), None);
        let store = r"shell:AppsFolder\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App";
        assert!(item(&[("kind", "app"), ("target", store)]).is_ok());
    }

    #[test]
    fn what_an_item_may_not_open_is_refused() {
        for (kind, target) in [
            ("script", r"C:\a.ps1"),
            ("app", "cmd.exe"),
            ("app", r"..\a.exe"),
            ("app", "shell:Startup"),
            ("app", r"shell:AppsFolder\a b & c"),
            ("app", r"\\.\pipe\x"),
            ("file", "https://example.com"),
            ("url", "file:///C:/a.exe"),
            ("url", "ms-settings:"),
            ("action", "format"),
            ("app", "C:\\a.exe\nrest"),
        ] {
            let read = item(&[("kind", kind), ("target", target)]);
            assert!(read.is_err(), "{kind} {target}");
        }
    }

    #[test]
    fn a_log_line_never_has_what_an_item_opens() {
        let app = item(&[
            ("kind", "app"),
            ("target", r"C:\Secret\App.exe"),
            ("args", "--token x"),
            ("label", "App"),
        ]);
        assert_eq!(format!("{:?}", app.unwrap()), "App \"App\"");
    }

    #[test]
    fn an_approval_is_for_one_target_with_its_arguments() {
        let with = |args| {
            item(&[("kind", "app"), ("target", r"C:\a.exe"), ("args", args)])
                .unwrap()
                .identity()
        };
        assert_ne!(with("--safe"), with("--other"));
        assert!(with("").is_some());
    }

    #[test]
    fn a_bad_item_is_left_out_and_said() {
        let good = Item::new(Kind::Url, "https://example.com", "Web").setting();
        let settings = Settings::from([(
            "items".to_owned(),
            Setting::List(vec![good.clone(), Setting::Bool(true), good]),
        )]);
        let (items, problems) = items(&settings).unwrap();
        assert_eq!((items.len(), problems.len()), (2, 1));
        assert!(super::items(&Settings::new()).is_none());
    }

    #[test]
    fn only_what_the_user_added_is_approved() {
        let pack = Item::new(Kind::App, r"C:\pack.exe", "Pack").setting();
        let mine = Item::new(Kind::App, r"C:\mine.exe", "Mine");
        let renamed = Item::new(Kind::App, r"C:\pack.exe", "Other name").setting();
        let had = Setting::List(vec![Setting::Bool(true), pack]);
        let list = Setting::List(vec![Setting::Bool(true), renamed, mine.setting()]);
        let (_, new) = chosen(Some(list), Some(&had)).unwrap();
        assert_eq!(new, [mine]);
        let bad = Setting::List(vec![Setting::Bool(false)]);
        assert!(chosen(Some(bad), Some(&had)).is_err());
    }

    #[test]
    fn removing_one_leaves_what_could_not_be_read() {
        let a = Item::new(Kind::App, r"C:\a.exe", "A").setting();
        let b = Item::new(Kind::App, r"C:\b.exe", "B").setting();
        let list = vec![Setting::Bool(true), a.clone(), b];
        let settings = Settings::from([("items".to_owned(), Setting::List(list))]);
        let left = without(&settings, 1);
        assert_eq!(left, Some(Setting::List(vec![Setting::Bool(true), a])));
        assert_eq!(without(&settings, 2), None);
    }

    #[test]
    fn one_carried_to_another_place_is_there_in_the_list() {
        let item = |name: &str| Item::new(Kind::App, &format!(r"C:\{name}.exe"), name).setting();
        let unread = Setting::Bool(true);
        let settings =
            |list: Vec<Setting>| Settings::from([("items".to_owned(), Setting::List(list))]);
        let had = settings(vec![unread.clone(), item("a"), item("b"), item("c")]);
        let now = |from, to| rearranged(&had, from, to);
        let list = |names: [&str; 3]| {
            let mut list = vec![unread.clone()];
            list.extend(names.map(item));
            Some(Setting::List(list))
        };
        assert_eq!(now(0, 2), list(["b", "c", "a"]));
        assert_eq!(now(2, 0), list(["c", "a", "b"]));
        assert_eq!(now(1, 1), list(["a", "b", "c"]));
        assert_eq!(now(3, 0), None);
    }

    #[test]
    fn a_menu_has_only_what_its_item_can_do() {
        let shared = Shared::default();
        assert!(shared.commands().is_empty());
        *shared.items.borrow_mut() = vec![
            Item::new(Kind::App, r"C:\a.exe", "A"),
            Item::new(Kind::Url, "https://example.com", "Web"),
        ];
        shared.pick(Some(0));
        assert_eq!(shared.commands().len(), 4);
        shared.pick(Some(1));
        assert_eq!(shared.commands(), [Command::Open, Command::Remove]);
        // One that was taken off meanwhile.
        shared.pick(Some(5));
        assert!(shared.commands().is_empty());
    }

    #[test]
    fn an_icon_is_kept_in_the_cache_and_read_from_it() {
        let folder = std::env::temp_dir().join(format!("zenith-dock-{}", std::process::id()));
        let cache = folder.join(CACHE);
        let exe = std::env::current_exe().unwrap();
        let item = Item::new(Kind::App, &exe.display().to_string(), "Test");
        let first = icon(&item, 32, &cache, &mut Icons::new()).unwrap();
        let kept: Vec<PathBuf> = std::fs::read_dir(&cache)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        assert_eq!(kept.len(), 1);
        assert!(kept[0].starts_with(&folder));
        let again = icon(&item, 32, &cache, &mut Icons::new()).unwrap();
        assert!(matches!((first, again), (Value::Image(a), Value::Image(b))
            if (a.width(), a.height()) == (b.width(), b.height())));
        assert_ne!(stamp("a", None, 32), stamp("a", None, 48));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
