//! Find a Place (docs/specs/location.md §4.3, docs/specs/weather.md §3):
//! the search box and the table of what was found, on Data & Privacy and
//! in the dialog that gives a widget a town of its own.

use eframe::egui;

use crate::form::{self, Column, icon};
use crate::privacy::sentence;
use zenith_core::config::Place;
use zenith_core::ipc::{Change, FIND_PLACE_MAX, Message, PlaceSearch, PrivacyInfo};
use zenith_core::widget::LINE_CHARS;

/// The fewest characters the service finds anything for.
const QUERY_MIN: usize = 2;
/// How wide the dialog is where the window has the room.
const WIDTH: f32 = 720.0;

/// What is said under a search box.
pub const SENT_HINT: &str =
    "The words go to Open-Meteo's place search when you press Search, and not before.";

/// The search box, `width` wide, and its button. A search asked for goes
/// in `asks`.
pub fn search_row(ui: &mut egui::Ui, query: &mut String, width: f32, asks: &mut Vec<Message>) {
    form::centred_row(ui, |ui| {
        let typed = ui.add(
            form::line_edit(query)
                .char_limit(FIND_PLACE_MAX)
                .hint_text("A town or a city")
                .desired_width(width),
        );
        let entered = typed.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let enough = query.trim().chars().count() >= QUERY_MIN;
        let pressed = ui
            .add_enabled(enough, form::button_of(ui, icon::SEARCH, "Search"))
            .clicked();
        if enough && (pressed || entered) {
            asks.push(Message::FindPlace {
                query: query.trim().to_owned(),
            });
        }
    });
}

/// What a search found, or says, each place with a Use Place button;
/// the place whose button was pressed.
pub fn results(ui: &mut egui::Ui, search: &PlaceSearch) -> Option<Place> {
    let found = match search {
        PlaceSearch::None => return None,
        PlaceSearch::Asking => {
            form::hint(ui, "Searching…");
            return None;
        }
        PlaceSearch::Failed(why) => {
            form::warning(ui, &sentence(why));
            return None;
        }
        PlaceSearch::Found(found) => found,
    };
    ui.add_space(form::PANE_GAP);
    let columns = [
        Column {
            name: "Place",
            width: 0.0,
        },
        Column {
            name: "Region",
            width: 0.0,
        },
        Column {
            name: "Coordinates",
            width: 210.0,
        },
        Column {
            name: "",
            width: 150.0,
        },
    ];
    let mut used = None;
    form::table(
        ui,
        &columns,
        found.len(),
        form::INPUT_ROW_HEIGHT,
        "Nothing was found.",
        |ui, row, column| {
            let Some(one) = found.get(row) else { return };
            match column {
                0 => {
                    ui.add(egui::Label::new(&one.place.name).truncate());
                }
                1 => {
                    ui.add(egui::Label::new(&one.region).truncate());
                }
                2 => {
                    ui.label(one.place.coordinates());
                }
                _ => {
                    if form::button(ui, icon::YES, "Use Place").clicked() {
                        used = Some(one.place.clone());
                    }
                }
            }
        },
    );
    form::hint(ui, "Place names from GeoNames, through Open-Meteo.");
    used
}

/// What a place found is written into: a widget's settings.
struct Open {
    /// The instance.
    id: String,
    /// What the user calls it.
    name: String,
    /// The setting that holds its coordinates, and the one for the
    /// place's name if it has one.
    coordinates: String,
    place_name: Option<String>,
    query: String,
    /// What this dialog's own search says; one made elsewhere is not shown.
    search: PlaceSearch,
}

/// The dialog that finds a town by name for one widget.
#[derive(Default)]
pub struct PlaceFinder {
    open: Option<Open>,
}

impl PlaceFinder {
    pub fn open(
        &mut self,
        id: String,
        name: String,
        coordinates: String,
        place_name: Option<String>,
    ) {
        self.open = Some(Open {
            id,
            name,
            coordinates,
            place_name,
            query: String::new(),
            search: PlaceSearch::None,
        });
    }

    pub fn close(&mut self) {
        self.open = None;
    }

    /// It waits for an answer to a search of its own.
    pub fn asking(&self) -> bool {
        matches!(&self.open, Some(open) if open.search == PlaceSearch::Asking)
    }

    /// Draws the dialog while it is open. `arrived` is Zenith's newest
    /// answer, taken only while [`Self::asking`].
    pub fn ui(
        &mut self,
        ctx: &egui::Context,
        arrived: Option<PrivacyInfo>,
        messages: &mut Vec<Message>,
    ) {
        let Some(open) = &mut self.open else {
            return;
        };
        if let Some(info) = arrived {
            open.search = info.search;
        }
        let mut done = false;
        let width = WIDTH.min(ctx.content_rect().width() - 80.0);
        let modal = egui::Modal::new(egui::Id::unique("place finder")).show(ctx, |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = form::ROW_GAP;
            ui.heading(format!("A Place for {}", open.name));
            let asked = messages.len();
            search_row(ui, &mut open.query, width - 160.0, messages);
            if messages.len() > asked {
                open.search = PlaceSearch::Asking;
            }
            form::hint(ui, SENT_HINT);
            if let Some(place) = results(ui, &open.search) {
                messages.extend(chosen(open, &place));
                done = true;
            }
            form::centred_row(ui, |ui| {
                done |= form::button(ui, icon::NO, "Close").clicked();
            });
        });
        if done || modal.should_close() {
            self.open = None;
        }
    }
}

/// What tells Zenith that `open`'s widget shows `place`: its coordinates,
/// and its name where the widget has a setting for one.
fn chosen(open: &Open, place: &Place) -> Vec<Message> {
    let words = |setting: &str, words: String| Message::Change {
        id: open.id.clone(),
        change: Change::Words(setting.to_owned(), words),
    };
    let mut messages = Vec::with_capacity(2);
    // The name first: the widget asks for its weather once more for each.
    let name: String = place.name.chars().take(LINE_CHARS).collect();
    if let Some(setting) = open.place_name.as_deref().filter(|_| !name.is_empty()) {
        messages.push(words(setting, name));
    }
    messages.push(words(&open.coordinates, place.coordinates()));
    messages
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_found_is_written_as_the_widget_s_own_settings() {
        let mut open = Open {
            id: "weather#2".into(),
            name: "Weather 2".into(),
            coordinates: "coordinates".into(),
            place_name: Some("place_name".into()),
            query: String::new(),
            search: PlaceSearch::None,
        };
        let place = Place::new("Reykjavík", 64.1466, -21.9426).expect("on the earth");
        let words = |setting: &str, words: &str| Message::Change {
            id: "weather#2".into(),
            change: Change::Words(setting.into(), words.into()),
        };
        let there = place.coordinates();
        assert_eq!(
            chosen(&open, &place),
            [
                words("place_name", "Reykjavík"),
                words("coordinates", &there)
            ]
        );
        // What is written is read back as the same place.
        assert_eq!(zenith_core::place::parse(&there), Some((64.1466, -21.9426)));
        // A widget with no setting for a name, and a place with no name.
        open.place_name = None;
        assert_eq!(chosen(&open, &place), [words("coordinates", &there)]);
        open.place_name = Some("place_name".into());
        let unnamed = Place::new("", 1.0, 2.0).expect("on the earth");
        assert_eq!(chosen(&open, &unnamed).len(), 1);
    }
}
