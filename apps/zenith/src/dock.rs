//! What is on a dock (docs/specs/dock.md): its items read and checked, the
//! first ones copied from the taskbar, their icons fetched on a thread of
//! its own, and what a click on one opens.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{MAIN_SEPARATOR, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, SyncSender, channel, sync_channel};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, Instant, SystemTime};

use zenith_core::bus::Bus;
use zenith_core::value::{ImageRef, Key, Value};
use zenith_core::widget::{Setting, Settings};
use zenith_platform_win::app_windows::{self, AppWindow};
use zenith_platform_win::apps::{AppKind, InstalledApp};
use zenith_platform_win::shell::{self, Launch, Launched};
use zenith_platform_win::widget::{PxRect, WidgetKey};
use zenith_platform_win::window_effect::{Place, Seen};
use zenith_platform_win::{apps, dialog, icons, image, widget, window_effect};
use zenith_render::icon_look::{self, Inks, Look};
use zenith_render::window_effect::{Area, Moment};
use zenith_render::{Definition, Dock, DockRow, Edge, Fonts, Spread, Theme};

use crate::folder::{Arrivals, Has, Listing, Order};
use crate::icon_packs::{self, Packs};

/// What the key of a dock's items starts with: `dock.items` in a
/// definition, which is its instance's own.
pub const PREFIX: &str = "dock.";
/// Where fetched icons are kept, in the data folder.
const CACHE: &str = "cache/icons";
/// Where the user's own icons are kept, in the data folder.
const ICONS: &str = "icons";
/// More icons than this and the cache starts again.
const MAX_CACHED: usize = 500;
/// The most items on one dock.
pub const MAX_ITEMS: usize = 60;
/// How long the Dock offers to put back what was taken off it.
const OFFERED: Duration = Duration::from_secs(8);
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
    /// The user's own icon: its file's name in `icons/`, or nothing.
    pub icon: String,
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
            icon: String::new(),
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
            icon: Some(text("icon"))
                .filter(|name| is_kept_icon(name))
                .unwrap_or_default(),
        };
        // One line each: what is asked about is what is opened.
        let all = [&item.target, &item.args, &item.folder, &item.label];
        if all.iter().any(|t| t.contains(|c: char| c.is_control())) {
            return Err(format!("an item of kind {name} has a line break in it"));
        }
        // Signs that show what follows them in another order.
        let turned = |c: char| matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
        if all[..3].iter().any(|t| t.contains(turned)) {
            return Err(format!("an item of kind {name} hides what it opens"));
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
            ("icon", &self.icon),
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
    path.is_absolute()
        && !target.starts_with(r"\\.\")
        && !target.starts_with(r"\\?\")
        // No name has one, and it would end the quotes a path is put in.
        && !target.contains('"')
}

/// The name of a file that [`keep_icon`] made, never a way to another one.
fn is_kept_icon(name: &str) -> bool {
    let hash = name.strip_suffix(".png");
    hash.is_some_and(|hash| {
        let small = |b: u8| b.is_ascii_digit() || (b'a'..=b'f').contains(&b);
        hash.len() == 16 && hash.bytes().all(small)
    })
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

/// An item that was taken off a dock.
#[derive(Clone, Debug, PartialEq)]
pub struct Removed {
    /// Its place in the list, and what was there.
    at: usize,
    entry: Setting,
    label: String,
    when: Instant,
}

/// `items` of `settings` without the one shown `at`th, and that one. One
/// that can't be read is not shown, and stays.
pub fn without(settings: &Settings, at: usize) -> Option<(Setting, Removed)> {
    let Some(Setting::List(list)) = settings.get("items") else {
        return None;
    };
    let mut shown = list
        .iter()
        .enumerate()
        .filter(|(_, i)| Item::read(i).is_ok());
    let (gone, _) = shown.nth(at)?;
    let mut list = list.clone();
    let entry = list.remove(gone);
    let removed = Removed {
        at: gone,
        label: Item::read(&entry).ok()?.label,
        entry,
        when: Instant::now(),
    };
    Some((Setting::List(list), removed))
}

/// `items` of `settings` with `removed` where it was, if there is room.
pub fn put_back(settings: &Settings, removed: &Removed) -> Option<Setting> {
    let mut list = match settings.get("items") {
        Some(Setting::List(list)) => list.clone(),
        _ => Vec::new(),
    };
    if list.len() >= MAX_ITEMS {
        return None;
    }
    list.insert(removed.at.min(list.len()), removed.entry.clone());
    Some(Setting::List(list))
}

/// `items` of `settings` with as many of `new` as there is room for before
/// the one shown at `place`, and how many that is.
pub fn with_dropped(settings: &Settings, place: usize, new: &[Item]) -> (Setting, usize) {
    let mut list = match settings.get("items") {
        Some(Setting::List(list)) => list.clone(),
        _ => Vec::new(),
    };
    let mut shown = (0..list.len()).filter(|n| Item::read(&list[*n]).is_ok());
    let at = shown.nth(place).unwrap_or(list.len());
    let fit = new.len().min(MAX_ITEMS.saturating_sub(list.len()));
    list.splice(at..at, new[..fit].iter().map(Item::setting));
    (Setting::List(list), fit)
}

/// What a file or a folder dropped on a dock becomes. A shortcut stays one,
/// with its arguments and its icon, but for one to a folder: that is the
/// folder.
fn item_of_file(path: &Path) -> Option<Item> {
    let link = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("lnk"));
    let folder = link
        .then(|| shell::shortcut(path))
        .flatten()
        .filter(|opens| Path::new(&opens.target).is_dir());
    let target = folder.map_or_else(|| path.to_str().map(str::to_owned), |f| Some(f.target))?;
    let named = kind_of_path(&target);
    let kind = KINDS.iter().find(|(name, _)| *name == named)?.1;
    let label = Item::new(kind, &target, "").own_label();
    // Held to what an item may be, like any other.
    Item::read(&Item::new(kind, &target, &label).setting()).ok()
}

/// `items` of `settings` with `icon` on the first that is `item`, or its
/// app's own again if that is empty.
pub fn with_icon(settings: &Settings, item: &Item, icon: &str) -> Option<Setting> {
    let Some(Setting::List(list)) = settings.get("items") else {
        return None;
    };
    let mut list = list.clone();
    let its = |entry: &&mut Setting| Item::read(entry).is_ok_and(|read| read == *item);
    let entry = list.iter_mut().find(its)?;
    let Setting::Table(table) = entry else {
        return None;
    };
    if icon.is_empty() {
        table.remove("icon");
    } else {
        table.insert("icon".into(), Setting::Text(icon.into()));
    }
    Some(Setting::List(list))
}

/// `items` of `settings` with the first that is `item` opening what `now`
/// does, by its name.
pub fn with_target(settings: &Settings, item: &Item, now: &Item) -> Option<Setting> {
    let Some(Setting::List(list)) = settings.get("items") else {
        return None;
    };
    let mut list = list.clone();
    let its = |entry: &&mut Setting| Item::read(entry).is_ok_and(|read| read == *item);
    let Setting::Table(table) = list.iter_mut().find(its)? else {
        return None;
    };
    table.insert("target".into(), Setting::Text(now.target.clone()));
    table.insert("label".into(), Setting::Text(now.label.clone()));
    Some(Setting::List(list))
}

/// The family of the Store package `target` is a file of, as in
/// `...\WindowsApps\<name>_<version>_<processor>_<resource>_<publisher>\...`:
/// its name and publisher, which stay when an update moves it.
fn package_family(target: &str) -> Option<String> {
    let mut folders = target.split('\\');
    folders.find(|folder| folder.eq_ignore_ascii_case("WindowsApps"))?;
    let parts: Vec<&str> = folders.next()?.split('_').collect();
    let [name, version, _, _, publisher] = parts[..] else {
        return None;
    };
    let numbered = version.split('.').all(|n| n.parse::<u32>().is_ok());
    (numbered && !name.is_empty() && !publisher.is_empty()).then(|| format!("{name}_{publisher}"))
}

/// `item`, if it is a file of a Store app, by the name Windows keeps for
/// that app; `None` too when its package has several, or is not in `apps`.
fn by_store_name(item: &Item, apps: &[InstalledApp]) -> Option<Item> {
    if item.kind != Kind::App || !item.args.is_empty() {
        return None;
    }
    let family = package_family(&item.target)?;
    let mut its = apps.iter().filter(|app| {
        let id = app.id.split_once('!');
        app.kind == AppKind::Store && id.is_some_and(|(of, _)| of.eq_ignore_ascii_case(&family))
    });
    let (Some(app), None) = (its.next(), its.next()) else {
        return None;
    };
    let target = format!("{}{}", apps::FOLDER, app.id);
    if !is_store_app(&target) {
        return None;
    }
    let named = item.label != item.own_label();
    Some(Item {
        target,
        label: if named { &item.label } else { &app.name }.clone(),
        ..item.clone()
    })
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
/// And a click on Undo Remove over the bar.
pub const UNDO: usize = 102;
pub const LISTED: usize = 200;
/// The longest a window's name is in that list.
const LONGEST_NAME: usize = 80;

/// What can be done with an item: first what its menu has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Open,
    OpenAsAdministrator,
    ShowInFolder,
    /// The user picks a picture for it.
    ChangeIcon,
    /// Its app's own icon again.
    ResetIcon,
    /// Its windows asked to close.
    Close,
    /// Its processes ended, with a window or without.
    ForceClose,
    Remove,
    /// An app that is there only because it runs is the user's from now on.
    Keep,
    /// The one last taken off, back where it was.
    Undo,
    /// The folder in File Explorer, however it is shown otherwise.
    OpenInExplorer,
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
            Self::ChangeIcon => "Change Icon...",
            Self::ResetIcon => "Reset Icon",
            Self::Close if windows > 1 => "Close All Windows",
            Self::Close => "Close Window",
            Self::ForceClose => "Force Close...",
            Self::Remove => "Remove from Dock",
            Self::Keep => "Keep on Dock",
            Self::Undo => "Undo Remove",
            Self::OpenInExplorer => "Open in File Explorer",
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
    /// How many of them are the user's; after those come a separator and the
    /// apps that only run.
    pub own: Cell<usize>,
    pub extras: RefCell<Vec<Item>>,
    /// The item last clicked, or under the menu, as it was then: an app that
    /// only runs may be gone, and another in its place.
    picked: RefCell<Option<(usize, Item)>>,
    running: Running,
    /// The windows the list has that is or was last open.
    listed: RefCell<Vec<isize>>,
    /// What the menu has that is or was last open.
    menu: RefCell<Vec<Command>>,
    /// Where the item last clicked is.
    pub spot: Cell<Option<Spot>>,
    /// The point next to the item the pointer was last on, on the side away
    /// from the screen's edge, in pixels of the dock's window.
    pub beside: Cell<Option<((f32, f32), Edge)>>,
    /// A window is over its place: one that hides then does.
    pub covered: Cell<bool>,
    /// A folder or the windows of an app are open at it: it stays.
    pub held: Cell<bool>,
    /// What was last taken off it.
    pub removed: RefCell<Option<Removed>>,
    /// The thread that makes its icons.
    maker: Option<Maker>,
    id: String,
    /// The dock as its settings have it and an icon's side in pixels, once
    /// it is shown.
    shown: RefCell<Option<(Dock, u32)>>,
    /// What it is drawn in, once it was drawn.
    theme: Cell<Option<Theme>>,
}

impl Shared {
    /// Shows its items as `dock` has them, with icons `side` pixels square.
    pub fn show(&self, dock: Dock, side: u32) {
        self.shown.replace(Some((dock, side)));
        self.make(Job::Show);
    }

    /// It is drawn in `theme`: a look in other colours is made again.
    pub fn drawn_in(&self, theme: &Theme) {
        if self.theme.replace(Some(*theme)) == Some(*theme) {
            return;
        }
        let shown = self.shown.borrow();
        if shown.as_ref().is_some_and(|(dock, _)| dock.look.is_some()) {
            drop(shown);
            self.make(Job::Recolour);
        }
    }

    fn make(&self, job: Job) {
        let shown = self.shown.borrow();
        let (Some(maker), Some((dock, side))) = (&self.maker, &*shown) else {
            return;
        };
        let style = match (dock.look, self.theme.get()) {
            (None, _) => None,
            (Some(look), Some(theme)) => Some(Style {
                look,
                inks: dock.inks(&theme).of(look),
                theme,
            }),
            // Asked for again once its colours are known.
            (Some(_), None) => return,
        };
        let show = Show {
            items: self.items.borrow().clone(),
            own: self.own.get(),
            side: *side,
            style,
            pack: dock.pack.clone(),
            running: dock.running,
        };
        maker.show(&self.id, show, job);
    }

    /// What it is drawn in.
    pub fn theme(&self) -> Option<Theme> {
        self.theme.get()
    }

    /// The words of the offer over its bar, and how long it still stands.
    pub fn offer(&self) -> Option<(String, Duration)> {
        let removed = self.removed.borrow();
        let removed = removed.as_ref()?;
        let left = OFFERED.checked_sub(removed.when.elapsed())?;
        (!left.is_zero()).then(|| (undo_title(removed), left))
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
        let (windows, names) = self.several()?;
        self.listed.replace(windows);
        Some(names)
    }

    /// The picked item's windows and their names, if there are several.
    pub fn several(&self) -> Option<(Vec<isize>, Vec<String>)> {
        let windows = self.windows();
        if windows.len() < 2 {
            return None;
        }
        let label = self.picked()?.1.label;
        let names = windows
            .iter()
            .map(|window| short_name(&app_windows::title(*window), &label))
            .collect();
        Some((windows, names))
    }

    /// What the content's command `n` asks for.
    pub fn command(&self, n: usize) -> Option<Command> {
        match n {
            CLICK => Some(Command::Click),
            NEW => Some(Command::Open),
            UNDO => Some(Command::Undo),
            LISTED.. => {
                let listed = self.listed.borrow();
                listed.get(n - LISTED).copied().map(Command::Show)
            }
            _ => self.menu.borrow().get(n).copied(),
        }
    }

    pub fn pick(&self, item: Option<usize>) {
        let items = self.items.borrow();
        let picked = item.and_then(|n| Some((n, items.get(n)?.clone())));
        self.picked.replace(picked);
    }

    /// Has `own` on it, and after them the apps that only run, if it is to
    /// show those.
    pub fn fill(&self, own: Vec<Item>, running: bool) {
        let mut items = own;
        self.own.set(items.len());
        if !running {
            self.extras.borrow_mut().clear();
        }
        let extras = self.extras.borrow();
        if !extras.is_empty() {
            if items
                .last()
                .is_some_and(|item| item.kind != Kind::Separator)
            {
                items.push(Item::new(Kind::Separator, "", ""));
            }
            items.extend(extras.iter().cloned());
        }
        drop(extras);
        self.items.replace(items);
    }

    /// The app at the place `at`, if it is there only because it runs.
    pub fn extra(&self, at: usize) -> Option<Item> {
        let items = self.items.borrow();
        let item = items.get(at).filter(|_| at >= self.own.get())?;
        (item.kind == Kind::App).then(|| item.clone())
    }

    /// Its place, and the item.
    pub fn picked(&self) -> Option<(usize, Item)> {
        self.picked.borrow().clone()
    }

    /// What can be done with the picked item, in its menu's order.
    fn commands(&self) -> Vec<Command> {
        let undo = self.removed.borrow().is_some().then_some(Command::Undo);
        let of_user =
            |(at, item): &(usize, Item)| *at < self.own.get() || item.kind != Kind::Separator;
        let Some((at, item)) = self.picked().filter(of_user) else {
            return undo.into_iter().collect();
        };
        let extra = at >= self.own.get();
        let mut all = vec![Command::Open];
        if item.kind == Kind::Folder {
            all.push(Command::OpenInExplorer);
        }
        if item.kind == Kind::App && item.path().is_some() {
            all.push(Command::OpenAsAdministrator);
        }
        if item.path().is_some() {
            all.push(Command::ShowInFolder);
        }
        if item.kind != Kind::Separator && !extra {
            all.push(Command::ChangeIcon);
        }
        if !item.icon.is_empty() {
            all.push(Command::ResetIcon);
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
        all.push(if extra {
            Command::Keep
        } else {
            Command::Remove
        });
        all.extend(undo);
        all
    }

    /// The picked item's menu, which [`Shared::command`] goes by from now on.
    pub fn titles(&self) -> Vec<String> {
        let windows = self.windows().len();
        let all = self.commands();
        let title = |command: &Command| match (command, &*self.removed.borrow()) {
            (Command::Undo, Some(removed)) => undo_title(removed),
            _ => command.title(windows).to_owned(),
        };
        let titles = all.iter().map(title).collect();
        self.menu.replace(all);
        titles
    }
}

fn undo_title(removed: &Removed) -> String {
    format!("Undo Remove {}", removed.label)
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
    /// This item of the dock with this id is better known as the second.
    Known(String, Item, Item),
    /// The apps that run and are not on the dock with this id.
    Extras(String, Vec<Item>),
    /// Some window is somewhere else, or there is another.
    Places,
    /// There are other icon packs than before.
    Packs,
    /// The user's own icon for this item of the dock with this id.
    Icon(String, Item, String),
    /// These were dropped on the dock with this id before the item at this
    /// place, and so many more that can't be items.
    Dropped(String, usize, Vec<Item>, usize),
    /// This folder on the dock with this id was read.
    Folder(String, Item, Arc<Listing>, Spread),
    /// Some of its icons, or of the pictures of an app's windows, are there.
    FolderIcons,
    /// In the view with this key, the pointer rests on this entry, there in
    /// the window; or on none any more.
    Rests(WidgetKey, Option<(usize, (i32, i32))>),
    /// The larger picture of this entry of that view, if there is one.
    Larger(WidgetKey, usize, Option<Arc<ImageRef>>),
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
    /// Some dock is to be shown: [`Wanted`] has which.
    Show,
    /// The same, in other colours only.
    Recolour,
    /// The dock with this id was removed.
    Gone(String),
    /// Some window came or went.
    Windows,
    /// To look which icon packs there are.
    Packs,
}

/// Every window there is, as last told.
type Windows = Arc<Mutex<Vec<AppWindow>>>;

/// A dock as it is to be shown.
struct Show {
    items: Vec<Item>,
    /// How many of them are the user's.
    own: usize,
    /// An icon's side in pixels.
    side: u32,
    /// `None` shows the apps' own icons.
    style: Option<Style>,
    /// The icon pack's name; empty for none.
    pack: String,
    /// Apps that run and are not on it are to be shown too.
    running: bool,
}

/// Raised when a look is drawn in another way, so that none is taken from
/// the cache as it was before.
const DRAWN_AS: u32 = 2;

/// How long its colours stay as they are before a dock's icons are made
/// again in them.
const COLOUR_QUIET: Duration = Duration::from_millis(200);

/// The look a dock's icons are drawn in.
#[derive(Clone, Copy)]
struct Style {
    look: Look,
    inks: Inks,
    /// For a letter in place of an icon.
    theme: Theme,
}

/// The docks still to be shown, by id. Only the last word on each counts,
/// so a colour that is dragged along is not made at every step.
type Wanted = Arc<Mutex<HashMap<String, Show>>>;

#[derive(Clone)]
struct Maker {
    jobs: SyncSender<Job>,
    wanted: Wanted,
}

impl Maker {
    fn show(&self, id: &str, show: Show, job: Job) {
        let mut wanted = self.wanted.lock().unwrap_or_else(PoisonError::into_inner);
        wanted.insert(id.to_owned(), show);
        drop(wanted);
        // With the queue full a job is still to come, and each one looks.
        let _ = self.jobs.try_send(job);
    }
}

/// The thread that fetches icons, and knows which items' apps are running.
pub struct Docks {
    maker: Option<Maker>,
    data: PathBuf,
    pub answers: Answers,
    running: Running,
    open: Windows,
    /// While a dock is shown, and whether it follows where windows are.
    watcher: Option<(app_windows::Watcher, bool)>,
    /// The icon packs there are.
    pub packs: Arc<Mutex<Vec<String>>>,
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
        let wanted = Wanted::default();
        let (data, waiting) = (data.to_owned(), Arc::clone(&wanted));
        let folder = data.clone();
        let packs = Arc::<Mutex<Vec<String>>>::default();
        let there = Arc::clone(&packs);
        let maker = std::thread::Builder::new()
            .name("dock".into())
            .spawn(move || {
                let to = To { bus: &bus, answers: &told, running: &runs, packs: &there };
                serve(&rx, &waiting, &folder, &all, &to);
            })
            .map_err(|e| {
                tracing::error!(target: "render", "the dock's thread could not start: {e}; it has no icons");
            })
            .ok()
            .map(|_| Maker { jobs: tx, wanted });
        Self {
            maker,
            data,
            answers,
            running,
            open,
            watcher: None,
            packs,
            moving: None,
        }
    }

    /// What the dock `id`'s content and the host both know of it.
    pub fn shared(&self, id: &str) -> Shared {
        Shared {
            running: Arc::clone(&self.running),
            maker: self.maker.clone(),
            id: id.to_owned(),
            ..Shared::default()
        }
    }

    /// Lets the user pick a picture for `item` of the dock `id`;
    /// [`Answer::Icon`] has it.
    pub fn change_icon(&self, id: &str, item: Item) {
        let (id, answers) = (id.to_owned(), Arc::clone(&self.answers));
        let folder = self.data.join(ICONS);
        dialog::pick_icon(move |chosen| {
            let Some(chosen) = chosen else {
                return;
            };
            match keep_icon(&chosen, &folder) {
                Ok(name) => answer(&answers, Answer::Icon(id, item, name)),
                Err(why) => {
                    tracing::warn!(target: "render", "no own icon for {item:?}: {why}");
                    let text = format!("That picture can't be an icon: {why}.");
                    answer(&answers, Answer::Notice(text));
                }
            }
        });
    }

    /// Looks at `files`, dropped on the dock `id` before its item at `place`;
    /// [`Answer::Dropped`] has what they are.
    pub fn dropped(&self, id: &str, files: Vec<PathBuf>, place: usize) {
        let (id, told) = (id.to_owned(), Arc::clone(&self.answers));
        let started = std::thread::Builder::new()
            .name("dock-drop".into())
            .spawn(move || {
                let items: Vec<Item> = files.iter().filter_map(|f| item_of_file(f)).collect();
                let not = files.len() - items.len();
                answer(&told, Answer::Dropped(id, place, items, not));
            });
        if let Err(e) = started {
            tracing::error!(target: "error", "nothing is added to the dock, no thread could start: {e}");
        }
    }

    /// Reads the folder `item` of the dock `id`, asking first if it was not
    /// `approved`; [`Answer::Folder`] has it, and its icons follow, `side`
    /// pixels square.
    pub fn read_folder(
        &self,
        id: &str,
        item: Item,
        (spread, order): (Spread, Order),
        (scale, previews): (f32, bool),
        approved: bool,
    ) {
        let (id, told) = (id.to_owned(), Arc::clone(&self.answers));
        let started = std::thread::Builder::new()
            .name("folder".into())
            .spawn(move || {
                if !approved && !ask_to_open(&item, &told) {
                    return;
                }
                let listing = match Listing::read(Path::new(&item.target), spread, order) {
                    Ok(listing) => Arc::new(listing),
                    Err(e) => {
                        let code = e.raw_os_error();
                        tracing::error!(target: "error", "dock: {item:?} can't be read ({code:?})");
                        let notice = format!("{} can't be shown: {e}", item.label);
                        answer(&told, Answer::Notice(notice));
                        return;
                    }
                };
                tracing::info!(target: "activity", "dock: {item:?} shown, {} entries", listing.names.len());
                answer(&told, Answer::Folder(id, item, Arc::clone(&listing), spread));
                listing.fetch(scale, previews, || answer(&told, Answer::FolderIcons));
            });
        if let Err(e) = started {
            tracing::error!(target: "error", "the folder can't be shown, no thread could start: {e}");
        }
    }

    /// Has small pictures of `windows` fetched for the view that takes them
    /// from `arrivals`.
    pub fn picture_windows(&self, windows: Vec<isize>, most: (u32, u32), to: Arc<Arrivals>) {
        let told = Arc::clone(&self.answers);
        let started = std::thread::Builder::new()
            .name("dock-windows".into())
            .spawn(move || {
                to.fetch_windows(&windows, most, || answer(&told, Answer::FolderIcons));
            });
        // They have their app's icon then.
        if let Err(e) = started {
            tracing::warn!(target: "render", "windows have no pictures, no thread could start: {e}");
        }
    }

    /// Has the view `window` say where the pointer rests.
    pub fn rests(&self, window: WidgetKey) -> crate::folder::Told {
        let told = Arc::clone(&self.answers);
        Box::new(move |rests| answer(&told, Answer::Rests(window, rests)))
    }

    /// Makes the larger pictures of the entries that are sent to it, of the
    /// view `window` that `has` them, until nothing can send any more. Of
    /// those that wait only the last is made (ADR-049).
    pub fn larger_pictures(
        &self,
        window: WidgetKey,
        has: Has,
        scale: f32,
    ) -> Option<Sender<usize>> {
        let told = Arc::clone(&self.answers);
        let (ask, asked) = channel();
        let started = std::thread::Builder::new()
            .name("dock-preview".into())
            .spawn(move || {
                while let Ok(n) = asked.recv() {
                    let n = asked.try_iter().last().unwrap_or(n);
                    let picture = has.larger(n, scale).map(Arc::new);
                    answer(&told, Answer::Larger(window, n, picture));
                }
            });
        if let Err(e) = started {
            tracing::warn!(target: "render", "no larger preview, no thread could start: {e}");
            return None;
        }
        Some(ask)
    }

    /// Has it looked which icon packs there are.
    pub fn look_for_packs(&self) {
        self.ask(Job::Packs);
    }

    /// Where the windows of apps are, while that is followed.
    pub fn places(&self) -> Vec<PxRect> {
        let open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        open.iter().filter_map(|window| window.area).collect()
    }

    /// Follows the windows of apps, or no longer; with `places` also where
    /// they are.
    pub fn watch(&mut self, on: bool, places: bool) {
        if !on {
            self.watcher = None;
            return;
        }
        let follows = self.watcher.as_ref().map(|(_, places)| *places);
        let Some(maker) = self.maker.clone().filter(|_| follows != Some(places)) else {
            return;
        };
        self.watcher = None;
        let (open, told) = (Arc::clone(&self.open), Arc::clone(&self.answers));
        let started = app_windows::Watcher::start(places, move |all| {
            let mut open = open.lock().unwrap_or_else(PoisonError::into_inner);
            let was = std::mem::replace(&mut *open, all);
            let same = was
                .iter()
                .map(|w| w.handle)
                .eq(open.iter().map(|w| w.handle));
            drop(open);
            if places {
                answer(&told, Answer::Places);
            }
            // With the queue full a job is still to come, and each one looks.
            if !same {
                let _ = maker.jobs.try_send(Job::Windows);
            }
        });
        match started {
            Ok(watcher) => self.watcher = Some((watcher, places)),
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
        if let Some(maker) = &self.maker {
            let mut wanted = maker.wanted.lock().unwrap_or_else(PoisonError::into_inner);
            wanted.remove(id);
        }
        self.ask(Job::Gone(id.to_owned()));
    }

    fn ask(&self, job: Job) {
        if let Some(maker) = &self.maker
            && maker.jobs.try_send(job).is_err()
        {
            tracing::warn!(target: "render", "a dock's icons are not made: earlier ones still are");
        }
    }

    /// Finds the first items of the dock `id`; [`Answer::First`] has them.
    pub fn first(&self, id: &str) {
        self.ask(Job::First(id.to_owned()));
    }
}

type Icons = HashMap<u64, Value>;

/// A dock as it is shown: each item with what is drawn of it and how its
/// windows are known.
#[derive(Default)]
struct Shows {
    items: Vec<(Item, DockRow, Option<Program>)>,
    /// How many of them are the user's.
    own: usize,
    /// Apps that run and are not on it are to be shown, and which were told
    /// of last.
    extras: Option<Vec<Item>>,
}

/// Where the docks' thread says what it found.
struct To<'a> {
    bus: &'a Bus,
    answers: &'a Answers,
    running: &'a Running,
    packs: &'a Mutex<Vec<String>>,
}

fn serve(jobs: &Receiver<Job>, wanted: &Wanted, data: &Path, open: &Windows, to: &To) {
    let (bus, answers) = (to.bus, to.answers);
    let mut packs = Packs::default();
    let mut named = Named::new();
    let mut icons = Icons::new();
    let mut shown: HashMap<String, Shows> = HashMap::new();
    // Files of Store apps no lasting name was found for.
    let mut nameless: Vec<String> = Vec::new();
    let mut next = None;
    while let Some(job) = next.take().or_else(|| jobs.recv().ok()) {
        let mut gone = false;
        match job {
            Job::First(id) => answer(answers, Answer::First(id, first_items())),
            Job::Gone(id) => {
                shown.remove(&id);
                // The bus holds its icons too.
                bus.publish(vec![(key(&id), Value::Unavailable("".into()))]);
                gone = true;
            }
            // A colour being dragged: every icon is made once, at the end.
            Job::Recolour => {
                next = loop {
                    match jobs.recv_timeout(COLOUR_QUIET) {
                        Ok(Job::Recolour) => {}
                        other => break other.ok(),
                    }
                }
            }
            Job::Show | Job::Windows => {}
            Job::Packs => {
                let now = icon_packs::names(data);
                let mut packs = to.packs.lock().unwrap_or_else(PoisonError::into_inner);
                if *packs != now {
                    *packs = now;
                    drop(packs);
                    answer(answers, Answer::Packs);
                }
                continue;
            }
        }
        let shows = std::mem::take(&mut *wanted.lock().unwrap_or_else(PoisonError::into_inner));
        let made = !shows.is_empty();
        if made {
            start_again_if_full(&data.join(CACHE));
        }
        for (id, show) in shows {
            // Its letters at once, so a slow disk leaves no gap.
            if !matches!(bus.get(&key(&id)), Some(Value::Table(_))) {
                let letters = show.items.iter().map(|item| row(item, |_, _| None));
                bus.publish(vec![(key(&id), zenith_render::dock_rows(letters))]);
            }
            let Show {
                items,
                own,
                side,
                style,
                pack,
                running,
            } = show;
            let moves = |item: &&Item| {
                package_family(&item.target).is_some() && !nameless.contains(&item.target)
            };
            let moving: Vec<Item> = items[..own].iter().filter(moves).cloned().collect();
            if !moving.is_empty() {
                let apps = apps::installed().unwrap_or_default();
                for item in moving {
                    nameless.push(item.target.clone());
                    if let Some(now) = by_store_name(&item, &apps) {
                        answer(answers, Answer::Known(id.clone(), item, now));
                    }
                }
            }
            let shows = items.into_iter().map(|item| {
                let program = Program::of(&item);
                let row = row(&item, |item, gone| {
                    let called = || called(item, program.as_ref());
                    let of_pack = (!pack.is_empty() && !gone)
                        .then(|| packs.find(data, &pack, &called()))
                        .flatten();
                    let picture = (of_pack.as_deref(), gone);
                    icon(item, picture, side, style.as_ref(), data, &mut icons)
                });
                (item, row, program)
            });
            let items: Vec<(Item, DockRow, Option<Program>)> = shows.collect();
            // What the host knows of is what it has shown.
            let extra = items[own..].iter().map(|(item, ..)| item);
            let extra = extra.filter(|item| item.kind == Kind::App).cloned();
            let extras = running.then(|| extra.collect());
            shown.insert(id, Shows { items, own, extras });
        }
        if made || gone {
            // One no dock shows any more is on the disk, should it come back.
            icons.retain(|_, icon| {
                let used = |row: &DockRow| row.icon.as_ref() == Some(&*icon);
                let mut all = shown.values().flat_map(|shows| &shows.items);
                all.any(|(_, row, _)| used(row))
            });
        }
        let open = open.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let now = count_windows(&mut shown, &open);
        *to.running.lock().unwrap_or_else(PoisonError::into_inner) = now;
        for (id, shows) in &mut shown {
            let Some(told) = &mut shows.extras else {
                continue;
            };
            let has = |window: &AppWindow| {
                let own = shows.items[..shows.own].iter();
                own.filter_map(|(_, _, program)| program.as_ref())
                    .any(|program| program.has(window))
            };
            let extras = unpinned(&open, has, MAX_ITEMS - shows.own.min(MAX_ITEMS), &mut named);
            if *told != extras {
                told.clone_from(&extras);
                answer(answers, Answer::Extras(id.clone(), extras));
            }
        }
        // The bus passes on only what is not as it was.
        let docks = shown.iter().map(|(id, shows)| {
            let rows = shows.items.iter().map(|(_, row, _)| row.clone());
            (key(id), zenith_render::dock_rows(rows))
        });
        bus.publish(docks.collect());
    }
}

/// What each app that runs is as an item, by its program and its id;
/// `None` for one that can't be one.
type Named = HashMap<(String, String), Option<Item>>;

/// The apps of the windows `open` that a dock has not, one item each, in
/// the order they came.
fn unpinned(
    open: &[AppWindow],
    has: impl Fn(&AppWindow) -> bool,
    most: usize,
    named: &mut Named,
) -> Vec<Item> {
    let own = std::env::current_exe().unwrap_or_default();
    let mut found: Vec<Item> = Vec::new();
    // Listing them takes a while: only for an app not met before.
    let mut installed = None;
    for window in open {
        if own.as_os_str().eq_ignore_ascii_case(&window.program) || has(window) {
            continue;
        }
        let known = (window.program.clone(), window.app_id.clone());
        let item = named.entry(known).or_insert_with(|| {
            let installed = installed.get_or_insert_with(|| apps::installed().unwrap_or_default());
            item_of_window(window, installed)
        });
        let Some(item) = item else {
            continue;
        };
        let same = |other: &Item| other.target.eq_ignore_ascii_case(&item.target);
        if !found.iter().any(same) {
            found.push(item.clone());
        }
    }
    found.truncate(most);
    found
}

/// The app of `window` as an item: a Store or a web app by its id, any
/// other by its program.
fn item_of_window(window: &AppWindow, installed: &[InstalledApp]) -> Option<Item> {
    let web = window.app_id.to_lowercase().contains(WEB_APP);
    let by_id = installed
        .iter()
        .find(|app| !window.app_id.is_empty() && app.id.eq_ignore_ascii_case(&window.app_id));
    let by_program = || {
        let is = |app: &&InstalledApp| {
            let program = app.program.as_deref();
            program.is_some_and(|program| program.eq_ignore_ascii_case(&window.program))
        };
        installed.iter().find(is)
    };
    let app = by_id.or_else(|| by_program().filter(|_| !web));
    let store = web || by_id.is_some_and(|app| app.kind == AppKind::Store);
    let target = if store {
        format!(
            "{}{}",
            apps::FOLDER,
            by_id.map_or(&window.app_id, |app| &app.id)
        )
    } else {
        window.program.clone()
    };
    // Never a window's name: an item's is logged.
    let label = match app {
        Some(app) => app.name.clone(),
        None if web => "Web App".to_owned(),
        None => String::new(),
    };
    Item::read(&Item::new(Kind::App, &target, &label).setting()).ok()
}

/// What an icon pack may call the picture of `item`: the user's name for it
/// first, then what it is.
fn called(item: &Item, program: Option<&Program>) -> Vec<String> {
    let mut names = vec![item.label.clone()];
    if let Some(program) = program {
        let started = program.started.iter().map(|(name, _)| name.as_str());
        let files = started.chain([program.path.as_str()]);
        let stems = files.filter_map(|file| Path::new(file).file_stem());
        names.extend(stems.map(|stem| stem.to_string_lossy().into_owned()));
        if program.path.ends_with("explorer.exe") {
            names.push("file-explorer".into());
        }
    }
    let known: &[&str] = match (item.kind, item.target.as_str()) {
        (Kind::Action, "recycle-bin") => &["recycle-bin", "trash", "user-trash"],
        (Kind::Action, "settings") => &["zenith-desklet", "zenith"],
        (Kind::Action, target) => &[target],
        (Kind::Folder, _) => &["folder"],
        _ => &[],
    };
    names.extend(known.iter().map(|name| (*name).to_owned()));
    names
}

fn row(item: &Item, icon: impl FnOnce(&Item, bool) -> Option<Value>) -> DockRow {
    let gone = item.path().is_some_and(|path| !path.exists());
    DockRow {
        label: item.label.as_str().into(),
        separator: item.kind == Kind::Separator,
        icon: icon(item, gone),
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
    for (item, row, program) in shown.values_mut().flat_map(|shows| &mut shows.items) {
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
fn stamp(of: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    of.hash(&mut hasher);
    hasher.finish()
}

/// When the file `target` was last written, if it is one.
fn changed(target: &str) -> Option<SystemTime> {
    std::fs::metadata(target).and_then(|m| m.modified()).ok()
}

/// What `item`, whose target may be `gone`, is shown by: the user's own
/// icon, the one `of_pack` or its app's in the dock's look, or else, in a
/// look, its first letter.
fn icon(
    item: &Item,
    (of_pack, gone): (Option<&Path>, bool),
    side: u32,
    style: Option<&Style>,
    data: &Path,
    icons: &mut Icons,
) -> Option<Value> {
    if item.kind == Kind::Separator {
        return None;
    }
    let cache = data.join(CACHE);
    if !item.icon.is_empty() {
        let own = kept(stamp(("own", &item.icon, side)), &cache, icons, || {
            let file = data.join(ICONS).join(&item.icon);
            let picture = image::decode(&file).map_err(|e| {
                tracing::warn!(target: "render", "the own icon of {item:?} is not there: {e}");
            });
            fitted(&picture.ok()?, side)
        });
        if own.is_some() {
            return own;
        }
    }
    // As large as there is, whatever size it is shown at.
    let draw = |icon: &image::Decoded, style: &Style| {
        let size = (icon.width, icon.height);
        let rgba = icon_look::draw(&icon.rgba, size, style.look, &style.inks, side)?;
        Some(square(rgba, side))
    };
    if let Some(file) = of_pack {
        let read = |side| {
            let picture = icon_packs::picture(file, side).map_err(|e| {
                tracing::warn!(target: "render", "the icon pack's picture for {item:?} is not used: {e}");
            });
            fitted(&picture.ok()?, side)
        };
        let written = std::fs::metadata(file).and_then(|m| m.modified()).ok();
        let known = ("pack", file, written);
        let found = match style {
            None => kept(stamp((known, side)), &cache, icons, || read(side)),
            Some(style) => {
                let look = (DRAWN_AS, style.look, style.inks, side);
                kept(stamp((known, look)), &cache, icons, || {
                    draw(&read(icons::MAX_SIDE)?, style)
                })
            }
        };
        if found.is_some() {
            return found;
        }
    }
    let target = item.pictured().filter(|_| !gone);
    let extract = |target: &str, side| {
        icons::extract(target, side)
            .map_err(|e| {
                tracing::warn!(target: "render", "no icon for {item:?}: {}", e.code());
            })
            .ok()
    };
    // The bin's icon says whether it is empty: asked for every time.
    let bin = target.as_deref() == Some(RECYCLE_BIN);
    let Some(style) = style else {
        let target = target?;
        if bin {
            return value(extract(&target, side)?);
        }
        let known = stamp((target.as_str(), changed(&target), side));
        return kept(known, &cache, icons, || extract(&target, side));
    };
    let look = (DRAWN_AS, style.look, style.inks, side);
    let of_app = target.and_then(|target| {
        if bin {
            let icon = extract(&target, icons::MAX_SIDE)?;
            return kept(stamp((&icon.rgba, look)), &cache, icons, || {
                draw(&icon, style)
            });
        }
        let known = stamp((target.as_str(), changed(&target), look));
        kept(known, &cache, icons, || {
            draw(&extract(&target, icons::MAX_SIDE)?, style)
        })
    });
    of_app.or_else(|| {
        let first = item.label.chars().next()?;
        let accent = style.theme.accent.to_color_u8();
        let accent = [accent.red(), accent.green(), accent.blue()];
        kept(stamp((first, accent, look)), &cache, icons, || {
            // Not kept: a letter is drawn once, and the fonts are large.
            let mut fonts = Fonts::bundled();
            let side = icons::MAX_SIDE;
            let letter = icon_look::letter(&mut fonts, first, &style.theme, side)?;
            draw(&square(letter, side), style)
        })
    })
}

fn square(rgba: Vec<u8>, side: u32) -> image::Decoded {
    image::Decoded {
        width: side,
        height: side,
        rgba,
    }
}

/// `picture` whole, in the middle of a square.
fn fitted(picture: &image::Decoded, side: u32) -> Option<image::Decoded> {
    let size = (picture.width, picture.height);
    Some(square(icon_look::fitted(&picture.rgba, size, side)?, side))
}

fn value(icon: image::Decoded) -> Option<Value> {
    let picture = ImageRef::new(icon.width, icon.height, icon.rgba.into())?;
    Some(Value::Image(Arc::new(picture)))
}

/// Copies the picture at `chosen` into `folder`, small enough for an icon,
/// and gives the name it has there: the same picture has the same name.
fn keep_icon(chosen: &Path, folder: &Path) -> Result<String, String> {
    let picture = if icon_packs::is_svg(chosen) {
        icon_packs::picture(chosen, icons::MAX_SIDE)?
    } else {
        let read = image::read_chosen(chosen).and_then(|bytes| image::decode_chosen(&bytes));
        read.map_err(|e| e.to_string())?.0
    };
    let icon = fitted(&picture, icons::MAX_SIDE).ok_or("it is empty")?;
    let name = format!("{:016x}.png", stamp(&icon.rgba));
    store(&folder.join(&name), &icon).map_err(|e| e.to_string())?;
    Ok(name)
}

/// The icon known by `stamp`: from memory, from `cache`, or made and kept.
fn kept(
    stamp: u64,
    cache: &Path,
    icons: &mut Icons,
    make: impl FnOnce() -> Option<image::Decoded>,
) -> Option<Value> {
    if let Some(known) = icons.get(&stamp) {
        return Some(known.clone());
    }
    let file = cache.join(format!("{stamp:016x}.png"));
    let icon = match image::decode(&file) {
        Ok(icon) => icon,
        Err(_) => {
            let made = make()?;
            if let Err(e) = store(&file, &made) {
                tracing::warn!(target: "render", "an icon was not kept: {e}");
            }
            made
        }
    };
    let icon = value(icon)?;
    icons.insert(stamp, icon.clone());
    Some(icon)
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
    // Whole or not at all: another start may read it.
    let written = file.with_extension("png.tmp");
    std::fs::write(&written, png)?;
    std::fs::rename(written, file)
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

/// Asks whether `item`, which the user did not add, may open, and tells the
/// host if so.
fn ask_to_open(item: &Item, answers: &Answers) -> bool {
    let Some(identity) = item.identity() else {
        return true;
    };
    let yes = widget::ask(&open_question(item));
    if yes {
        answer(answers, Answer::Approved(identity));
    }
    yes
}

/// Opens the file or folder `path` of a folder the user has open, on a
/// thread of its own.
pub fn open_entry(path: PathBuf, answers: &Answers) {
    let told = Arc::clone(answers);
    let started = std::thread::Builder::new()
        .name("launch".into())
        .spawn(move || {
            if let Err(e) = shell::open(&path) {
                tracing::error!(target: "error", "dock: an entry of a folder did not open");
                let name = path.file_name().unwrap_or(path.as_os_str());
                let notice = format!("{} did not open: {e}", name.to_string_lossy());
                answer(&told, Answer::Notice(notice));
            }
        });
    if let Err(e) = started {
        tracing::error!(target: "error", "the dock can't open anything, no thread could start: {e}");
    }
}

/// Opens `item` on a thread of its own, as administrator with `admin`. One
/// that was not `approved` asks first, once.
pub fn open(item: Item, admin: bool, approved: bool, answers: &Answers) {
    let told = Arc::clone(answers);
    let started = std::thread::Builder::new()
        .name("launch".into())
        .spawn(move || {
            if !approved && !ask_to_open(&item, &told) {
                return;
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

/// What is asked before `item`, which the user did not add, is opened: all
/// that decides what then runs.
fn open_question(item: &Item) -> String {
    let mut question = format!("Open this from the dock?\n\n{}", item.target);
    if !item.args.is_empty() {
        question = format!("{question}\n\nWith: {}", item.args);
    }
    if !item.folder.is_empty() {
        question = format!("{question}\n\nIn: {}", item.folder);
    }
    question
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
        let (left, removed) = without(&settings, 1).unwrap();
        assert_eq!(left, Setting::List(vec![Setting::Bool(true), a.clone()]));
        assert_eq!(without(&settings, 2), None);

        // Undone, it is where it was; also when others went meanwhile.
        let after = Settings::from([("items".to_owned(), left)]);
        assert_eq!(put_back(&after, &removed).as_ref(), settings.get("items"));
        let empty = Settings::from([("items".to_owned(), Setting::List(Vec::new()))]);
        assert!(matches!(put_back(&empty, &removed), Some(Setting::List(l)) if l.len() == 1));
        let full = Settings::from([("items".to_owned(), Setting::List(vec![a; MAX_ITEMS]))]);
        assert_eq!(put_back(&full, &removed), None);
    }

    #[test]
    fn what_is_dropped_comes_where_it_was_dropped_and_up_to_the_most() {
        let item = |name: &str| Item::new(Kind::App, &format!(r"C:\{name}.exe"), name);
        let unread = Setting::Bool(true);
        let list = vec![item("a").setting(), unread.clone(), item("b").setting()];
        let settings = Settings::from([("items".to_owned(), Setting::List(list))]);
        let new = [item("x"), item("y")];
        let (x, y) = (new[0].setting(), new[1].setting());
        let (a, b) = (item("a").setting(), item("b").setting());
        let between = vec![a.clone(), unread.clone(), x.clone(), y.clone(), b.clone()];
        let dropped = with_dropped(&settings, 1, &new);
        assert_eq!(dropped, (Setting::List(between), 2));
        let end = vec![a.clone(), unread, b, x, y];
        let dropped = with_dropped(&settings, 2, &new);
        assert_eq!(dropped, (Setting::List(end), 2));
        let nearly = Setting::List(vec![a; MAX_ITEMS - 1]);
        let nearly = Settings::from([("items".to_owned(), nearly)]);
        assert_eq!(with_dropped(&nearly, 0, &new).1, 1);
    }

    #[test]
    fn a_dropped_file_is_the_item_the_dialog_would_make() {
        let windows = std::env::var("SystemRoot").unwrap();
        let kind = |path: &str| item_of_file(Path::new(path)).map(|i| (i.kind, i.label));
        assert_eq!(kind(&windows).map(|k| k.0), Some(Kind::Folder));
        let program = kind(&format!(r"{windows}\explorer.exe"));
        assert_eq!(program, Some((Kind::App, "explorer".into())));
        let file = kind(&format!(r"{windows}\win.ini"));
        assert_eq!(file, Some((Kind::File, "win.ini".into())));
        assert_eq!(kind("not a whole path.txt"), None);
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
        let mut items = vec![
            Item::new(Kind::App, r"C:\a.exe", "A"),
            Item::new(Kind::Url, "https://example.com", "Web"),
        ];
        shared.fill(items.clone(), false);
        shared.pick(Some(0));
        assert_eq!(shared.commands().len(), 5);
        shared.pick(Some(1));
        let all = [Command::Open, Command::ChangeIcon, Command::Remove];
        assert_eq!(shared.commands(), all);
        items[1].icon = "0123456789abcdef.png".into();
        shared.fill(items, false);
        shared.pick(Some(1));
        assert_eq!(shared.commands()[2], Command::ResetIcon);
        // One that was taken off meanwhile.
        shared.pick(Some(5));
        assert!(shared.commands().is_empty());
    }

    fn window(handle: isize, program: &str, app_id: &str) -> AppWindow {
        AppWindow {
            handle,
            program: program.into(),
            app_id: app_id.into(),
            area: None,
        }
    }

    #[test]
    fn apps_that_run_and_are_not_on_the_dock_come_once_each() {
        let app = |id: &str, name: &str, program: Option<&str>, kind| InstalledApp {
            name: name.into(),
            id: id.into(),
            program: program.map(str::to_owned),
            kind,
        };
        let installed = [
            app("Notes_abc!App", "Notes", None, AppKind::Store),
            app(
                "Paint",
                "Paint It",
                Some(r"C:\Apps\paint.exe"),
                AppKind::Desktop,
            ),
        ];
        let open = [
            window(1, r"C:\Apps\pinned.exe", ""),
            window(2, r"C:\APPS\Paint.exe", ""),
            window(3, r"C:\Apps\notes.exe", "notes_abc!App"),
            window(4, r"C:\Apps\paint.exe", "Some.Id"),
            window(5, r"C:\Apps\Other Tool.exe", ""),
            // Windows does not say what it is.
            window(6, "", ""),
            window(7, r"C:\Apps\chrome.exe", "Chrome._crx_abcd"),
        ];
        // Known already, so that this PC's own apps are not asked for.
        let mut named = Named::new();
        for w in &open {
            let item = item_of_window(w, &installed);
            named.insert((w.program.clone(), w.app_id.clone()), item);
        }
        let pinned = |w: &AppWindow| w.program.ends_with("pinned.exe");
        let found = unpinned(&open, pinned, 10, &mut named);
        let said: Vec<_> = found
            .iter()
            .map(|item| (item.label.as_str(), item.target.as_str()))
            .collect();
        assert_eq!(
            said,
            [
                ("Paint It", r"C:\APPS\Paint.exe"),
                ("Notes", r"shell:AppsFolder\Notes_abc!App"),
                ("Other Tool", r"C:\Apps\Other Tool.exe"),
                ("Web App", r"shell:AppsFolder\Chrome._crx_abcd"),
            ]
        );
        assert_eq!(unpinned(&open, pinned, 2, &mut named).len(), 2);
    }

    #[test]
    fn only_the_users_items_are_theirs_to_change() {
        let app = |name: &str| Item::new(Kind::App, &format!(r"C:\{name}.exe"), name);
        let shared = Shared::default();
        shared.extras.replace(vec![app("runs")]);
        shared.fill(vec![app("mine")], true);
        let kinds: Vec<Kind> = shared.items.borrow().iter().map(|i| i.kind).collect();
        assert_eq!(kinds, [Kind::App, Kind::Separator, Kind::App]);
        let menu = |at| {
            shared.pick(Some(at));
            shared.commands()
        };
        assert!(menu(0).contains(&Command::Remove) && !menu(0).contains(&Command::Keep));
        assert_eq!(menu(1), []);
        assert!(menu(2).contains(&Command::Keep) && !menu(2).contains(&Command::Remove));
        assert!(!menu(2).contains(&Command::ChangeIcon));
        assert_eq!(shared.extra(2), Some(app("runs")));
        assert_eq!((shared.extra(0), shared.extra(1)), (None, None));
        // The menu is of what it was opened on, whatever comes there.
        shared.pick(Some(2));
        shared.extras.replace(vec![app("another")]);
        shared.fill(vec![app("mine")], true);
        assert_eq!(shared.picked(), Some((2, app("runs"))));
        shared.fill(vec![app("mine")], false);
        assert_eq!(shared.items.borrow().len(), 1);
    }

    #[test]
    fn a_pack_goes_before_the_apps_icon_and_after_the_users() {
        let data = std::env::temp_dir().join(format!("zenith-of-pack-{}", std::process::id()));
        let file = data.join("red.svg");
        std::fs::create_dir_all(&data).unwrap();
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8"><rect width="8" height="8" fill="#ff0000"/></svg>"##;
        std::fs::write(&file, svg).unwrap();
        // Its app is not there: without the pack it has no icon.
        let item = Item::new(Kind::App, r"C:\nowhere\at-all.exe", "At All");
        // The middle: a picture made smaller has a soft edge.
        let shown = |item: &Item, pack| {
            let icon = icon(item, (pack, false), 16, None, &data, &mut Icons::new());
            match icon {
                Some(Value::Image(icon)) => Some(icon.rgba()[(8 * 16 + 8) * 4..][..4].to_vec()),
                _ => None,
            }
        };
        assert_eq!(shown(&item, Some(&file)), Some(vec![255, 0, 0, 255]));
        assert!(data.join(CACHE).read_dir().unwrap().count() == 1);
        assert_eq!(shown(&item, None), None);
        std::fs::write(data.join("green.svg"), svg.replace("#ff0000", "#00ff00")).unwrap();
        let own = Item {
            icon: keep_icon(&data.join("green.svg"), &data.join(ICONS)).unwrap(),
            ..item
        };
        assert_eq!(shown(&own, Some(&file)), Some(vec![0, 255, 0, 255]));
        std::fs::remove_dir_all(data).unwrap();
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
        let shared = docks.shared("dock");
        let app = Item::new(Kind::App, r"C:\a.exe", "A");
        let file = Item::new(Kind::File, r"C:\a.exe", "The file");
        shared.fill(vec![app.clone(), file.clone()], false);
        let shows = [app, file].map(|item| {
            let program = Program::of(&item);
            (item, DockRow::default(), program)
        });
        let shows = Shows {
            items: Vec::from(shows),
            own: 2,
            extras: None,
        };
        let mut shown = HashMap::from([("dock".to_owned(), shows)]);
        let open = [window(7, r"C:\a.exe", ""), window(8, r"C:\b.exe", "")];
        *docks.running.lock().unwrap() = count_windows(&mut shown, &open);
        assert_eq!(shown["dock"].items[0].1.windows, 1);
        assert_eq!(shown["dock"].items[1].1.windows, 0);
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
        let first = icon(&item, (None, false), 32, None, &folder, &mut Icons::new()).unwrap();
        let kept: Vec<PathBuf> = std::fs::read_dir(&cache)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        assert_eq!(kept.len(), 1);
        assert!(kept[0].starts_with(&folder));
        let again = icon(&item, (None, false), 32, None, &folder, &mut Icons::new()).unwrap();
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
        assert_ne!(stamp(("a", 32)), stamp(("a", 48)));
        std::fs::remove_dir_all(folder).unwrap();
    }

    fn style(look: Look, accent: (u8, u8, u8)) -> Style {
        let theme = Theme::nova().with_accent(accent.0, accent.1, accent.2);
        let dock = Dock {
            look: Some(look),
            ..Dock::default()
        };
        Style {
            look,
            inks: dock.inks(&theme),
            theme,
        }
    }

    #[test]
    fn a_look_is_kept_and_made_again_only_in_other_colours() {
        let folder = std::env::temp_dir().join(format!("zenith-looks-{}", std::process::id()));
        let cache = folder.join(CACHE);
        let files = || std::fs::read_dir(&cache).unwrap().count();
        let web = Item::new(Kind::Url, "https://example.com", "Web");
        let made = |style: Option<&Style>| {
            icon(&web, (None, false), 32, style, &folder, &mut Icons::new())
        };
        // A link has no icon of its own; in a look it has its letter.
        assert!(made(None).is_none());
        let cyan = made(Some(&style(Look::Wireframe, (0, 200, 255)))).unwrap();
        assert_eq!(files(), 1);
        let again = made(Some(&style(Look::Wireframe, (0, 200, 255)))).unwrap();
        let pixels = |icon: &Value| match icon {
            Value::Image(icon) => icon.rgba().to_vec(),
            other => panic!("{other:?}"),
        };
        assert_eq!((files(), pixels(&again)), (1, pixels(&cyan)));
        let red = made(Some(&style(Look::Wireframe, (255, 40, 40)))).unwrap();
        assert_eq!(files(), 2);
        assert_ne!(pixels(&red), pixels(&cyan));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn an_own_icon_is_copied_and_goes_before_any_look() {
        let folder = std::env::temp_dir().join(format!("zenith-own-{}", std::process::id()));
        let red = |side: u32| {
            let pixels = [200u8, 0, 0, 255].repeat((side * side) as usize);
            square(pixels, side)
        };
        let chosen = folder.join("mine.png");
        store(&chosen, &red(300)).unwrap();
        let name = keep_icon(&chosen, &folder.join(ICONS)).unwrap();
        assert!(is_kept_icon(&name));
        assert!(folder.join(ICONS).join(&name).is_file());
        std::fs::write(&chosen, "no picture").unwrap();
        assert!(keep_icon(&chosen, &folder.join(ICONS)).is_err());

        let had = Item::new(Kind::Url, "https://example.com", "Web");
        let settings = |list: Setting| Settings::from([("items".to_owned(), list)]);
        let list = with_icon(&settings(setting(std::slice::from_ref(&had))), &had, &name).unwrap();
        let (items, _) = items(&settings(list.clone())).unwrap();
        assert_eq!(items[0].icon, name);
        // It opens what it did, so it is not asked about again.
        assert_eq!(items[0].identity(), had.identity());
        let look = style(Look::Neon, (0, 200, 255));
        let icon = |item: &Item| match icon(
            item,
            (None, false),
            32,
            Some(&look),
            &folder,
            &mut Icons::new(),
        ) {
            Some(Value::Image(icon)) => icon.rgba()[(16 * 32 + 16) * 4..][..4].to_vec(),
            other => panic!("{other:?}"),
        };
        assert_eq!(icon(&items[0]), [200, 0, 0, 255]);
        // Without its file it is as if there were none.
        let lost = Item {
            icon: "0123456789abcdef.png".into(),
            ..had.clone()
        };
        assert_ne!(icon(&lost), [200, 0, 0, 255]);
        let reset = with_icon(&settings(list), &items[0], "").unwrap();
        assert_eq!(reset, setting(&[had]));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// BUG-0007: the folder of a Store app has its version in it, and an
    /// update takes that folder away.
    #[test]
    fn a_store_apps_file_is_known_by_the_name_that_stays() {
        const OLD: &str = r"C:\Program Files\WindowsApps\Tool_1.2.3.0_x64__abc123\app\tool.exe";
        assert_eq!(package_family(OLD).as_deref(), Some("Tool_abc123"));
        for other in [
            r"C:\Apps\Tool_1.2.3.0_x64__abc123\tool.exe",
            r"C:\Users\a\AppData\Local\Microsoft\WindowsApps\tool.exe",
            r"shell:AppsFolder\Tool_abc123!Tool",
        ] {
            assert_eq!(package_family(other), None, "{other}");
        }
        let app = |id: &str| InstalledApp {
            name: "The Tool".into(),
            id: id.into(),
            program: None,
            kind: AppKind::Store,
        };
        let apps = [app("Other_abc123!App"), app("Tool_abc123!Tool")];
        let entry = item(&[("kind", "app"), ("target", OLD)]).unwrap();
        let now = by_store_name(&entry, &apps).unwrap();
        assert_eq!(now.target, r"shell:AppsFolder\Tool_abc123!Tool");
        assert_eq!(now.label, "The Tool");
        // The user's own name for it stays.
        let named = Item {
            label: "Mine".into(),
            ..entry.clone()
        };
        assert_eq!(by_store_name(&named, &apps).unwrap().label, "Mine");
        // Which of two it was can't be told.
        let two = [app("Tool_abc123!Tool"), app("Tool_abc123!Help")];
        assert_eq!(by_store_name(&entry, &two), None);

        let settings = |list: Setting| Settings::from([("items".to_owned(), list)]);
        let list = with_target(
            &settings(setting(std::slice::from_ref(&entry))),
            &entry,
            &now,
        );
        let (items, problems) = items(&settings(list.unwrap())).unwrap();
        assert!(items == [now] && problems.is_empty());
    }

    /// From the settings to what the dock is told to draw: its own icon
    /// goes with Reset Icon, whichever look there is, and a look comes and
    /// goes.
    #[test]
    fn a_reset_icon_and_another_look_reach_the_dock() {
        let folder = std::env::temp_dir().join(format!("zenith-reset-{}", std::process::id()));
        let bus = Arc::new(Bus::new(Box::new(|| true)));
        let shared = Docks::start(Arc::clone(&bus), &folder).shared("dock#1");
        shared.drawn_in(&Theme::nova());
        let name = "0123456789abcdef.png";
        let red = square([200u8, 0, 0, 255].repeat(300 * 300), 300);
        store(&folder.join(ICONS).join(name), &red).unwrap();
        let web = Item::new(Kind::Url, "https://example.com", "Web");
        let own = Item {
            icon: name.into(),
            ..web.clone()
        };
        // The middle of what is shown once it is as `wanted`.
        let shows = |item: &Item, look: Option<Look>, wanted: &dyn Fn(Option<&[u8]>) -> bool| {
            shared.items.replace(vec![item.clone()]);
            let dock = Dock {
                look,
                ..Dock::default()
            };
            shared.show(dock, 32);
            (0..500).any(|_| {
                std::thread::sleep(std::time::Duration::from_millis(10));
                let items = bus.get(&key("dock#1"));
                let icon = items.as_ref().and_then(|items| icon_of(items, 0));
                items.is_some()
                    && wanted(icon.as_ref().map(|i| &i.rgba()[(16 * 32 + 16) * 4..][..4]))
            })
        };
        let is_own = |at: Option<&[u8]>| at == Some(&[200, 0, 0, 255][..]);
        let is_drawn = |at: Option<&[u8]>| at.is_some_and(|at| at != [200, 0, 0, 255]);
        let is_letter = |at: Option<&[u8]>| at.is_none();
        assert!(shows(&web, None, &is_letter));
        assert!(shows(&own, None, &is_own));
        assert!(shows(&web, None, &is_letter));
        assert!(shows(&own, Some(Look::Neon), &is_own));
        assert!(shows(&web, Some(Look::Neon), &is_drawn));
        assert!(shows(&web, None, &is_letter));
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn an_own_icon_is_a_name_and_never_a_path() {
        assert!(is_kept_icon("0123456789abcdef.png"));
        for name in [
            r"..\..\a.png",
            r"\\evil\a.png",
            "0123456789ABCDEF.png",
            "",
            ".png",
        ] {
            assert!(!is_kept_icon(name), "{name}");
        }
        let fields = [
            ("kind", "url"),
            ("target", "https://a.b"),
            ("icon", r"C:\a.png"),
        ];
        assert_eq!(item(&fields).unwrap().icon, "");
    }

    #[test]
    fn what_is_asked_names_all_that_decides_what_runs() {
        let mut item = Item::new(Kind::App, r"C:\a.exe", "A");
        assert!(!open_question(&item).contains("In:"));
        item.args = "-x".into();
        item.folder = r"C:\there".into();
        let question = open_question(&item);
        for part in [r"C:\a.exe", "With: -x", r"In: C:\there"] {
            assert!(question.contains(part), "{question}");
        }
        for target in ["C:\\a\u{202e}gpj.exe", "C:\\a\" /root,\"b.exe"] {
            let fields = [("kind", "app"), ("target", target)];
            assert!(super::tests::item(&fields).is_err(), "{target}");
        }
    }

    #[test]
    fn a_colour_dragged_along_makes_the_icons_once_and_a_dock_gone_lets_them_go() {
        let folder = std::env::temp_dir().join(format!("zenith-recolour-{}", std::process::id()));
        let bus = Arc::new(Bus::new(Box::new(|| true)));
        let docks = Docks::start(Arc::clone(&bus), &folder);
        let shared = docks.shared("dock#1");
        shared
            .items
            .replace(vec![Item::new(Kind::Url, "https://a.b", "Web")]);
        let nova = Theme::nova();
        shared.drawn_in(&nova);
        let dock = Dock {
            look: Some(Look::Neon),
            ..Dock::default()
        };
        shared.show(dock, 32);
        let icon = || bus.get(&key("dock#1")).and_then(|items| icon_of(&items, 0));
        let until = |done: &dyn Fn() -> bool| {
            (0..500).any(|_| {
                std::thread::sleep(Duration::from_millis(10));
                done()
            })
        };
        assert!(until(&|| icon().is_some()));
        let first = icon();
        for step in 1..=10u8 {
            let mut theme = nova;
            theme.accent = tiny_skia::Color::from_rgba8(step * 20, 10, 10, 255);
            shared.drawn_in(&theme);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(until(&|| icon().is_some() && icon() != first));
        // The first colours' and the last ones': none in between.
        let kept = std::fs::read_dir(folder.join(CACHE)).unwrap().count();
        assert_eq!(kept, 2);
        docks.forget("dock#1");
        assert!(until(&|| matches!(
            bus.get(&key("dock#1")),
            Some(Value::Unavailable(_))
        )));
        let _ = std::fs::remove_dir_all(folder);
    }
}
