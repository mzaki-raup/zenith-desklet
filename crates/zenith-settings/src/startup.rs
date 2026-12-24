//! The Startup & Recovery page (docs/specs/settings-app.md §4.7): Start
//! with Windows, the start delay, the session, what the supervisor does
//! about a crash, and the crash reports. Each change goes to Zenith at
//! once; a number goes when its drag or its typing ends.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use eframe::egui::{self, RichText};

use crate::form::{self, Column, card, icon};
use zenith_core::ipc::{
    HANG_TIMEOUT, MAX_RESTARTS, Message, RecoveryChange, START_DELAY_MAX, StartupChange, State,
};

/// The longest start delay the slider offers; a longer one from
/// `config.toml` is shown as it is.
const DELAY_SLIDER: u32 = 60;

/// One crash report, as the page lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    /// The file's name in the crash folder.
    pub name: String,
    /// When it was written, ready to show.
    pub time: String,
    /// What happened, one line.
    pub what: String,
}

/// The crash reports, newest first, or why they can't be read. Reads
/// files: called on a thread of its own.
pub type ListCrashes = Arc<dyn Fn() -> Result<Vec<Report>, String> + Send + Sync>;

/// Opens the report with this file name in the program Windows uses for
/// it, or the crash folder for `None`; why not, if it couldn't.
pub type OpenCrash = Box<dyn Fn(Option<&str>) -> Result<(), String>>;

/// The crash list as the page has it.
#[derive(Debug, PartialEq)]
enum History {
    Reading,
    Listed(Vec<Report>),
    Failed(String),
}

impl History {
    /// What the page says in place of a list, if there is none to show.
    fn says(&self) -> Option<String> {
        match self {
            Self::Reading => Some("Reading the crash reports…".into()),
            Self::Listed(reports) if reports.is_empty() => Some("No crashes recorded.".into()),
            Self::Listed(_) => None,
            Self::Failed(why) => Some(format!("The crash reports couldn't be read: {why}.")),
        }
    }
}

/// A number being dragged or typed: sent once, when the editing ends, and
/// shown until Zenith's answer agrees.
#[derive(Default)]
struct Number {
    editing: Option<u32>,
    sent: Option<u32>,
}

impl Number {
    /// What the control shows while Zenith has `current`.
    fn shown(&mut self, current: u32) -> u32 {
        if self.sent == Some(current) {
            self.sent = None;
        }
        self.editing.or(self.sent).unwrap_or(current)
    }

    /// The control showed `value` this frame; `changed` if the user moved
    /// it, `resting` once no drag or typing is going on. The value to send,
    /// when there is one.
    fn settle(&mut self, value: u32, changed: bool, resting: bool, current: u32) -> Option<u32> {
        if changed {
            self.editing = Some(value);
        }
        if !resting {
            return None;
        }
        let ended = self.editing.take()?;
        if ended == current {
            return None;
        }
        self.sent = Some(ended);
        Some(ended)
    }
}

pub struct StartupPage {
    list: ListCrashes,
    open: OpenCrash,
    history: History,
    done_send: Sender<Result<Vec<Report>, String>>,
    done: Receiver<Result<Vec<Report>, String>>,
    /// The frame the page was last drawn in: one that isn't the frame
    /// before this one means the page was just opened.
    drawn: Option<u64>,
    /// Why a report or the folder did not open.
    open_note: Option<String>,
    delay: Number,
    restarts: Number,
    hang: Number,
}

impl StartupPage {
    pub fn new(list: ListCrashes, open: OpenCrash) -> Self {
        let (done_send, done) = channel();
        Self {
            list,
            open,
            history: History::Reading,
            done_send,
            done,
            drawn: None,
            open_note: None,
            delay: Number::default(),
            restarts: Number::default(),
            hang: Number::default(),
        }
    }

    /// Reads the crash folder again, on a thread of its own.
    fn read(&mut self, ctx: &egui::Context) {
        let (list, send, wake) = (Arc::clone(&self.list), self.done_send.clone(), ctx.clone());
        let started = std::thread::Builder::new()
            .name("crash-list".into())
            .spawn(move || {
                // The window is gone if this fails: nothing to tell.
                let _ = send.send(list());
                wake.request_repaint();
            });
        if let Err(e) = started {
            self.history = History::Failed(format!("the reading thread could not start: {e}"));
        }
    }

    /// Draws the page. `state` is Zenith's, `None` while it isn't there:
    /// the settings are then left out, and the crash reports, which are
    /// files, still listed. `refused` is why Zenith last refused Start
    /// with Windows. What the user changed goes in `asks`.
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        state: Option<&State>,
        refused: Option<&str>,
        asks: &mut Vec<Message>,
    ) {
        let frame = ui.ctx().cumulative_frame_nr();
        if self.drawn.is_none_or(|last| last + 1 != frame) {
            self.read(ui.ctx());
        }
        self.drawn = Some(frame);
        // Only the newest answer matters.
        while let Ok(answer) = self.done.try_recv() {
            self.history = match answer {
                Ok(reports) => History::Listed(reports),
                Err(why) => History::Failed(why),
            };
        }
        egui::ScrollArea::vertical()
            .auto_shrink([false, true])
            .show(ui, |ui| {
                match state {
                    Some(state) => self.settings(ui, state, refused, asks),
                    None => {
                        ui.label(
                            "Not connected to Zenith — startup and recovery can be changed once it is.",
                        );
                    }
                }
                self.crashes(ui);
            });
    }

    fn settings(
        &mut self,
        ui: &mut egui::Ui,
        state: &State,
        refused: Option<&str>,
        asks: &mut Vec<Message>,
    ) {
        card(ui, "Startup", |ui| {
            form::field_grid(ui, "startup", form::LABEL_WIDTH, |ui| {
                let mut on = state.startup.start_with_windows;
                form::control_row(ui, |ui| {
                    if ui.checkbox(&mut on, "Start with Windows").changed() {
                        asks.push(Message::SetStartup(StartupChange::StartWithWindows(on)));
                    }
                });
                if state.start_disabled_by_windows {
                    form::control_row(ui, |ui| {
                        form::warning(
                            ui,
                            "Disabled by Windows Startup settings. Turn Zenith back on in Task Manager's Startup apps; Zenith won't do it itself.",
                        );
                    });
                }
                if let Some(reason) = refused {
                    form::control_row(ui, |ui| form::warning(ui, reason));
                }
                let seconds =
                    u32::try_from(state.startup.start_delay.as_secs()).unwrap_or(u32::MAX);
                let mut delay = self.delay.shown(seconds);
                form::label(ui, "Start Delay");
                let most = DELAY_SLIDER.max(delay).min(START_DELAY_MAX);
                let response =
                    form::slider(ui, egui::Slider::new(&mut delay, 0..=most).suffix(" s"));
                ui.end_row();
                if let Some(to) =
                    self.delay
                        .settle(delay, response.changed(), resting(&response), seconds)
                {
                    asks.push(Message::SetStartup(StartupChange::StartDelay(to)));
                }
                form::row_hint(
                    ui,
                    "How long Zenith waits after Windows starts it at sign-in.",
                );
                let mut restore = state.startup.restore_session;
                form::control_row(ui, |ui| {
                    if ui.checkbox(&mut restore, "Restore Last Session").changed() {
                        asks.push(Message::SetStartup(StartupChange::RestoreSession(restore)));
                    }
                });
                form::row_hint(
                    ui,
                    "When off, Zenith starts with the default widgets each time and keeps no changes to the layout.",
                );
                let mut cached = state.startup.show_cached_values;
                form::control_row(ui, |ui| {
                    if ui
                        .checkbox(&mut cached, "Show Cached Values at Start")
                        .changed()
                    {
                        asks.push(Message::SetStartup(StartupChange::ShowCachedValues(cached)));
                    }
                });
                form::row_hint(
                    ui,
                    "Widgets show their last values, dimmed, until fresh ones arrive.",
                );
            });
            form::hint(
                ui,
                "The delay, the session and the cached values apply the next time Zenith starts.",
            );
        });
        card(ui, "Recovery", |ui| {
            form::field_grid(ui, "recovery", form::LABEL_WIDTH, |ui| {
                let mut restart = state.recovery.auto_restart;
                form::control_row(ui, |ui| {
                    if ui
                        .checkbox(&mut restart, "Auto-Restart After a Crash")
                        .changed()
                    {
                        asks.push(Message::SetRecovery(RecoveryChange::AutoRestart(restart)));
                    }
                });
                let current = state.recovery.max_restarts;
                let mut restarts = self.restarts.shown(current);
                form::sub_label(ui, "Restarts Before Giving Up");
                let response = ui.add_enabled(
                    state.recovery.auto_restart,
                    egui::DragValue::new(&mut restarts).range(MAX_RESTARTS),
                );
                ui.end_row();
                if let Some(to) =
                    self.restarts
                        .settle(restarts, response.changed(), resting(&response), current)
                {
                    asks.push(Message::SetRecovery(RecoveryChange::MaxRestarts(to)));
                }
                let current =
                    u32::try_from(state.recovery.hang_timeout.as_secs()).unwrap_or(u32::MAX);
                let mut hang = self.hang.shown(current);
                form::label(ui, "Hang Timeout");
                let response = ui.add(
                    egui::DragValue::new(&mut hang)
                        .range(HANG_TIMEOUT)
                        .suffix(" s"),
                );
                ui.end_row();
                if let Some(to) =
                    self.hang
                        .settle(hang, response.changed(), resting(&response), current)
                {
                    asks.push(Message::SetRecovery(RecoveryChange::HangTimeout(to)));
                }
                form::row_hint(
                    ui,
                    "Zenith is taken to have hung, and is restarted, after this long without a sign of life.",
                );
            });
            form::hint(ui, "The supervisor reads these when Zenith next starts.");
        });
    }

    fn crashes(&mut self, ui: &mut egui::Ui) {
        let mut open: Option<Option<String>> = None;
        card(ui, "Crash History", |ui| {
            form::centred_row(ui, |ui| {
                if form::button(ui, icon::FOLDER, "Open Folder").clicked() {
                    open = Some(None);
                }
                if form::button(ui, icon::REFRESH, "Refresh")
                    .on_hover_text("Read the crash folder again")
                    .clicked()
                {
                    self.read(ui.ctx());
                }
            });
            if let Some(note) = &self.open_note {
                form::warning(ui, note);
            }
            match &self.history {
                History::Listed(reports) => {
                    let columns = [
                        Column {
                            name: "Time",
                            width: 180.0,
                        },
                        Column {
                            name: "What Happened",
                            width: 0.0,
                        },
                        Column {
                            name: "",
                            width: 160.0,
                        },
                    ];
                    form::table(
                        ui,
                        &columns,
                        reports.len(),
                        form::INPUT_ROW_HEIGHT,
                        "No crashes recorded.",
                        |ui, row, column| {
                            let Some(report) = reports.get(row) else {
                                return;
                            };
                            match column {
                                0 => {
                                    ui.label(RichText::new(&report.time).monospace());
                                }
                                1 => {
                                    ui.add(egui::Label::new(&report.what).truncate())
                                        .on_hover_text(&report.what);
                                }
                                _ => {
                                    if form::button(ui, icon::REPORT, "Open Report").clicked() {
                                        open = Some(Some(report.name.clone()));
                                    }
                                }
                            }
                        },
                    );
                }
                other => {
                    if let Some(says) = other.says() {
                        form::hint(ui, &says);
                    }
                }
            }
        });
        if let Some(target) = open {
            self.open_note = (self.open)(target.as_deref()).err();
        }
    }
}

/// True once nothing is being dragged or typed in the control.
fn resting(response: &egui::Response) -> bool {
    !response.dragged() && !response.has_focus()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_crash_list_says_so_when_it_is_empty_being_read_or_unreadable() {
        assert_eq!(
            History::Listed(Vec::new()).says().as_deref(),
            Some("No crashes recorded.")
        );
        assert_eq!(
            History::Reading.says().as_deref(),
            Some("Reading the crash reports…")
        );
        assert_eq!(
            History::Failed("Access is denied".into()).says().as_deref(),
            Some("The crash reports couldn't be read: Access is denied.")
        );
        let one = History::Listed(vec![Report {
            name: "2026-12-20-183737.txt".into(),
            time: "2026-12-20 18:37:37".into(),
            what: "Panic: index out of bounds".into(),
        }]);
        assert_eq!(one.says(), None);
    }

    #[test]
    fn a_number_is_sent_once_when_its_editing_ends_and_shown_until_zenith_agrees() {
        let mut n = Number::default();
        assert_eq!(n.shown(5), 5);
        // Dragged through 6 and 7: nothing sent while it moves.
        assert_eq!(n.settle(6, true, false, 5), None);
        assert_eq!(n.settle(7, true, false, 5), None);
        assert_eq!(n.shown(5), 7);
        // Let go: sent once.
        assert_eq!(n.settle(7, false, true, 5), Some(7));
        assert_eq!(n.settle(7, false, true, 5), None);
        // Zenith still says 5: the control keeps 7, then follows Zenith.
        assert_eq!(n.shown(5), 7);
        assert_eq!(n.shown(7), 7);
        assert_eq!(n.shown(9), 9);
        // Dragged away and back to where it was: nothing to send.
        assert_eq!(n.settle(8, true, false, 9), None);
        assert_eq!(n.settle(9, true, false, 9), None);
        assert_eq!(n.settle(9, false, true, 9), None);
        assert_eq!(n.shown(9), 9);
    }
}
