//! The dock's dialog (docs/specs/dock.md §3): what is on it, in order. What
//! is added here is what the user chose, so it opens without asking.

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
}

impl Draft {
    /// The item, if it is right.
    fn item(&self) -> Result<Setting, String> {
        let mut table = Settings::new();
        for (key, value) in &self.fields {
            match value {
                Setting::Text(text) if text.trim().is_empty() => {}
                Setting::Text(text) => {
                    table.insert(key.clone(), Setting::Text(text.trim().to_owned()));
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
    wrong: Option<String>,
}

/// What was done to the table.
enum Did {
    Up(usize),
    Down(usize),
    Remove(usize),
    Edit(usize),
}

#[derive(Default)]
pub struct DockItems {
    open: Option<Open>,
}

impl DockItems {
    pub fn open(&mut self, id: String, name: String) {
        self.open = Some(Open {
            id,
            name,
            items: None,
            asked: None,
            editing: None,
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
        let (mut changed, mut done) = (false, false);
        let modal = egui::Modal::new(egui::Id::unique("dock items")).show(ctx, |ui| {
            ui.set_width(WIDTH.min(screen.x - 80.0));
            ui.spacing_mut().item_spacing.y = form::ROW_GAP;
            ui.heading(match &open.editing {
                None => format!("Items of {}", open.name),
                Some(Draft { at: None, .. }) => "Add Link".into(),
                Some(_) => "Edit Item".into(),
            });
            let Some(items) = &mut open.items else {
                form::hint(ui, "Asking Zenith what is on it…");
                done = form::button(ui, icon::NO, "Close").clicked();
                return;
            };
            if let Some(draft) = &mut open.editing {
                draft_form(ui, draft);
            } else {
                egui::ScrollArea::vertical()
                    .max_height((screen.y - 260.0).max(120.0))
                    .show(ui, |ui| match table(ui, items) {
                        None => {}
                        Some(Did::Edit(row)) => {
                            if let Some(Setting::Table(fields)) = items.get(row) {
                                open.editing = Some(Draft {
                                    at: Some(row),
                                    fields: fields.clone(),
                                });
                            }
                        }
                        Some(did) => changed = act(items, &did),
                    });
                changed |= adds(ui, items, picking, browse, &mut open.editing);
            }
            if let Some(wrong) = &open.wrong {
                form::warning(ui, &format!("Not saved: {wrong}."));
            }
            form::centred_row(ui, |ui| {
                let Some(draft) = &open.editing else {
                    done = form::button(ui, icon::YES, "Done").clicked();
                    return;
                };
                if form::button(ui, icon::YES, "Save").clicked() {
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
            if !done && open.editing.take().is_some() {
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
) -> bool {
    let before = items.len();
    let room = before < MAX_ITEMS;
    ui.add_enabled_ui(room, |ui| {
        ui.horizontal_wrapped(|ui| {
            for (label, pick) in [
                ("Add App…", ItemPick::App),
                ("Add File…", ItemPick::File),
                ("Add Folder…", ItemPick::Folder),
            ] {
                let button = form::button_of(ui, icon::ADD, label);
                if ui.add_enabled(!picking, button).clicked() {
                    *browse = Some(pick);
                }
            }
            if form::button(ui, icon::ADD, "Add Link…").clicked() {
                *editing = Some(Draft {
                    at: None,
                    fields: Settings::from([("kind".to_owned(), Setting::Text("url".into()))]),
                });
            }
            if form::button(ui, icon::ADD, "Add Separator").clicked() {
                items.push(item("separator", ""));
            }
            egui::ComboBox::from_id_salt("dock action")
                .selected_text("Add Action")
                .show_ui(ui, |ui| {
                    for (action, title) in ACTIONS {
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
    if kind != "url" && kind != "action" {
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
        let mut dialog = DockItems::default();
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
        let mut draft = Draft {
            at: None,
            fields: Settings::from([
                ("kind".to_owned(), Setting::Text("url".into())),
                ("target".to_owned(), Setting::Text("file:///C:/a".into())),
                ("label".to_owned(), Setting::Text("  ".into())),
            ]),
        };
        assert!(draft.item().is_err());
        let address = Setting::Text(" https://example.com ".into());
        draft.fields.insert("target".into(), address);
        assert_eq!(draft.item(), Ok(item("url", "https://example.com")));
    }
}
