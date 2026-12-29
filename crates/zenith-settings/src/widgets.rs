//! The Widgets page (docs/specs/settings-app.md §4.6): a gallery of the
//! widget types to add, the instances there are under their types, and the
//! selected one's settings in the same pane the Desktop page has.

use eframe::egui::{self, Color32, Rect, RichText, Sense, pos2, vec2};
use zenith_core::ipc::{self, Change, InstanceInfo, Message, State, TypeInfo};
use zenith_core::layout::{NAME_MAX, valid_name};

use crate::desktop::{Ask, DesktopPage, PANE, PANE_GAP};
use crate::fonts::FontPicker;
use crate::form::{self, Column, icon};

/// The narrowest a gallery card is made, its height, the height of the
/// box its picture is fitted in, and the gap between cards.
const CARD_MIN: f32 = 170.0;
const CARD_HEIGHT: f32 = 186.0;
const PICTURE_HEIGHT: f32 = 88.0;
const GAP: f32 = 10.0;
/// Space inside a card's edge.
const INSET: f32 = 12.0;
/// The width of the list's column of four row actions.
const ACTIONS: f32 = 4.0 * form::FIELD_HEIGHT + 3.0 * form::BUTTON_GAP + 20.0;

/// How many cards go in a row `width` wide, and how wide each is: as many
/// of [`CARD_MIN`] as fit, at least one, stretched to fill the row.
fn columns(width: f32) -> (usize, f32) {
    let count = (((width + GAP) / (CARD_MIN + GAP)).floor() as usize).max(1);
    let each = (width - GAP * (count - 1) as f32) / count as f32;
    (count, each.max(1.0))
}

/// The instances of each type in `types`' order, then those of a type the
/// gallery doesn't list (one this PC can't add again, such as Battery
/// without a battery), each group in the order the host gives.
fn grouped<'a>(
    types: &'a [TypeInfo],
    instances: &'a [InstanceInfo],
) -> Vec<(&'a str, Vec<&'a InstanceInfo>)> {
    let mut groups: Vec<(&str, Vec<&InstanceInfo>)> =
        types.iter().map(|t| (t.id.as_str(), Vec::new())).collect();
    for instance in instances {
        match groups.iter_mut().find(|(id, _)| *id == instance.type_id) {
            Some((_, list)) => list.push(instance),
            None => groups.push((instance.type_id.as_str(), vec![instance])),
        }
    }
    groups.retain(|(_, list)| !list.is_empty());
    groups
}

impl DesktopPage {
    /// Draws the Widgets page. `state` is `None` while not connected.
    pub fn widgets_ui(
        &mut self,
        ui: &mut egui::Ui,
        state: Option<&State>,
        picking: bool,
        picker: &mut FontPicker,
        asks: &mut Vec<Ask>,
    ) {
        let Some(state) = state else {
            ui.label("Not connected to Zenith — your widgets show here once it is.");
            return;
        };
        if self
            .selected
            .as_ref()
            .is_some_and(|id| !state.instances.iter().any(|i| &i.id == id))
        {
            self.selected = None;
        }
        // The gallery and the list on the left, the selected widget's pane
        // on the right, as on the Desktop page.
        let whole = ui.available_rect_before_wrap();
        let mut list = whole;
        list.max.x = (whole.max.x - PANE - PANE_GAP).max(whole.min.x + 1.0);
        let mut pane = whole;
        pane.min.x = list.max.x + PANE_GAP;
        ui.allocate_rect(list, Sense::hover());
        ui.scope_builder(egui::UiBuilder::new().max_rect(list), |ui| {
            crate::form::scroll(
                ui,
                egui::ScrollArea::vertical()
                    .id_salt("widgets page")
                    .auto_shrink([false, false]),
                |ui| {
                    // The page's width and no more, less the scroll bar's
                    // room: what the cards and the list arrange to.
                    let width = (list.width() - 14.0).max(1.0);
                    ui.set_width(width);
                    ui.set_max_width(width);
                    self.gallery(ui, state, asks);
                    ui.add_space(14.0);
                    self.instances(ui, state, asks);
                    ui.add_space(8.0);
                },
            );
        });
        self.pane(ui, pane, state, picking, picker, asks, false);
        self.confirm_remove(ui.ctx(), state, asks);
    }

    /// A card for each type: its picture, name, one line on it, and Add.
    /// As many cards a row as the page is wide enough for.
    fn gallery(&mut self, ui: &mut egui::Ui, state: &State, asks: &mut Vec<Ask>) {
        form::section(ui, "Add a Widget", |ui| self.types(ui, state, asks));
    }

    fn types(&mut self, ui: &mut egui::Ui, state: &State, asks: &mut Vec<Ask>) {
        if state.types.is_empty() {
            form::hint(ui, "Zenith listed no widget types to add.");
            return;
        }
        let (count, width) = columns(ui.available_width());
        for row in state.types.chunks(count) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                for kind in row {
                    let full = ipc::type_is_full(&state.instances, &kind.id);
                    self.card(ui, kind, width, full, asks);
                }
            });
            ui.add_space(GAP - ui.spacing().item_spacing.y);
        }
    }

    /// One gallery card, `width` wide and [`CARD_HEIGHT`] high whatever it
    /// says, so the cards line up.
    fn card(
        &self,
        ui: &mut egui::Ui,
        kind: &TypeInfo,
        width: f32,
        full: bool,
        asks: &mut Vec<Ask>,
    ) {
        let (rect, _) = ui.allocate_exact_size(vec2(width, CARD_HEIGHT), Sense::hover());
        let visuals = ui.visuals().clone();
        ui.painter().rect(
            rect,
            6.0,
            // Apart from the card they are all in.
            visuals.panel_fill,
            visuals.widgets.noninteractive.bg_stroke,
            egui::StrokeKind::Inside,
        );
        let inner = rect.shrink(INSET);
        // A child of its own, top to bottom: the row the card sits in lays
        // things out left to right, and must not be moved by what is inside.
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(inner)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        let ui = &mut child;
        ui.set_clip_rect(inner.intersect(ui.clip_rect()));
        let (picture, _) =
            ui.allocate_exact_size(vec2(inner.width(), PICTURE_HEIGHT), Sense::hover());
        ui.painter()
            .rect_filled(picture, 4.0, visuals.extreme_bg_color);
        match self.gallery.get(&ipc::gallery_id(&kind.id)) {
            Some(texture) => {
                let size = texture.resolution_vec2();
                let room = picture.shrink(6.0);
                let scale = (room.width() / size.x).min(room.height() / size.y).min(1.0);
                let at = Rect::from_center_size(room.center(), size * scale);
                let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                ui.painter().image(texture.id(), at, uv, Color32::WHITE);
            }
            None => {
                ui.painter().text(
                    picture.center(),
                    egui::Align2::CENTER_CENTER,
                    "Drawing…",
                    egui::TextStyle::Body.resolve(ui.style()),
                    visuals.weak_text_color(),
                );
            }
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.set_min_height(ui.spacing().interact_size.y);
            ui.label(RichText::new(&kind.title).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // The glyph alone, so the type's name is shown whole.
                let tip = if full {
                    ipc::full_hint(&kind.id)
                } else {
                    "Put another one on the desktop".to_owned()
                };
                if form::icon_button(ui, !full, icon::ADD, &tip).clicked() {
                    asks.push(Ask::Send(Message::Add {
                        type_id: kind.id.clone(),
                    }));
                }
            });
        });
        ui.add(egui::Label::new(RichText::new(&kind.description).weak().small()).wrap());
    }

    /// Every instance, hidden ones too, in one table as wide as the page,
    /// in the gallery's order of types.
    fn instances(&mut self, ui: &mut egui::Ui, state: &State, asks: &mut Vec<Ask>) {
        form::section(ui, "Your Widgets", |ui| self.list(ui, state, asks));
    }

    fn list(&mut self, ui: &mut egui::Ui, state: &State, asks: &mut Vec<Ask>) {
        let rows: Vec<(&str, &InstanceInfo)> = grouped(&state.types, &state.instances)
            .into_iter()
            .flat_map(|(type_id, list)| list.into_iter().map(move |i| (type_id, i)))
            .collect();
        let columns = [
            Column {
                name: "Name",
                width: 0.0,
            },
            Column {
                name: "Type",
                width: 120.0,
            },
            Column {
                name: "State",
                width: 80.0,
            },
            Column {
                name: "",
                width: ACTIONS,
            },
        ];
        form::table(
            ui,
            &columns,
            rows.len(),
            form::INPUT_ROW_HEIGHT,
            "No widgets yet. Add one from the gallery above.",
            |ui, row, column| {
                let Some((type_id, instance)) = rows.get(row).copied() else {
                    return;
                };
                let full = ipc::type_is_full(&state.instances, type_id);
                self.instance_cell(ui, instance, type_id, full, column, asks);
            },
        );
        if let Some(note) = self.rename_note() {
            ui.add_space(form::PANE_GAP);
            form::warning(ui, note);
        }
    }

    /// One cell of an instance's row: its name (or the box it is being
    /// renamed in), its type, whether it shows, and its actions.
    fn instance_cell(
        &mut self,
        ui: &mut egui::Ui,
        instance: &InstanceInfo,
        type_id: &str,
        full: bool,
        column: usize,
        asks: &mut Vec<Ask>,
    ) {
        let change = |asks: &mut Vec<Ask>, change| {
            asks.push(Ask::Send(Message::Change {
                id: instance.id.clone(),
                change,
            }));
        };
        let renaming = self
            .renaming
            .as_ref()
            .is_some_and(|(id, _)| *id == instance.id);
        match column {
            0 if renaming => {
                let mut done = None;
                if let Some((_, text)) = &mut self.renaming {
                    let edit = ui.add(
                        form::line_edit(text)
                            .char_limit(NAME_MAX)
                            .desired_width(ui.available_width() - 16.0),
                    );
                    if !edit.has_focus() && !edit.lost_focus() {
                        edit.request_focus();
                    }
                    let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        done = Some(false);
                    } else if edit.lost_focus() && enter {
                        done = Some(true);
                    }
                }
                if let Some(save) = done {
                    self.end_rename(instance, save, asks);
                }
            }
            0 => {
                let selected = self.selected.as_deref() == Some(instance.id.as_str());
                if ui
                    .selectable_label(selected, self.name(instance))
                    .on_hover_text("Select it to change its settings")
                    .clicked()
                {
                    self.selected = Some(instance.id.clone());
                }
            }
            1 => {
                let title = self
                    .titles
                    .get(type_id)
                    .cloned()
                    .unwrap_or_else(|| type_id.to_string());
                ui.add(egui::Label::new(RichText::new(title).weak()).truncate());
            }
            2 => {
                if instance.visible {
                    ui.label("Shown");
                } else {
                    ui.weak("Hidden");
                }
            }
            _ if renaming => {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if form::icon_button(ui, true, icon::NO, "Cancel").clicked() {
                        self.end_rename(instance, false, asks);
                    }
                    if form::icon_button(ui, true, icon::YES, "Save the name").clicked() {
                        self.end_rename(instance, true, asks);
                    }
                });
            }
            _ => {
                // From the right, each drawn whether it can act or not, so
                // the column lines up.
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if form::icon_button(ui, true, icon::REMOVE, "Remove").clicked() {
                        self.removing = Some(instance.id.clone());
                    }
                    let duplicate = if full {
                        ipc::full_hint(type_id)
                    } else {
                        "Duplicate".to_owned()
                    };
                    if form::icon_button(ui, !full, icon::DUPLICATE, &duplicate).clicked() {
                        change(asks, Change::Duplicate);
                    }
                    if form::icon_button(ui, true, icon::EDIT, "Rename").clicked() {
                        self.renaming = Some((instance.id.clone(), self.name(instance)));
                    }
                    let show = if instance.visible {
                        "It is on the desktop already"
                    } else {
                        "Bring it back to the desktop"
                    };
                    if form::icon_button(ui, !instance.visible, icon::SHOW, show).clicked() {
                        change(asks, Change::Show);
                    }
                });
            }
        }
    }

    /// Ends the rename of `instance`: with `save`, sends the new name if it
    /// is one and has changed. A name that won't do stays in the box, with
    /// the note.
    fn end_rename(&mut self, instance: &InstanceInfo, save: bool, asks: &mut Vec<Ask>) {
        if save {
            let Some(name) = self
                .renaming
                .as_ref()
                .and_then(|(_, text)| valid_name(text))
            else {
                return;
            };
            if instance.name.as_deref() != Some(name.as_str()) {
                asks.push(Ask::Send(Message::Change {
                    id: instance.id.clone(),
                    change: Change::Rename(name),
                }));
            }
        }
        self.renaming = None;
    }

    /// Why the name being typed can't be saved, if it can't.
    fn rename_note(&self) -> Option<&'static str> {
        let (_, text) = self.renaming.as_ref()?;
        valid_name(text)
            .is_none()
            .then_some("A name has 1 to 40 characters.")
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use zenith_core::config::Background;
    use zenith_core::fonts::InstanceFonts;
    use zenith_core::layout::ZOrder;

    fn kind(id: &str) -> TypeInfo {
        TypeInfo {
            id: id.into(),
            title: id.into(),
            description: String::new(),
        }
    }

    pub(crate) fn instance(id: &str, type_id: &str) -> InstanceInfo {
        InstanceInfo {
            id: id.into(),
            type_id: type_id.into(),
            name: None,
            visible: true,
            rect: None,
            min_size: (1.0, 1.0),
            locked: false,
            click_through: false,
            z_order: ZOrder::OnDesktop,
            accent: None,
            secondary: None,
            text: None,
            label: None,
            outline: None,
            background: Background::Solid,
            background_image: None,
            background_note: None,
            background_opacity: 55,
            opacity: 100,
            entrance: None,
            easing: None,
            fonts: InstanceFonts::default(),
            choice: None,
            switches: Vec::new(),
            numbers: Vec::new(),
            colors: Vec::new(),
            logs: None,
            choices: Vec::new(),
            dock: None,
            texts: Vec::new(),
            groups: Vec::new(),
            code: None,
            runner: None,
        }
    }

    #[test]
    fn a_type_is_full_at_its_most_hidden_ones_counted_and_others_are_not() {
        let mut all: Vec<InstanceInfo> = (1..5)
            .map(|n| instance(&format!("clock#{n}"), "clock"))
            .collect();
        all.push(instance("volume#1", "volume"));
        assert!(!ipc::type_is_full(&all, "clock"));
        let mut hidden = instance("clock#9", "clock");
        hidden.visible = false;
        all.push(hidden);
        assert!(ipc::type_is_full(&all, "clock"));
        assert!(!ipc::type_is_full(&all, "volume"));
        assert!(!ipc::type_is_full(&all, "calendar"));
        assert!(ipc::full_hint("clock").contains(" 5 "));

        let mut all: Vec<InstanceInfo> = (1..15)
            .map(|n| instance(&format!("wireframe#{n}"), "wireframe"))
            .collect();
        assert!(!ipc::type_is_full(&all, "wireframe"));
        all.push(instance("wireframe#15", "wireframe"));
        assert!(ipc::type_is_full(&all, "wireframe"));
        assert!(ipc::full_hint("wireframe").contains(" 15 "));
    }

    fn ids<'a>(groups: &'a [(&'a str, Vec<&'a InstanceInfo>)]) -> Vec<(&'a str, Vec<&'a str>)> {
        groups
            .iter()
            .map(|(id, list)| (*id, list.iter().map(|i| i.id.as_str()).collect()))
            .collect()
    }

    #[test]
    fn the_gallery_has_as_many_cards_a_row_as_fit_and_they_fill_it() {
        // Too narrow for two: one card, the row's width.
        assert_eq!(columns(300.0), (1, 300.0));
        assert_eq!(columns(100.0), (1, 100.0));
        // Two of the narrowest and the gap between them just fit.
        let two = 2.0 * CARD_MIN + GAP;
        assert_eq!(columns(two), (2, CARD_MIN));
        assert_eq!(columns(two - 1.0), (1, two - 1.0));
        // Wider: more cards, each stretched so the row is full.
        let (count, each) = columns(820.0);
        assert_eq!(count, 4);
        assert!((each * 4.0 + GAP * 3.0 - 820.0).abs() < 0.01);
        assert!(each >= CARD_MIN);
    }

    #[test]
    fn instances_are_listed_under_their_type_in_the_gallerys_order() {
        let types = [
            kind("nova/clock"),
            kind("nova/calendar"),
            kind("nova/volume"),
        ];
        let instances = [
            instance("volume#1", "nova/volume"),
            instance("clock#2", "nova/clock"),
            instance("battery#1", "nova/battery"),
            instance("clock#1", "nova/clock"),
        ];
        // A type with no instance has no heading; one the gallery doesn't
        // offer comes last.
        assert_eq!(
            ids(&grouped(&types, &instances)),
            [
                ("nova/clock", vec!["clock#2", "clock#1"]),
                ("nova/volume", vec!["volume#1"]),
                ("nova/battery", vec!["battery#1"]),
            ]
        );
    }

    #[test]
    fn removing_the_last_instance_of_a_type_takes_its_heading_with_it() {
        let types = [kind("nova/clock"), kind("nova/volume")];
        let before = [
            instance("clock#1", "nova/clock"),
            instance("volume#1", "nova/volume"),
        ];
        assert_eq!(grouped(&types, &before).len(), 2);
        let after = [instance("clock#1", "nova/clock")];
        assert_eq!(
            ids(&grouped(&types, &after)),
            [("nova/clock", vec!["clock#1"])]
        );
        // None left at all: the list says so, and the gallery still has
        // every type to add.
        assert!(grouped(&types, &[]).is_empty());
        assert_eq!(types.len(), 2);
    }
}
