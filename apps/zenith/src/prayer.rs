//! Whose prayer times each Prayer Times widget shows
//! (docs/specs/prayer-times.md §6): a JAKIM zone picked by hand, or the
//! widget's place, which is the Weather's kind of place. The provider's
//! values are keyed by what is asked, so that two widgets of one zone share
//! them; a widget finds its own through a key of its instance.

use zenith_core::config::Place;
use zenith_core::value::Key;
use zenith_core::widget::{Setting, Settings};
use zenith_providers::prayer::calc::{Asr, HighLatitude, Method, Setup};
use zenith_render::Definition;

pub use zenith_providers::prayer::provider::{KIND, Mode, PREFIX, Wanted};

/// The settings, besides the place's, that say whose times they are.
pub const MOVED_BY: [&str; 5] = ["zone", "source", "method", "asr", "high_latitude"];
/// Where the times came from, and in a widget why there are none.
pub const SOURCE: &str = "prayer.source";

/// Where the instance `id` is told what its times' keys start with.
pub fn at_key(id: &str) -> Key {
    Key::from(format!("prayer-at.{id}"))
}

pub fn is_prayer(definition: &Definition) -> bool {
    definition.sources.iter().any(|source| source.kind == KIND)
}

/// What an instance with `settings` asks for; `None` with neither a zone
/// nor a place. `shared` is the place of Data & Privacy.
pub fn wanted_of(
    definition: &Definition,
    settings: &Settings,
    shared: Option<&Place>,
) -> Option<Wanted> {
    // The instance's own word first: the definition may be an older one.
    let chosen = |setting: &str| match settings.get(setting) {
        Some(Setting::Text(text)) => Some(text.as_str()),
        _ => {
            let mut choices = definition.choices.iter().chain(&definition.looks);
            let choice = choices.find(|choice| choice.setting == setting)?;
            choice.options.get(choice.current).map(|(v, _)| v.as_str())
        }
    };
    let zone = chosen("zone").filter(|zone| *zone != "auto");
    let place = crate::weather::place_of(definition, settings, shared);
    if zone.is_none() && place.is_none() {
        return None;
    }
    let setup = Setup {
        method: chosen("method").and_then(Method::named).unwrap_or_default(),
        asr: match chosen("asr") {
            Some("hanafi") => Asr::Hanafi,
            _ => Asr::Shafii,
        },
        high: chosen("high_latitude")
            .and_then(HighLatitude::named)
            .unwrap_or_default(),
    };
    let mode = chosen("source").and_then(Mode::named).unwrap_or_default();
    let place = place.map(|place| (place.lat, place.lon));
    Some(Wanted::new(zone, place, setup, mode))
}

#[cfg(test)]
mod tests {
    use super::*;
    use zenith_core::widget::TypeId;

    #[test]
    fn a_widget_asks_for_its_zone_or_its_place_and_for_nothing_without_either() {
        let type_id = TypeId::new("zenith-nova/prayer-times");
        let made = |settings: &Settings| {
            crate::skins::definition_of(&type_id, settings).expect("the Prayer Times widget")
        };
        let mut settings = Settings::new();
        let plain = made(&settings);
        assert!(is_prayer(&plain));
        // No place set, no zone picked: nobody is asked.
        assert_eq!(wanted_of(&plain, &settings, None), None);
        let shared = Place::new("Kuala Lumpur", 3.139, 101.687);
        let here = wanted_of(&plain, &settings, shared.as_ref()).expect("times");
        let place = Some((3.139, 101.687));
        assert_eq!(here, Wanted::new(None, place, Setup::default(), Mode::Auto));
        // A zone picked by hand, and the other choices, are followed even
        // before the definition is made again.
        let text = |text: &str| Setting::Text(text.to_owned());
        settings.insert("zone".to_owned(), text("JHR01"));
        settings.insert("asr".to_owned(), text("hanafi"));
        settings.insert("method".to_owned(), text("mwl"));
        settings.insert("high_latitude".to_owned(), text("angle"));
        settings.insert("source".to_owned(), text("calculated"));
        let setup = Setup {
            method: Method::Mwl,
            asr: Asr::Hanafi,
            high: HighLatitude::AngleBased,
        };
        assert_eq!(
            wanted_of(&plain, &settings, None),
            Some(Wanted::new(Some("JHR01"), None, setup, Mode::Calculated))
        );
        assert_ne!(
            wanted_of(&plain, &settings, None).map(|w| w.prefix()),
            Some(here.prefix())
        );
        assert_eq!(at_key("7").as_ref(), "prayer-at.7");
    }
}
