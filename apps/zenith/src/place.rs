//! Which place a World Map shows its dot at (docs/specs/world-map.md §3):
//! its own town, or the place of Data & Privacy, by the same settings as
//! a Weather widget has. Nothing is asked of anyone: the host tells the
//! widget its place through three keys of its instance.

use std::sync::Arc;

use zenith_core::config::Place;
use zenith_core::value::{Key, Value};
use zenith_core::widget::{Setting, Settings};
use zenith_render::Definition;

use crate::weather;

/// The source a widget asks for to be told its place.
pub const KIND: &str = "place";
/// What a definition's keys of the place start with.
pub const PREFIX: &str = "place.";
/// The heading: the user's own words, else the place's name, else the
/// words the widget file has.
const TITLE: &str = "title";
/// Where the place is, for a line of text.
const COORDS: &str = "coords";
/// Its latitude and longitude in degrees, for a map's dot.
const POINT: &str = "point";
/// The setting with the user's own heading.
pub const TITLE_SETTING: &str = "title";
/// What the line under a map with no place says.
pub const NO_PLACE: &str = "Set a place in Settings, Data & Privacy";

/// What the keys the instance `id` is told its place by start with.
pub fn at(id: &str) -> String {
    format!("place-of.{id}.")
}

pub fn is_placed(definition: &Definition) -> bool {
    definition.sources.iter().any(|source| source.kind == KIND)
}

/// The keys of the instance `id`, to subscribe it to.
pub fn keys(id: &str) -> [Key; 3] {
    let at = at(id);
    [TITLE, COORDS, POINT].map(|name| Key::from(format!("{at}{name}")))
}

/// What the instance `id` with `settings` is told: its heading, the line
/// under its map and where its dot is. Never for a log.
pub fn told(
    id: &str,
    definition: &Definition,
    settings: &Settings,
    shared: Option<&Place>,
) -> Vec<(Key, Value)> {
    // A widget that is not shown the switch follows nothing.
    let place = definition
        .switches
        .iter()
        .any(|switch| switch.setting == weather::MY_LOCATION)
        .then(|| weather::place_of(definition, settings, shared))
        .flatten();
    // The widget file's words are nobody's own.
    let first = definition
        .texts
        .iter()
        .find(|text| text.setting == TITLE_SETTING)
        .map_or(definition.widget.title.as_str(), |text| &text.default);
    let own = match settings.get(TITLE_SETTING) {
        Some(Setting::Text(words)) if !words.trim().is_empty() && words.trim() != first => {
            Some(words.trim())
        }
        _ => None,
    };
    let named = place.as_ref().map(|place| place.name.trim());
    let title = own
        .or(named.filter(|name| !name.is_empty()))
        .unwrap_or(first);
    let (coords, point) = match &place {
        Some(place) => (
            Value::Text(weather::coords_of(place).into()),
            Value::Series(Arc::from([place.lat as f32, place.lon as f32])),
        ),
        None => {
            let none: Arc<str> = Arc::from(NO_PLACE);
            (Value::Text(Arc::clone(&none)), Value::Unavailable(none))
        }
    };
    let [title_key, coords_key, point_key] = keys(id);
    vec![
        (title_key, Value::Text(title.into())),
        (coords_key, coords),
        (point_key, point),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The World Map as an instance with `settings` is drawn.
    fn map(settings: &Settings) -> Definition {
        let id = zenith_core::widget::TypeId::new("zenith-nova/world-map");
        crate::skins::definition_of(&id, settings).expect("the World Map")
    }

    fn text(told: &[(Key, Value)], n: usize) -> String {
        match &told[n].1 {
            Value::Text(text) => text.to_string(),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_heading_is_the_users_words_then_the_place_then_the_widgets_name() {
        assert!(is_placed(&map(&Settings::new())));
        let kl = Place::new("Kuala Lumpur", 3.15, 101.7);
        let mut settings = Settings::new();
        let told_at = |settings: &Settings, shared: Option<&Place>| {
            told("world-map#1", &map(settings), settings, shared)
        };
        // No place: the widget's own name, and the line says what to do.
        let none = told_at(&settings, None);
        assert_eq!(text(&none, 0), "World Map");
        assert_eq!(text(&none, 1), NO_PLACE);
        assert!(matches!(none[2].1, Value::Unavailable(_)));
        assert_eq!(&*none[0].0, "place-of.world-map#1.title");
        // The shared place: its name, and the dot where it is.
        let found = told_at(&settings, kl.as_ref());
        assert_eq!(text(&found, 0), "Kuala Lumpur");
        assert_eq!(text(&found, 1), "3.15° N, 101.70° E");
        assert_eq!(found[2].1, Value::Series(Arc::from([3.15_f32, 101.7])));
        // A place nobody named has the widget's name.
        let unnamed = Place::new("", 3.15, 101.7);
        assert_eq!(text(&told_at(&settings, unnamed.as_ref()), 0), "World Map");
        // The user's own words always win.
        settings.insert(TITLE_SETTING.into(), Setting::Text("Home".into()));
        assert_eq!(text(&told_at(&settings, kl.as_ref()), 0), "Home");
        // A wireframe follows only when told to, and only a planet can.
        let wireframe = |settings: &Settings| {
            let id = zenith_core::widget::TypeId::new("zenith-nova/wireframe");
            let definition = crate::skins::definition_of(&id, settings).expect("the Wireframe");
            told("wireframe#1", &definition, settings, kl.as_ref())
        };
        let mut shape = Settings::new();
        assert_eq!(text(&wireframe(&shape), 0), "Wireframe");
        shape.insert("shape".into(), Setting::Text("earth".into()));
        let own = wireframe(&shape);
        assert_eq!(text(&own, 0), "Wireframe");
        assert_eq!(own[2].1, Value::Series(Arc::from([51.4779_f32, 0.0])));
        shape.insert(weather::MY_LOCATION.into(), Setting::Bool(true));
        let follows = wireframe(&shape);
        assert_eq!(text(&follows, 0), "Kuala Lumpur");
        assert_eq!(follows[2].1, Value::Series(Arc::from([3.15_f32, 101.7])));
        shape.insert("shape".into(), Setting::Text("cube".into()));
        assert_eq!(text(&wireframe(&shape), 0), "Wireframe");
        assert!(matches!(wireframe(&shape)[2].1, Value::Unavailable(_)));
        // A town of its own, in place of the shared one.
        // The words it came with are not the user's.
        settings.insert(TITLE_SETTING.into(), Setting::Text("World Map".into()));
        assert_eq!(text(&told_at(&settings, kl.as_ref()), 0), "Kuala Lumpur");
        settings.insert(weather::MY_LOCATION.into(), Setting::Bool(false));
        let own = told_at(&settings, kl.as_ref());
        assert_eq!(text(&own, 0), "Greenwich");
        assert_eq!(text(&own, 1), "51.48° N, 0.00° E");
    }
}
