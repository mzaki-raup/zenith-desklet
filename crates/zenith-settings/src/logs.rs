//! The Logs page (docs/specs/settings-app.md §4.8): the files under `logs/`
//! followed live by this process, filtered by category, level, widget and
//! text; a level per category, applied by Zenith at once; and Export Logs.

use std::collections::{BTreeSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui::{self, RichText};
use tracing::Level;
use zenith_core::config::LogLevel;
use zenith_core::ipc::{Message, State};

use crate::form::{self, icon};
use zenith_log::{Category, Follower, Line};

/// The most lines held; older ones drop.
const HELD: usize = 10_000;
/// How often the files are looked at for new lines and a rollover: the
/// only polling in the window, and only while this page is open.
const LOOK_EVERY: Duration = Duration::from_millis(250);

/// Writes the redacted zip and says where it is, or why not. Reads and
/// compresses every log: called on a thread of its own.
pub type ExportLogs = Arc<dyn Fn() -> Result<PathBuf, String> + Send + Sync>;

/// A folder of Zenith's the page can open in File Explorer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Folder {
    Logs,
    Exports,
    IconPacks,
    Consoles,
}

/// Opens one of Zenith's folders; why not, if it couldn't.
pub type OpenFolder = Box<dyn Fn(Folder) -> Result<(), String>>;

/// What the view shows of the lines it holds.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Filter {
    /// Categories not shown.
    hidden: BTreeSet<String>,
    /// The least severe level shown.
    lowest: Level,
    /// Part of a widget's id or name, anywhere in the line.
    widget: String,
    /// Any text in the line.
    text: String,
}

impl Default for Filter {
    fn default() -> Self {
        Self {
            hidden: BTreeSet::new(),
            lowest: Level::TRACE,
            widget: String::new(),
            text: String::new(),
        }
    }
}

impl Filter {
    /// Ready to match: the two texts in lower case, once.
    fn needles(&self) -> (String, String) {
        (
            self.widget.trim().to_lowercase(),
            self.text.trim().to_lowercase(),
        )
    }

    fn shows(&self, held: &Held, needles: &(String, String)) -> bool {
        held.line.level <= self.lowest
            && !self.hidden.contains(&held.line.category)
            && (needles.0.is_empty() || held.lower.contains(&needles.0))
            && (needles.1.is_empty() || held.lower.contains(&needles.1))
    }
}

/// A line and what the text filters search: its category and text in
/// lower case, made once when it arrives.
struct Held {
    line: Line,
    lower: String,
}

impl Held {
    fn new(line: Line) -> Self {
        let lower = format!("{} {}", line.category, line.text).to_lowercase();
        Self { line, lower }
    }
}

/// The `log-tail` thread, while the page is open.
struct Tail {
    stop: Arc<AtomicBool>,
    /// Lines read and not yet taken by the page; the oldest drop past
    /// [`HELD`], as while the view is paused.
    pending: Arc<Mutex<VecDeque<Line>>>,
}

impl Drop for Tail {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

pub struct LogsPage {
    dir: PathBuf,
    export: ExportLogs,
    open: OpenFolder,
    tail: Option<Tail>,
    lines: VecDeque<Held>,
    filter: Filter,
    /// The filter `shown` was made with, and the lines it shows, by index.
    shown_for: Option<Filter>,
    shown: Vec<usize>,
    paused: bool,
    exporting: bool,
    exported_send: Sender<Result<PathBuf, String>>,
    exported: Receiver<Result<PathBuf, String>>,
    /// What the last export or Open Folder came to; true for a failure.
    note: Option<(bool, String)>,
}

impl LogsPage {
    /// `dir` is `logs/` in the data folder.
    pub fn new(dir: PathBuf, export: ExportLogs, open: OpenFolder) -> Self {
        let (exported_send, exported) = channel();
        Self {
            dir,
            export,
            open,
            tail: None,
            lines: VecDeque::new(),
            filter: Filter::default(),
            shown_for: None,
            shown: Vec::new(),
            paused: false,
            exporting: false,
            exported_send,
            exported,
            note: None,
        }
    }

    /// The page is no longer the one shown: the thread ends and the lines
    /// go; opening it again starts from the newest lines.
    /// Opens `exports/` in File Explorer.
    pub fn open_exports(&self) -> Result<(), String> {
        (self.open)(Folder::Exports)
    }

    /// Opens `iconpacks/` in File Explorer.
    pub fn open_icon_packs(&self) -> Result<(), String> {
        (self.open)(Folder::IconPacks)
    }

    /// Opens `consoles/` in File Explorer.
    pub fn open_consoles(&self) -> Result<(), String> {
        (self.open)(Folder::Consoles)
    }

    pub fn closed(&mut self) {
        if self.tail.take().is_some() {
            self.lines.clear();
            self.shown.clear();
            self.shown_for = None;
            self.paused = false;
        }
    }

    /// Starts the `log-tail` thread: the newest lines, then each new one.
    fn follow(&mut self, ctx: &egui::Context) {
        let stop = Arc::new(AtomicBool::new(false));
        let pending = Arc::new(Mutex::new(VecDeque::new()));
        let (dir, wake) = (self.dir.clone(), ctx.clone());
        let (stopped, into) = (Arc::clone(&stop), Arc::clone(&pending));
        let started = std::thread::Builder::new()
            .name("log-tail".into())
            .spawn(move || {
                let (mut follower, mut lines) = Follower::open(&dir);
                loop {
                    if !lines.is_empty() {
                        let mut pending = into.lock().unwrap_or_else(|e| e.into_inner());
                        pending.extend(lines);
                        let over = pending.len().saturating_sub(HELD);
                        pending.drain(..over);
                        drop(pending);
                        wake.request_repaint();
                    }
                    std::thread::sleep(LOOK_EVERY);
                    if stopped.load(Ordering::Acquire) {
                        return;
                    }
                    lines = follower.poll();
                }
            });
        match started {
            Ok(_) => self.tail = Some(Tail { stop, pending }),
            Err(e) => self.note = Some((true, format!("The logs can't be followed: {e}."))),
        }
    }

    /// Takes what the thread has read, unless paused.
    fn take_new(&mut self) {
        if self.paused {
            return;
        }
        let Some(tail) = &self.tail else { return };
        let new = std::mem::take(&mut *tail.pending.lock().unwrap_or_else(|e| e.into_inner()));
        if new.is_empty() {
            return;
        }
        self.lines.extend(new.into_iter().map(Held::new));
        let over = self.lines.len().saturating_sub(HELD);
        self.lines.drain(..over);
        self.shown_for = None;
    }

    /// Works out which lines show, when the lines or the filter changed.
    fn refilter(&mut self) {
        if self.shown_for.as_ref() == Some(&self.filter) {
            return;
        }
        let needles = self.filter.needles();
        self.shown.clear();
        self.shown.extend(
            self.lines
                .iter()
                .enumerate()
                .filter(|(_, held)| self.filter.shows(held, &needles))
                .map(|(at, _)| at),
        );
        self.shown_for = Some(self.filter.clone());
    }

    /// Draws the page. `state` is Zenith's, `None` while it isn't there:
    /// the levels are then left out, and the view, which reads files,
    /// carries on. A level the user changed goes in `asks`.
    pub fn ui(&mut self, ui: &mut egui::Ui, state: Option<&State>, asks: &mut Vec<Message>) {
        if self.tail.is_none() {
            self.follow(ui.ctx());
        }
        self.take_new();
        while let Ok(done) = self.exported.try_recv() {
            self.exporting = false;
            self.note = Some(match done {
                Ok(zip) => {
                    let name = zip
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    match (self.open)(Folder::Exports) {
                        Ok(()) => (false, format!("Exported to exports\\{name}.")),
                        Err(why) => (
                            true,
                            format!(
                                "Exported to exports\\{name}, but the folder did not open: {why}"
                            ),
                        ),
                    }
                }
                Err(why) => (true, format!("The export failed: {why}.")),
            });
        }
        crate::form::card(ui, "Filters", |ui| self.filters(ui));
        self.refilter();
        self.actions(ui);
        form::frame(ui).show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::CollapsingHeader::new("Log Levels")
                .default_open(false)
                .show(ui, |ui| levels(ui, state, asks));
        });
        ui.add_space(form::PANE_GAP);
        self.view(ui);
    }

    fn filters(&mut self, ui: &mut egui::Ui) {
        form::centred_row_wrapped(ui, |ui| {
            ui.label("Lowest Level");
            egui::ComboBox::from_id_salt("logs-lowest")
                .width(110.0)
                .selected_text(level_title(self.filter.lowest))
                .show_ui(ui, |ui| {
                    crate::form::drag_list(ui);
                    let all = [
                        Level::ERROR,
                        Level::WARN,
                        Level::INFO,
                        Level::DEBUG,
                        Level::TRACE,
                    ];
                    for level in form::a_to_z(all, |level| level_title(*level)) {
                        ui.selectable_value(&mut self.filter.lowest, level, level_title(level));
                    }
                });
            ui.add_space(form::OPTION_GAP - form::BUTTON_GAP);
            ui.label("Widget");
            ui.add(
                form::line_edit(&mut self.filter.widget)
                    .hint_text("clock#1")
                    .desired_width(130.0),
            );
            ui.add_space(form::OPTION_GAP - form::BUTTON_GAP);
            ui.label("Text");
            ui.add(
                form::line_edit(&mut self.filter.text)
                    .hint_text("Any text in the line")
                    .desired_width(220.0),
            );
        });
        form::options(ui, |ui| {
            for name in form::a_to_z(Category::ALL.map(Category::name), |name| *name) {
                let mut on = !self.filter.hidden.contains(name);
                if ui.checkbox(&mut on, title(name)).changed() {
                    if on {
                        self.filter.hidden.remove(name);
                    } else {
                        self.filter.hidden.insert(name.to_string());
                    }
                }
            }
        });
    }

    fn actions(&mut self, ui: &mut egui::Ui) {
        form::centred_row_wrapped(ui, |ui| {
            let (glyph, pause) = if self.paused {
                (icon::RESUME, "Resume")
            } else {
                (icon::PAUSE, "Pause")
            };
            if form::button(ui, glyph, pause)
                .on_hover_text("Stop or go on showing new lines; none are lost while paused")
                .clicked()
            {
                self.paused = !self.paused;
            }
            if form::button(ui, icon::FOLDER, "Open Folder").clicked() {
                self.note = (self.open)(Folder::Logs).err().map(|why| (true, why));
            }
            let export = if self.exporting {
                "Exporting…"
            } else {
                "Export Logs"
            };
            if ui
                .add_enabled(!self.exporting, form::button_of(ui, icon::EXPORT, export))
                .on_hover_text(
                    "A zip of the logs and crash reports in the exports folder, with addresses, coordinates and your folders' names masked. Nothing is sent anywhere.",
                )
                .clicked()
            {
                self.export(ui.ctx());
            }
            ui.weak(format!(
                "{} of {} lines",
                self.shown.len(),
                self.lines.len()
            ));
        });
        if let Some((failed, note)) = &self.note {
            ui.add_space(form::PANE_GAP);
            if *failed {
                form::warning(ui, note);
            } else {
                form::hint(ui, note);
            }
        }
        ui.add_space(form::PANE_GAP);
    }

    fn export(&mut self, ctx: &egui::Context) {
        let (export, send, wake) = (
            Arc::clone(&self.export),
            self.exported_send.clone(),
            ctx.clone(),
        );
        let started = std::thread::Builder::new()
            .name("log-export".into())
            .spawn(move || {
                // The window is gone if this fails: nothing to tell.
                let _ = send.send(export());
                wake.request_repaint();
            });
        match started {
            Ok(_) => {
                self.exporting = true;
                self.note = None;
            }
            Err(e) => self.note = Some((true, format!("The export could not start: {e}."))),
        }
    }

    /// Draws the lines; a number that changes when they move or the room
    /// for them changes, if there are any.
    fn view(&mut self, ui: &mut egui::Ui) -> Option<f32> {
        let visuals = ui.visuals().clone();
        crate::form::frame(ui)
            .fill(visuals.extreme_bg_color)
            .show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                if self.shown.is_empty() {
                    ui.weak(if self.lines.is_empty() {
                        "No log lines yet."
                    } else {
                        "No lines match the filters."
                    });
                    return None;
                }
                let mono = egui::TextStyle::Monospace;
                // A whole number of points: with a part of one, the place
                // the view sticks to is rounded up in one frame and down in
                // the next, and it never rests (BUG-0017).
                let row = ui.text_style_height(&mono).ceil();
                let scrolled = crate::form::dragged(
                    egui::ScrollArea::both()
                        .auto_shrink([false, false])
                        // Always there: one that came with a long line
                        // pushed that line out of the view, went with
                        // it, and let it in again, for ever (BUG-0017).
                        .scroll_bar_visibility(
                            egui::scroll_area::ScrollBarVisibility::AlwaysVisible,
                        )
                        .stick_to_bottom(!self.paused),
                )
                .show_rows(ui, row, self.shown.len(), |ui, rows| {
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    // A row is a line of text high, not a field: egui
                    // opens a horizontal row at the inputs' height.
                    ui.spacing_mut().interact_size.y = row;
                    for at in rows {
                        let Some(held) = self.shown.get(at).and_then(|&i| self.lines.get(i)) else {
                            continue;
                        };
                        let line = &held.line;
                        // Only the level's word wears its colour.
                        let colour = crate::look::level_color(&visuals, line.level);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            ui.label(
                                RichText::new(time_of(&line.stamp))
                                    .text_style(mono.clone())
                                    .color(visuals.weak_text_color()),
                            );
                            ui.label(
                                RichText::new(format!("{:<5}", line.level.as_str()))
                                    .text_style(mono.clone())
                                    .color(colour),
                            );
                            ui.label(
                                RichText::new(format!("{:<10}", line.category))
                                    .text_style(mono.clone())
                                    .color(visuals.weak_text_color()),
                            );
                            ui.label(
                                RichText::new(&line.text)
                                    .text_style(mono.clone())
                                    .color(visuals.text_color()),
                            );
                        });
                    }
                });
                Some(scrolled.state.clamped_offset().y + scrolled.inner_rect.height() * 1000.0)
            })
            .inner
    }
}

/// A dropdown per category: the level Zenith writes it at.
fn levels(ui: &mut egui::Ui, state: Option<&State>, asks: &mut Vec<Message>) {
    let Some(state) = state else {
        form::hint(
            ui,
            "Not connected to Zenith — the levels can be changed once it is.",
        );
        return;
    };
    egui::Grid::new("log-levels")
        .num_columns(4)
        .spacing([form::LABEL_GAP, form::ROW_GAP])
        .min_row_height(form::FIELD_HEIGHT)
        .show(ui, |ui| {
            for (n, (category, level)) in state.log_levels.iter().enumerate() {
                form::label(ui, &title(category));
                let mut chosen = *level;
                egui::ComboBox::from_id_salt(("log-level", n))
                    .width(110.0)
                    .selected_text(log_level_title(chosen))
                    .show_ui(ui, |ui| {
                        crate::form::drag_list(ui);
                        for option in form::a_to_z(LogLevel::ALL, |level| log_level_title(*level)) {
                            ui.selectable_value(&mut chosen, option, log_level_title(option));
                        }
                    });
                if chosen != *level {
                    asks.push(Message::SetLogLevels {
                        category: category.clone(),
                        level: chosen,
                    });
                }
                if n % 2 == 1 {
                    ui.end_row();
                }
            }
        });
    ui.add_space(form::ROW_GAP);
    form::hint(
        ui,
        "A change applies to the running Zenith at once; the supervisor takes it when Zenith next starts.",
    );
}

/// `21:04:05.123` out of a line's time, or all of it if it isn't one.
fn time_of(stamp: &str) -> &str {
    stamp.get(11..23).unwrap_or(stamp)
}

/// A category's name as a label: `activity` → `Activity`.
fn title(name: &str) -> String {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

fn level_title(level: Level) -> &'static str {
    match level {
        Level::ERROR => "Error",
        Level::WARN => "Warning",
        Level::INFO => "Info",
        Level::DEBUG => "Debug",
        Level::TRACE => "Trace",
    }
}

fn log_level_title(level: LogLevel) -> &'static str {
    match level {
        LogLevel::Off => "Off",
        LogLevel::Error => "Error",
        LogLevel::Warn => "Warning",
        LogLevel::Info => "Info",
        LogLevel::Debug => "Debug",
        LogLevel::Trace => "Trace",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(level: Level, category: &str, text: &str) -> Held {
        Held::new(Line {
            stamp: "2026-12-13T21:04:05.123+08:00".into(),
            level,
            category: category.into(),
            text: text.into(),
        })
    }

    /// BUG-0017: the view went up and down by itself with nothing new in
    /// it.
    #[test]
    fn the_view_stands_still_when_nothing_new_comes() {
        let wide = "a line far wider than the view ".repeat(12);
        // Wherever a long line is among the last rows, or nowhere, and
        // however high the view is, it settles.
        for (from_end, high) in
            (0..40).flat_map(|n| [(n, 300.0), (n, 307.0), (n, 451.5), (n, 333.3), (n, 512.7)])
        {
            let mut page = LogsPage::new(
                PathBuf::new(),
                Arc::new(|| Err(String::new())),
                Box::new(|_| Ok(())),
            );
            for n in 0..200 {
                let text = if n == 200 - from_end {
                    wide.as_str()
                } else {
                    "Settings"
                };
                page.lines.push_back(held(Level::INFO, "activity", text));
            }
            page.shown = (0..200).collect();
            let ctx = egui::Context::default();
            ctx.all_styles_mut(form::style);
            let mut seen = Vec::new();
            for _ in 0..14 {
                let size = egui::vec2(600.0, high);
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    ..Default::default()
                };
                ctx.run_ui(input, |ui| seen.push(page.view(ui)))
                    .drop_without_applying_deltas();
            }
            let settled = &seen[6..];
            assert!(
                settled.iter().all(|at| at == &settled[0]),
                "a long line {from_end} from the end, {high} high: {settled:?}"
            );
        }
    }

    fn shown(filter: &Filter, lines: &[Held]) -> Vec<String> {
        let needles = filter.needles();
        lines
            .iter()
            .filter(|held| filter.shows(held, &needles))
            .map(|held| held.line.text.clone())
            .collect()
    }

    fn sample() -> Vec<Held> {
        vec![
            held(Level::INFO, "activity", "[widget=clock#1] moved to (12, 8)"),
            held(Level::WARN, "render", "[widget=Clock#2] the crop FAILED"),
            held(
                Level::ERROR,
                "error",
                "layout.toml, line 58: unclosed table",
            ),
            held(
                Level::DEBUG,
                "animation",
                "[widget=volume#1] frame 3 took 0.6 ms",
            ),
            held(Level::TRACE, "provider", "cpu sampled"),
        ]
    }

    #[test]
    fn with_no_filter_every_line_shows() {
        assert_eq!(shown(&Filter::default(), &sample()).len(), 5);
    }

    #[test]
    fn the_lowest_level_hides_what_is_less_severe() {
        let mut filter = Filter {
            lowest: Level::WARN,
            ..Filter::default()
        };
        assert_eq!(
            shown(&filter, &sample()),
            [
                "[widget=Clock#2] the crop FAILED",
                "layout.toml, line 58: unclosed table"
            ]
        );
        filter.lowest = Level::ERROR;
        assert_eq!(shown(&filter, &sample()).len(), 1);
        filter.lowest = Level::DEBUG;
        assert_eq!(shown(&filter, &sample()).len(), 4);
    }

    #[test]
    fn an_unticked_category_is_hidden() {
        let filter = Filter {
            hidden: BTreeSet::from(["render".to_string(), "provider".to_string()]),
            ..Filter::default()
        };
        let left = shown(&filter, &sample());
        assert_eq!(left.len(), 3);
        assert!(!left.iter().any(|t| t.contains("crop") || t.contains("cpu")));
    }

    #[test]
    fn the_widget_and_the_text_are_matched_anywhere_whatever_the_case() {
        let mut filter = Filter {
            widget: " clock# ".into(),
            ..Filter::default()
        };
        assert_eq!(shown(&filter, &sample()).len(), 2);
        // Both must be there.
        filter.text = "failed".into();
        assert_eq!(
            shown(&filter, &sample()),
            ["[widget=Clock#2] the crop FAILED"]
        );
        filter.widget.clear();
        filter.text = "LAYOUT.toml".into();
        assert_eq!(shown(&filter, &sample()).len(), 1);
        // The category's name is part of what is searched.
        filter.text = "animation".into();
        assert_eq!(shown(&filter, &sample()).len(), 1);
        filter.text = "nothing has this".into();
        assert!(shown(&filter, &sample()).is_empty());
    }

    #[test]
    fn a_line_shows_its_time_of_day_and_a_category_its_title() {
        assert_eq!(time_of("2026-12-13T21:04:05.123+08:00"), "21:04:05.123");
        assert_eq!(time_of(""), "");
        assert_eq!(title("activity"), "Activity");
        assert_eq!(title(""), "");
    }
}
