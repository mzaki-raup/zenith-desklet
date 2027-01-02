//! The skins this run has (docs/specs/skin-format.md): the built-in one,
//! read once from the copy inside the exe. Every definition the host, the
//! gallery and the self-test draw from comes through here.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::thread::JoinHandle;

use zenith_core::filler::Filler;
use zenith_core::shape::{Flip, Shape};
use zenith_core::widget::{Setting, Settings, TypeId, WidgetType};
use zenith_render::{Align, Definition, Element, Group, Kind, Layout, Length, Text, Token};
use zenith_skin::{APP_FILLER, APP_SHAPE, BUILT_IN_ID, Folder, Widget};

/// The most folders under `skins/` that are read.
const MAX_SKINS: usize = 32;

#[derive(Clone)]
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
    /// The types whose files no longer load, each with why: `known` has
    /// the last definition of each that did (docs/specs/hot-reload.md).
    broken: Vec<(TypeId, String)>,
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

/// The other skins as they are now, and what was read since and not yet
/// taken by the UI thread.
static OTHERS: RwLock<Option<Arc<Others>>> = RwLock::new(None);
static REREAD: Mutex<Option<Others>> = Mutex::new(None);

/// The other skins, waiting for them to be read if they still are. Only
/// what needs one waits: a desktop of built-in widgets never does.
fn others() -> Arc<Others> {
    if let Ok(now) = OTHERS.read()
        && let Some(others) = now.as_ref()
    {
        return Arc::clone(others);
    }
    let handle = READING.lock().ok().and_then(|mut reading| reading.take());
    let read = Arc::new(
        handle
            .and_then(|handle| handle.join().ok())
            .unwrap_or_default(),
    );
    match OTHERS.write() {
        Ok(mut now) => Arc::clone(now.get_or_insert(read)),
        Err(_) => read,
    }
}

/// Reads the other skins' folders again, on the thread that calls: the
/// watcher's. The UI thread takes the result with [`take_reread`]; one
/// not yet taken is replaced, since only the newest matters.
pub fn reread(data: &Path) {
    let read = read_folders(&data.join(SKINS_FOLDER));
    if let Ok(mut slot) = REREAD.lock() {
        *slot = Some(read);
    }
}

/// What a reload changed, for the host to act on.
pub struct Reloaded {
    /// A widget type came or went: the gallery is another.
    pub types_changed: bool,
    /// The files that stopped loading with this reload, each as
    /// `file:line: what is wrong`: said to the user once.
    pub newly_broken: Vec<String>,
    /// The skins whose scripts or asks are now others: their scripted
    /// providers start again from the new files.
    pub scripts_changed: Vec<String>,
}

/// `new`, with the last good definition of each type `old` had and `new`
/// lacks, marked broken with why.
fn carried_over(old: &Others, mut new: Others) -> Others {
    for known in &old.known {
        if new.known.iter().any(|k| k.type_id == known.type_id) {
            continue;
        }
        let why = why_missing_in(&new, &known.type_id);
        new.broken.push((known.type_id.clone(), why));
        new.known.push(known.clone());
    }
    new
}

/// Makes what [`reread`] read the skins there are, on the UI thread.
/// `None` if nothing was read since the last call.
pub fn take_reread() -> Option<Reloaded> {
    let read = REREAD.lock().ok()?.take()?;
    let old = others();
    let new = carried_over(&old, read);
    let newly_broken = new
        .broken
        .iter()
        .filter(|broken| !old.broken.contains(broken))
        .map(|(_, why)| why.clone())
        .collect();
    let ids = |others: &Others| -> Vec<TypeId> {
        others.known.iter().map(|k| k.type_id.clone()).collect()
    };
    let types_changed = ids(&old) != ids(&new);
    let scripted = |folder: &Folder| (folder.scripts.clone(), folder.manifest.clone());
    let mut scripts_changed: Vec<String> = Vec::new();
    for folder in old.folders.iter().chain(&new.folders) {
        let was = old.folders.iter().find(|f| f.id == folder.id).map(scripted);
        let is = new.folders.iter().find(|f| f.id == folder.id).map(scripted);
        if was != is && !scripts_changed.contains(&folder.id) {
            scripts_changed.push(folder.id.clone());
        }
    }
    if let Ok(mut now) = OTHERS.write() {
        *now = Some(Arc::new(new));
    }
    Some(Reloaded {
        types_changed,
        newly_broken,
        scripts_changed,
    })
}

/// Whether `type_id` is drawn from its last good definition because its
/// file no longer loads.
pub fn is_broken(type_id: &TypeId) -> bool {
    others().broken.iter().any(|(id, _)| id == type_id)
}

/// Whether `type_id` is one of the built-in skin's, which no file under
/// `skins/` changes.
pub fn is_built_in(type_id: &TypeId) -> bool {
    type_id.as_str().starts_with(&format!("{BUILT_IN_ID}/"))
}

fn find(type_id: &TypeId) -> Option<(Known, bool)> {
    let built_in = &loaded().0;
    if let Some(known) = built_in.iter().find(|k| &k.type_id == type_id) {
        return Some((known.clone(), false));
    }
    if is_built_in(type_id) {
        return None;
    }
    let others = others();
    let known = others.known.iter().find(|k| &k.type_id == type_id)?;
    let broken = others.broken.iter().any(|(id, _)| id == type_id);
    Some((known.clone(), broken))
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
/// The skins for the Skins page: the built-in one, then the folders
/// under `skins/` in the order of their ids. `current` is the id of the
/// one in use.
pub fn list(
    current: &str,
    approvals: &zenith_skin::approvals::Approvals,
) -> Vec<zenith_core::ipc::SkinInfo> {
    use zenith_core::ipc::{SkinGrants, SkinInfo};
    let shown = |grants: zenith_skin::approvals::Grants| SkinGrants {
        scripts: grants.scripts,
        network: grants.network,
        providers: grants.providers,
    };
    use zenith_skin::store;
    let mut all = vec![SkinInfo {
        id: zenith_skin::BUILT_IN_ID.to_owned(),
        name: store::BUILT_IN_NAME.to_owned(),
        read_only: true,
        imported: false,
        current: current == zenith_skin::BUILT_IN_ID,
        note: None,
        asks: SkinGrants::default(),
        granted: SkinGrants::default(),
    }];
    for folder in &others().folders {
        // Its folder here is the reference copy.
        if folder.id == zenith_skin::BUILT_IN_ID {
            continue;
        }
        let asks = folder
            .manifest
            .as_ref()
            .map(zenith_skin::approvals::asks)
            .unwrap_or_default();
        let imported = folder
            .manifest
            .as_ref()
            .is_some_and(|manifest| manifest.imported);
        all.push(SkinInfo {
            granted: shown(approvals.granted(&folder.id, &asks)),
            asks: shown(asks),
            name: folder
                .manifest
                .as_ref()
                .map_or_else(|| folder.id.clone(), |manifest| manifest.name.clone()),
            read_only: store::is_read_only(&folder.id) || imported,
            imported,
            current: folder.id == current,
            note: folder
                .errors
                .first()
                .map(|e| format!("{}, line {}: {}", e.file, e.line, e.message)),
            id: folder.id.clone(),
        });
    }
    all
}

/// The scripted provider `kind` (`<skin id>/<id>`) and its skin's
/// manifest, if the skin and the script loaded.
pub fn script(kind: &str) -> Option<(zenith_skin::ScriptFile, zenith_skin::Manifest)> {
    let others = others();
    let (skin, _) = kind.split_once('/')?;
    let folder = others.folders.iter().find(|folder| folder.id == skin)?;
    let file = folder.scripts.iter().find(|script| script.name == kind)?;
    Some((file.clone(), folder.manifest.clone()?))
}

pub fn all_types() -> Vec<TypeId> {
    let mut all = types();
    all.extend(others().known.iter().map(|k| k.type_id.clone()));
    all
}

/// The shape the user chose for every widget's panel, if any
/// (docs/specs/panel-shapes.md §3).
static PANEL_SHAPE: RwLock<Option<Shape>> = RwLock::new(None);

/// Makes every definition from now on follow `shape`, unless its instance
/// has its own.
pub fn set_panel_shape(shape: Option<Shape>) {
    *PANEL_SHAPE.write().unwrap_or_else(|e| e.into_inner()) = shape;
}

/// What the user chose to have drawn at every widget's edge
/// (docs/specs/edge-fillers.md §3).
static EDGE_FILLER: RwLock<Filler> = RwLock::new(Filler::None);

/// Makes every definition from now on have `filler` at its edge, unless
/// its instance has its own.
pub fn set_edge_filler(filler: Filler) {
    *EDGE_FILLER.write().unwrap_or_else(|e| e.into_inner()) = filler;
}

/// The definition an instance of `type_id` with `settings` is drawn from,
/// with `text` giving the text under a key; `None` for a type no skin
/// has.
pub fn definition_with(
    type_id: &TypeId,
    settings: &Settings,
    text: &dyn Fn(&str) -> Option<String>,
) -> Option<Definition> {
    let (known, broken) = find(type_id)?;
    let shape = *PANEL_SHAPE.read().unwrap_or_else(|e| e.into_inner());
    let filler = *EDGE_FILLER.read().unwrap_or_else(|e| e.into_inner());
    let definition = if shape.is_some() || filler != Filler::None {
        let mut settings = settings.clone();
        if let Some(shape) = shape {
            settings.insert(APP_SHAPE.into(), Setting::Text(shape.as_str().into()));
        }
        settings.insert(APP_FILLER.into(), Setting::Text(filler.as_str().into()));
        known.widget.definition(&known.skin, &settings, text)
    } else {
        known.widget.definition(&known.skin, settings, text)
    };
    Some(if broken {
        marked(definition)
    } else {
        definition
    })
}

/// [`definition_with`], or the Missing Widget panel for a type no skin
/// has.
pub fn definition_or_missing(
    type_id: &TypeId,
    settings: &Settings,
    text: &dyn Fn(&str) -> Option<String>,
) -> Definition {
    definition_with(type_id, settings, text)
        .unwrap_or_else(|| missing(type_id, &why_missing(type_id)))
}

/// `definition` with a `!` in the warning colour at its top right: its
/// file no longer loads, and this is the last version that did.
fn marked(mut definition: Definition) -> Definition {
    let Ok(mut mark) = Text::new("! ") else {
        return definition;
    };
    mark.color = Token::Warn;
    mark.align = Align::End;
    let mut mark = Element::new(Kind::Text(mark));
    mark.area.w = Some(Length::Percent(100.0));
    let mut root = definition.root;
    root.area.w.get_or_insert(Length::Percent(100.0));
    root.area.h.get_or_insert(Length::Percent(100.0));
    definition.root = Element::new(Kind::Group(Group {
        layout: Layout::Absolute,
        padding: 0.0,
        gap: 0.0,
        children: vec![root, mark],
    }));
    definition
}

/// Why no skin has the type `type_id`: what was wrong with its file or
/// its skin, or that there is no such thing.
pub fn why_missing(type_id: &TypeId) -> String {
    why_missing_in(&others(), type_id)
}

fn why_missing_in(others: &Others, type_id: &TypeId) -> String {
    let (skin, name) = type_id
        .as_str()
        .split_once('/')
        .unwrap_or(("", type_id.as_str()));
    match others.folders.iter().find(|folder| folder.id == skin) {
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
        choices: Vec::new(),
        halo: true,
        filler: Filler::None,
        widget: WidgetType {
            id: type_id.clone(),
            title: "Missing Widget".into(),
            defaults: Settings::new(),
        },
        size: (300.0, 96.0),
        min_size: (160.0, 72.0),
        radius: 10.0,
        shape: Shape::Rounded,
        flip: Flip::default(),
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
        numbers: Vec::new(),
        colors: Vec::new(),
        texts: Vec::new(),
        groups: Vec::new(),
        keys: Vec::new(),
        rebuilt_on: Vec::new(),
    }
}

/// [`definition_with`] before any provider has answered: Disk Space is
/// made for the volumes present now, so it starts at the size it will
/// have. A setting with a value its widget cannot have is said once here.
pub fn definition_of(type_id: &TypeId, settings: &Settings) -> Option<Definition> {
    let (known, _) = find(type_id)?;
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
    fn a_type_that_stops_loading_keeps_its_last_good_definition_marked() {
        let hello = zenith_skin::load_widget(
            "skins/mine/widgets/hello.widget.toml",
            "[widget]\nname = \"Hello\"\nsize = [120, 60]\n\n[[element]]\ntype = \"text\"\nformat = \"hi\"\n",
            &zenith_skin::Host {
                providers: &[],
                held_back: &[],
                scripts: &[],
            },
        )
        .expect("loads")
        .value;
        let good = Others {
            known: vec![known("mine", hello.clone())],
            ..Others::default()
        };
        let type_id = TypeId::new("mine/hello");
        // Read again with the file broken: nothing loads, and it says why.
        let broken_folder = Folder {
            id: "mine".into(),
            errors: vec![zenith_skin::SkinError {
                file: "skins/mine/widgets/hello.widget.toml".into(),
                line: 3,
                message: "size is missing".into(),
            }],
            ..Folder::default()
        };
        let now = carried_over(
            &good,
            Others {
                folders: vec![broken_folder],
                ..Others::default()
            },
        );
        assert_eq!(now.known.len(), 1);
        assert_eq!(
            now.broken,
            [(
                type_id.clone(),
                "skins/mine/widgets/hello.widget.toml:3: size is missing".to_owned()
            )]
        );
        // Still broken at the next read: kept, and the same reason.
        let again = carried_over(&now, Others::default());
        assert_eq!(again.known.len(), 1);
        assert_eq!(again.broken[0].0, type_id);
        // Mended: it is as read, and no longer broken.
        let mended = carried_over(
            &again,
            Others {
                known: vec![known("mine", hello.clone())],
                ..Others::default()
            },
        );
        assert_eq!(mended.known.len(), 1);
        assert!(mended.broken.is_empty());
        // The mark is one more element over the widget, which is whole
        // under it, and asks for nothing more.
        let plain = hello.definition("mine", &Settings::new(), &|_| None);
        let with = marked(plain.clone());
        let Kind::Group(group) = &with.root.kind else {
            panic!("a group");
        };
        assert_eq!(group.children.len(), 2);
        assert_eq!(group.children[0].kind, plain.root.kind);
        assert!(matches!(&group.children[1].kind, Kind::Text(t) if t.color == Token::Warn));
        assert_eq!((with.size, with.keys()), (plain.size, plain.keys()));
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
        assert_eq!(types().len(), 19);
        let have: Vec<String> =
            crate::providers::system(&zenith_providers::audio::Control::default(), None)
                .iter()
                .map(|source| source.key.kind.to_string())
                .collect();
        // The host, not a provider, gives these four, and makes the
        // weather and the prayer times for a place.
        let from_feed = [
            crate::weather::KIND,
            crate::prayer::KIND,
            crate::place::KIND,
            zenith_providers::ip::PUBLIC_KIND,
            crate::feed::KIND,
            zenith_skin::LOG_SOURCE,
            zenith_skin::CODE_SOURCE,
            zenith_skin::TERMINAL_SOURCE,
            zenith_skin::DOCK_SOURCE,
        ];
        let asked = zenith_skin::PROVIDERS.iter();
        for name in asked.filter(|name| !from_feed.contains(name)) {
            assert!(have.iter().any(|kind| kind == name), "no {name} provider");
        }
    }
}
