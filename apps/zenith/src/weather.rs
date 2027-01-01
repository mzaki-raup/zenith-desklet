//! Which place each Weather widget shows (docs/specs/weather.md §3, §9):
//! its own town, or the place of Data & Privacy. The provider's values are
//! keyed by the place, so that two widgets of one town share them; a widget
//! finds its own through two keys of its instance, which say where to look
//! and what the place is called.

use std::sync::Arc;

use zenith_core::config::Place;
use zenith_core::value::Key;
use zenith_core::widget::{Setting, Settings};
use zenith_render::Definition;

pub use zenith_providers::weather::{KIND, PREFIX};

/// The switch that is off for a widget with a town of its own.
pub const MY_LOCATION: &str = "my_location";
pub const PLACE_NAME: &str = "place_name";
pub const COORDINATES: &str = "coordinates";
/// The settings that say which place it is.
pub const PLACED_BY: [&str; 3] = [MY_LOCATION, PLACE_NAME, COORDINATES];

/// The place's name, as a definition binds it.
pub const PLACE: &str = "weather.place";
/// Where the place is on the earth, as a definition binds it.
pub const COORDS: &str = "weather.coords";
/// What says how old the weather is, and in a widget why there is none.
pub const AGE: &str = "weather.age";
/// What a widget with no place says.
pub const NO_PLACE: &str = "Set a place in Settings, Data & Privacy";

/// Where the instance `id` is told what its weather's keys start with.
pub fn at_key(id: &str) -> Key {
    Key::from(format!("weather-at.{id}"))
}

/// Where the instance `id` is told what its place is called.
pub fn name_key(id: &str) -> Key {
    Key::from(format!("weather-place.{id}"))
}

/// Where the instance `id` is told where its place is.
pub fn coords_key(id: &str) -> Key {
    Key::from(format!("weather-coords.{id}"))
}

/// `3.14° N, 101.69° E`: where `place` is, to about a kilometre, for a
/// widget to show. Never for a log.
pub fn coords_of(place: &Place) -> String {
    let (ns, ew) = (
        if place.lat < 0.0 { 'S' } else { 'N' },
        if place.lon < 0.0 { 'W' } else { 'E' },
    );
    format!("{:.2}° {ns}, {:.2}° {ew}", place.lat.abs(), place.lon.abs())
}

/// What a widget's last line says for weather that is unavailable for
/// `why`: the scheduler's own word for a failed sample says nothing.
pub fn said(why: Arc<str>) -> Arc<str> {
    use zenith_core::scheduler::{TIMED_OUT, UNAVAILABLE};
    if [UNAVAILABLE, TIMED_OUT].contains(&&*why) {
        Arc::from("No answer from the weather service")
    } else {
        why
    }
}

pub fn is_weather(definition: &Definition) -> bool {
    definition.sources.iter().any(|source| source.kind == KIND)
}

/// The place an instance with `settings` shows: its own town if it has
/// one, else `shared`, the place of Data & Privacy.
pub fn place_of(
    definition: &Definition,
    settings: &Settings,
    shared: Option<&Place>,
) -> Option<Place> {
    let follows = definition
        .switches
        .iter()
        .find(|switch| switch.setting == MY_LOCATION)
        .is_none_or(|switch| match settings.get(MY_LOCATION) {
            Some(Setting::Bool(on)) => *on,
            _ => switch.default,
        });
    if follows {
        return shared.cloned();
    }
    let text = |setting: &str| match settings.get(setting) {
        Some(Setting::Text(text)) if !text.trim().is_empty() => Some(text.as_str()),
        _ => {
            let own = definition.texts.iter().find(|text| text.setting == setting);
            own.map(|text| text.default.as_str())
        }
    };
    let (lat, lon) = zenith_core::place::parse(text(COORDINATES)?)?;
    Place::new(text(PLACE_NAME).unwrap_or_default(), lat, lon)
}

#[cfg(test)]
mod tests {
    use super::*;
    use zenith_core::widget::TypeId;

    /// The Weather widget as an instance with `settings` is drawn.
    fn weather(settings: &Settings) -> Definition {
        let type_id = TypeId::new("zenith-nova/weather");
        crate::skins::definition_of(&type_id, settings).expect("the Weather widget")
    }

    #[test]
    fn a_widget_shows_the_shared_place_until_it_has_a_town_of_its_own() {
        let shared = Place::new("Putrajaya", 2.9228, 101.6572);
        let south_west = Place::new("Lima", -12.0464, -77.0428).expect("a place");
        assert_eq!(coords_of(&south_west), "12.05° S, 77.04° W");
        assert_eq!(
            shared.as_ref().map(coords_of).as_deref(),
            Some("2.92° N, 101.66° E")
        );
        let mut settings = Settings::new();
        let place = |settings: &Settings, shared: Option<&Place>| {
            place_of(&weather(settings), settings, shared)
        };
        assert!(is_weather(&weather(&settings)));
        assert_eq!(place(&settings, shared.as_ref()), shared);
        assert_eq!(place(&settings, None), None);
        // Its own, at first the one the widget file names.
        settings.insert(MY_LOCATION.to_owned(), Setting::Bool(false));
        let own = place(&settings, shared.as_ref()).expect("a place");
        assert_eq!(
            (own.name.as_str(), own.lat, own.lon),
            ("Greenwich", 51.4779, 0.0)
        );
        settings.insert(PLACE_NAME.to_owned(), Setting::Text("Reykjavik".into()));
        let there = Setting::Text("64.1466° N, 21.9426° W".into());
        settings.insert(COORDINATES.to_owned(), there);
        let own = place(&settings, None).expect("a place");
        assert_eq!(
            (own.name.as_str(), own.lat, own.lon),
            ("Reykjavik", 64.1466, -21.9426)
        );
        // What is no place is none, not the shared one.
        settings.insert(COORDINATES.to_owned(), Setting::Text("somewhere".into()));
        assert_eq!(place(&settings, shared.as_ref()), None);
    }

    #[test]
    fn every_key_the_widget_binds_is_one_the_provider_publishes() {
        let names = zenith_providers::weather::names();
        for key in weather(&Settings::new()).keys() {
            assert!(
                [PLACE, COORDS].contains(&&**key) || names.iter().any(|name| name == &**key),
                "{key} is not published"
            );
        }
        assert!(names.iter().any(|name| name == AGE));
        assert_eq!(&*said(NO_PLACE.into()), NO_PLACE);
        assert_eq!(
            &*said(zenith_core::scheduler::UNAVAILABLE.into()),
            "No answer from the weather service"
        );
    }
}
