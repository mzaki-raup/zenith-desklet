//! The Skins page (docs/specs/skins-hold-the-look.md §3, §4.5, §4.6): the
//! skins with the current one marked, and New Skin, Duplicate, Rename,
//! Make Current and Delete. It only asks; Zenith does the work and sends
//! the list again.

use eframe::egui::{self, RichText};
use zenith_core::ipc::{Message, SkinAsk, SkinGrants, SkinInfo, State};
use zenith_skin::store;

use crate::form::{self, Column, icon};

/// What is being asked of the user in a dialog.
enum Dialog {
    /// A new skin's name.
    New(String),
    /// The skin `0`'s new name.
    Rename(String, String),
    /// Whether the skin takes the desktop or only gives its look.
    MakeCurrent(String),
    Delete(String),
    /// What the skin `0` is allowed, as ticked so far.
    Permissions(String, SkinGrants),
}

#[derive(Default)]
pub(crate) struct SkinsPage {
    dialog: Option<Dialog>,
}

impl SkinsPage {
    /// Draws the page; what it asks of Zenith goes into `asks`.
    pub(crate) fn ui(
        &mut self,
        ui: &mut egui::Ui,
        state: Option<&State>,
        refused: Option<&str>,
        asks: &mut Vec<Message>,
    ) {
        let Some(state) = state else {
            ui.label("Not connected to Zenith — skins can be changed once it is.");
            return;
        };
        let mut open = None;
        form::card(ui, "Skins", |ui| {
            form::hint(
                ui,
                "A skin holds the colours, fonts, backdrop and layout. What you change is saved to the current skin.",
            );
            ui.add_space(form::ROW_GAP);
            if let Some(why) = refused {
                form::warning(ui, why);
                ui.add_space(form::ROW_GAP);
            }
            let columns = [
                Column {
                    name: "Name",
                    width: 0.0,
                },
                Column {
                    name: "Kind",
                    width: 110.0,
                },
                Column {
                    name: "",
                    width: 370.0,
                },
                Column {
                    name: "Current",
                    width: 100.0,
                },
            ];
            // From A to Z by name (owner, 2026-12-31).
            let skins = form::a_to_z(state.skins.iter(), |skin| skin.name.as_str());
            form::table(
                ui,
                &columns,
                skins.len(),
                form::INPUT_ROW_HEIGHT,
                "Zenith listed no skins.",
                |ui, row, column| {
                    let Some(skin) = skins.get(row).copied() else {
                        return;
                    };
                    match column {
                        0 => name(ui, skin),
                        1 => {
                            ui.label(if skin.imported {
                                "Imported"
                            } else if skin.read_only {
                                "Built-In"
                            } else {
                                "Yours"
                            });
                        }
                        3 => {
                            if skin.current {
                                ui.label(RichText::new("Current").strong());
                            }
                        }
                        _ => {
                            if let Some(asked) = actions(ui, skin, asks) {
                                open = Some(asked);
                            }
                        }
                    }
                },
            );
            ui.add_space(form::ROW_GAP);
            if form::button(ui, icon::ADD, "New Skin").clicked() {
                open = Some(Dialog::New(String::new()));
            }
        });
        if open.is_some() {
            self.dialog = open;
        }
        self.show_dialog(ui.ctx(), state, asks);
    }

    /// The dialog that is open, if one is.
    fn show_dialog(&mut self, ctx: &egui::Context, state: &State, asks: &mut Vec<Message>) {
        let name_of = |id: &str| {
            state
                .skins
                .iter()
                .find(|skin| skin.id == id)
                .map(|skin| skin.name.clone())
        };
        let Some(dialog) = &mut self.dialog else {
            return;
        };
        // `Some(ask)` sends it and closes; `None` inside closes without.
        let answer: Option<Option<SkinAsk>> = match dialog {
            Dialog::New(text) => ask_name(ctx, "New Skin", "Create", text).map(|create| {
                create.then(|| SkinAsk::New {
                    name: text.trim().to_owned(),
                })
            }),
            Dialog::Rename(id, text) => {
                ask_name(ctx, "Rename Skin", "Rename", text).map(|rename| {
                    rename.then(|| SkinAsk::Rename {
                        id: id.clone(),
                        name: text.trim().to_owned(),
                    })
                })
            }
            Dialog::MakeCurrent(id) => match name_of(id) {
                Some(name) => ask_layout(ctx, &name).map(|keep_layout| {
                    keep_layout.map(|keep_layout| SkinAsk::MakeCurrent {
                        id: id.clone(),
                        keep_layout,
                    })
                }),
                // Gone while the dialog was open.
                None => Some(None),
            },
            Dialog::Permissions(id, ticked) => {
                match state.skins.iter().find(|skin| &skin.id == id) {
                    Some(skin) => ask_permissions(ctx, skin, ticked).map(|save| {
                        save.then(|| SkinAsk::Approve {
                            id: id.clone(),
                            grants: ticked.clone(),
                        })
                    }),
                    None => Some(None),
                }
            }
            Dialog::Delete(id) => match name_of(id) {
                Some(name) => ask_delete(ctx, &name)
                    .map(|yes| yes.then(|| SkinAsk::Delete { id: id.clone() })),
                None => Some(None),
            },
        };
        if let Some(answer) = answer {
            self.dialog = None;
            asks.extend(answer.map(Message::Skin));
        }
    }
}

/// A skin's name, strong when it is the current one, with what is wrong
/// with its files if something is.
fn name(ui: &mut egui::Ui, skin: &SkinInfo) {
    let text = if skin.current {
        RichText::new(&skin.name).strong()
    } else {
        RichText::new(&skin.name)
    };
    let label = ui.add(egui::Label::new(text).truncate());
    if skin.asks != skin.granted {
        ui.label(RichText::new("Needs Approval").color(ui.visuals().warn_fg_color))
            .on_hover_text(
                "This skin asks for something you have not allowed. Open its Permissions.",
            );
    }
    if let Some(note) = &skin.note {
        label.on_hover_text(note);
        ui.label(
            RichText::new("!")
                .color(ui.visuals().warn_fg_color)
                .strong(),
        )
        .on_hover_text(note);
    }
}

/// A skin's row of actions. Duplicate is done at once; the others open a
/// dialog first, which is given.
fn actions(ui: &mut egui::Ui, skin: &SkinInfo, asks: &mut Vec<Message>) -> Option<Dialog> {
    let mut open = None;
    if form::icon_button(ui, true, icon::DUPLICATE, "Duplicate").clicked() {
        asks.push(Message::Skin(SkinAsk::Duplicate {
            id: skin.id.clone(),
        }));
    }
    let tip = if skin.asks.is_empty() {
        "Permissions: this skin asks for nothing"
    } else {
        "Permissions"
    };
    if form::icon_button(ui, !skin.asks.is_empty(), icon::PERMISSIONS, tip).clicked() {
        open = Some(Dialog::Permissions(skin.id.clone(), skin.granted.clone()));
    }
    if form::icon_button(ui, !skin.read_only, icon::EDIT, "Rename").clicked() {
        open = Some(Dialog::Rename(skin.id.clone(), skin.name.clone()));
    }
    if form::icon_button(ui, !skin.read_only || skin.imported, icon::REMOVE, "Delete").clicked() {
        open = Some(Dialog::Delete(skin.id.clone()));
    }
    ui.add_enabled_ui(!skin.current, |ui| {
        if form::button(ui, icon::YES, "Make Current").clicked() {
            open = Some(Dialog::MakeCurrent(skin.id.clone()));
        }
    });
    open
}

/// A dialog asking for a skin's name: `Some(true)` to go ahead with
/// `text`, `Some(false)` when it was cancelled, `None` while it is open.
fn ask_name(ctx: &egui::Context, title: &str, go: &str, text: &mut String) -> Option<bool> {
    let modal = egui::Modal::new(egui::Id::unique(("skin name", title))).show(ctx, |ui| {
        ui.set_width(340.0);
        ui.heading(title);
        ui.add_space(form::ROW_GAP);
        let field = ui.add(form::line_edit(text).desired_width(f32::INFINITY));
        if !ui.memory(|m| m.focused().is_some()) {
            field.request_focus();
        }
        let valid = store::valid_name(text).is_some();
        if !valid && !text.trim().is_empty() {
            form::hint(ui, "A name is up to 40 characters.");
        }
        ui.add_space(form::ROW_GAP);
        let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let mut answer = None;
        form::centred_row(ui, |ui| {
            if ui
                .add_enabled(valid, form::button_of(ui, icon::YES, go))
                .clicked()
                || (valid && entered)
            {
                answer = Some(true);
            }
            if form::button(ui, icon::NO, "Cancel").clicked() {
                answer = Some(false);
            }
        });
        answer
    });
    match modal.inner {
        None if modal.should_close() => Some(false),
        answer => answer,
    }
}

/// Asks whether the skin named `name` takes the desktop: `Some(Some(keep))`
/// with whether the layout is kept, `Some(None)` when cancelled.
fn ask_layout(ctx: &egui::Context, name: &str) -> Option<Option<bool>> {
    let modal = egui::Modal::new(egui::Id::unique("make skin current")).show(ctx, |ui| {
        ui.set_width(420.0);
        ui.heading("Make Current");
        ui.add_space(4.0);
        ui.label(format!(
            "Switch to {name} with its own layout, or keep your widgets where they are and take only its colours, fonts and backdrop?"
        ));
        ui.add_space(form::ROW_GAP);
        let mut answer = None;
        form::centred_row(ui, |ui| {
            if form::button(ui, icon::YES, "Use Its Layout").clicked() {
                answer = Some(Some(false));
            }
            if form::button(ui, icon::SHOW, "Keep My Layout").clicked() {
                answer = Some(Some(true));
            }
            if form::button(ui, icon::NO, "Cancel").clicked() {
                answer = Some(None);
            }
        });
        answer
    });
    match modal.inner {
        None if modal.should_close() => Some(None),
        answer => answer,
    }
}

/// What `skin` asks for, each with a checkbox ticked in `ticked`:
/// `Some(true)` to save them, `Some(false)` when cancelled.
fn ask_permissions(ctx: &egui::Context, skin: &SkinInfo, ticked: &mut SkinGrants) -> Option<bool> {
    let modal = egui::Modal::new(egui::Id::unique("skin permissions")).show(ctx, |ui| {
        ui.set_width(460.0);
        ui.heading("Permissions");
        ui.add_space(4.0);
        ui.label(format!(
            "{} asks for what is listed here. It gets only what you tick, and you can take it back here at any time.",
            skin.name
        ));
        ui.add_space(form::ROW_GAP);
        if skin.asks.scripts {
            ui.checkbox(&mut ticked.scripts, "Run Its Scripts");
            form::hint(
                ui,
                "Scripts work out values for its widgets. They cannot read or write your files, start programs or reach the network unless a host is ticked below.",
            );
            ui.add_space(form::ROW_GAP);
        }
        each(ui, "Reach These Hosts Over HTTPS", &skin.asks.network, &mut ticked.network);
        each(ui, "Use These Private Sources", &skin.asks.providers, &mut ticked.providers);
        let mut answer = None;
        form::centred_row(ui, |ui| {
            if form::button(ui, icon::YES, "Save").clicked() {
                answer = Some(true);
            }
            if form::button(ui, icon::NO, "Cancel").clicked() {
                answer = Some(false);
            }
        });
        answer
    });
    match modal.inner {
        None if modal.should_close() => Some(false),
        answer => answer,
    }
}

/// A checkbox for each of `asked` under `title`; a ticked one is in
/// `ticked`.
fn each(ui: &mut egui::Ui, title: &str, asked: &[String], ticked: &mut Vec<String>) {
    if asked.is_empty() {
        return;
    }
    form::section(ui, title, |ui| {
        for name in asked {
            let mut on = ticked.contains(name);
            if ui.checkbox(&mut on, name.as_str()).changed() {
                if on {
                    ticked.push(name.clone());
                } else {
                    ticked.retain(|t| t != name);
                }
            }
        }
    });
    ui.add_space(form::ROW_GAP);
}

/// Asks before a skin is deleted, No first: `Some(yes)` once answered.
fn ask_delete(ctx: &egui::Context, name: &str) -> Option<bool> {
    let modal = egui::Modal::new(egui::Id::unique("delete skin")).show(ctx, |ui| {
        ui.set_width(360.0);
        ui.heading("Delete Skin");
        ui.add_space(4.0);
        ui.label(format!(
            "Delete {name}? Its colours, fonts, layout and widget files are removed. This cannot be undone."
        ));
        ui.add_space(form::ROW_GAP);
        let mut answer = None;
        form::centred_row(ui, |ui| {
            let no = form::button(ui, icon::NO, "No");
            if !ui.memory(|m| m.focused().is_some()) {
                no.request_focus();
            }
            if no.clicked() {
                answer = Some(false);
            }
            if form::danger_button(ui, icon::YES, "Yes").clicked() {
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
