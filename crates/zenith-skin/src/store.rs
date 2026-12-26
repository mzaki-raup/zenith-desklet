//! Skins as folders the user owns (docs/specs/skins-hold-the-look.md):
//! where a skin keeps its look and its layout, the copy made of a
//! read-only skin, and the one move of the look out of `config.toml` and
//! the top-level `layout.toml` into a first skin.

use std::io;
use std::path::{Path, PathBuf};

use zenith_core::{config, layout, session};

use crate::built_in::BUILT_IN_ID;
use crate::folder::MAX_WIDGETS;
use crate::load::{MAX_FILE, is_id, load_manifest};

/// The folder of the data folder that holds the skins.
pub const SKINS_FOLDER: &str = "skins";

/// The built-in skin's name, for the name of its copy.
pub const BUILT_IN_NAME: &str = "Zenith Nova";

/// Where, under `session/`, the files are kept as they were before the
/// look moved into a skin.
pub const BEFORE_FOLDER: &str = "before-skins";

/// The most copies of one skin [`make_custom`] numbers.
const MAX_COPIES: u32 = 99;

/// Whether the skin `id` is the built-in one: never written to, renamed
/// or deleted.
pub fn is_read_only(id: &str) -> bool {
    id == BUILT_IN_ID
}

/// Whether the skin `id` under `skins` came from a pack: its look and its
/// layout are never written to, though it can be deleted.
pub fn is_imported(skins: &Path, id: &str) -> bool {
    let Some(file) = folder(skins, id).map(|folder| folder.join("skin.toml")) else {
        return false;
    };
    let small = std::fs::symlink_metadata(&file)
        .is_ok_and(|meta| meta.is_file() && meta.len() <= MAX_FILE as u64);
    small
        && std::fs::read_to_string(&file)
            .ok()
            .and_then(|text| load_manifest(id, "skin.toml", &text).ok())
            .is_some_and(|loaded| loaded.value.imported)
}

/// The folder of the skin `id` under `skins`, if `id` can be a skin's:
/// never a path out of `skins`.
pub fn folder(skins: &Path, id: &str) -> Option<PathBuf> {
    is_id(id).then(|| skins.join(id))
}

/// Makes the skin `id`, named `name`, under `skins`: its folder and its
/// `skin.toml`. Its look is the default and its layout empty until they
/// are written.
pub fn make(skins: &Path, id: &str, name: &str) -> io::Result<()> {
    let folder = folder(skins, id).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{id} cannot be a skin's id"),
        )
    })?;
    std::fs::create_dir_all(&folder)?;
    let text = format!(
        "[skin]\nformat = 1\nid = {}\nname = {}\n",
        toml_edit::Value::from(id),
        toml_edit::Value::from(name)
    );
    std::fs::write(folder.join("skin.toml"), text)
}

/// Makes the user's own copy of the read-only skin `of_id`, named
/// `of_name`: "<Name> (Custom)", or "(Custom 2)" and so on when that is
/// there already, so nothing of the user's is ever written over. Gives
/// its id and name.
pub fn make_custom(skins: &Path, of_id: &str, of_name: &str) -> io::Result<(String, String)> {
    for n in 1..=MAX_COPIES {
        let (id, name) = if n == 1 {
            (format!("{of_id}-custom"), format!("{of_name} (Custom)"))
        } else {
            (
                format!("{of_id}-custom-{n}"),
                format!("{of_name} (Custom {n})"),
            )
        };
        if of_id != BUILT_IN_ID {
            // An imported skin: everything it has goes into the copy.
            if list_names(skins).contains(&name) {
                continue;
            }
            let id = free_id(skins, &name)?;
            copy_skin(skins, of_id, &id, &name)?;
            return Ok((id, name));
        }
        if skins.join(&id).exists() {
            continue;
        }
        make(skins, &id, &name)?;
        return Ok((id, name));
    }
    Err(io::Error::other(format!(
        "there are {MAX_COPIES} copies of {of_name} already"
    )))
}

/// The longest name a skin may be given.
pub const NAME_MAX: usize = 40;

/// `name` as a skin's name: trimmed, 1 to [`NAME_MAX`] characters, none
/// of them a control character.
pub fn valid_name(name: &str) -> Option<String> {
    let name = name.trim();
    let fits = (1..=NAME_MAX).contains(&name.chars().count());
    (fits && !name.chars().any(char::is_control)).then(|| name.to_owned())
}

/// An id made from `name` that no folder under `skins` has: lower case,
/// `-` for anything else, then `-2`, `-3` when taken.
pub(crate) fn free_id(skins: &Path, name: &str) -> io::Result<String> {
    let mut base = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            base.push(c.to_ascii_lowercase());
        } else if !base.is_empty() && !base.ends_with('-') {
            base.push('-');
        }
    }
    // Room for the number.
    base.truncate(36);
    let base = base.trim_end_matches('-');
    let base = if base.is_empty() { "skin" } else { base };
    (1..=MAX_COPIES)
        .map(|n| match n {
            1 => base.to_owned(),
            n => format!("{base}-{n}"),
        })
        .find(|id| id != BUILT_IN_ID && !skins.join(id).exists())
        .ok_or_else(|| {
            io::Error::other(format!("there are {MAX_COPIES} skins named {name} already"))
        })
}

fn refused(why: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, why.into())
}

/// A new skin named `name` (§4.6): the default look and no widgets
/// placed. Gives its id.
pub fn new_skin(skins: &Path, name: &str) -> io::Result<String> {
    let name = valid_name(name).ok_or_else(|| refused("A skin's name is 1 to 40 characters."))?;
    let id = free_id(skins, &name)?;
    make(skins, &id, &name)?;
    layout::save(&skins.join(&id).join(layout::LAYOUT_FILE), &[]).map_err(io::Error::other)?;
    Ok(id)
}

/// Copies one regular file of at most [`MAX_FILE`] bytes; anything else
/// (a link, a folder, a larger file) is left out.
fn copy_file(from: &Path, to: &Path) -> io::Result<bool> {
    let Ok(meta) = std::fs::symlink_metadata(from) else {
        return Ok(false);
    };
    if !meta.is_file() || meta.len() > MAX_FILE as u64 {
        return Ok(false);
    }
    std::fs::copy(from, to).map(|_| true)
}

/// The names of the skins under `skins`, as their `skin.toml` gives them.
fn list_names(skins: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(skins) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let id = entry.file_name().to_string_lossy().into_owned();
            let text = std::fs::read_to_string(entry.path().join("skin.toml")).ok()?;
            Some(load_manifest(&id, "skin.toml", &text).ok()?.value.name)
        })
        .collect()
}

/// `text` of one of a skin's files with the skin's id `old` written as
/// `new`: the widget types of a layout and the scripts a widget asks for
/// (`"old/…`), and the keys of its scripted `providers` (`old.<id>.…`).
pub(crate) fn reid(text: &str, old: &str, new: &str, providers: &[String]) -> String {
    let mut text = text
        .replace(&format!("\"{old}/"), &format!("\"{new}/"))
        .replace(&format!("'{old}/"), &format!("'{new}/"));
    for provider in providers {
        let (from, to) = (format!("{old}.{provider}."), format!("{new}.{provider}."));
        let mut out = String::with_capacity(text.len());
        let mut rest = text.as_str();
        while let Some(at) = rest.find(&from) {
            // Not the tail of a longer name.
            let whole = !rest[..at]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
            out.push_str(&rest[..at]);
            out.push_str(if whole { &to } else { &from });
            rest = &rest[at + from.len()..];
        }
        out.push_str(rest);
        text = out;
    }
    text
}

/// The most levels of folders under a skin's `assets/` that are copied.
const MAX_DEPTH: usize = 6;

/// Copies the regular files under `from` to `to`, folders too, down to
/// `depth` levels. A link is never followed and a file over
/// [`crate::pack::MAX_ENTRY`] is left out.
fn copy_tree(from: &Path, to: &Path, depth: usize) -> io::Result<()> {
    let Ok(entries) = std::fs::read_dir(from) else {
        return Ok(());
    };
    for entry in entries.filter_map(Result::ok) {
        let Ok(meta) = std::fs::symlink_metadata(entry.path()) else {
            continue;
        };
        let target = to.join(entry.file_name());
        if meta.is_dir() && depth > 0 {
            copy_tree(&entry.path(), &target, depth - 1)?;
        } else if meta.is_file() && meta.len() <= crate::pack::MAX_ENTRY {
            std::fs::create_dir_all(to)?;
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// Makes the skin `id`, named `name`, a copy of the folder skin `from`
/// under the same `skins`: its `skin.toml` with the new id and name and
/// never `imported`, its look, its layout, its own widget files, its
/// scripts and its assets, each naming the copy where it named `from`.
/// The copy has no approvals: its scripts wait for the user again.
pub(crate) fn copy_skin(skins: &Path, from: &str, id: &str, name: &str) -> io::Result<()> {
    let (source, to) = (skins.join(from), skins.join(id));
    make(skins, id, name)?;
    let mut providers = Vec::new();
    let manifest = source.join("skin.toml");
    let reads = std::fs::symlink_metadata(&manifest)
        .is_ok_and(|meta| meta.is_file() && meta.len() <= MAX_FILE as u64);
    if let Some(mut doc) = reads
        .then(|| std::fs::read_to_string(&manifest).ok())
        .flatten()
        .and_then(|text| text.parse::<toml_edit::DocumentMut>().ok())
    {
        if let Some(list) = doc
            .get("provider")
            .and_then(toml_edit::Item::as_array_of_tables)
        {
            providers = list
                .iter()
                .filter_map(|table| table.get("id")?.as_str().map(str::to_owned))
                .collect();
        }
        if let Some(skin) = doc
            .get_mut("skin")
            .and_then(toml_edit::Item::as_table_like_mut)
        {
            skin.insert("id", toml_edit::value(id));
            skin.insert("name", toml_edit::value(name));
            skin.remove("imported");
            std::fs::write(to.join("skin.toml"), doc.to_string())?;
        }
    }
    copy_file(&source.join(config::LOOK_FILE), &to.join(config::LOOK_FILE))?;
    // The skin's own widget types and scripts are the copy's own now.
    let renamed = |file: &Path, target: &Path| -> io::Result<()> {
        if std::fs::symlink_metadata(file).is_ok_and(|m| m.is_file() && m.len() <= MAX_FILE as u64)
        {
            let text = std::fs::read_to_string(file)?;
            std::fs::write(target, reid(&text, from, id, &providers))?;
        }
        Ok(())
    };
    renamed(
        &source.join(layout::LAYOUT_FILE),
        &to.join(layout::LAYOUT_FILE),
    )?;
    if let Ok(entries) = std::fs::read_dir(source.join("widgets")) {
        let mut names: Vec<_> = entries
            .filter_map(Result::ok)
            .map(|e| e.file_name())
            .collect();
        names.sort();
        names.retain(|name| name.to_string_lossy().ends_with(".widget.toml"));
        names.truncate(MAX_WIDGETS);
        if !names.is_empty() {
            std::fs::create_dir_all(to.join("widgets"))?;
        }
        for name in names {
            renamed(
                &source.join("widgets").join(&name),
                &to.join("widgets").join(&name),
            )?;
        }
    }
    copy_tree(&source.join("scripts"), &to.join("scripts"), 0)?;
    copy_tree(&source.join("assets"), &to.join("assets"), MAX_DEPTH)
}

/// A copy of the skin `from`, shown as `from_name`, under "<Name> Copy"
/// (§4.6): everything [`copy_skin`] copies. The copy is the user's
/// whatever the original was. Gives its id and name.
pub fn duplicate(skins: &Path, from: &str, from_name: &str) -> io::Result<(String, String)> {
    let name: String = format!("{from_name} Copy").chars().take(NAME_MAX).collect();
    let id = free_id(skins, &name)?;
    if from == BUILT_IN_ID || folder(skins, from).is_none() {
        // The built-in skin: its look is the default and its layout the
        // starting one, which is what a skin with neither file has.
        make(skins, &id, &name)?;
    } else {
        copy_skin(skins, from, &id, &name)?;
    }
    Ok((id, name))
}

/// Gives the skin `id` the name `name`. Its folder, and so its id, stays.
pub fn rename(skins: &Path, id: &str, name: &str) -> io::Result<()> {
    let name = valid_name(name).ok_or_else(|| refused("A skin's name is 1 to 40 characters."))?;
    if is_read_only(id) {
        return Err(refused(format!("{BUILT_IN_NAME} keeps its name.")));
    }
    if is_imported(skins, id) {
        return Err(refused(
            "An imported skin keeps its name. Duplicate it to have one of your own.",
        ));
    }
    let file = folder(skins, id)
        .ok_or_else(|| refused(format!("{id} cannot be a skin's id")))?
        .join("skin.toml");
    let text = std::fs::read_to_string(&file)?;
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(io::Error::other)?;
    let skin = doc
        .get_mut("skin")
        .and_then(toml_edit::Item::as_table_like_mut)
        .ok_or_else(|| io::Error::other("skin.toml has no [skin] table"))?;
    skin.insert("name", toml_edit::value(name));
    let tmp = file.with_extension("toml.tmp");
    std::fs::write(&tmp, doc.to_string()).and_then(|()| std::fs::rename(&tmp, &file))
}

/// Removes the skin `id` and everything in its folder. Never the built-in
/// skin, and never a folder that is not directly under `skins`.
pub fn delete(skins: &Path, id: &str) -> io::Result<()> {
    if is_read_only(id) {
        return Err(refused(format!("{BUILT_IN_NAME} cannot be deleted.")));
    }
    let folder = folder(skins, id).ok_or_else(|| refused(format!("{id} cannot be a skin's id")))?;
    // Not followed: a link would name a folder somewhere else.
    if !std::fs::symlink_metadata(&folder)?.is_dir() {
        return Err(refused(format!("{id} is not a skin's folder")));
    }
    std::fs::remove_dir_all(folder)
}

/// The first run of a version whose skins hold the look (§4.7): if
/// `config.toml` names no current skin and it or a top-level
/// `layout.toml` holds a look or a layout, both files are copied to
/// `session/before-skins/`, a skin "Zenith Nova (Custom)" is made from
/// them and made current, and they leave their old places. Gives the new
/// skin's name, or `None` when there was nothing to move.
pub fn migrate(data: &Path) -> Result<Option<String>, String> {
    let config_file = data.join(config::CONFIG_FILE);
    let layout_file = data.join(layout::LAYOUT_FILE);
    let loaded = config::load(&config_file).map_err(|e| e.to_string())?;
    if loaded.skin.is_some() {
        return Ok(None);
    }
    let has_layout = layout_file.is_file();
    if !has_layout && !loaded.has_look() {
        return Ok(None);
    }
    let io = |what: &str, e: io::Error| format!("{what}: {e}");
    let before = data.join(session::SESSION_FOLDER).join(BEFORE_FOLDER);
    std::fs::create_dir_all(&before).map_err(|e| io("the folder for the old files", e))?;
    for file in [&config_file, &layout_file] {
        if let (true, Some(name)) = (file.is_file(), file.file_name()) {
            std::fs::copy(file, before.join(name)).map_err(|e| io("keeping the old files", e))?;
        }
    }
    let skins = data.join(SKINS_FOLDER);
    let (id, name) =
        make_custom(&skins, BUILT_IN_ID, BUILT_IN_NAME).map_err(|e| io("making the skin", e))?;
    let folder = skins.join(&id);
    let look = folder.join(config::LOOK_FILE);
    let written = config::save_look_appearance(&look, &loaded.appearance)
        .and_then(|()| config::save_look_fonts(&look, &loaded.fonts))
        .and_then(|()| match &loaded.backdrop_picture {
            Some(picture) => config::save_backdrop_picture(&look, picture),
            None => Ok(()),
        });
    written.map_err(|e| e.to_string())?;
    if has_layout {
        std::fs::copy(&layout_file, folder.join(layout::LAYOUT_FILE))
            .map_err(|e| io("moving the layout", e))?;
    }
    // Last, so a move that stopped half way is made again from files
    // that are still whole.
    config::remove_look(&config_file)
        .and_then(|()| config::save_current_skin(&config_file, &id))
        .map_err(|e| e.to_string())?;
    if has_layout {
        std::fs::remove_file(&layout_file).map_err(|e| io("removing the old layout", e))?;
    }
    Ok(Some(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let data = std::env::temp_dir().join(format!("zenith-store-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        std::fs::create_dir_all(&data).expect("made");
        data
    }

    #[test]
    fn a_copy_of_a_skin_with_scripts_names_itself_and_loads() {
        let data = scratch("scripted");
        let skins = data.join(SKINS_FOLDER);
        let skin = skins.join("mine");
        for sub in ["widgets", "scripts", "assets"] {
            std::fs::create_dir_all(skin.join(sub)).expect("made");
        }
        let write =
            |file: &str, text: &str| std::fs::write(skin.join(file), text).expect("written");
        write(
            "skin.toml",
            "[skin]\nformat = 1\nid = \"mine\"\nname = \"Mine\"\nimported = true\n\n[[provider]]\nid = \"up\"\nscript = \"scripts/up.rhai\"\ninterval = \"1s\"\n",
        );
        write(
            "widgets/up.widget.toml",
            "[widget]\nname = \"Up\"\ndescription = \"Uptime\"\nsize = [200, 80]\n\n[[source]]\ntype = \"mine/up\"\ninterval = \"1s\"\n\n[[element]]\ntype = \"text\"\nformat = \"Up {}\"\nbind = \"mine.up.seconds\"\n",
        );
        write("scripts/up.rhai", "#{ seconds: 1 }");
        write("assets/hello.txt", "hello");
        write(
            "layout.toml",
            "[[instance]]\nid = \"up#1\"\ntype = \"mine/up\"\nmonitor = 0\npos = [1.0, 2.0]\n",
        );
        assert!(is_imported(&skins, "mine"));
        assert!(rename(&skins, "mine", "Other").is_err());

        let (copy, name) = duplicate(&skins, "mine", "Mine").expect("copied");
        assert_eq!((copy.as_str(), name.as_str()), ("mine-copy", "Mine Copy"));
        assert!(!is_imported(&skins, &copy));
        let folder = crate::load_folder(&skins.join(&copy));
        assert!(folder.errors.is_empty(), "{:?}", folder.errors);
        assert_eq!(folder.scripts[0].name, "mine-copy/up");
        assert_eq!(folder.widgets.len(), 1);
        let widget = std::fs::read_to_string(skins.join(&copy).join("widgets/up.widget.toml"))
            .expect("read");
        assert!(
            widget.contains("bind = \"mine-copy.up.seconds\""),
            "{widget}"
        );
        assert!(skins.join(&copy).join("assets/hello.txt").is_file());
        let layout = std::fs::read_to_string(skins.join(&copy).join("layout.toml")).expect("read");
        assert!(layout.contains("type = \"mine-copy/up\""), "{layout}");

        // The copy made when an imported skin is changed: numbered, never
        // written over, and everything with it.
        let first = make_custom(&skins, "mine", "Mine").expect("made");
        assert_eq!(
            first,
            ("mine-custom".to_owned(), "Mine (Custom)".to_owned())
        );
        let second = make_custom(&skins, "mine", "Mine").expect("made");
        assert_eq!(second.1, "Mine (Custom 2)");
        assert!(crate::load_folder(&skins.join(&first.0)).errors.is_empty());
        // An imported skin can be deleted.
        delete(&skins, "mine").expect("deleted");
        std::fs::remove_dir_all(&data).expect("removed");
    }

    #[test]
    fn an_id_is_rewritten_only_where_it_is_the_skins() {
        let providers = ["up".to_owned()];
        assert_eq!(
            reid(
                "type = \"a/up\" bind = \"a.up.x\" {a.up.y} xa.up.z a.other.x 'a/w'",
                "a",
                "b",
                &providers
            ),
            "type = \"b/up\" bind = \"b.up.x\" {b.up.y} xa.up.z a.other.x 'b/w'"
        );
    }

    const LAYOUT: &str =
        "[[instance]]\nid = \"clock#1\"\ntype = \"clock\"\nmonitor = 0\npos = [10.0, 20.0]\n";

    #[test]
    fn the_first_run_moves_the_look_and_the_layout_into_a_skin_once() {
        let data = scratch("move");
        let config_text =
            "[appearance]\ntheme = \"light\"\nopacity = 70\n\n[startup]\nrestore_session = true\n";
        std::fs::write(data.join("config.toml"), config_text).expect("written");
        std::fs::write(data.join("layout.toml"), LAYOUT).expect("written");

        assert_eq!(
            migrate(&data).expect("moved").as_deref(),
            Some("Zenith Nova (Custom)")
        );
        let skin = data.join("skins").join("zenith-nova-custom");
        // Where everything landed.
        assert_eq!(
            std::fs::read_to_string(skin.join("layout.toml")).expect("there"),
            LAYOUT
        );
        assert!(!data.join("layout.toml").exists());
        let look = config::load(&skin.join("look.toml")).expect("reads");
        assert_eq!(look.appearance.opacity, 70);
        let before = data.join("session").join("before-skins");
        assert_eq!(
            std::fs::read_to_string(before.join("config.toml")).expect("kept"),
            config_text
        );
        assert_eq!(
            std::fs::read_to_string(before.join("layout.toml")).expect("kept"),
            LAYOUT
        );
        let app = config::load(&data.join("config.toml")).expect("reads");
        assert_eq!(app.skin.as_deref(), Some("zenith-nova-custom"));
        assert!(!app.has_look());
        assert_eq!(app.appearance.theme, zenith_core::config::AppTheme::Light);
        // The skin reads as one, with no complaint.
        let read = crate::load_folder(&skin);
        assert!(read.errors.is_empty(), "{:?}", read.errors);
        assert_eq!(
            read.manifest.expect("a manifest").name,
            "Zenith Nova (Custom)"
        );

        // Run again: nothing moves and no second skin is made.
        let after = std::fs::read_to_string(data.join("config.toml")).expect("there");
        assert_eq!(migrate(&data).expect("nothing to do"), None);
        assert_eq!(
            std::fs::read_to_string(data.join("config.toml")).expect("there"),
            after
        );
        assert_eq!(
            std::fs::read_dir(data.join("skins"))
                .expect("there")
                .count(),
            1
        );
        let _ = std::fs::remove_dir_all(data);
    }

    #[test]
    fn a_data_folder_with_no_look_and_no_layout_is_left_as_it_is() {
        let data = scratch("nothing");
        assert_eq!(migrate(&data).expect("nothing to do"), None);
        std::fs::write(
            data.join("config.toml"),
            "[appearance]\ntheme = \"light\"\n",
        )
        .expect("written");
        assert_eq!(migrate(&data).expect("nothing to do"), None);
        assert!(!data.join("skins").exists());
        assert!(!data.join("session").exists());
        let _ = std::fs::remove_dir_all(data);
    }

    #[test]
    fn new_duplicate_rename_and_delete_stay_under_skins() {
        let data = scratch("actions");
        let skins = data.join("skins");
        // New: the default look and no widgets placed.
        let id = new_skin(&skins, "  My Skin!  ").expect("made");
        assert_eq!(id, "my-skin");
        let placed = layout::load(&skins.join("my-skin").join("layout.toml")).expect("reads");
        assert!(placed.expect("a file").instances.is_empty());
        assert_eq!(new_skin(&skins, "My Skin").expect("made"), "my-skin-2");
        assert!(new_skin(&skins, "   ").is_err());
        assert!(new_skin(&skins, &"x".repeat(41)).is_err());
        // A name with nothing an id can hold still gets a folder.
        assert_eq!(new_skin(&skins, "天空").expect("made"), "skin");
        // The built-in skin's id is never taken.
        assert_eq!(
            new_skin(&skins, "Zenith Nova").expect("made"),
            "zenith-nova-2"
        );

        // Duplicate: the look, the layout with its own types renamed, the
        // widget files; nothing else.
        let mine = skins.join("my-skin");
        std::fs::write(mine.join("look.toml"), "[appearance]\nopacity = 55\n").expect("written");
        std::fs::write(
            mine.join("layout.toml"),
            "[[instance]]\nid = \"a#1\"\ntype = \"my-skin/a\"\n\n[[instance]]\nid = \"clock#1\"\ntype = \"zenith-nova/clock\"\n",
        )
        .expect("written");
        std::fs::create_dir_all(mine.join("widgets")).expect("made");
        std::fs::write(mine.join("widgets").join("a.widget.toml"), "# a").expect("written");
        std::fs::write(mine.join("widgets").join("notes.txt"), "mine").expect("written");
        std::fs::write(mine.join("secret.txt"), "mine").expect("written");
        let (copy, name) = duplicate(&skins, "my-skin", "My Skin").expect("copied");
        assert_eq!(
            (copy.as_str(), name.as_str()),
            ("my-skin-copy", "My Skin Copy")
        );
        let copied = skins.join(&copy);
        assert_eq!(
            std::fs::read_to_string(copied.join("look.toml")).expect("there"),
            "[appearance]\nopacity = 55\n"
        );
        let layout_text = std::fs::read_to_string(copied.join("layout.toml")).expect("there");
        assert!(
            layout_text.contains("type = \"my-skin-copy/a\""),
            "{layout_text}"
        );
        assert!(
            layout_text.contains("type = \"zenith-nova/clock\""),
            "{layout_text}"
        );
        assert!(copied.join("widgets").join("a.widget.toml").is_file());
        assert!(!copied.join("widgets").join("notes.txt").exists());
        assert!(!copied.join("secret.txt").exists());
        let read = crate::load_folder(&copied);
        assert_eq!(read.manifest.expect("a manifest").name, "My Skin Copy");
        // A copy of the built-in skin is a skin with nothing of its own.
        let (nova, name) = duplicate(&skins, BUILT_IN_ID, BUILT_IN_NAME).expect("copied");
        assert_eq!(
            (nova.as_str(), name.as_str()),
            ("zenith-nova-copy", "Zenith Nova Copy")
        );
        assert!(!skins.join(&nova).join("layout.toml").exists());

        // Rename: the name, not the folder.
        rename(&skins, "my-skin", "Night").expect("renamed");
        let read = crate::load_folder(&mine);
        assert_eq!(read.manifest.expect("a manifest").name, "Night");
        assert!(rename(&skins, BUILT_IN_ID, "Mine").is_err());
        assert!(rename(&skins, "my-skin", "").is_err());

        // Delete: that folder and no other; never the built-in skin or a
        // path out of skins.
        std::fs::create_dir_all(skins.join(BUILT_IN_ID)).expect("made");
        std::fs::write(data.join("keep.txt"), "mine").expect("written");
        assert!(delete(&skins, BUILT_IN_ID).is_err());
        assert!(skins.join(BUILT_IN_ID).is_dir());
        assert!(delete(&skins, "..").is_err());
        assert!(delete(&skins, "../skins").is_err());
        assert!(delete(&skins, "not-there").is_err());
        delete(&skins, "my-skin").expect("deleted");
        assert!(!mine.exists());
        assert!(copied.is_dir() && data.join("keep.txt").is_file());
        let _ = std::fs::remove_dir_all(data);
    }

    #[test]
    fn a_copy_never_takes_the_place_of_one_that_is_there_and_never_leaves_skins() {
        let data = scratch("copies");
        let skins = data.join("skins");
        let first = make_custom(&skins, BUILT_IN_ID, BUILT_IN_NAME).expect("made");
        assert_eq!(first.0, "zenith-nova-custom");
        std::fs::write(skins.join(&first.0).join("look.toml"), "# mine\n").expect("written");
        let second = make_custom(&skins, BUILT_IN_ID, BUILT_IN_NAME).expect("made");
        assert_eq!(
            second,
            (
                "zenith-nova-custom-2".to_owned(),
                "Zenith Nova (Custom 2)".to_owned()
            )
        );
        assert_eq!(
            std::fs::read_to_string(skins.join(&first.0).join("look.toml")).expect("there"),
            "# mine\n"
        );
        // An id that is a path is refused before anything is made.
        assert!(make(&skins, "../out", "Out").is_err());
        assert!(make(&skins, "a/b", "Out").is_err());
        assert!(!data.join("out").exists());
        assert!(is_read_only(BUILT_IN_ID) && !is_read_only(&first.0));
        let _ = std::fs::remove_dir_all(data);
    }
}
