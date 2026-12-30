//! The Import / Export page (docs/specs/packs.md §3, §4.4). An export and
//! an import are Zenith's to do: the page asks and shows what came of it.
//! A pack the user chose is checked here first, on a thread of its own,
//! reading it and writing nothing, and shown whole before Import can be
//! pressed.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};

use eframe::egui::{self, RichText};
use zenith_core::ipc::{Message, PackAsk, PackKind, SkinInfo, State};
use zenith_skin::pack::{self, Review};

use crate::form::{self, Column, icon};
use crate::link::PackDone;

/// What the page is waiting for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Busy {
    Exporting,
    Checking,
    Importing,
}

/// A skin of the pack under review, said once.
struct ReviewedSkin {
    title: String,
    exists: bool,
    /// "Asks to …", or nothing when it asks for nothing.
    asks: Option<String>,
}

/// The pack under review, with its lines made once, not each frame.
struct Reviewing {
    path: PathBuf,
    kind: PackKind,
    says: String,
    skins: Vec<ReviewedSkin>,
    /// Each file and its size, as text.
    files: Vec<(String, String)>,
    /// Replace, not Keep Both or Merge.
    replace: bool,
}

impl Reviewing {
    fn new(path: PathBuf, review: Review) -> Self {
        let what = match review.kind {
            PackKind::Skin => "A skin",
            PackKind::SkinLayout => "A skin with its layout",
            PackKind::Settings => "A backup of all settings",
        };
        let by = if review.app.is_empty() {
            "an unknown version of Zenith Desklet".to_owned()
        } else {
            format!("Zenith Desklet {}", review.app)
        };
        let on = if review.created.is_empty() {
            String::new()
        } else {
            format!(" on {}", review.created)
        };
        let skins = review
            .skins
            .iter()
            .map(|skin| {
                let mut asks = Vec::new();
                if skin.asks.scripts {
                    asks.push("run its scripts".to_owned());
                }
                asks.extend(
                    skin.asks
                        .network
                        .iter()
                        .map(|host| format!("reach {host} over HTTPS")),
                );
                asks.extend(skin.asks.providers.iter().map(|name| format!("use {name}")));
                ReviewedSkin {
                    title: format!("{} ({})", skin.name, skin.id),
                    exists: skin.exists,
                    asks: (!asks.is_empty()).then(|| format!("Asks to {}.", asks.join(", "))),
                }
            })
            .collect();
        Self {
            path,
            kind: review.kind,
            says: format!("{what}, made by {by}{on}."),
            skins,
            files: review
                .files
                .into_iter()
                .map(|(name, size)| (name, zenith_core::format::bytes_text(size)))
                .collect(),
            replace: false,
        }
    }
}

/// A status line: whether it is a failure, what it says, and what was
/// left out or renamed.
type Note = (bool, String, Vec<String>);

type Checked = (PathBuf, Result<Review, String>);

pub(crate) struct PacksPage {
    /// `skins/` in the data folder, to say which ids are taken.
    skins_dir: PathBuf,
    kind: PackKind,
    skin: String,
    picture: bool,
    paths: bool,
    busy: Option<Busy>,
    export_note: Option<Note>,
    import_note: Option<Note>,
    checked_send: Sender<Checked>,
    checked: Receiver<Checked>,
    reviewing: Option<Reviewing>,
}

fn kind_title(kind: PackKind) -> &'static str {
    match kind {
        PackKind::Skin => "Skin Only",
        PackKind::SkinLayout => "Skin + My Layout",
        PackKind::Settings => "All Settings",
    }
}

fn kind_hint(kind: PackKind) -> &'static str {
    match kind {
        PackKind::Skin => "The skin's look, widgets, scripts and assets, for sharing.",
        PackKind::SkinLayout => "The skin and where your widgets are: your desktop.",
        PackKind::Settings => "Every skin of your own and your settings: a backup.",
    }
}

fn note(ui: &mut egui::Ui, note: Option<&Note>) {
    let Some((bad, text, more)) = note else {
        return;
    };
    ui.add_space(form::ROW_GAP);
    if *bad {
        form::warning(ui, text);
    } else {
        ui.add(egui::Label::new(text.as_str()).wrap());
    }
    for line in more {
        form::hint(ui, line);
    }
}

impl PacksPage {
    pub(crate) fn new(skins_dir: PathBuf) -> Self {
        let (checked_send, checked) = channel();
        Self {
            skins_dir,
            kind: PackKind::Skin,
            skin: String::new(),
            picture: false,
            paths: false,
            busy: None,
            export_note: None,
            import_note: None,
            checked_send,
            checked,
            reviewing: None,
        }
    }

    /// The user chose the pack at `path`: it is checked on a thread of
    /// its own, and reviewed when that is done.
    pub(crate) fn chosen(&mut self, path: PathBuf, ctx: &egui::Context) {
        let (skins, send, wake) = (
            self.skins_dir.clone(),
            self.checked_send.clone(),
            ctx.clone(),
        );
        let started = std::thread::Builder::new()
            .name("pack-check".into())
            .spawn(move || {
                let checked = pack::inspect(&path, &skins);
                // The window is gone if this fails: nothing to tell.
                let _ = send.send((path, checked));
                wake.request_repaint();
            });
        match started {
            Ok(_) => {
                self.busy = Some(Busy::Checking);
                self.import_note = None;
            }
            Err(e) => {
                self.import_note = Some((
                    true,
                    format!("The pack could not be checked: {e}."),
                    Vec::new(),
                ));
            }
        }
    }

    /// Draws the page. `done` is Zenith's answer to the last ask, if it
    /// has come; what the page asks goes into `asks`, and `pick` is set
    /// when Choose Pack… was pressed. `picking` is true while a file
    /// dialog is open.
    #[allow(
        clippy::too_many_arguments,
        reason = "the page's inputs, as the other pages take theirs"
    )]
    pub(crate) fn ui(
        &mut self,
        ui: &mut egui::Ui,
        state: Option<&State>,
        done: Option<PackDone>,
        picking: bool,
        open_exports: &dyn Fn() -> Result<(), String>,
        asks: &mut Vec<Message>,
        pick: &mut bool,
    ) {
        while let Ok((path, checked)) = self.checked.try_recv() {
            self.busy = None;
            match checked {
                Ok(review) => self.reviewing = Some(Reviewing::new(path, review)),
                Err(why) => {
                    self.import_note = Some((
                        true,
                        format!("This pack was not imported: {why}"),
                        Vec::new(),
                    ));
                }
            }
        }
        if let Some(done) = done {
            self.busy = None;
            if done.exported {
                let (mut bad, mut text) = (!done.ok, done.text);
                if done.ok
                    && let Err(why) = open_exports()
                {
                    bad = true;
                    text = format!("{text} The folder did not open: {why}");
                }
                self.export_note = Some((bad, text, done.notes));
            } else {
                self.import_note = Some((!done.ok, done.text, done.notes));
            }
        }
        let Some(state) = state else {
            ui.label("Not connected to Zenith — packs can be exported and imported once it is.");
            return;
        };
        self.export_card(ui, state, asks);
        ui.add_space(form::PANE_GAP);
        form::card(ui, "Import", |ui| {
            form::hint(
                ui,
                "Choose a .zdpack file. Zenith checks it and shows what it is, what it asks for and every file in it before anything is written.",
            );
            ui.add_space(form::ROW_GAP);
            form::centred_row(ui, |ui| {
                let free = self.busy.is_none() && !picking && self.reviewing.is_none();
                if ui
                    .add_enabled(free, form::button_of(ui, icon::FOLDER, "Choose Pack…"))
                    .clicked()
                {
                    *pick = true;
                }
                match self.busy {
                    Some(Busy::Checking) => {
                        ui.label("Checking the pack…");
                    }
                    Some(Busy::Importing) => {
                        ui.label("Importing…");
                        if form::button(ui, icon::NO, "Cancel").clicked() {
                            asks.push(Message::Pack(PackAsk::Cancel));
                        }
                    }
                    _ => {}
                }
            });
            note(ui, self.import_note.as_ref());
        });
        let answer = self
            .reviewing
            .as_mut()
            .and_then(|reviewing| review_dialog(ui.ctx(), reviewing));
        if let Some(import) = answer
            && let Some(reviewing) = self.reviewing.take()
            && import
        {
            asks.push(Message::Pack(PackAsk::Import {
                path: reviewing.path.to_string_lossy().into_owned(),
                replace: reviewing.replace,
            }));
            self.busy = Some(Busy::Importing);
            self.import_note = None;
        }
    }

    fn export_card(&mut self, ui: &mut egui::Ui, state: &State, asks: &mut Vec<Message>) {
        form::card(ui, "Export", |ui| {
            form::hint(
                ui,
                "A pack is one .zdpack file, written to the exports folder. What you allowed a skin, and fonts installed in Windows, never go into one.",
            );
            ui.add_space(form::ROW_GAP);
            let own: Vec<&SkinInfo> = state
                .skins
                .iter()
                .filter(|skin| skin.id != zenith_skin::BUILT_IN_ID)
                .collect();
            if !own.iter().any(|skin| skin.id == self.skin) {
                self.skin = own
                    .iter()
                    .find(|skin| skin.current)
                    .or(own.first())
                    .map(|skin| skin.id.clone())
                    .unwrap_or_default();
            }
            form::field_grid(ui, "export", form::LABEL_WIDTH, |ui| {
                form::label(ui, "What to Export");
                let before = self.kind;
                form::options(ui, |ui| {
                    for kind in PackKind::ALL {
                        ui.radio_value(&mut self.kind, kind, kind_title(kind))
                            .on_hover_text(kind_hint(kind));
                    }
                });
                ui.end_row();
                if self.kind != before {
                    // A backup carries it unless told not to.
                    self.picture = self.kind == PackKind::Settings;
                }
                form::label(ui, "Skin");
                let one = self.kind != PackKind::Settings && !own.is_empty();
                ui.add_enabled_ui(one, |ui| {
                    let shown = match (self.kind, own.iter().find(|skin| skin.id == self.skin)) {
                        (PackKind::Settings, _) => "Every Skin of Yours",
                        (_, Some(skin)) => skin.name.as_str(),
                        (_, None) => "None of Your Own Yet",
                    };
                    egui::ComboBox::from_id_salt("export skin")
                        .width(SKIN_WIDTH)
                        .selected_text(shown)
                        .show_ui(ui, |ui| {
                            crate::form::drag_list(ui);
                            for skin in form::a_to_z(&own, |skin| skin.name.as_str()) {
                                ui.selectable_value(
                                    &mut self.skin,
                                    skin.id.clone(),
                                    skin.name.as_str(),
                                );
                            }
                        });
                });
                ui.end_row();
                form::control_row(ui, |ui| {
                    ui.checkbox(&mut self.picture, "Include the Backdrop Picture");
                });
                form::control_row(ui, |ui| {
                    ui.checkbox(
                        &mut self.paths,
                        "Include Paths Outside the Data Folder and Coordinates",
                    );
                });
                form::row_hint(
                    ui,
                    "A widget's own background picture and what is on a dock are such paths. Only the path's text goes into the pack, never the file it names. Coordinates are the place a widget is set to, which may be your home.",
                );
            });
            ui.add_space(form::ROW_GAP);
            let label = if self.busy == Some(Busy::Exporting) {
                "Exporting…"
            } else {
                "Export"
            };
            let ready = self.busy.is_none() && !own.is_empty();
            if ui
                .add_enabled(ready, form::button_of(ui, icon::EXPORT, label))
                .clicked()
            {
                asks.push(Message::Pack(PackAsk::Export {
                    kind: self.kind,
                    skin: if self.kind == PackKind::Settings {
                        String::new()
                    } else {
                        self.skin.clone()
                    },
                    picture: self.picture,
                    paths: self.paths,
                }));
                self.busy = Some(Busy::Exporting);
                self.export_note = None;
            }
            if own.is_empty() {
                ui.add_space(form::ROW_GAP);
                form::hint(
                    ui,
                    "There is no skin of your own to export yet. Change something while Zenith Nova is current, or make one under Skins.",
                );
            }
            note(ui, self.export_note.as_ref());
        });
    }
}

/// The Skin dropdown's width.
const SKIN_WIDTH: f32 = 260.0;
/// The review dialog's width, and how much of its file list shows.
const REVIEW_WIDTH: f32 = 640.0;
const FILES_HEIGHT: f32 = 220.0;

/// Shows the pack under review: `Some(true)` to import it, `Some(false)`
/// when cancelled. Nothing has been written while this shows.
fn review_dialog(ctx: &egui::Context, reviewing: &mut Reviewing) -> Option<bool> {
    let modal = egui::Modal::new(egui::Id::unique("pack review")).show(ctx, |ui| {
        ui.set_width(REVIEW_WIDTH);
        ui.heading("Import This Pack?");
        ui.add_space(4.0);
        ui.add(egui::Label::new(reviewing.says.as_str()).wrap());
        ui.add_space(form::ROW_GAP);
        form::section(ui, "Skins", |ui| {
        for skin in &reviewing.skins {
            ui.add(egui::Label::new(RichText::new(&skin.title).strong()).truncate());
            if skin.exists {
                form::warning(
                    ui,
                    "You have a skin with this id. Replacing it takes back what you allowed it.",
                );
            }
            match &skin.asks {
                Some(asks) => {
                    ui.add(egui::Label::new(asks.as_str()).wrap());
                }
                None => form::hint(ui, "Asks for nothing."),
            }
        }
        if reviewing.skins.iter().any(|skin| skin.asks.is_some()) {
            form::hint(
                ui,
                "Everything stays off until you allow it under Skins, Permissions. Importing grants nothing.",
            );
        }
        });
        ui.add_space(form::ROW_GAP);
        form::section(ui, &format!("Files ({})", reviewing.files.len()), |ui| {
        let columns = [
            Column {
                name: "File",
                width: 0.0,
            },
            Column {
                name: "Size",
                width: 110.0,
            },
        ];
        crate::form::scroll(ui, egui::ScrollArea::vertical().max_height(FILES_HEIGHT), |ui| {
                form::table(
                    ui,
                    &columns,
                    reviewing.files.len(),
                    form::INPUT_ROW_HEIGHT,
                    "The pack has no files.",
                    |ui, row, column| {
                        let Some((name, size)) = reviewing.files.get(row) else {
                            return;
                        };
                        let text = if column == 0 { name } else { size };
                        ui.add(egui::Label::new(text.as_str()).truncate());
                    },
                );
            });
        });
        ui.add_space(form::ROW_GAP);
        let taken = reviewing.skins.iter().any(|skin| skin.exists);
        if reviewing.kind == PackKind::Settings {
            form::section(ui, "Your Settings", |ui| {
            form::options(ui, |ui| {
                ui.radio_value(&mut reviewing.replace, false, "Merge");
                ui.radio_value(&mut reviewing.replace, true, "Replace");
            });
            form::hint(
                ui,
                if reviewing.replace {
                    "Takes the pack's settings and its current skin, and replaces skins with the same id. Yours are kept in session/before-import until the next import."
                } else {
                    "Adds the pack's skins and pictures. Your settings and your current skin stay as they are."
                },
            );
            });
            ui.add_space(form::ROW_GAP);
        } else if taken {
            form::section(ui, "The Skin You Have", |ui| {
            form::options(ui, |ui| {
                ui.radio_value(&mut reviewing.replace, false, "Keep Both");
                ui.radio_value(&mut reviewing.replace, true, "Replace");
            });
            form::hint(
                ui,
                if reviewing.replace {
                    "The pack's skin takes the place of yours. Yours is kept in session/before-import until the next import."
                } else {
                    "The pack's skin arrives beside yours, under a numbered name."
                },
            );
            });
            ui.add_space(form::ROW_GAP);
        }
        let mut answer = None;
        form::centred_row(ui, |ui| {
            if form::button(ui, icon::NO, "Cancel").clicked() {
                answer = Some(false);
            }
            if form::button(ui, icon::YES, "Import").clicked() {
                answer = Some(true);
            }
        });
        answer
    });
    match modal.inner {
        None if modal.should_close() => Some(false),
        answer => answer,
    }
}
