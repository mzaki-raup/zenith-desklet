//! The skins this run has (docs/specs/skin-format.md): the built-in one,
//! read once from the copy inside the exe. Every definition the host, the
//! gallery and the self-test draw from comes through here.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;

use zenith_core::widget::{Settings, TypeId, WidgetType};
use zenith_render::{Definition, Element, Group, Kind, Layout, Text, Token};
use zenith_skin::{BUILT_IN_ID, Folder, Widget};

/// The most folders under `skins/` that are read.
const MAX_SKINS: usize = 32;

struct Known {
    type_id: TypeId,
    skin: String,
    widget: Arc<Widget>,
}

fn known(skin: &str, widget: Widget) -> Known {
    Known {
        type_id: TypeId::new(&format!("{skin}/{}", widget.id)),
        skin: skin.to_owned(),
        widget: Arc::new(widget),
    }
}

/// What was read, and why nothing was if that failed.
fn loaded() -> &'static (Vec<Known>, Option<String>) {
    static LOADED: OnceLock<(Vec<Known>, Option<String>)> = OnceLock::new();
    LOADED.get_or_init(|| match zenith_skin::built_in() {
        Ok(loaded) => {
            for warning in &loaded.warnings {
                tracing::warn!(target: "skin", "{warning}");
            }
            let (manifest, widgets) = loaded.value;
            tracing::info!(
                target: "skin",
                "{} read: {} widgets",
                manifest.name,
                widgets.len()
            );
            let known = widgets
                .into_iter()
                .map(|widget| known(BUILT_IN_ID, widget))
                .collect();
            (known, None)
        }
        Err(e) => {
            tracing::error!(target: "skin", "the built-in skin: {e}");
            (Vec::new(), Some(e.to_string()))
        }
    })
}

/// The skins in the data folder other than the built-in one.
#[derive(Default)]
struct Others {
    known: Vec<Known>,
    folders: Vec<Folder>,
}

/// The thread reading them, until its answer is taken.
static READING: Mutex<Option<JoinHandle<Others>>> = Mutex::new(None);

/// Starts reading the other skins under `<data>/skins/` on a thread of
/// its own, so a large or slow folder does not hold the start up. Called
/// once, by the host; without it there are no other skins.
pub fn read_others(data: &Path) {
    let folder = data.join(SKINS_FOLDER);
    let spawned = std::thread::Builder::new()
        .name("skins".into())
        .spawn(move || read_folders(&folder));
    match spawned {
        Ok(handle) => {
            if let Ok(mut reading) = READING.lock() {
                *reading = Some(handle);
            }
        }
        Err(e) => tracing::error!(target: "skin", "the skins could not be read: {e}"),
    }
}

/// Every skin under `skins`, but the built-in one's reference copy.
fn read_folders(skins: &Path) -> Others {
    let mut folders: Vec<PathBuf> = match std::fs::read_dir(skins) {
        Ok(entries) => entries
            .filter_map(Result::ok)
            // A folder itself, not a link to one somewhere else.
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
            .map(|entry| entry.path())
            .filter(|path| path.file_name().is_some_and(|name| name != BUILT_IN_ID))
            .collect(),
        Err(_) => Vec::new(),
    };
    folders.sort();
    if folders.len() > MAX_SKINS {
        tracing::warn!(
            target: "skin",
            "{SKINS_FOLDER}: more than {MAX_SKINS} skins; the rest are not read"
        );
        folders.truncate(MAX_SKINS);
    }
    let mut others = Others::default();
    for path in folders {
        let mut folder = zenith_skin::load_folder(&path);
        for warning in &folder.warnings {
            tracing::warn!(target: "skin", "{warning}");
        }
        for error in &folder.errors {
            tracing::error!(target: "skin", "{error}");
        }
        if let Some(manifest) = &folder.manifest {
            tracing::info!(
                target: "skin",
                "{} ({SKINS_FOLDER}/{}) read: {} widgets",
                manifest.name,
                folder.id,
                folder.widgets.len()
            );
        }
        let skin = folder.id.clone();
        others.known.extend(
            std::mem::take(&mut folder.widgets)
                .into_iter()
                .map(|widget| known(&skin, widget)),
        );
        others.folders.push(folder);
    }
    others
}

/// The other skins, waiting for them to be read if they still are. Only
/// what needs one waits: a desktop of built-in widgets never does.
fn others() -> &'static Others {
    static OTHERS: OnceLock<Others> = OnceLock::new();
    OTHERS.get_or_init(|| {
        let handle = READING.lock().ok().and_then(|mut reading| reading.take());
        handle
            .and_then(|handle| handle.join().ok())
            .unwrap_or_default()
    })
}

fn find(type_id: &TypeId) -> Option<&'static Known> {
    let built_in = &loaded().0;
    if let Some(known) = built_in.iter().find(|k| &k.type_id == type_id) {
        return Some(known);
    }
    if type_id.as_str().starts_with(&format!("{BUILT_IN_ID}/")) {
        return None;
    }
    others().known.iter().find(|k| &k.type_id == type_id)
}

/// Why the built-in skin did not load, if it didn't.
pub fn load_error() -> Option<&'static str> {
    loaded().1.as_deref()
}

/// The built-in skin's widget types, in the order a new desktop shows
/// them.
pub fn types() -> Vec<TypeId> {
    loaded().0.iter().map(|k| k.type_id.clone()).collect()
}

/// Every widget type of every skin, the built-in ones first: what the
/// gallery offers.
pub fn all_types() -> Vec<TypeId> {
    let mut all = types();
    all.extend(others().known.iter().map(|k| k.type_id.clone()));
    all
}

/// The definition an instance of `type_id` with `settings` is drawn from,
/// with `text` giving the text under a key; `None` for a type no skin
/// has.
pub fn definition_with(
    type_id: &TypeId,
    settings: &Settings,
    text: &dyn Fn(&str) -> Option<String>,
) -> Option<Definition> {
    let known = find(type_id)?;
    Some(known.widget.definition(&known.skin, settings, text))
}

/// Why no skin has the type `type_id`: what was wrong with its file or
/// its skin, or that there is no such thing.
pub fn why_missing(type_id: &TypeId) -> String {
    let (skin, name) = type_id
        .as_str()
        .split_once('/')
        .unwrap_or(("", type_id.as_str()));
    match others().folders.iter().find(|folder| folder.id == skin) {
        Some(folder) => match folder.why_not(name) {
            Some(error) => error.to_string(),
            None => format!("{SKINS_FOLDER}/{skin} has no widget {name}"),
        },
        None if skin == BUILT_IN_ID => format!("Zenith has no widget {name}"),
        None => format!("There is no skin {skin} in {SKINS_FOLDER}"),
    }
}

/// What stands in for an instance whose type did not load: a panel that
/// says which widget is missing and why, so it keeps its place
/// (docs/specs/skin-format.md §8).
pub fn missing(type_id: &TypeId, why: &str) -> Definition {
    // Braces are a format's fields; these are words to show as they are.
    let line = |words: &str, size: f32, color: Token| {
        let escaped = words.replace('{', "{{").replace('}', "}}");
        let mut text = Text::new(&escaped).ok()?;
        text.size = size;
        text.color = color;
        Some(Element::new(Kind::Text(text)))
    };
    Definition {
        widget: WidgetType {
            id: type_id.clone(),
            title: "Missing Widget".into(),
            defaults: Settings::new(),
        },
        size: (300.0, 96.0),
        min_size: (160.0, 72.0),
        radius: 10.0,
        sources: Vec::new(),
        root: Element::new(Kind::Group(Group {
            layout: Layout::Column,
            padding: 12.0,
            gap: 4.0,
            children: [
                line("Missing Widget", 14.0, Token::Warn),
                line(type_id.as_str(), 13.0, Token::Text),
                line(why, 12.0, Token::TextDim),
            ]
            .into_iter()
            .flatten()
            .collect(),
        })),
        on_click: None,
        on_scroll: None,
        looks: None,
        description: String::new(),
        switches: Vec::new(),
        keys: Vec::new(),
        rebuilt_on: Vec::new(),
    }
}

/// [`definition_with`] before any provider has answered: Disk Space is
/// made for the volumes present now, so it starts at the size it will
/// have. A setting with a value its widget cannot have is said once here.
pub fn definition_of(type_id: &TypeId, settings: &Settings) -> Option<Definition> {
    let known = find(type_id)?;
    for (key, value) in settings {
        if known
            .widget
            .value(settings, key)
            .is_some_and(|used| &used != value)
        {
            tracing::warn!(
                target: "config",
                "{}: {key} is not something {type_id} can be; using its default",
                zenith_core::layout::LAYOUT_FILE
            );
        }
    }
    definition_with(type_id, settings, &|key| {
        (key == zenith_providers::disks::LETTERS).then(crate::providers::volume_letters)
    })
}

/// The folder in the data folder that holds skins.
pub const SKINS_FOLDER: &str = "skins";

/// Makes `<data>/skins/zenith-nova/` the built-in skin's files: each one
/// that is missing or differs is written from the copy inside the exe,
/// so the folder is a reference to read and copy that an edit or an
/// update never leaves stale. Returns how many files were written. The
/// widgets are not drawn from it (docs/specs/skin-format.md).
pub fn put_back(data: &Path) -> io::Result<usize> {
    let folder = data.join(SKINS_FOLDER).join(BUILT_IN_ID);
    let mut written = 0;
    for (name, text) in zenith_skin::built_in_files() {
        let file = folder.join(name);
        if std::fs::read(&file).is_ok_and(|now| now == text.as_bytes()) {
            continue;
        }
        if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&file, text)?;
        written += 1;
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn other_skins_are_read_from_their_folders_and_a_missing_type_says_why() {
        let skins = std::env::temp_dir()
            .join(format!("zenith-other-skins-{}", std::process::id()))
            .join("skins");
        let _ = std::fs::remove_dir_all(&skins);
        let manifest = |id: &str| format!("[skin]\nformat = 1\nid = \"{id}\"\nname = \"Mine\"\n");
        let widget = "[widget]\nname = \"Hello\"\nsize = [120, 60]\n\n[[element]]\ntype = \"text\"\nformat = \"hi\"\n";
        for id in ["mine", BUILT_IN_ID] {
            std::fs::create_dir_all(skins.join(id).join("widgets")).expect("made");
            std::fs::write(skins.join(id).join("skin.toml"), manifest(id)).expect("written");
            std::fs::write(skins.join(id).join("widgets/hello.widget.toml"), widget)
                .expect("written");
        }
        std::fs::write(skins.join("mine/widgets/bad.widget.toml"), "[widget]\n").expect("written");
        let others = read_folders(&skins);
        // The built-in skin's folder is its reference copy, never read.
        let ids: Vec<&str> = others.known.iter().map(|k| k.type_id.as_str()).collect();
        assert_eq!(ids, ["mine/hello"]);
        assert_eq!(others.folders.len(), 1);
        let why = others.folders[0].why_not("bad").expect("it says why");
        assert!(
            why.to_string()
                .starts_with("skins/mine/widgets/bad.widget.toml:")
        );
        // No skins folder at all is no other skins.
        assert!(read_folders(&skins.join("nowhere")).known.is_empty());
        let _ = std::fs::remove_dir_all(skins);
    }

    #[test]
    fn a_missing_widgets_panel_names_it_and_why_and_asks_for_nothing() {
        let type_id = TypeId::new("gone/gauge");
        // No other skins were read in a test: there is no such skin.
        let why = why_missing(&type_id);
        assert_eq!(why, "There is no skin gone in skins");
        assert_eq!(
            why_missing(&TypeId::new("zenith-nova/sundial")),
            "Zenith has no widget sundial"
        );
        assert!(definition_of(&type_id, &Settings::new()).is_none());
        let panel = missing(
            &type_id,
            "skins/gone/widgets/gauge.widget.toml:3: a {brace}",
        );
        assert_eq!(panel.widget.id, type_id);
        assert!(panel.sources.is_empty() && panel.keys().is_empty());
        let Kind::Group(group) = &panel.root.kind else {
            panic!("a group");
        };
        assert_eq!(group.children.len(), 3);
        assert!(panel.min_size.0 <= panel.size.0 && panel.min_size.1 <= panel.size.1);
    }

    #[test]
    fn the_built_in_skin_is_written_under_the_data_folders_skins_and_put_back() {
        let data = std::env::temp_dir().join(format!("zenith-skins-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        let count = zenith_skin::built_in_files().count();
        assert_eq!(put_back(&data).expect("written"), count);
        // Where they landed: skins/zenith-nova/, and nothing beside it.
        let folder = data.join("skins").join("zenith-nova");
        for (name, text) in zenith_skin::built_in_files() {
            let landed = std::fs::read_to_string(folder.join(name)).expect("the file is there");
            assert_eq!(landed, text, "{name}");
        }
        let top: Vec<_> = std::fs::read_dir(&data)
            .expect("the data folder")
            .map(|e| e.expect("an entry").file_name())
            .collect();
        assert_eq!(top, ["skins"]);
        let inside: Vec<_> = std::fs::read_dir(data.join("skins"))
            .expect("skins")
            .map(|e| e.expect("an entry").file_name())
            .collect();
        assert_eq!(inside, ["zenith-nova"]);
        // Nothing to do the second time; an edited file and a deleted
        // one are put back, and a file of the user's own is left alone.
        assert_eq!(put_back(&data).expect("checked"), 0);
        let clock = folder.join("widgets").join("clock.widget.toml");
        std::fs::write(&clock, "edited").expect("edited");
        std::fs::remove_file(folder.join("skin.toml")).expect("deleted");
        let own = folder.join("notes.txt");
        std::fs::write(&own, "mine").expect("written");
        assert_eq!(put_back(&data).expect("put back"), 2);
        assert_ne!(std::fs::read_to_string(&clock).expect("read"), "edited");
        assert!(folder.join("skin.toml").is_file());
        assert_eq!(std::fs::read_to_string(&own).expect("read"), "mine");
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn the_built_in_skin_loads_and_every_source_is_a_provider_this_app_has() {
        assert_eq!(load_error(), None);
        assert_eq!(types().len(), 7);
        let have: Vec<String> =
            crate::providers::system(&zenith_providers::audio::Control::default())
                .iter()
                .map(|source| source.key.kind.to_string())
                .collect();
        for name in zenith_skin::PROVIDERS {
            assert!(have.iter().any(|kind| kind == name), "no {name} provider");
        }
    }
}
