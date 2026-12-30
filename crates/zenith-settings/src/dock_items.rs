//! The dock's dialog (docs/specs/dock.md §3): what is on it, in order. What
//! is added here is what the user chose, so it opens without asking.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use eframe::egui;
use zenith_core::ipc::{self, Change, LogLists, LogsInfo, Message};
use zenith_core::widget::{Setting, Settings};

use crate::form::{self, Column, icon};

const WIDTH: f32 = 760.0;
const LABELS: f32 = 110.0;
/// The most items on a dock.
const MAX_ITEMS: usize = 60;

const KINDS: &[(&str, &str)] = &[
    ("app", "App"),
    ("command", "Command"),
    ("file", "File"),
    ("folder", "Folder"),
    ("url", "Link"),
    ("action", "Action"),
    ("separator", "Separator"),
];

const ACTIONS: &[(&str, &str)] = &[
    ("recycle-bin", "Recycle Bin"),
    ("show-desktop", "Show Desktop"),
    ("lock", "Lock"),
    ("sleep", "Sleep"),
    ("settings", "Zenith Settings"),
];

/// More installed apps than this are not shown at once: a search finds the
/// others.
const MAX_SHOWN: usize = 100;

/// An app Windows has, as an item would open it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstalledApp {
    pub name: String,
    pub target: String,
    /// Where it came from, as the list says it.
    pub kind: &'static str,
}

type Listed = Result<Vec<InstalledApp>, String>;
/// The kind of item a program is, and its whole path.
type Found = Option<(&'static str, String)>;

/// What the dialog asks Windows. Both block: called on a thread of its own.
pub struct DockApps {
    pub list: Arc<dyn Fn() -> Listed + Send + Sync>,
    /// What a typed name or path means.
    pub find: Arc<dyn Fn(&str) -> Found + Send + Sync>,
}

/// An answer that takes a moment.
struct Coming<T>(Receiver<T>);

impl<T: Send + 'static> Coming<T> {
    fn ask(ctx: &egui::Context, ask: impl FnOnce() -> T + Send + 'static) -> Self {
        let (send, coming) = channel();
        let ctx = ctx.clone();
        let started = std::thread::Builder::new()
            .name("dock-apps".into())
            .spawn(move || {
                // Fails only once the dialog is gone.
                let _ = send.send(ask());
                ctx.request_repaint();
            });
        if let Err(e) = started {
            tracing::error!(target: "error", "settings: the apps can't be looked up: {e}");
        }
        Self(coming)
    }

    /// The answer once it is there; an error if there will be none.
    fn get(&self) -> Option<Result<T, ()>> {
        match self.0.try_recv() {
            Ok(answer) => Some(Ok(answer)),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(())),
        }
    }
}

/// What a typed command is.
#[derive(Debug, PartialEq, Eq)]
enum Typed {
    /// An item of this kind, with this target.
    Item(&'static str, String),
    /// A program, a file or a folder still to be found, and the arguments
    /// that were typed after it.
    Program(String, String),
}

/// Reads what the user typed or pasted, as the Run box would take it.
fn typed(command: &str) -> Typed {
    const APPS: &str = r"shell:AppsFolder\";
    let command = command.trim();
    if let Some(rest) = command.strip_prefix('"') {
        let (program, args) = rest.split_once('"').unwrap_or((rest, ""));
        return Typed::Program(program.trim().into(), args.trim().into());
    }
    let starts = |with: &str| {
        let start = command.get(..with.len());
        start.is_some_and(|start| start.eq_ignore_ascii_case(with))
    };
    if starts(APPS) {
        return Typed::Item("app", format!("{APPS}{}", &command[APPS.len()..]));
    }
    if starts("https://") || starts("http://") {
        return Typed::Item("url", command.into());
    }
    if let Some((scheme, rest)) = command.split_once(':')
        && scheme.len() > 1
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
    {
        let scheme = scheme.to_ascii_lowercase();
        return Typed::Item("command", format!("{scheme}:{rest}"));
    }
    // A path may have spaces, so it ends where its program does.
    let lower = command.to_ascii_lowercase();
    match lower.find(".exe ") {
        Some(at) => Typed::Program(command[..at + 4].into(), command[at + 5..].trim().into()),
        None => Typed::Program(command.into(), String::new()),
    }
}

/// Which of `apps` have every word of `search` in their name or kind.
fn matching(apps: &[InstalledApp], search: &str) -> Vec<usize> {
    let search = search.to_lowercase();
    let has = |app: &InstalledApp| {
        let about = format!("{} {}", app.name, app.kind).to_lowercase();
        search.split_whitespace().all(|word| about.contains(word))
    };
    (0..apps.len()).filter(|n| has(&apps[*n])).collect()
}

/// The list of installed apps, while it is shown.
struct Installed {
    coming: Option<Coming<Listed>>,
    listed: Listed,
    search: String,
    /// The rows `search` leaves.
    rows: Vec<usize>,
}

/// What Browse… and the Add buttons have Windows' dialog choose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemPick {
    App,
    File,
    Folder,
}

impl ItemPick {
    fn kind(self) -> &'static str {
        match self {
            Self::App => "app",
            Self::File => "file",
            Self::Folder => "folder",
        }
    }
}

fn text_of(item: &Settings, key: &str) -> String {
    match item.get(key) {
        Some(Setting::Text(text)) => text.clone(),
        _ => String::new(),
    }
}

fn title<'a>(of: &'a [(&str, &str)], name: &'a str) -> &'a str {
    of.iter()
        .find(|(known, _)| *known == name)
        .map_or(name, |(_, title)| title)
}

/// How many items it has, for the widget's pane.
pub fn summary(items: u8) -> String {
    match items {
        0 => "Nothing on it yet".into(),
        1 => "1 item".into(),
        n => format!("{n} items"),
    }
}

/// What an item is called in the table.
fn name_of(item: &Settings) -> String {
    let (label, kind) = (text_of(item, "label"), text_of(item, "kind"));
    if !label.is_empty() || kind == "separator" {
        return label;
    }
    let target = text_of(item, "target");
    match kind.as_str() {
        "action" => title(ACTIONS, &target).to_owned(),
        "url" => target,
        _ => {
            let path = std::path::Path::new(&target);
            let name = if kind == "app" {
                path.file_stem()
            } else {
                path.file_name()
            };
            name.map_or(target.clone(), |name| name.to_string_lossy().into_owned())
        }
    }
}

fn item(kind: &str, target: &str) -> Setting {
    let mut table = Settings::from([("kind".to_owned(), Setting::Text(kind.into()))]);
    if !target.is_empty() {
        table.insert("target".into(), Setting::Text(target.into()));
    }
    Setting::Table(table)
}

/// The item in a form: a new one, or the one at a row.
struct Draft {
    at: Option<usize>,
    fields: Settings,
    /// Its program is being looked for.
    finding: Option<Coming<Found>>,
}

impl Draft {
    fn new(at: Option<usize>, fields: Settings) -> Self {
        Self {
            at,
            fields,
            finding: None,
        }
    }

    fn of_kind(kind: &str) -> Self {
        let kind = ("kind".to_owned(), Setting::Text(kind.into()));
        Self::new(None, Settings::from([kind]))
    }

    fn set(&mut self, key: &str, text: String) {
        self.fields.insert(key.into(), Setting::Text(text));
    }

    /// Takes a typed command apart into the fields its kind of item has.
    /// The program it names, if it is one, is still to be found.
    fn read_command(&mut self) -> Result<Option<String>, String> {
        let command = text_of(&self.fields, "target");
        if command.trim().is_empty() {
            return Err("there is no command".into());
        }
        match typed(&command) {
            Typed::Item(kind, target) => {
                self.set("kind", kind.into());
                self.set("target", target);
                Ok(None)
            }
            Typed::Program(program, args) => {
                if !args.is_empty() {
                    let own = text_of(&self.fields, "args");
                    self.set("args", format!("{args} {own}").trim().to_owned());
                    self.set("target", program.clone());
                }
                Ok(Some(program))
            }
        }
    }

    /// The item, if it is right.
    fn item(&self) -> Result<Setting, String> {
        let mut table = Settings::new();
        for (key, value) in &self.fields {
            match value {
                Setting::Text(text) if text.trim().is_empty() => {}
                Setting::Text(text) => {
                    let text = match key.as_str() {
                        "folder" => form::path_of(text),
                        _ => text.trim(),
                    };
                    table.insert(key.clone(), Setting::Text(text.to_owned()));
                }
                other => {
                    table.insert(key.clone(), other.clone());
                }
            }
        }
        if text_of(&table, "kind") == "url" {
            let target = text_of(&table, "target").to_ascii_lowercase();
            let rest = target
                .strip_prefix("https://")
                .or(target.strip_prefix("http://"));
            if rest.is_none_or(str::is_empty) {
                return Err("a link starts with https:// or http://".into());
            }
        }
        Ok(Setting::Table(table))
    }
}

struct Open {
    /// The instance's id and what the user calls it.
    id: String,
    name: String,
    items: Option<Vec<Setting>>,
    /// The number of the last State it asked after.
    asked: Option<u64>,
    editing: Option<Draft>,
    installed: Option<Installed>,
    wrong: Option<String>,
}

/// What was done to the table.
enum Did {
    Up(usize),
    Down(usize),
    Remove(usize),
    Edit(usize),
}

pub struct DockItems {
    apps: DockApps,
    open: Option<Open>,
}

impl DockItems {
    pub fn new(apps: DockApps) -> Self {
        Self { apps, open: None }
    }

    pub fn open(&mut self, id: String, name: String) {
        self.open = Some(Open {
            id,
            name,
            items: None,
            asked: None,
            editing: None,
            installed: None,
            wrong: None,
        });
    }

    pub fn close(&mut self) {
        self.open = None;
    }

    /// Windows' dialog found this: what to send for it.
    pub fn chosen(&mut self, pick: ItemPick, path: &str) -> Option<Message> {
        let open = self.open.as_mut()?;
        open.items.as_mut()?.push(item(pick.kind(), path));
        open.message()
    }

    /// Draws the dialog while it is open. `told` is what the host answered,
    /// `browse` is set when something is to be picked.
    pub fn ui(
        &mut self,
        ctx: &egui::Context,
        states: u64,
        told: Option<LogsInfo>,
        picking: bool,
        messages: &mut Vec<Message>,
        browse: &mut Option<ItemPick>,
    ) {
        let Some(open) = &mut self.open else {
            return;
        };
        if let Some(told) = told.filter(|told| told.id == open.id) {
            open.items = Some(match told.lists.0.get("items") {
                Some(Setting::List(items)) => items.clone(),
                _ => Vec::new(),
            });
        }
        if open.asked != Some(states) {
            open.asked = Some(states);
            messages.push(Message::AskLogs {
                id: open.id.clone(),
            });
        }
        let screen = ctx.content_rect().size();
        let (mut changed, mut done, mut save) = (false, false, false);
        let modal = egui::Modal::new(egui::Id::unique("dock items")).show(ctx, |ui| {
            ui.set_width(WIDTH.min(screen.x - 80.0));
            ui.spacing_mut().item_spacing.y = form::ROW_GAP;
            ui.heading(match &open.editing {
                None => format!("Items of {}", open.name),
                Some(Draft {
                    at: None, fields, ..
                }) if text_of(fields, "kind") == "url" => "Add Link".into(),
                Some(Draft { at: None, .. }) => "Add Command".into(),
                Some(_) => "Edit Item".into(),
            });
            let Some(items) = &mut open.items else {
                form::hint(ui, "Asking Zenith what is on it…");
                done = form::button(ui, icon::NO, "Close").clicked();
                return;
            };
            if let Some(found) = open.editing.as_mut().and_then(Draft::found) {
                match found {
                    Ok(()) => save = true,
                    Err(why) => open.wrong = Some(why),
                }
            }
            if let Some(draft) = &mut open.editing {
                draft_form(ui, draft);
            } else if let Some(installed) = &mut open.installed {
                changed = apps_table(ui, installed, items, screen.y);
            } else {
                crate::form::scroll(
                    ui,
                    egui::ScrollArea::vertical().max_height((screen.y - 260.0).max(120.0)),
                    |ui| match table(ui, items) {
                        None => {}
                        Some(Did::Edit(row)) => {
                            if let Some(Setting::Table(fields)) = items.get(row) {
                                open.editing = Some(Draft::new(Some(row), fields.clone()));
                            }
                        }
                        Some(did) => changed = act(items, &did),
                    },
                );
                let mut list = false;
                changed |= adds(ui, items, picking, browse, &mut open.editing, &mut list);
                if list {
                    let list = Arc::clone(&self.apps.list);
                    open.installed = Some(Installed {
                        coming: Some(Coming::ask(ctx, move || list())),
                        listed: Ok(Vec::new()),
                        search: String::new(),
                        rows: Vec::new(),
                    });
                }
            }
            if let Some(wrong) = &open.wrong {
                form::warning(ui, &format!("Not saved: {wrong}."));
            }
            form::centred_row(ui, |ui| {
                let Some(draft) = &mut open.editing else {
                    let clicked = form::button(ui, icon::YES, "Done").clicked();
                    if clicked && open.installed.take().is_none() {
                        done = true;
                    }
                    return;
                };
                let waits = draft.finding.is_some();
                let button = form::button_of(ui, icon::YES, "Save");
                if ui.add_enabled(!waits, button).clicked() {
                    match draft.look_up(&self.apps, ctx) {
                        Ok(there) => save = there,
                        Err(why) => open.wrong = Some(why),
                    }
                }
                if save {
                    match draft.item() {
                        Ok(item) => {
                            match draft.at.and_then(|at| items.get_mut(at)) {
                                Some(old) => *old = item,
                                None => items.push(item),
                            }
                            (open.editing, open.wrong) = (None, None);
                            changed = true;
                        }
                        Err(why) => open.wrong = Some(why),
                    }
                } else if form::button(ui, icon::NO, "Cancel").clicked() {
                    (open.editing, open.wrong) = (None, None);
                }
            });
        });
        if changed {
            messages.extend(open.message());
        }
        if done || modal.should_close() {
            // Escape and a click outside leave the form first.
            if !done && (open.editing.take().is_some() || open.installed.take().is_some()) {
                open.wrong = None;
            } else {
                self.open = None;
            }
        }
    }
}

impl Open {
    /// The items as they are now, to send; asked for again after it, so a
    /// refused change is not left in the table.
    fn message(&mut self) -> Option<Message> {
        let items = Setting::List(self.items.clone()?);
        self.asked = None;
        let message = Message::Change {
            id: self.id.clone(),
            change: Change::Items(LogLists(Settings::from([("items".to_owned(), items)]))),
        };
        self.wrong = None;
        if ipc::fits(&message) {
            return Some(message);
        }
        self.wrong = Some("the items are too long together".into());
        None
    }
}

impl Draft {
    /// Before it is saved: what was typed is read, and its program looked
    /// for. Whether it is ready.
    fn look_up(&mut self, apps: &DockApps, ctx: &egui::Context) -> Result<bool, String> {
        if text_of(&self.fields, "kind") != "command" {
            return Ok(true);
        }
        let Some(program) = self.read_command()? else {
            return Ok(true);
        };
        let find = Arc::clone(&apps.find);
        self.finding = Some(Coming::ask(ctx, move || find(&program)));
        Ok(false)
    }

    /// Takes the answer about its program, once it is there.
    fn found(&mut self) -> Option<Result<(), String>> {
        let answer = self.finding.as_ref()?.get()?;
        self.finding = None;
        let Ok(Some((kind, path))) = answer else {
            return Some(Err(
                "Windows can't find that program. Give its whole path".into()
            ));
        };
        self.set("kind", kind.into());
        self.set("target", path);
        Some(Ok(()))
    }
}

/// The installed apps, each with a button that adds it; whether one was.
fn apps_table(
    ui: &mut egui::Ui,
    installed: &mut Installed,
    items: &mut Vec<Setting>,
    height: f32,
) -> bool {
    if let Some(answer) = installed.coming.as_ref().and_then(Coming::get) {
        installed.coming = None;
        installed.listed = answer.unwrap_or_else(|()| Err("nothing was answered".into()));
        if let Ok(apps) = &installed.listed {
            installed.rows = matching(apps, &installed.search);
        }
    }
    if installed.coming.is_some() {
        form::hint(ui, "Asking Windows which apps are installed…");
        return false;
    }
    let apps = match &installed.listed {
        Ok(apps) => apps,
        Err(why) => {
            form::warning(ui, &format!("Windows did not list its apps: {why}"));
            return false;
        }
    };
    let search = form::line_edit(&mut installed.search)
        .hint_text("Search by name, or for store, chrome, edge or desktop")
        .desired_width(f32::INFINITY);
    if ui.add(search).changed() {
        installed.rows = matching(apps, &installed.search);
    }
    let columns = [
        Column {
            name: "Name",
            width: 0.0,
        },
        Column {
            name: "Kind",
            width: 130.0,
        },
        Column {
            name: "",
            width: form::FIELD_HEIGHT + form::BUTTON_GAP + 12.0,
        },
    ];
    let on: Vec<String> = items
        .iter()
        .filter_map(|item| match item {
            Setting::Table(item) => Some(text_of(item, "target")),
            _ => None,
        })
        .collect();
    let room = items.len() < MAX_ITEMS;
    let mut add = None;
    crate::form::scroll(
        ui,
        egui::ScrollArea::vertical().max_height((height - 260.0).max(120.0)),
        |ui| {
            form::table(
                ui,
                &columns,
                installed.rows.len().min(MAX_SHOWN),
                form::INPUT_ROW_HEIGHT,
                "No installed app has that in its name.",
                |ui, row, column| {
                    let app = &apps[installed.rows[row]];
                    match column {
                        0 => {
                            ui.add(egui::Label::new(&app.name).truncate());
                        }
                        1 => {
                            ui.label(app.kind);
                        }
                        _ => {
                            let there = on.contains(&app.target);
                            let tip = match (there, room) {
                                (true, _) => "It is on the dock",
                                (_, false) => "The dock is full",
                                _ => "Add to the dock",
                            };
                            let can = room && !there;
                            if form::icon_button(ui, can, icon::ADD, tip).clicked() {
                                add = Some(app);
                            }
                        }
                    }
                },
            );
        },
    );
    if installed.rows.len() > MAX_SHOWN {
        form::hint(
            ui,
            &format!(
                "The first {MAX_SHOWN} of {} are shown. Search for the others.",
                installed.rows.len()
            ),
        );
    }
    let Some(app) = add else {
        return false;
    };
    let mut new = item("app", &app.target);
    if let Setting::Table(new) = &mut new {
        new.insert("label".into(), Setting::Text(app.name.clone()));
    }
    items.push(new);
    true
}

/// Does what a row's button says; whether anything changed.
fn act(items: &mut Vec<Setting>, did: &Did) -> bool {
    match *did {
        Did::Up(row) if row > 0 && row < items.len() => items.swap(row, row - 1),
        Did::Down(row) if row + 1 < items.len() => items.swap(row, row + 1),
        Did::Remove(row) if row < items.len() => {
            items.remove(row);
        }
        _ => return false,
    }
    true
}

fn table(ui: &mut egui::Ui, items: &[Setting]) -> Option<Did> {
    let mut did = None;
    let columns = [
        Column {
            name: "Name",
            width: 170.0,
        },
        Column {
            name: "Kind",
            width: 90.0,
        },
        Column {
            name: "Opens",
            width: 0.0,
        },
        Column {
            name: "",
            width: 4.0 * (form::FIELD_HEIGHT + form::BUTTON_GAP) + 12.0,
        },
    ];
    let cut = |ui: &mut egui::Ui, text: &str| {
        ui.add(egui::Label::new(text).truncate());
    };
    let nothing = Settings::new();
    form::table(
        ui,
        &columns,
        items.len(),
        form::INPUT_ROW_HEIGHT,
        "Nothing is on it yet. Add an app, a file, a folder or a link.",
        |ui, row, column| {
            let item = match &items[row] {
                Setting::Table(item) => item,
                _ => &nothing,
            };
            let kind = text_of(item, "kind");
            match column {
                0 => cut(ui, &name_of(item)),
                1 => cut(ui, title(KINDS, &kind)),
                2 => {
                    let target = text_of(item, "target");
                    cut(
                        ui,
                        if kind == "action" {
                            title(ACTIONS, &target)
                        } else {
                            &target
                        },
                    );
                }
                _ => {
                    if form::icon_button(ui, row > 0, icon::UP, "Move Up").clicked() {
                        did = Some(Did::Up(row));
                    }
                    let last = row + 1 == items.len();
                    if form::icon_button(ui, !last, icon::DOWN, "Move Down").clicked() {
                        did = Some(Did::Down(row));
                    }
                    let edits = kind != "separator";
                    if form::icon_button(ui, edits, icon::EDIT, "Edit").clicked() {
                        did = Some(Did::Edit(row));
                    }
                    if form::icon_button(ui, true, icon::REMOVE, "Remove").clicked() {
                        did = Some(Did::Remove(row));
                    }
                }
            }
        },
    );
    did
}

/// The buttons under the table; whether they added something.
fn adds(
    ui: &mut egui::Ui,
    items: &mut Vec<Setting>,
    picking: bool,
    browse: &mut Option<ItemPick>,
    editing: &mut Option<Draft>,
    list: &mut bool,
) -> bool {
    let before = items.len();
    let room = before < MAX_ITEMS;
    ui.add_enabled_ui(room, |ui| {
        ui.horizontal_wrapped(|ui| {
            *list = form::button(ui, icon::ADD, "Add Installed App…").clicked();
            if form::button(ui, icon::ADD, "Add Command…").clicked() {
                *editing = Some(Draft::of_kind("command"));
            }
            for (label, pick) in [
                ("Add App File…", ItemPick::App),
                ("Add File…", ItemPick::File),
                ("Add Folder…", ItemPick::Folder),
            ] {
                let button = form::button_of(ui, icon::ADD, label);
                if ui.add_enabled(!picking, button).clicked() {
                    *browse = Some(pick);
                }
            }
            if form::button(ui, icon::ADD, "Add Link…").clicked() {
                *editing = Some(Draft::of_kind("url"));
            }
            if form::button(ui, icon::ADD, "Add Separator").clicked() {
                items.push(item("separator", ""));
            }
            egui::ComboBox::from_id_salt("dock action")
                .selected_text("Add Action")
                .show_ui(ui, |ui| {
                    crate::form::drag_list(ui);
                    for (action, title) in form::a_to_z(ACTIONS, |one| one.1) {
                        if ui.selectable_label(false, *title).clicked() {
                            items.push(item("action", action));
                        }
                    }
                });
        });
    });
    if !room {
        form::hint(ui, &format!("There can be at most {MAX_ITEMS} items."));
    }
    items.len() > before
}

/// The fields the item's kind has.
fn draft_form(ui: &mut egui::Ui, draft: &mut Draft) {
    let kind = text_of(&draft.fields, "kind");
    let mut fields = vec![("label", "Name", "Its own name")];
    match kind.as_str() {
        "url" => fields.push(("target", "Address", "https://example.com")),
        "command" => fields.extend([
            ("target", "Command", "shell:Downloads"),
            ("args", "Arguments", "None"),
            ("folder", "Start In", "Windows' choice"),
        ]),
        "app" => fields.extend([
            ("args", "Arguments", "None"),
            ("folder", "Start In", "Windows' choice"),
        ]),
        _ => {}
    }
    form::field_grid(ui, "dock item", LABELS, |ui| {
        for (key, label, hint) in fields {
            form::label(ui, label);
            let mut text = text_of(&draft.fields, key);
            let edit = form::line_edit(&mut text)
                .hint_text(hint)
                .desired_width(f32::INFINITY);
            if ui.add(edit).changed() {
                draft.fields.insert(key.into(), Setting::Text(text));
            }
            ui.end_row();
        }
    });
    if draft.finding.is_some() {
        form::hint(ui, "Looking for that program…");
    } else if kind == "command" {
        form::hint(
            ui,
            "What Windows' Run box takes: a program and its arguments, shell:Downloads, \
             ms-settings:display, shell:AppsFolder\\ and an app's ID, or \
             chrome_proxy.exe --app-id= and a web app's ID.",
        );
    } else if kind != "url" && kind != "action" {
        form::hint(
            ui,
            &format!("It opens {}.", text_of(&draft.fields, "target")),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(items: Vec<Setting>) -> DockItems {
        let mut dialog = DockItems::new(DockApps {
            list: Arc::new(|| Ok(Vec::new())),
            find: Arc::new(|_| None),
        });
        dialog.open("dock#1".into(), "Dock".into());
        dialog.open.as_mut().expect("open").items = Some(items);
        dialog
    }

    fn sent(message: Option<Message>) -> Vec<Setting> {
        match message {
            Some(Message::Change {
                change: Change::Items(LogLists(lists)),
                ..
            }) => match lists.get("items") {
                Some(Setting::List(items)) => items.clone(),
                _ => panic!("no items"),
            },
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn what_is_picked_goes_at_the_end() {
        let mut dialog = told(vec![item("separator", "")]);
        let items = sent(dialog.chosen(ItemPick::App, r"C:\Tools\Some App.exe"));
        assert_eq!(items.len(), 2);
        let Setting::Table(app) = &items[1] else {
            panic!("no table")
        };
        assert_eq!(name_of(app), "Some App");
        assert_eq!(text_of(app, "kind"), "app");
    }

    #[test]
    fn a_command_is_read_as_the_run_box_takes_it() {
        let program = |path: &str, args: &str| Typed::Program(path.into(), args.into());
        for (command, means) in [
            (
                "Shell:Downloads",
                Typed::Item("command", "shell:Downloads".into()),
            ),
            (
                "ms-settings:display",
                Typed::Item("command", "ms-settings:display".into()),
            ),
            (
                r"shell:appsfolder\A.B_c!App",
                Typed::Item("app", r"shell:AppsFolder\A.B_c!App".into()),
            ),
            (
                "https://example.com",
                Typed::Item("url", "https://example.com".into()),
            ),
            (
                r#" "C:\My Apps\a.exe" --app-id=x "#,
                program(r"C:\My Apps\a.exe", "--app-id=x"),
            ),
            (
                r"C:\My Apps\a.EXE --one two",
                program(r"C:\My Apps\a.EXE", "--one two"),
            ),
            ("notepad", program("notepad", "")),
            (r"C:\My Folder", program(r"C:\My Folder", "")),
        ] {
            assert_eq!(typed(command), means, "{command}");
        }
    }

    #[test]
    fn a_command_becomes_the_item_it_means() {
        let mut draft = Draft::of_kind("command");
        assert!(draft.read_command().is_err());
        draft.set("target", "chrome_proxy.exe --app-id=x".into());
        draft.set("args", "--more".into());
        let program = draft.read_command();
        assert_eq!(program, Ok(Some("chrome_proxy.exe".into())));
        assert_eq!(text_of(&draft.fields, "args"), "--app-id=x --more");
        // Tried again after it was not found, nothing is said twice.
        assert_eq!(draft.read_command(), program);
        assert_eq!(text_of(&draft.fields, "args"), "--app-id=x --more");
        draft.set("target", "ms-settings:".into());
        assert_eq!(draft.read_command(), Ok(None));
    }

    #[test]
    fn a_search_looks_at_the_name_and_the_kind() {
        let app = |name: &str, kind| InstalledApp {
            name: name.into(),
            target: String::new(),
            kind,
        };
        let apps = [
            app("Calculator", "Store App"),
            app("Mail", "Chrome App"),
            app("Mail Store", "Desktop App"),
        ];
        assert_eq!(matching(&apps, ""), [0, 1, 2]);
        assert_eq!(matching(&apps, "STORE"), [0, 2]);
        assert_eq!(matching(&apps, "chrome mail"), [1]);
    }

    #[test]
    fn rows_move_and_go() {
        let mut items = vec![item("url", "a"), item("url", "b"), item("url", "c")];
        assert!(act(&mut items, &Did::Down(0)));
        assert_eq!(items[0], item("url", "b"));
        assert!(act(&mut items, &Did::Up(2)));
        assert_eq!(items[1], item("url", "c"));
        assert!(!act(&mut items, &Did::Up(0)));
        assert!(!act(&mut items, &Did::Down(2)));
        assert!(act(&mut items, &Did::Remove(0)));
        assert_eq!(items.len(), 2);
    }

    #[test]
    fn a_link_is_a_web_address_and_an_empty_field_is_left_out() {
        let mut draft = Draft::of_kind("url");
        draft.set("target", "file:///C:/a".into());
        draft.set("label", "  ".into());
        assert!(draft.item().is_err());
        let address = Setting::Text(" https://example.com ".into());
        draft.fields.insert("target".into(), address);
        assert_eq!(draft.item(), Ok(item("url", "https://example.com")));
    }
}
