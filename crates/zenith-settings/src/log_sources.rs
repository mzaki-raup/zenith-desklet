//! The Log Scroller's dialog (docs/specs/log-scroller.md §3): what it
//! follows, its filters and its highlight rules. Every change is sent at
//! once, as on the pages; a source chosen here is one the user approved.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

use eframe::egui::{self, RichText};
use zenith_core::ipc::{Change, LogLists, LogsCount, LogsInfo, Message, SourceState};
use zenith_core::widget::{Setting, Settings};
use zenith_providers::logs::{MAX_RULES, MAX_SOURCES, Rule, Source};

use crate::form::{self, Column, icon};

/// What the dialog can list for the user to pick from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogList {
    /// Windows' Event Log channels.
    Channels,
    /// The Linux distributions in WSL.
    Distros,
}

/// Lists them, or says why not. Blocks: called on a thread of its own.
pub type ListLogs = Arc<dyn Fn(LogList) -> Result<Vec<String>, String> + Send + Sync>;

const WIDTH: f32 = 760.0;
const LABELS: f32 = 110.0;
const CONTROL: f32 = 200.0;
/// The most of a long list drawn at once; the search finds the rest.
const LISTED: usize = 100;

/// A source's kinds, as `layout.toml` and the user know them.
const KINDS: &[(&str, &str)] = &[
    ("zenith", "Zenith's Log"),
    ("eventlog", "Windows Event Log"),
    ("file", "File"),
    ("folder", "Newest File in a Folder"),
    ("wsl", "File in WSL"),
    ("ssh", "File over SSH"),
    ("command", "Command"),
];

const COLOURS: &[(&str, &str)] = &[
    ("accent", "Accent"),
    ("accent_alt", "Secondary"),
    ("text_dim", "Label Text"),
    ("warn", "Warning"),
    ("crit", "Critical"),
];

const LEVELS: &[(&str, &str)] = &[
    ("", "Everything"),
    ("debug", "Debug and Up"),
    ("info", "Info and Up"),
    ("warn", "Warnings and Errors"),
    ("error", "Errors Only"),
];

const FORMATS: &[(&str, &str)] = &[
    ("auto", "Find the Time and Level"),
    ("plain", "Plain Text"),
    ("json", "JSON Lines"),
    ("pattern", "Pattern"),
];

const FILTERS: &[(&str, &str)] = &[("include", "Show Only"), ("exclude", "Hide")];

/// What `name` is called, or itself.
fn title<'a>(of: &[(&str, &'a str)], name: &'a str) -> &'a str {
    of.iter()
        .find(|(known, _)| *known == name)
        .map_or(name, |(_, title)| title)
}

/// "3 sources, 1 waiting for approval", for the widget's pane.
pub fn summary(logs: LogsCount) -> String {
    let mut out = match logs.sources {
        0 => "No sources".to_owned(),
        1 => "1 source".to_owned(),
        n => format!("{n} sources"),
    };
    if logs.waiting > 0 {
        out.push_str(&format!(", {} waiting for approval", logs.waiting));
    }
    if logs.problems > 0 {
        out.push_str(&format!(", {} with a problem", logs.problems));
    }
    out
}

fn text_of(table: &Settings, key: &str) -> String {
    match table.get(key) {
        Some(Setting::Text(text)) => text.clone(),
        _ => String::new(),
    }
}

/// The tables of the list `key`.
fn list_of(lists: &Settings, key: &str) -> Vec<Settings> {
    match lists.get(key) {
        Some(Setting::List(list)) => list
            .iter()
            .map(|item| match item {
                Setting::Table(table) => table.clone(),
                _ => Settings::new(),
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// The fields that say what each kind reads: the key and its label.
fn fields(kind: &str) -> &'static [(&'static str, &'static str)] {
    match kind {
        "zenith" => &[("category", "Category")],
        "eventlog" => &[("channel", "Channel")],
        "file" => &[("path", "File")],
        "folder" => &[("path", "Folder"), ("pattern", "File Names")],
        "wsl" => &[("distro", "Distribution"), ("path", "Path")],
        "ssh" => &[("host", "Host"), ("path", "Path")],
        "command" => &[("command", "Command")],
        _ => &[],
    }
}

/// What a source reads, in one line.
fn reads(source: &Settings) -> String {
    let kind = text_of(source, "kind");
    let parts: Vec<String> = fields(&kind)
        .iter()
        .map(|(key, _)| text_of(source, key))
        .filter(|text| !text.is_empty())
        .collect();
    if parts.is_empty() && kind == "zenith" {
        "Every category".into()
    } else {
        parts.join("  ·  ")
    }
}

/// A source as it is being typed: every key as text.
#[derive(Clone, Debug, PartialEq)]
struct Draft {
    fields: Settings,
    /// `format`, and the pattern when it is one.
    format: String,
    pattern: String,
}

impl Draft {
    fn of(source: &Settings) -> Self {
        let written = text_of(source, "format");
        let (format, pattern) = match written.as_str() {
            "" => ("auto".to_owned(), String::new()),
            "auto" | "plain" | "json" => (written, String::new()),
            _ => ("pattern".to_owned(), written),
        };
        let mut fields = source.clone();
        fields.remove("format");
        if !fields.contains_key("color") {
            fields.insert("color".into(), Setting::Text("accent".into()));
        }
        Self {
            fields,
            format,
            pattern,
        }
    }

    fn new() -> Self {
        Self::of(&Settings::from([(
            "kind".to_owned(),
            Setting::Text("eventlog".into()),
        )]))
    }

    fn kind(&self) -> String {
        text_of(&self.fields, "kind")
    }

    fn set(&mut self, key: &str, value: String) {
        self.fields.insert(key.into(), Setting::Text(value));
    }

    /// The source to save: only what its kind has, and nothing empty.
    fn source(&self) -> Result<Settings, String> {
        let kind = self.kind();
        let mut out = Settings::new();
        let keys = fields(&kind).iter().map(|(key, _)| *key);
        for key in keys.chain(["kind", "label", "color", "min_level"]) {
            let text = text_of(&self.fields, key);
            let text = match key {
                "path" => form::path_of(&text),
                _ => text.trim(),
            };
            if !text.is_empty() {
                out.insert(key.into(), Setting::Text(text.into()));
            }
        }
        match self.format.as_str() {
            "auto" => {}
            "pattern" if self.pattern.trim().is_empty() => {
                return Err("a pattern is needed to read the lines with".into());
            }
            "pattern" => {
                out.insert("format".into(), Setting::Text(self.pattern.trim().into()));
            }
            format => {
                out.insert("format".into(), Setting::Text(format.into()));
            }
        }
        Source::read(&out)?;
        Ok(out)
    }
}

enum Editing {
    /// A source: the one at this place, or a new one.
    Source(Option<usize>, Draft),
    /// A rule of `filters` or `highlights`.
    Rule {
        list: &'static str,
        at: Option<usize>,
        kind: String,
        text: String,
        pattern: bool,
    },
}

struct Open {
    /// The instance's id and what the user calls it.
    id: String,
    name: String,
    info: Option<LogsInfo>,
    /// The `State` the host was last asked after.
    asked: Option<u64>,
    editing: Option<Editing>,
    /// Why what is being edited can't be saved.
    wrong: Option<String>,
    search: String,
}

/// A list that takes a moment to get.
#[derive(Default)]
struct Listing {
    coming: Option<Receiver<Result<Vec<String>, String>>>,
    got: Option<Result<Vec<String>, String>>,
}

impl Listing {
    /// The list, asked for on a thread the first time.
    fn get(
        &mut self,
        what: LogList,
        list: &ListLogs,
        ctx: &egui::Context,
    ) -> Option<&Result<Vec<String>, String>> {
        if self.got.is_none() && self.coming.is_none() {
            let (send, coming) = channel();
            let (list, ctx) = (Arc::clone(list), ctx.clone());
            let started = std::thread::Builder::new()
                .name("log-list".into())
                .spawn(move || {
                    // Fails only once the window is gone.
                    let _ = send.send(list(what));
                    ctx.request_repaint();
                });
            match started {
                Ok(_) => self.coming = Some(coming),
                Err(e) => self.got = Some(Err(e.to_string())),
            }
        }
        if let Some(got) = self.coming.as_ref().and_then(|c| c.try_recv().ok()) {
            self.got = Some(got);
            self.coming = None;
        }
        self.got.as_ref()
    }
}

pub struct LogSources {
    list: ListLogs,
    channels: Listing,
    distros: Listing,
    open: Option<Open>,
}

impl LogSources {
    pub fn new(list: ListLogs) -> Self {
        Self {
            list,
            channels: Listing::default(),
            distros: Listing::default(),
            open: None,
        }
    }

    pub fn open(&mut self, id: String, name: String) {
        // What is installed may be another since the last time.
        self.channels = Listing::default();
        self.distros = Listing::default();
        self.open = Some(Open {
            id,
            name,
            info: None,
            asked: None,
            editing: None,
            wrong: None,
            search: String::new(),
        });
    }

    pub fn close(&mut self) {
        self.open = None;
    }

    /// Browse… found this.
    pub fn chosen(&mut self, path: String) {
        if let Some(Open {
            editing: Some(Editing::Source(_, draft)),
            ..
        }) = &mut self.open
        {
            draft.set("path", path);
        }
    }

    /// Draws the dialog while it is open. `told` is what the host answered,
    /// `browse` is set when a file (`false`) or a folder is to be picked.
    pub fn ui(
        &mut self,
        ctx: &egui::Context,
        states: u64,
        told: Option<LogsInfo>,
        picking: bool,
        messages: &mut Vec<Message>,
        browse: &mut Option<bool>,
    ) {
        let Some(open) = &mut self.open else {
            return;
        };
        if let Some(told) = told.filter(|told| told.id == open.id) {
            open.info = Some(told);
        }
        // The host says so with a new State when a source is doing
        // something else.
        if open.asked != Some(states) {
            open.asked = Some(states);
            messages.push(Message::AskLogs {
                id: open.id.clone(),
            });
        }
        let screen = ctx.content_rect().size();
        let mut lists = open.info.as_ref().map(|info| info.lists.0.clone());
        let mut changed = false;
        let mut done = false;
        let modal = egui::Modal::new(egui::Id::unique("log sources")).show(ctx, |ui| {
            ui.set_width(WIDTH.min(screen.x - 80.0));
            ui.spacing_mut().item_spacing.y = form::ROW_GAP;
            let heading = match &open.editing {
                None => format!("Sources of {}", open.name),
                Some(Editing::Source(None, _)) => "Add Source".into(),
                Some(Editing::Source(..)) => "Edit Source".into(),
                Some(Editing::Rule { list, .. }) if *list == "filters" => "Filter".into(),
                Some(Editing::Rule { .. }) => "Highlight Rule".into(),
            };
            ui.heading(heading);
            let Some(lists) = &mut lists else {
                form::hint(ui, "Asking Zenith what it follows…");
                done = form::button(ui, icon::NO, "Close").clicked();
                return;
            };
            crate::form::scroll(
                ui,
                egui::ScrollArea::vertical().max_height((screen.y - 190.0).max(160.0)),
                |ui| match &mut open.editing {
                    None => {
                        let info = open.info.as_ref();
                        let states = info.map_or(&[][..], |info| &info.states);
                        let edit = tables(ui, lists, states, &mut changed);
                        if edit.is_some() {
                            (open.editing, open.wrong) = (edit, None);
                            open.search.clear();
                        }
                    }
                    Some(Editing::Source(_, draft)) => source_form(
                        ui,
                        draft,
                        &mut open.search,
                        &self.list,
                        (&mut self.channels, &mut self.distros),
                        picking,
                        browse,
                    ),
                    Some(Editing::Rule {
                        list,
                        kind,
                        text,
                        pattern,
                        ..
                    }) => rule_form(ui, list, kind, text, pattern),
                },
            );
            if let Some(wrong) = &open.wrong {
                form::warning(ui, &format!("Not saved: {wrong}."));
            }
            form::centred_row(ui, |ui| {
                let Some(editing) = &open.editing else {
                    done = form::button(ui, icon::YES, "Done").clicked();
                    return;
                };
                if form::button(ui, icon::YES, "Save").clicked() {
                    match save(editing, lists) {
                        Ok(()) => {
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
        if changed && let Some(lists) = lists {
            messages.push(Message::Change {
                id: open.id.clone(),
                change: Change::Logs(LogLists(lists)),
            });
            messages.push(Message::AskLogs {
                id: open.id.clone(),
            });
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

/// Puts what was edited into `lists`, if it is right.
fn save(editing: &Editing, lists: &mut Settings) -> Result<(), String> {
    let (key, at, item) = match editing {
        Editing::Source(at, draft) => {
            let mut source = draft.source()?;
            source.insert("approve".into(), Setting::Bool(true));
            ("sources", *at, source)
        }
        Editing::Rule {
            list,
            at,
            kind,
            text,
            pattern,
        } => {
            let highlight = *list == "highlights";
            let mut rule = Settings::from([
                (
                    if highlight { "color" } else { "kind" }.to_owned(),
                    Setting::Text(kind.clone()),
                ),
                ("text".to_owned(), Setting::Text(text.clone())),
            ]);
            if *pattern {
                rule.insert("pattern".into(), Setting::Bool(true));
            }
            let alone = Setting::List(vec![Setting::Table(rule.clone())]);
            Rule::read_all(Some(&alone), highlight)?;
            (*list, *at, rule)
        }
    };
    let list = lists
        .entry(key.to_owned())
        .or_insert_with(|| Setting::List(Vec::new()));
    let Setting::List(list) = list else {
        return Err(format!("{key} is not a list"));
    };
    match at.and_then(|at| list.get_mut(at)) {
        Some(slot) => *slot = Setting::Table(item),
        None => list.push(Setting::Table(item)),
    }
    Ok(())
}

/// Takes one out of the list `key`.
fn remove(lists: &mut Settings, key: &str, at: usize) {
    if let Some(Setting::List(list)) = lists.get_mut(key)
        && at < list.len()
    {
        list.remove(at);
    }
}

fn cut(ui: &mut egui::Ui, text: impl Into<egui::WidgetText>) -> egui::Response {
    ui.add(egui::Label::new(text).truncate())
}

/// The three tables. What is to be edited, if a button asks for it.
fn tables(
    ui: &mut egui::Ui,
    lists: &mut Settings,
    states: &[SourceState],
    changed: &mut bool,
) -> Option<Editing> {
    let mut edit = None;
    let sources = list_of(lists, "sources");
    form::section(ui, "Sources", |ui| {
        form::hint(
            ui,
            "Zenith opens only what you choose here. Lines from every source are shown in one list, in the order they were written.",
        );
        let columns = [
            Column {
                name: "Label",
                width: 110.0,
            },
            Column {
                name: "Kind",
                width: 140.0,
            },
            Column {
                name: "Reads",
                width: 0.0,
            },
            Column {
                name: "State",
                width: 140.0,
            },
            Column {
                name: "",
                width: 136.0,
            },
        ];
        let (mut gone, mut approved) = (None, None);
        form::table(
            ui,
            &columns,
            sources.len(),
            form::INPUT_ROW_HEIGHT,
            "It follows nothing yet. Add a source.",
            |ui, row, column| {
                let source = &sources[row];
                let kind = text_of(source, "kind");
                let state = states.get(row);
                match column {
                    0 => {
                        let label = text_of(source, "label");
                        cut(ui, if label.is_empty() { kind } else { label });
                    }
                    1 => {
                        cut(ui, title(KINDS, &kind));
                    }
                    2 => {
                        cut(ui, reads(source));
                    }
                    3 => match state {
                        Some(SourceState::Following) => {
                            ui.label("Following");
                        }
                        Some(SourceState::Paused) => {
                            ui.label(RichText::new("Paused").weak())
                                .on_hover_text("The widget is hidden");
                        }
                        Some(SourceState::NeedsApproval) => {
                            let colour = ui.visuals().warn_fg_color;
                            ui.label(RichText::new("Needs Approval").color(colour));
                        }
                        Some(SourceState::Problem(why)) => {
                            let colour = ui.visuals().warn_fg_color;
                            // A reason is a status line here: a sentence.
                            let why = zenith_core::format::sentence(why);
                            cut(ui, RichText::new(&*why).color(colour)).on_hover_text(&*why);
                        }
                        None => {}
                    },
                    _ => {
                        let waits = state == Some(&SourceState::NeedsApproval);
                        if form::icon_button(ui, waits, icon::PERMISSIONS, "Approve").clicked() {
                            approved = Some(row);
                        }
                        if form::icon_button(ui, true, icon::EDIT, "Edit").clicked() {
                            edit = Some(Editing::Source(Some(row), Draft::of(source)));
                        }
                        if form::icon_button(ui, true, icon::REMOVE, "Remove").clicked() {
                            gone = Some(row);
                        }
                    }
                }
            },
        );
        if let Some(row) = approved
            && let Some(Setting::List(list)) = lists.get_mut("sources")
            && let Some(Setting::Table(source)) = list.get_mut(row)
        {
            source.insert("approve".into(), Setting::Bool(true));
            *changed = true;
        }
        if let Some(row) = gone {
            remove(lists, "sources", row);
            *changed = true;
        }
        let add = form::button_of(ui, icon::ADD, "Add Source");
        if ui
            .add_enabled(sources.len() < MAX_SOURCES, add)
            .on_disabled_hover_text(format!("A Log Scroller has at most {MAX_SOURCES} sources"))
            .clicked()
        {
            edit = Some(Editing::Source(None, Draft::new()));
        }
    });
    for (key, name, empty, first, adds) in [
        (
            "filters",
            "Filters",
            "Every line is shown.",
            "Lines",
            "Add Filter",
        ),
        (
            "highlights",
            "Highlights",
            "Only the word of a line's level is coloured.",
            "Colour",
            "Add Highlight",
        ),
    ] {
        form::section(ui, name, |ui| {
            let rules = list_of(lists, key);
            let kind_key = if key == "filters" { "kind" } else { "color" };
            let kinds = if key == "filters" { FILTERS } else { COLOURS };
            let start = if key == "filters" { "include" } else { "crit" };
            let of = |rule: &Settings| {
                let kind = text_of(rule, kind_key);
                if kind.is_empty() { start.into() } else { kind }
            };
            let is_pattern = |rule: &Settings| rule.get("pattern") == Some(&Setting::Bool(true));
            let columns = [
                Column {
                    name: first,
                    width: 140.0,
                },
                Column {
                    name: "With",
                    width: 0.0,
                },
                Column {
                    name: "Matching",
                    width: 110.0,
                },
                Column {
                    name: "",
                    width: 96.0,
                },
            ];
            let mut gone = None;
            ui.push_id(key, |ui| {
                form::table(
                    ui,
                    &columns,
                    rules.len(),
                    form::INPUT_ROW_HEIGHT,
                    empty,
                    |ui, row, column| {
                        let rule = &rules[row];
                        match column {
                            0 => {
                                cut(ui, title(kinds, &of(rule)));
                            }
                            1 => {
                                cut(ui, text_of(rule, "text"));
                            }
                            2 => {
                                ui.label(if is_pattern(rule) { "Pattern" } else { "Text" });
                            }
                            _ => {
                                if form::icon_button(ui, true, icon::EDIT, "Edit").clicked() {
                                    edit = Some(Editing::Rule {
                                        list: key,
                                        at: Some(row),
                                        kind: of(rule),
                                        text: text_of(rule, "text"),
                                        pattern: is_pattern(rule),
                                    });
                                }
                                if form::icon_button(ui, true, icon::REMOVE, "Remove").clicked() {
                                    gone = Some(row);
                                }
                            }
                        }
                    },
                );
            });
            if let Some(row) = gone {
                remove(lists, key, row);
                *changed = true;
            }
            let add = form::button_of(ui, icon::ADD, adds);
            if ui
                .add_enabled(rules.len() < MAX_RULES, add)
                .on_disabled_hover_text(format!("There can be at most {MAX_RULES}"))
                .clicked()
            {
                edit = Some(Editing::Rule {
                    list: key,
                    at: None,
                    kind: start.into(),
                    text: String::new(),
                    pattern: false,
                });
            }
        });
    }
    edit
}

/// A dropdown over `options`, by name; the one with none stands for no
/// choice, and stays on top.
fn choose(ui: &mut egui::Ui, id: &str, options: &[(&str, &str)], now: &mut String) {
    egui::ComboBox::from_id_salt(id)
        .width(CONTROL)
        .selected_text(title(options, now).to_owned())
        .show_ui(ui, |ui| {
            crate::form::drag_list(ui);
            let mut all = form::a_to_z(options, |one| one.1);
            all.sort_by_key(|one| !one.0.is_empty());
            for (name, title) in all {
                ui.selectable_value(now, (*name).to_owned(), *title);
            }
        });
}

fn source_form(
    ui: &mut egui::Ui,
    draft: &mut Draft,
    search: &mut String,
    list: &ListLogs,
    (channels, distros): (&mut Listing, &mut Listing),
    picking: bool,
    browse: &mut Option<bool>,
) {
    let ctx = ui.ctx().clone();
    form::field_grid(ui, "log source", LABELS, |ui| {
        form::label(ui, "Kind");
        let mut kind = draft.kind();
        choose(ui, "log kind", KINDS, &mut kind);
        draft.set("kind", kind.clone());
        ui.end_row();
        for (key, name) in fields(&kind) {
            form::label(ui, name);
            let mut value = text_of(&draft.fields, key);
            match (kind.as_str(), *key) {
                ("zenith", _) => {
                    let mut all = vec![("", "Every Category")];
                    all.extend(
                        zenith_log::Category::ALL
                            .iter()
                            .map(|c| (c.name(), c.name())),
                    );
                    choose(ui, "log category", &all, &mut value);
                }
                ("wsl", "distro") => {
                    let mut all = vec![("", "The Default One")];
                    let got = distros.get(LogList::Distros, list, &ctx);
                    if let Some(Ok(names)) = got {
                        all.extend(names.iter().map(|n| (n.as_str(), n.as_str())));
                    }
                    choose(ui, "log distro", &all, &mut value);
                    ui.end_row();
                    match got {
                        None => form::row_hint(ui, "Asking WSL what is installed…"),
                        Some(Err(why)) => {
                            form::row_hint(ui, &format!("WSL did not answer: {why}."));
                        }
                        Some(Ok(names)) if names.is_empty() => {
                            form::row_hint(ui, "WSL has no distribution installed.");
                        }
                        _ => {}
                    }
                    draft.set(key, value);
                    continue;
                }
                ("file" | "folder", "path") => form::centred_row(ui, |ui| {
                    ui.add(form::line_edit(&mut value).desired_width(ui.available_width() - 130.0));
                    let button = form::button_of(ui, icon::FOLDER, "Browse…");
                    if ui.add_enabled(!picking, button).clicked() {
                        *browse = Some(kind == "folder");
                    }
                }),
                _ => {
                    let example = match (kind.as_str(), *key) {
                        ("eventlog", _) => "System",
                        ("folder", _) => "*.log",
                        ("wsl" | "ssh", "path") => "/var/log/syslog",
                        ("ssh", _) => "user@server",
                        _ => "docker logs -f web",
                    };
                    ui.add(
                        form::line_edit(&mut value)
                            .hint_text(example)
                            .desired_width(f32::INFINITY),
                    );
                }
            }
            draft.set(key, value);
            ui.end_row();
        }
        match kind.as_str() {
            "eventlog" => form::control_row(ui, |ui| {
                if let Some(channel) = channel_list(ui, search, channels, list, &ctx) {
                    draft.set("channel", channel);
                }
            }),
            "ssh" => form::row_hint(
                ui,
                "Uses your own SSH key and settings. Zenith never asks for a password. Connect to a new host once in a terminal first.",
            ),
            "command" => form::row_hint(
                ui,
                "Runs under your account while the widget is shown, and each line it prints is shown. For a pipe, start it with cmd /c.",
            ),
            _ => {}
        }
        form::label(ui, "Label");
        let mut label = text_of(&draft.fields, "label");
        ui.add(
            form::line_edit(&mut label)
                .hint_text("Shown with Show Source")
                .desired_width(CONTROL),
        );
        draft.set("label", label);
        ui.end_row();
        form::label(ui, "Colour");
        let mut colour = text_of(&draft.fields, "color");
        choose(ui, "log colour", COLOURS, &mut colour);
        draft.set("color", colour);
        ui.end_row();
        form::label(ui, "Levels");
        let mut level = text_of(&draft.fields, "min_level");
        choose(ui, "log level", LEVELS, &mut level);
        draft.set("min_level", level);
        ui.end_row();
        if kind != "eventlog" {
            form::label(ui, "Lines Are");
            choose(ui, "log format", FORMATS, &mut draft.format);
            ui.end_row();
            if draft.format == "pattern" {
                form::sub_label(ui, "Pattern");
                ui.add(
                    form::line_edit(&mut draft.pattern)
                        .hint_text(r"^(?<time>\S+) (?<level>\w+) (?<message>.*)")
                        .desired_width(f32::INFINITY),
                );
                ui.end_row();
                form::row_hint(
                    ui,
                    "A regular expression with the named groups time, level, source and message.",
                );
            }
        }
    });
}

/// The Event Log's channels to pick one from, with a search over them.
fn channel_list(
    ui: &mut egui::Ui,
    search: &mut String,
    channels: &mut Listing,
    list: &ListLogs,
    ctx: &egui::Context,
) -> Option<String> {
    let mut picked = None;
    ui.vertical(|ui| {
        ui.add(
            form::line_edit(search)
                .hint_text("Search the channels")
                .desired_width(f32::INFINITY),
        );
        match channels.get(LogList::Channels, list, ctx) {
            None => form::hint(ui, "Asking Windows for its channels…"),
            Some(Err(why)) => form::warning(ui, &format!("The channels can't be listed: {why}.")),
            Some(Ok(names)) => {
                let wanted = search.trim().to_lowercase();
                let found: Vec<&String> = names
                    .iter()
                    .filter(|name| name.to_lowercase().contains(&wanted))
                    .take(LISTED)
                    .collect();
                if found.is_empty() {
                    form::hint(ui, "No channel has that in its name.");
                }
                crate::form::scroll(
                    ui,
                    egui::ScrollArea::vertical()
                        .id_salt("channels")
                        .max_height(130.0),
                    |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().interact_size.y = 22.0;
                        ui.spacing_mut().item_spacing.y = 0.0;
                        for name in found {
                            if ui.selectable_label(false, name).clicked() {
                                picked = Some(name.clone());
                            }
                        }
                    },
                );
            }
        }
        form::hint(
            ui,
            "The Security channel needs Zenith to run as administrator.",
        );
    });
    picked
}

fn rule_form(
    ui: &mut egui::Ui,
    list: &str,
    kind: &mut String,
    text: &mut String,
    pattern: &mut bool,
) {
    let filter = list == "filters";
    form::field_grid(ui, "log rule", LABELS, |ui| {
        form::label(ui, if filter { "Lines" } else { "Colour" });
        choose(
            ui,
            "rule kind",
            if filter { FILTERS } else { COLOURS },
            kind,
        );
        ui.end_row();
        form::label(ui, "With");
        ui.add(form::line_edit(text).desired_width(f32::INFINITY));
        ui.end_row();
        form::control_row(ui, |ui| {
            ui.checkbox(pattern, "Pattern")
                .on_hover_text("The text is a regular expression")
        });
        form::row_hint(
            ui,
            if filter {
                "Capitals don't matter in plain text. With any Show Only filter, a line must match one of them."
            } else {
                "Capitals don't matter in plain text. The first rule that matches a line colours it."
            },
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(pairs: &[(&str, &str)]) -> Settings {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), Setting::Text((*v).to_owned())))
            .collect()
    }

    #[test]
    fn every_kind_comes_out_of_the_form_as_it_went_in() {
        for source in [
            table(&[("kind", "zenith"), ("color", "accent")]),
            table(&[("kind", "zenith"), ("category", "fetch"), ("color", "crit")]),
            table(&[
                ("kind", "eventlog"),
                ("channel", "System"),
                ("min_level", "warn"),
                ("color", "warn"),
            ]),
            table(&[
                ("kind", "file"),
                ("path", r"D:\a.log"),
                ("color", "accent"),
                ("format", "json"),
            ]),
            table(&[
                ("kind", "folder"),
                ("path", r"D:\logs"),
                ("pattern", "*.txt"),
                ("color", "accent"),
            ]),
            table(&[
                ("kind", "wsl"),
                ("distro", "Ubuntu"),
                ("path", "/a"),
                ("color", "accent"),
            ]),
            table(&[
                ("kind", "ssh"),
                ("host", "me@web"),
                ("path", "/a"),
                ("color", "accent"),
                ("label", "web"),
            ]),
            table(&[
                ("kind", "command"),
                ("command", "docker logs -f web"),
                ("color", "accent"),
                ("format", "^(?<message>.*)$"),
            ]),
        ] {
            assert_eq!(Draft::of(&source).source().as_ref(), Ok(&source));
        }
    }

    #[test]
    fn another_kind_leaves_the_old_ones_fields_out_and_a_wrong_one_is_not_saved() {
        let mut draft = Draft::of(&table(&[("kind", "ssh"), ("host", "web"), ("path", "/a")]));
        draft.set("kind", "command".into());
        assert!(draft.source().is_err());
        draft.set("command", "ping -t web".into());
        let source = draft.source().expect("right");
        assert!(!source.contains_key("host") && !source.contains_key("path"));

        let mut lists = Settings::new();
        save(&Editing::Source(None, draft), &mut lists).expect("saved");
        let saved = list_of(&lists, "sources");
        assert_eq!(saved[0].get("approve"), Some(&Setting::Bool(true)));
        let rule = |text: &str| Editing::Rule {
            list: "filters",
            at: None,
            kind: "exclude".into(),
            text: text.into(),
            pattern: true,
        };
        assert!(save(&rule("("), &mut lists).is_err());
        assert!(!lists.contains_key("filters"));
        save(&rule("a+"), &mut lists).expect("saved");
        remove(&mut lists, "sources", 0);
        assert_eq!(list_of(&lists, "sources").len(), 0);
        assert_eq!(list_of(&lists, "filters").len(), 1);
    }

    #[test]
    fn the_pane_says_how_many_wait_and_how_many_are_wrong() {
        let count = |sources, waiting, problems| {
            summary(LogsCount {
                sources,
                waiting,
                problems,
            })
        };
        assert_eq!(count(0, 0, 0), "No sources");
        assert_eq!(count(1, 0, 0), "1 source");
        assert_eq!(
            count(3, 1, 1),
            "3 sources, 1 waiting for approval, 1 with a problem"
        );
    }
}
