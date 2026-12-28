//! What is on a dock (docs/specs/dock.md): its items read and checked, the
//! first ones copied from the taskbar, their icons fetched on a thread of
//! its own, and what a click on one opens.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{MAIN_SEPARATOR, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::SystemTime;

use zenith_core::bus::Bus;
use zenith_core::value::{ImageRef, Key, Value};
use zenith_core::widget::{Setting, Settings};
use zenith_platform_win::app_windows::{self, AppWindow};
use zenith_platform_win::apps::{AppKind, InstalledApp};
use zenith_platform_win::shell::{self, Launch, Launched};
use zenith_platform_win::window_effect::{Place, Seen};
use zenith_platform_win::{apps, icons, image, widget, window_effect};
use zenith_render::window_effect::{Area, Moment};
use zenith_render::{Definition, Dock, DockRow, Edge};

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
/// The app that `ms-settings:` addresses open.
const WINDOWS_SETTINGS: &str = r"shell:AppsFolder\windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel";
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
    /// A `shell:` name or another program's own address, as the Run box
    /// opens them.
    Command,
    Folder,
    File,
    Url,
    Action,
    Separator,
}

const KINDS: [(&str, Kind); 7] = [
    ("app", Kind::App),
    ("command", Kind::Command),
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
            Kind::Command => is_command(&item.target),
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
            Kind::Command => self.target.trim_start_matches("shell:").to_owned(),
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
            // Asking Windows about any other address might open something.
            Kind::Command if self.target.starts_with("shell:") => Some(self.target.clone()),
            Kind::Command if self.target.starts_with("ms-settings:") => {
                Some(WINDOWS_SETTINGS.into())
            }
            Kind::Command | Kind::Url | Kind::Separator => None,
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
    let name = target.strip_prefix(apps::FOLDER);
    name.is_some_and(|name| {
        !name.is_empty()
            && name
                .chars()
                .all(|c| c.is_alphanumeric() || r"._-!{}\ +(),~#'@/:".contains(c))
    })
}

/// A place Windows has a name for, such as `shell:Downloads`, or an address
/// another program opens, such as `ms-settings:display`. Not one that is
/// another kind of item, or that holds a script.
fn is_command(target: &str) -> bool {
    let Some((scheme, rest)) = target.split_once(':') else {
        return false;
    };
    let named = scheme.len() > 1
        && scheme.starts_with(|c: char| c.is_ascii_lowercase())
        && scheme
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"+-.".contains(&b));
    const OTHERS: [&str; 6] = ["http", "https", "file", "javascript", "vbscript", "data"];
    named
        && !OTHERS.contains(&scheme)
        && !target.contains('"')
        && (scheme != "shell" || (!rest.is_empty() && !target.starts_with(apps::FOLDER)))
}

/// The AppUserModelID, in small letters, of the web app a browser is told
/// to open: `chrome_proxy.exe --app-id=…`.
fn web_app(program: &str, args: &str) -> Option<String> {
    let browser = match Path::new(program).file_name()?.to_str()? {
        "chrome.exe" | "chrome_proxy.exe" => "chrome",
        "msedge.exe" | "msedge_proxy.exe" => "msedge",
        _ => return None,
    };
    let id = args
        .split_whitespace()
        .find_map(|word| word.trim_matches('"').strip_prefix("--app-id="))?;
    (!id.is_empty()).then(|| format!("{browser}{WEB_APP}{}", id.to_lowercase()))
}

/// The kind of item a program, a folder or a file is.
pub fn kind_of_path(path: &str) -> &'static str {
    let path = Path::new(path);
    let runs = |e: &std::ffi::OsStr| {
        ["exe", "lnk", "com", "bat", "cmd"]
            .iter()
            .any(|known| e.eq_ignore_ascii_case(known))
    };
    if path.is_dir() {
        "folder"
    } else if path.extension().is_some_and(runs) {
        "app"
    } else {
        "file"
    }
}

/// An app Windows lists as the dock's dialog offers it. One with a name no
/// item can have is offered by its program, if it has one.
pub fn offered(app: InstalledApp) -> Option<zenith_settings::InstalledApp> {
    let whole = format!("{}{}", apps::FOLDER, app.id);
    let target = if is_store_app(&whole) {
        whole
    } else {
        app.program.filter(|path| is_path(path))?
    };
    Some(zenith_settings::InstalledApp {
        name: app.name,
        target,
        kind: match app.kind {
            AppKind::Desktop => "Desktop App",
            AppKind::Store => "Store App",
            AppKind::ChromeWebApp => "Chrome App",
            AppKind::EdgeWebApp => "Edge App",
            AppKind::WebApp => "Web App",
        },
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

/// What a browser puts between its name and a web app's in the
/// AppUserModelID it gives that app's windows.
const WEB_APP: &str = "._crx_";

/// What tells the windows of an item's app from others.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Program {
    /// Its whole path, in small letters.
    path: String,
    /// Its AppUserModelID, in small letters.
    app_id: String,
    /// The program an updater starts, and the folder both are under.
    started: Option<(String, String)>,
}

impl Program {
    /// Follows a shortcut, so it may read the disk.
    fn of(item: &Item) -> Option<Self> {
        let by_path = |path: &str| Self {
            path: path.to_lowercase(),
            ..Self::default()
        };
        if item.kind == Kind::Action && item.target == "settings" {
            let exe = std::env::current_exe().ok()?;
            return Some(by_path(&exe.display().to_string()));
        }
        if item.kind != Kind::App {
            return None;
        }
        if let Some(id) = item.target.strip_prefix(apps::FOLDER) {
            let app_id = id.to_lowercase();
            // A web app's program is its browser's.
            let program = if app_id.contains(WEB_APP) {
                None
            } else {
                apps::program_of(id)
            };
            return Some(Self {
                path: program.map_or(String::new(), |path| path.to_lowercase()),
                app_id,
                started: None,
            });
        }
        let path = Path::new(&item.target);
        let link = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("lnk"));
        let (target, args) = if link {
            let opens = shell::shortcut(path)?;
            (opens.target, opens.args)
        } else {
            (item.target.clone(), item.args.clone())
        };
        let mut program = by_path(&target);
        if let Some(app_id) = web_app(&program.path, &args) {
            return Some(Self {
                app_id,
                ..Self::default()
            });
        }
        let mut words = args.split_whitespace();
        let started = words
            .find(|word| word.eq_ignore_ascii_case("--processStart"))
            .and_then(|_| words.next());
        if let (Some(name), Some(folder)) = (started, Path::new(&program.path).parent()) {
            let name = name.trim_matches('"').to_lowercase();
            let folder = format!("{}{MAIN_SEPARATOR}", folder.display());
            program.started = Some((name, folder));
        }
        Some(program)
    }

    fn has(&self, window: &AppWindow) -> bool {
        self.is(&window.program, &window.app_id)
    }

    /// Whether a process of `program` is one Force Close ends. Never
    /// Explorer, which is the desktop and the taskbar too, and never Zenith.
    fn ends(&self, program: &str, app_id: &str) -> bool {
        let file = Path::new(program).file_name().unwrap_or_default();
        let own = || {
            std::env::current_exe().is_ok_and(|exe| exe.as_os_str().eq_ignore_ascii_case(program))
        };
        self.is(program, app_id) && !file.eq_ignore_ascii_case("explorer.exe") && !own()
    }

    fn is(&self, program: &str, app_id: &str) -> bool {
        let path = program.to_lowercase();
        let started = |(name, folder): &(String, String)| {
            path.starts_with(folder.as_str())
                && path.rsplit(MAIN_SEPARATOR).next() == Some(name.as_str())
        };
        let app_id = app_id.to_lowercase();
        // A web app's window is not its browser's.
        let own = !app_id.contains(WEB_APP);
        (own && !self.path.is_empty() && path == self.path)
            || (!self.app_id.is_empty() && app_id == self.app_id)
            || self.started.as_ref().is_some_and(started)
    }
}

/// An app on a dock, and the windows it has open.
#[derive(Clone, Default)]
pub struct Open {
    program: Program,
    windows: Vec<isize>,
}

/// Each app on a dock, by what `approvals.toml` knows the item by.
type Running = Arc<Mutex<HashMap<String, Open>>>;

/// What the content asks the host for beside an item's menu: a click, a
/// middle click, and the windows a click on an app with several lists.
pub const CLICK: usize = 100;
pub const NEW: usize = 101;
pub const LISTED: usize = 200;
/// The longest a window's name is in that list.
const LONGEST_NAME: usize = 80;

/// What can be done with an item: first what its menu has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Open,
    OpenAsAdministrator,
    ShowInFolder,
    /// Its windows asked to close.
    Close,
    /// Its processes ended, with a window or without.
    ForceClose,
    Remove,
    /// Its window to the front or away, or else open it.
    Click,
    /// This window to the front.
    Show(isize),
}

impl Command {
    fn title(self, windows: usize) -> &'static str {
        match self {
            Self::Open if windows > 0 => "Open New Instance",
            Self::Open | Self::Click | Self::Show(_) => "Open",
            Self::OpenAsAdministrator => "Open as Administrator",
            Self::ShowInFolder => "Show in Folder",
            Self::Close if windows > 1 => "Close All Windows",
            Self::Close => "Close Window",
            Self::ForceClose => "Force Close...",
            Self::Remove => "Remove from Dock",
        }
    }
}

/// What an app's window goes into (docs/specs/dock.md §4.8).
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    /// The icon, in pixels of the dock's window.
    pub icon: Area,
    pub edge: Edge,
    pub accent: [u8; 3],
}

/// What the dock's content and the host both know of it.
#[derive(Default)]
pub struct Shared {
    pub items: RefCell<Vec<Item>>,
    /// The item last clicked, or under the menu.
    picked: Cell<Option<usize>>,
    running: Running,
    /// The windows the list has that is or was last open.
    listed: RefCell<Vec<isize>>,
    /// What the menu has that is or was last open.
    menu: RefCell<Vec<Command>>,
    /// Where the item last clicked is.
    pub spot: Cell<Option<Spot>>,
}

impl Shared {
    pub fn new(running: Running) -> Self {
        Self {
            running,
            ..Self::default()
        }
    }

    fn app(&self) -> Option<Open> {
        let app = self.picked().filter(|(_, item)| item.kind == Kind::App);
        let identity = app?.1.identity()?;
        let running = self.running.lock().unwrap_or_else(PoisonError::into_inner);
        running.get(&identity).cloned()
    }

    /// The windows the picked item's app has open.
    pub fn windows(&self) -> Vec<isize> {
        self.app().unwrap_or_default().windows
    }

    /// What the picked item's app is known by.
    pub fn program(&self) -> Option<Program> {
        Some(self.app()?.program)
    }

    /// The names of the picked item's windows, for the user to choose one,
    /// if there are several.
    pub fn list(&self) -> Option<Vec<String>> {
        let windows = self.windows();
        if windows.len() < 2 {
            return None;
        }
        let label = self.picked()?.1.label;
        let names = windows
            .iter()
            .map(|window| short_name(&app_windows::title(*window), &label))
            .collect();
        self.listed.replace(windows);
        Some(names)
    }

    /// What the content's command `n` asks for.
    pub fn command(&self, n: usize) -> Option<Command> {
        match n {
            CLICK => Some(Command::Click),
            NEW => Some(Command::Open),
            LISTED.. => {
                let listed = self.listed.borrow();
                listed.get(n - LISTED).copied().map(Command::Show)
            }
            _ => self.menu.borrow().get(n).copied(),
        }
    }

    pub fn pick(&self, item: Option<usize>) {
        self.picked.set(item);
    }

    /// Its place, and the item.
    pub fn picked(&self) -> Option<(usize, Item)> {
        let n = self.picked.get()?;
        Some((n, self.items.borrow().get(n)?.clone()))
    }

    /// What can be done with the picked item, in its menu's order.
    fn commands(&self) -> Vec<Command> {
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
        if let Some(app) = self.app() {
            if !app.windows.is_empty() {
                all.push(Command::Close);
            }
            // One in the system tray has no window, only processes.
            if !app_windows::running(|program, id| app.program.ends(program, id)).is_empty() {
                all.push(Command::ForceClose);
            }
        }
        all.push(Command::Remove);
        all
    }

    /// The picked item's menu, which [`Shared::command`] goes by from now on.
    pub fn titles(&self) -> Vec<String> {
        let windows = self.windows().len();
        let all = self.commands();
        let titles = all.iter().map(|c| c.title(windows).to_owned()).collect();
        self.menu.replace(all);
        titles
    }
}

/// A window's `title` on one line of a menu; one without is called `label`.
fn short_name(title: &str, label: &str) -> String {
    let title = title.replace(|c: char| c.is_control(), " ");
    let title = title.trim();
    if title.is_empty() {
        return label.to_owned();
    }
    if title.chars().count() <= LONGEST_NAME {
        return title.to_owned();
    }
    let start: String = title.chars().take(LONGEST_NAME - 1).collect();
    format!("{}…", start.trim_end())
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
    /// The dock with this id was removed.
    Gone(String),
    /// Some window came or went.
    Windows,
}

/// Every window there is, as last told.
type Windows = Arc<Mutex<Vec<AppWindow>>>;

/// The thread that fetches icons, and knows which items' apps are running.
pub struct Docks {
    jobs: Option<SyncSender<Job>>,
    pub answers: Answers,
    pub running: Running,
    open: Windows,
    /// While a dock is shown.
    watcher: Option<app_windows::Watcher>,
    /// The window last on its way, and what ends that at once.
    moving: Option<(isize, Weak<AtomicBool>)>,
}

impl Docks {
    /// Starts it; it publishes on `bus` and keeps icons under `data`.
    /// Without a thread a dock shows letters, logged.
    pub fn start(bus: Arc<Bus>, data: &Path) -> Self {
        let answers = Answers::default();
        let (tx, rx) = sync_channel(QUEUE);
        let (running, open) = (Running::default(), Windows::default());
        let told = Arc::clone(&answers);
        let (runs, all) = (Arc::clone(&running), Arc::clone(&open));
        let cache = data.join(CACHE);
        let jobs = std::thread::Builder::new()
            .name("dock".into())
            .spawn(move || serve(&rx, &bus, &cache, &told, &all, &runs))
            .map_err(|e| {
                tracing::error!(target: "render", "the dock's thread could not start: {e}; it has no icons");
            })
            .ok()
            .map(|_| tx);
        Self {
            jobs,
            answers,
            running,
            open,
            watcher: None,
            moving: None,
        }
    }

    /// Follows the windows of apps, or no longer.
    pub fn watch(&mut self, on: bool) {
        if !on {
            self.watcher = None;
            return;
        }
        let Some(jobs) = self.jobs.clone().filter(|_| self.watcher.is_none()) else {
            return;
        };
        let open = Arc::clone(&self.open);
        let started = app_windows::Watcher::start(move |all| {
            *open.lock().unwrap_or_else(PoisonError::into_inner) = all;
            // With the queue full a job is still to come, and each one looks.
            let _ = jobs.try_send(Job::Windows);
        });
        match started {
            Ok(watcher) => self.watcher = Some(watcher),
            Err(e) => {
                tracing::error!(target: "error", "the dock can't tell which apps are running: {e}");
            }
        }
    }

    /// Ends the effect that still plays, if one does: whether it was the
    /// window `window`'s.
    pub fn end_effect(&mut self, window: isize) -> bool {
        let Some((moving, cut)) = self.moving.take() else {
            return false;
        };
        let Some(cut) = cut.upgrade() else {
            return false;
        };
        cut.store(true, Ordering::Relaxed);
        moving == window
    }

    /// Minimises the window `window` of `item`'s app into the icon at
    /// `spot`, on the screen, or lets it out of there, on a thread of its own.
    pub fn move_window(
        &mut self,
        item: Item,
        window: isize,
        minimise: bool,
        spot: Spot,
        dock: &Dock,
    ) {
        let cut = Arc::new(AtomicBool::new(false));
        self.moving = Some((window, Arc::downgrade(&cut)));
        let told = Arc::clone(&self.answers);
        let (effect, length) = (dock.window_effect, dock.window_time);
        let started = std::thread::Builder::new()
            .name("window-effect".into())
            .spawn(move || {
                let seen = |t, [x, y, w, h]: Place| seen(effect.at(t, Area { x, y, w, h }, spot.icon, spot.edge));
                match window_effect::show_or_minimise(window, minimise, length, spot.accent, &cut, seen) {
                    Ok(how) => tracing::info!(target: "activity", "dock: {item:?} {how:?}"),
                    // Closed meanwhile.
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                    Err(e) => {
                        let code = e.raw_os_error();
                        tracing::error!(target: "error", "dock: {item:?} did not come forward ({code:?})");
                        answer(&told, Answer::Notice(not_let("move", &item)));
                    }
                }
            });
        if let Err(e) = started {
            tracing::error!(target: "error", "the window stays where it is, no thread could start: {e}");
        }
    }

    /// The dock `id` was removed.
    pub fn forget(&self, id: &str) {
        self.ask(Job::Gone(id.to_owned()));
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

/// A dock as it is shown: each item with what is drawn of it and how its
/// windows are known.
type Shows = Vec<(Item, DockRow, Option<Program>)>;

fn serve(
    jobs: &Receiver<Job>,
    bus: &Bus,
    cache: &Path,
    answers: &Answers,
    open: &Windows,
    running: &Running,
) {
    start_again_if_full(cache);
    let mut icons = Icons::new();
    let mut shown: HashMap<String, Shows> = HashMap::new();
    while let Ok(job) = jobs.recv() {
        match job {
            Job::First(id) => answer(answers, Answer::First(id, first_items())),
            Job::Show { id, items, side } => {
                // Its letters at once, so a slow disk leaves no gap.
                if !matches!(bus.get(&key(&id)), Some(Value::Table(_))) {
                    let letters = items.iter().map(|item| row(item, |_| None));
                    bus.publish(vec![(key(&id), zenith_render::dock_rows(letters))]);
                }
                let shows = items.into_iter().map(|item| {
                    let row = row(&item, |item| icon(item, side, cache, &mut icons));
                    let program = Program::of(&item);
                    (item, row, program)
                });
                shown.insert(id, shows.collect());
            }
            Job::Gone(id) => drop(shown.remove(&id)),
            Job::Windows => {}
        }
        let open = open.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let now = count_windows(&mut shown, &open);
        *running.lock().unwrap_or_else(PoisonError::into_inner) = now;
        // The bus passes on only what is not as it was.
        let docks = shown.iter().map(|(id, shows)| {
            let rows = shows.iter().map(|(_, row, _)| row.clone());
            (key(id), zenith_render::dock_rows(rows))
        });
        bus.publish(docks.collect());
    }
}

fn row(item: &Item, icon: impl FnOnce(&Item) -> Option<Value>) -> DockRow {
    let gone = item.path().is_some_and(|path| !path.exists());
    DockRow {
        label: item.label.as_str().into(),
        separator: item.kind == Kind::Separator,
        icon: if gone { None } else { icon(item) },
        gone,
        windows: 0,
    }
}

/// The icon of the item at the place `at` of the published `items`.
pub fn icon_of(items: &Value, at: usize) -> Option<Arc<ImageRef>> {
    let Value::Table(table) = items else {
        return None;
    };
    match table.rows.get(at)?.get(table.column("icon")?)? {
        Value::Image(icon) => Some(Arc::clone(icon)),
        _ => None,
    }
}

/// Gives every item the number of its windows in `open`: every app, and
/// which those are.
fn count_windows(shown: &mut HashMap<String, Shows>, open: &[AppWindow]) -> HashMap<String, Open> {
    let mut running = HashMap::new();
    for (item, row, program) in shown.values_mut().flatten() {
        let Some(program) = program else {
            continue;
        };
        let its = open.iter().filter(|window| program.has(window));
        let windows: Vec<isize> = its.map(|window| window.handle).collect();
        row.windows = windows.len();
        if let Some(identity) = item.identity() {
            let program = program.clone();
            running.insert(identity, Open { program, windows });
        }
    }
    running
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

/// Asks the user, then ends every process of `item`'s app, on a thread of
/// its own.
pub fn force_close(item: Item, app: Program, answers: &Answers) {
    let told = Arc::clone(answers);
    let started = std::thread::Builder::new()
        .name("force-close".into())
        .spawn(move || {
            let its = |program: &str, id: &str| app.ends(program, id);
            let running = app_windows::running(its);
            if running.is_empty() || !widget::ask(&force_question(&item.label, &running)) {
                return;
            }
            let left = app_windows::end(its);
            if left == 0 {
                tracing::info!(target: "activity", "dock: {item:?} forced to close");
                return;
            }
            tracing::error!(target: "error", "dock: {item:?} did not close: {left} of its processes are there");
            answer(&told, Answer::Notice(format!(
                "{} is still running. It may be running as administrator, or start itself again.",
                item.label
            )));
        });
    if let Err(e) = started {
        tracing::error!(target: "error", "the dock can't close anything, no thread could start: {e}");
    }
}

/// What is asked before the processes of the programs `running` are ended.
fn force_question(label: &str, running: &[String]) -> String {
    let mut files: Vec<&str> = running
        .iter()
        .filter_map(|program| program.rsplit(MAIN_SEPARATOR).next())
        .collect();
    files.sort_unstable();
    files.dedup();
    let files = files.join(", ");
    let what = match running.len() {
        1 => files,
        n => format!("{files} ({n} processes)"),
    };
    format!(
        "Force {label} to close?\n\nThis ends {what} at once, in the system tray too. Anything not saved in it is lost."
    )
}

/// An effect's moment as what draws it takes it.
fn seen(moment: Moment) -> Seen {
    let place = |a: Area| [a.x, a.y, a.w, a.h];
    let pieces = moment.pieces.into_iter().map(|piece| window_effect::Piece {
        part: place(piece.part),
        at: place(piece.at),
        alpha: piece.alpha,
    });
    Seen {
        pieces: pieces.collect(),
        line: moment.line.map(place),
    }
}

/// Why a window of `item`'s app did not do what was asked.
pub fn not_let(what: &str, item: &Item) -> String {
    format!(
        "Windows does not let Zenith {what} the window of {}. It may be running as administrator.",
        item.label
    )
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

    fn window(handle: isize, program: &str, app_id: &str) -> AppWindow {
        AppWindow {
            handle,
            program: program.into(),
            app_id: app_id.into(),
        }
    }

    #[test]
    fn a_window_is_an_items_by_its_program_its_store_name_or_its_updater() {
        let app = |target: &str, args: &str| {
            let mut item = Item::new(Kind::App, target, "App");
            item.args = args.into();
            Program::of(&item).unwrap()
        };
        let plain = app(r"C:\Apps\Édit.exe", "--new");
        assert!(plain.has(&window(1, r"c:\apps\édit.EXE", "")));
        assert!(!plain.has(&window(1, r"C:\Other\Édit.exe", "")));
        // What Windows would not say is nobody's.
        assert!(!plain.has(&window(1, "", "")));
        let store = app(r"shell:AppsFolder\Some.App_x!App", "");
        assert!(store.has(&window(1, r"C:\Windows\Frame.exe", "some.app_X!app")));
        assert!(!store.has(&window(1, r"C:\Windows\Frame.exe", "")));
        let chat = app(r"C:\Chat\Update.exe", "--processStart \"Chat.exe\"");
        assert!(chat.has(&window(1, r"C:\Chat\app-1.2\Chat.exe", "")));
        assert!(!chat.has(&window(1, r"C:\Chat\app-1.2\Other.exe", "")));
        assert!(!chat.has(&window(1, r"C:\Chatter\Chat.exe", "")));
        // A shortcut that is not there, and what is no app.
        let gone = Item::new(Kind::App, r"C:\no such\a.lnk", "Gone");
        assert_eq!(Program::of(&gone), None);
        let folder = Item::new(Kind::Folder, r"C:\Apps", "Apps");
        assert_eq!(Program::of(&folder), None);
    }

    #[test]
    fn a_web_apps_windows_are_not_its_browsers() {
        const CHROME: &str = r"C:\Google\chrome.exe";
        let app = |target: &str, args: &str| {
            let mut item = Item::new(Kind::App, target, "App");
            item.args = args.into();
            Program::of(&item).unwrap()
        };
        let mail = window(1, CHROME, "Chrome._crx_abcd");
        let browser = window(2, CHROME, "Chrome");
        let by_id = app(r"shell:AppsFolder\Chrome._crx_abcd", "");
        let by_args = app(
            r"C:\Google\chrome_proxy.exe",
            "--profile-directory=Default --app-id=abcd",
        );
        for item in [by_id, by_args] {
            assert!(item.has(&mail) && !item.has(&browser));
        }
        let chrome = app(CHROME, "");
        assert!(chrome.has(&browser) && !chrome.has(&mail));
        // The same site as an app of Edge is another app.
        let edge = app(r"C:\Edge\msedge_proxy.exe", "--app-id=abcd");
        assert!(!edge.has(&mail));
        assert!(edge.has(&window(3, r"C:\Edge\msedge.exe", "MSEdge._crx_abcd")));
    }

    #[test]
    fn a_command_is_a_shell_name_or_a_programs_own_address() {
        let command = |target: &str| item(&[("kind", "command"), ("target", target)]);
        for target in [
            "shell:Downloads",
            "shell:::{20D04FE0-3AEA-1069-A2D8-08002B30309D}",
            "ms-settings:display",
            "ms-settings:",
            "steam://rungameid/10",
        ] {
            assert!(command(target).is_ok(), "{target}");
        }
        for target in [
            "",
            "shell:",
            "notepad",
            r"C:\a.exe",
            "https://example.com",
            "file:///C:/a.exe",
            "javascript:alert(1)",
            r"shell:AppsFolder\Some.App_x!App",
            "ms-settings:\"x\"",
        ] {
            assert!(command(target).is_err(), "{target}");
        }
        let settings = command("ms-settings:display").unwrap();
        assert_eq!(settings.pictured().as_deref(), Some(WINDOWS_SETTINGS));
        // A pack's asks once, like anything else that opens.
        assert!(settings.identity().is_some());
        assert_eq!(command("shell:Downloads").unwrap().label, "Downloads");
        let tool = r"shell:AppsFolder\{6D809377-6AF0-444B-8957-A3773F02200E}\Notepad++\a b.exe";
        assert!(item(&[("kind", "app"), ("target", tool)]).is_ok());
    }

    #[test]
    fn a_click_on_a_running_app_knows_its_windows() {
        let docks = Docks::start(Arc::new(Bus::new(Box::new(|| true))), Path::new(""));
        let shared = Shared::new(Arc::clone(&docks.running));
        let app = Item::new(Kind::App, r"C:\a.exe", "A");
        let file = Item::new(Kind::File, r"C:\a.exe", "The file");
        *shared.items.borrow_mut() = vec![app.clone(), file.clone()];
        let shows = [app, file].map(|item| {
            let program = Program::of(&item);
            (item, DockRow::default(), program)
        });
        let mut shown = HashMap::from([("dock".to_owned(), Vec::from(shows))]);
        let open = [window(7, r"C:\a.exe", ""), window(8, r"C:\b.exe", "")];
        *docks.running.lock().unwrap() = count_windows(&mut shown, &open);
        assert_eq!(shown["dock"][0].1.windows, 1);
        assert_eq!(shown["dock"][1].1.windows, 0);
        shared.pick(Some(0));
        assert_eq!(shared.windows(), [7]);
        let titles = shared.titles();
        assert_eq!(titles[0], "Open New Instance");
        let at = titles.iter().position(|t| t == "Close Window").unwrap();
        assert_eq!(shared.command(at), Some(Command::Close));
        // The menu stays as it was opened, whatever closes meanwhile.
        docks.running.lock().unwrap().clear();
        assert_eq!(shared.command(at), Some(Command::Close));
        *docks.running.lock().unwrap() = count_windows(&mut shown, &open);
        assert_eq!(shared.list(), None);
        assert_eq!(shared.command(CLICK), Some(Command::Click));
        assert_eq!(shared.command(NEW), Some(Command::Open));
        assert_eq!(shared.command(LISTED), None);
        // The file itself is not running.
        shared.pick(Some(1));
        assert!(shared.windows().is_empty());
        assert_eq!(shared.titles()[0], "Open");
        assert!(!shared.commands().contains(&Command::Close));
        // Two windows are for the user to choose from.
        let both = [window(7, r"C:\a.exe", ""), window(8, r"C:\A.exe", "")];
        *docks.running.lock().unwrap() = count_windows(&mut shown, &both);
        shared.pick(Some(0));
        assert_eq!(shared.list().map(|names| names.len()), Some(2));
        assert!(shared.titles().contains(&"Close All Windows".to_owned()));
        assert_eq!(shared.command(LISTED + 1), Some(Command::Show(8)));
        assert_eq!(shared.command(LISTED + 2), None);
    }

    #[test]
    fn only_an_apps_own_processes_are_forced_to_close() {
        let app = |target: &str, args: &str| {
            let mut item = Item::new(Kind::App, target, "App");
            item.args = args.into();
            Program::of(&item).unwrap()
        };
        let chat = app(r"C:\Chat\chat.exe", "");
        assert!(chat.ends(r"C:\chat\Chat.exe", ""));
        assert!(!chat.ends(r"C:\Other\chat.exe", ""));
        assert!(!chat.ends("", ""));
        // The desktop is Explorer's, and Zenith is ended from its tray icon.
        let explorer = r"C:\Windows\explorer.exe";
        assert!(app(explorer, "").is(explorer, "") && !app(explorer, "").ends(explorer, ""));
        let own = std::env::current_exe().unwrap().display().to_string();
        assert!(app(&own, "").is(&own, "") && !app(&own, "").ends(&own, ""));
        // A web app lives in its browser's processes, which are not its own.
        let mail = app(r"C:\Google\chrome_proxy.exe", "--app-id=abcd");
        assert!(!mail.ends(r"C:\Google\chrome.exe", ""));
    }

    #[test]
    fn a_forced_close_says_what_it_ends() {
        let programs = [r"C:\a\Chat.exe", r"C:\a\Chat.exe"].map(String::from);
        let one = force_question("Chat", &programs[..1]);
        assert!(one.contains("This ends Chat.exe at once"), "{one}");
        let two = force_question("Chat", &programs);
        assert!(two.contains("Chat.exe (2 processes)"), "{two}");
    }

    #[test]
    fn a_window_in_the_list_has_a_name_of_one_short_line() {
        assert_eq!(short_name(" a\tb\n", "App"), "a b");
        assert_eq!(short_name("", "App"), "App");
        let long = short_name(&"é".repeat(200), "App");
        assert_eq!(long.chars().count(), LONGEST_NAME);
        assert!(long.ends_with('…'));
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
        let rows = zenith_render::dock_rows([
            DockRow::default(),
            DockRow {
                icon: Some(first.clone()),
                ..DockRow::default()
            },
        ]);
        assert!(icon_of(&rows, 0).is_none() && icon_of(&rows, 2).is_none());
        assert_eq!(icon_of(&rows, 1).map(Value::Image), Some(first.clone()));
        assert!(matches!((first, again), (Value::Image(a), Value::Image(b))
            if (a.width(), a.height()) == (b.width(), b.height())));
        assert_ne!(stamp("a", None, 32), stamp("a", None, 48));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
