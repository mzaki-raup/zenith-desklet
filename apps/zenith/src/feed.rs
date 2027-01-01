//! A Feed Ticker's side of the host (docs/specs/feed.md): which addresses
//! an instance asks, and opening a headline's page once the user has said
//! its site may be opened. No address and no link is ever logged.

use zenith_core::value::Key;
use zenith_core::widget::{Setting, Settings, is_address};
use zenith_platform_win::widget;
pub use zenith_providers::feed::{KIND, MAX_FEEDS, PREFIX, site_of};
use zenith_render::Definition;

/// The setting that says how many feeds an instance has.
const FEEDS: &str = "feeds";

/// Where the instance `id` is told what its feeds' keys start with.
pub fn at_key(id: &str) -> Key {
    Key::from(format!("feed-at.{id}"))
}

pub fn is_feed(definition: &Definition) -> bool {
    definition.sources.iter().any(|source| source.kind == KIND)
}

/// Whether `setting` says which feeds a widget of `definition` asks.
pub fn sets_feeds(definition: &Definition, setting: &str) -> bool {
    let address = |text: &zenith_render::TextChoice| text.address && text.setting == setting;
    is_feed(definition) && (setting == FEEDS || definition.texts.iter().any(address))
}

/// The addresses an instance with `settings` asks: each address setting
/// it shows, its own or else the one it starts with, once.
pub fn addresses_of(definition: &Definition, settings: &Settings) -> Vec<String> {
    let mut addresses: Vec<String> = Vec::new();
    for text in definition.texts.iter().filter(|text| text.address) {
        let address = match settings.get(&text.setting) {
            Some(Setting::Text(own)) if is_address(own) => own,
            _ => &text.default,
        };
        if is_address(address) && !addresses.contains(address) && addresses.len() < MAX_FEEDS {
            addresses.push(address.clone());
        }
    }
    addresses
}

/// The name the approval to open `link`'s site is kept under, if `link`
/// is a web page's.
pub fn approval_of(link: &str) -> Option<String> {
    site_of(link).map(|site| format!("web:{}", site.to_ascii_lowercase()))
}

/// Opens `link` in the browser, after asking unless the user was `asked`
/// about its site already. On a thread of its own: the question waits for
/// its answer. `answered` is called when the user has said yes.
pub fn open(link: String, asked: bool, answered: impl FnOnce() + Send + 'static) {
    let Some(site) = site_of(&link).map(str::to_owned) else {
        return;
    };
    let started = std::thread::Builder::new()
        .name("open-link".into())
        .spawn(move || {
            if !asked {
                let question = format!(
                    "Open this page in your browser?\n\n{link}\n\nYou won't be asked again for {site}."
                );
                if !widget::ask(&question) {
                    return;
                }
                answered();
            }
            tracing::info!(target: "activity", "feed: a headline's page opened");
            if let Err(e) = zenith_platform_win::shell::open_link(&link) {
                tracing::warn!(target: "error", "the headline's page did not open: {e}");
            }
        });
    if let Err(e) = started {
        tracing::error!(target: "error", "the page can't be opened, no thread could start: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn made(settings: &[(&str, &str)]) -> (Definition, Settings) {
        let settings: Settings = settings
            .iter()
            .map(|(key, value)| ((*key).to_owned(), Setting::Text((*value).to_owned())))
            .collect();
        let id = crate::skins::types()
            .into_iter()
            .find(|id| id.name() == "feed-ticker")
            .expect("a Feed Ticker");
        let definition =
            crate::skins::definition_with(&id, &settings, &|_| None).expect("its definition");
        (definition, settings)
    }

    #[test]
    fn an_instance_asks_the_addresses_it_shows_each_once() {
        let asks = |settings: &[(&str, &str)]| {
            let (definition, settings) = made(settings);
            addresses_of(&definition, &settings)
        };
        let first = "https://www.bernama.com/en/rssfeed.php";
        assert_eq!(asks(&[]), [first]);
        assert_eq!(
            asks(&[("feed_1", "https://a.example/rss")]),
            ["https://a.example/rss"]
        );
        // One that is no address is not asked: what it started with is.
        assert_eq!(asks(&[("feed_1", "http://a.example/rss")]), [first]);
        assert_eq!(asks(&[("feed_1", "javascript:alert(1)")]), [first]);
        // Only as many as Feeds says, an empty one skipped, a second of
        // the same left out.
        let three = [
            ("feeds", "3"),
            ("feed_2", "https://b.example/atom"),
            ("feed_4", "https://d.example/rss"),
        ];
        assert_eq!(asks(&three), [first, "https://b.example/atom"]);
        let twice = [("feeds", "2"), ("feed_2", first)];
        assert_eq!(asks(&twice), [first]);
        let (definition, _) = made(&[]);
        assert!(is_feed(&definition));
        assert!(sets_feeds(&definition, "feeds") && sets_feeds(&definition, "feed_1"));
        assert!(!sets_feeds(&definition, "title"));
    }

    #[test]
    fn a_site_is_approved_by_name_and_only_a_web_page_has_one() {
        assert_eq!(
            approval_of("http://WWW.Bernama.com/en/news.php?id=1"),
            Some("web:www.bernama.com".into())
        );
        assert_eq!(approval_of("javascript:alert(1)"), None);
        assert_eq!(approval_of("file:///C:/Windows/notepad.exe"), None);
    }
}
