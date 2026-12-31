//! The Data & Privacy page (docs/specs/location.md §3): the Network
//! switch, the public IP switch, where the place comes from, the search
//! for one, and every service that asks the internet with its switch. A
//! change goes to Zenith at once; the place the user types goes when Set
//! Place is pressed.

use eframe::egui;

use crate::form::{self, Column, card, icon};
use zenith_core::config::{LocationSource, PLACE_NAME_MAX, Place};
use zenith_core::ipc::{
    FIND_PLACE_MAX, Message, PlaceSearch, PrivacyChange, PrivacyInfo, Whereabouts,
};

/// How wide the boxes for a name, coordinates and a search are.
const BOX_WIDTH: f32 = 320.0;
/// The fewest characters the service finds anything for.
const QUERY_MIN: usize = 2;

#[derive(Default)]
pub struct PrivacyPage {
    /// What Zenith last said.
    info: Option<PrivacyInfo>,
    /// The frame the page was last drawn in: one that isn't the frame
    /// before this one means the page was just opened.
    drawn: Option<u64>,
    /// The connection the page last asked on.
    asked_on: Option<u64>,
    name: String,
    coordinates: String,
    /// The manual place the two boxes were last filled from.
    filled_from: Option<Option<Place>>,
    /// Why the place typed was not taken.
    note: Option<String>,
    query: String,
}

impl PrivacyPage {
    /// Draws the page. `arrived` is Zenith's newest answer, if one came
    /// since the last frame; `connection` counts the connections, `None`
    /// while Zenith isn't there. What the user changed goes in `asks`.
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        connection: Option<u64>,
        arrived: Option<PrivacyInfo>,
        asks: &mut Vec<Message>,
    ) {
        if let Some(info) = arrived {
            self.info = Some(info);
        }
        let Some(connection) = connection else {
            self.asked_on = None;
            ui.label("Not connected to Zenith — data and privacy can be changed once it is.");
            return;
        };
        let frame = ui.ctx().cumulative_frame_nr();
        let opened = self.drawn.is_none_or(|last| last + 1 != frame);
        self.drawn = Some(frame);
        if opened || self.asked_on != Some(connection) {
            self.asked_on = Some(connection);
            asks.push(Message::AskPrivacy);
        }
        let Some(info) = self.info.clone() else {
            form::hint(ui, "Asking Zenith…");
            return;
        };
        if self.filled_from.as_ref() != Some(&info.privacy.manual_location) {
            let place = info.privacy.manual_location.as_ref();
            self.name = place.map(|p| p.name.clone()).unwrap_or_default();
            self.coordinates = place.map(Place::coordinates).unwrap_or_default();
            self.filled_from = Some(info.privacy.manual_location.clone());
            self.note = None;
        }
        form::scroll(
            ui,
            egui::ScrollArea::vertical().auto_shrink([false, true]),
            |ui| {
                network(ui, &info, asks);
                self.location(ui, &info, asks);
                services(ui, &info, asks);
            },
        );
    }

    fn location(&mut self, ui: &mut egui::Ui, info: &PrivacyInfo, asks: &mut Vec<Message>) {
        let source = info.privacy.location;
        card(ui, "Location", |ui| {
            form::field_grid(ui, "location", form::LABEL_WIDTH, |ui| {
                let mut chosen = source;
                form::label(ui, "Source");
                form::options(ui, |ui| {
                    for option in LocationSource::ALL {
                        ui.radio_value(&mut chosen, option, source_title(option));
                    }
                });
                ui.end_row();
                if chosen != source {
                    asks.push(Message::SetPrivacy(PrivacyChange::Location(chosen)));
                }
                form::row_hint(ui, source_hint(source));
                form::label(ui, "Place Now");
                form::centred_row(ui, |ui| {
                    ui.label(now_text(&info.place));
                    if source != LocationSource::Manual
                        && form::button(ui, icon::REFRESH, "Find Now")
                            .on_hover_text("Ask the source again where this PC is")
                            .clicked()
                    {
                        asks.push(Message::Locate);
                    }
                });
                ui.end_row();
                if let Whereabouts::Failed(why) = &info.place {
                    form::control_row(ui, |ui| form::warning(ui, &sentence(why)));
                }
                if source != LocationSource::Manual {
                    return;
                }
                form::label(ui, "Name");
                ui.add(
                    form::line_edit(&mut self.name)
                        .char_limit(PLACE_NAME_MAX)
                        .desired_width(BOX_WIDTH),
                );
                ui.end_row();
                form::label(ui, "Coordinates");
                form::centred_row(ui, |ui| {
                    ui.add(
                        form::line_edit(&mut self.coordinates)
                            .hint_text(zenith_core::place::EXAMPLE)
                            .desired_width(BOX_WIDTH),
                    );
                    if form::button(ui, icon::YES, "Set Place").clicked() {
                        match placed(&self.name, &self.coordinates) {
                            Ok(place) => {
                                self.note = None;
                                asks.push(Message::SetPrivacy(PrivacyChange::ManualLocation(
                                    Some(place),
                                )));
                            }
                            Err(why) => self.note = Some(why),
                        }
                    }
                    let set = info.privacy.manual_location.is_some();
                    if ui
                        .add_enabled(set, form::button_of(ui, icon::REMOVE, "Clear Place"))
                        .clicked()
                    {
                        asks.push(Message::SetPrivacy(PrivacyChange::ManualLocation(None)));
                    }
                });
                ui.end_row();
                if let Some(note) = &self.note {
                    form::control_row(ui, |ui| form::warning(ui, note));
                }
                form::label(ui, "Find a Place");
                form::centred_row(ui, |ui| {
                    let typed = ui.add(
                        form::line_edit(&mut self.query)
                            .char_limit(FIND_PLACE_MAX)
                            .hint_text("A town or a city")
                            .desired_width(BOX_WIDTH),
                    );
                    let entered =
                        typed.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let enough = self.query.trim().chars().count() >= QUERY_MIN;
                    let pressed = ui
                        .add_enabled(enough, form::button_of(ui, icon::SEARCH, "Search"))
                        .clicked();
                    if enough && (pressed || entered) {
                        asks.push(Message::FindPlace {
                            query: self.query.trim().to_owned(),
                        });
                    }
                });
                ui.end_row();
                form::row_hint(
                    ui,
                    "The words go to Open-Meteo's place search when you press Search, and not before.",
                );
            });
            if source != LocationSource::Manual {
                return;
            }
            match &info.search {
                PlaceSearch::None => {}
                PlaceSearch::Asking => form::hint(ui, "Searching…"),
                PlaceSearch::Failed(why) => form::warning(ui, &sentence(why)),
                PlaceSearch::Found(found) => {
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
                                        asks.push(Message::SetPrivacy(
                                            PrivacyChange::ManualLocation(Some(one.place.clone())),
                                        ));
                                    }
                                }
                            }
                        },
                    );
                    form::hint(ui, "Place names from GeoNames, through Open-Meteo.");
                }
            }
        });
    }
}

fn network(ui: &mut egui::Ui, info: &PrivacyInfo, asks: &mut Vec<Message>) {
    card(ui, "Network", |ui| {
        form::field_grid(ui, "network", form::LABEL_WIDTH, |ui| {
            let mut allow = info.privacy.allow_network;
            form::control_row(ui, |ui| {
                if ui.checkbox(&mut allow, "Allow Network").changed() {
                    asks.push(Message::SetPrivacy(PrivacyChange::AllowNetwork(allow)));
                }
            });
            form::row_hint(
                ui,
                "When off, Zenith sends nothing to the internet: no widget, no skin's script and no update check.",
            );
            let mut public_ip = info.privacy.public_ip;
            form::control_row(ui, |ui| {
                if ui
                    .checkbox(&mut public_ip, "Look Up My Public IP Address")
                    .changed()
                {
                    asks.push(Message::SetPrivacy(PrivacyChange::PublicIp(public_ip)));
                }
            });
            form::row_hint(
                ui,
                "Off until you turn it on. A widget that shows your public address asks a service for it.",
            );
        });
    });
}

fn services(ui: &mut egui::Ui, info: &PrivacyInfo, asks: &mut Vec<Message>) {
    card(ui, "Services", |ui| {
        form::centred_row(ui, |ui| {
            if form::button(ui, icon::REFRESH, "Refresh")
                .on_hover_text("Ask Zenith again when each was last asked")
                .clicked()
            {
                asks.push(Message::AskPrivacy);
            }
        });
        let columns = [
            Column {
                name: "Service",
                width: 220.0,
            },
            Column {
                name: "Asks",
                width: 0.0,
            },
            Column {
                name: "Last Asked",
                width: 0.0,
            },
            Column {
                name: "On",
                width: 70.0,
            },
        ];
        form::table(
            ui,
            &columns,
            info.services.len(),
            form::INPUT_ROW_HEIGHT,
            "This version asks nothing of the internet.",
            |ui, row, column| {
                let Some(service) = info.services.get(row) else {
                    return;
                };
                match column {
                    0 => {
                        ui.label(&service.title);
                    }
                    1 => {
                        ui.add(egui::Label::new(&service.host).truncate());
                    }
                    2 => {
                        let last = if service.last.is_empty() {
                            "Not since Zenith started"
                        } else {
                            &service.last
                        };
                        ui.add(egui::Label::new(last).truncate())
                            .on_hover_text(last);
                    }
                    _ => {
                        let mut on = service.on;
                        if ui.checkbox(&mut on, "").changed() {
                            asks.push(Message::SetPrivacy(PrivacyChange::Service(
                                service.name.clone(),
                                on,
                            )));
                        }
                    }
                }
            },
        );
        form::hint(
            ui,
            "A service is asked only while something uses it. Every request is in the fetch log, by host alone.",
        );
    });
}

fn source_title(source: LocationSource) -> &'static str {
    match source {
        LocationSource::Manual => "Manual",
        LocationSource::Windows => "Windows Location",
        LocationSource::Ip => "By IP Address",
    }
}

fn source_hint(source: LocationSource) -> &'static str {
    match source {
        LocationSource::Manual => "The place you set below. Nobody is asked where you are.",
        LocationSource::Windows => {
            "Windows is asked where this PC is. Location must be on in Windows Settings, Privacy & security, Location; Zenith does not change it."
        }
        LocationSource::Ip => {
            "GeoJS (get.geojs.io) is asked where your public address is. It sees that address, and is right to the nearest city at best."
        }
    }
}

/// The place as the page names it.
fn now_text(place: &Whereabouts) -> String {
    match place {
        Whereabouts::NotSet => "Not set".to_owned(),
        Whereabouts::Asking => "Asking…".to_owned(),
        Whereabouts::Failed(_) => "Not known".to_owned(),
        Whereabouts::Known(place) if place.name.is_empty() => place.coordinates(),
        Whereabouts::Known(place) => format!("{} · {}", place.name, place.coordinates()),
    }
}

/// `why` as a sentence of its own.
fn sentence(why: &str) -> String {
    let mut letters = why.chars();
    let first = letters.next().map(|c| c.to_uppercase().collect::<String>());
    let end = if why.ends_with('.') { "" } else { "." };
    format!("{}{}{end}", first.unwrap_or_default(), letters.as_str())
}

/// The place the two boxes give, or what is wrong with them.
fn placed(name: &str, coordinates: &str) -> Result<Place, String> {
    zenith_core::place::parse(coordinates)
        .and_then(|(lat, lon)| Place::new(name, lat, lon))
        .ok_or_else(|| {
            format!(
                "Coordinates are a latitude and a longitude, such as {}.",
                zenith_core::place::EXAMPLE
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_boxes_give_a_place_or_say_what_coordinates_look_like() {
        let place = placed(" Putrajaya ", "2.9228° N, 101.6572° E").unwrap();
        assert_eq!(
            (place.name.as_str(), place.lat, place.lon),
            ("Putrajaya", 2.9228, 101.6572)
        );
        // What the page shows for a place is read back as the same place.
        assert_eq!(placed("Putrajaya", &place.coordinates()), Ok(place));
        assert_eq!(placed("", "-33.5, 151").map(|p| p.lat), Ok(-33.5));
        for wrong in ["", "Kuala Lumpur", "95, 10", "3.1"] {
            let why = placed("X", wrong).unwrap_err();
            assert!(why.contains("2.9228° N, 101.6572° E"), "{why}");
        }
    }

    #[test]
    fn the_place_is_named_whatever_is_known_of_it() {
        let named = Place::new("Putrajaya", 2.9228, 101.6572).unwrap();
        let bare = Place::new("", -33.5, 151.0).unwrap();
        assert_eq!(now_text(&Whereabouts::NotSet), "Not set");
        assert_eq!(now_text(&Whereabouts::Asking), "Asking…");
        assert_eq!(now_text(&Whereabouts::Failed("x".into())), "Not known");
        assert_eq!(
            now_text(&Whereabouts::Known(named)),
            "Putrajaya · 2.9228° N, 101.6572° E"
        );
        assert_eq!(
            now_text(&Whereabouts::Known(bare)),
            "33.5000° S, 151.0000° E"
        );
        assert_eq!(
            sentence("the network is switched off"),
            "The network is switched off."
        );
        assert_eq!(sentence("Turn it on."), "Turn it on.");
    }
}
