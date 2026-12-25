//! Skins as folders the user owns (docs/specs/skins-hold-the-look.md):
//! where a skin keeps its look and its layout, the copy made of a
//! read-only skin, and the one move of the look out of `config.toml` and
//! the top-level `layout.toml` into a first skin.

use std::io;
use std::path::{Path, PathBuf};

use zenith_core::{config, layout, session};

use crate::built_in::BUILT_IN_ID;
use crate::load::is_id;

/// The folder of the data folder that holds the skins.
pub const SKINS_FOLDER: &str = "skins";

/// The built-in skin's name, for the name of its copy.
pub const BUILT_IN_NAME: &str = "Zenith Nova";

/// Where, under `session/`, the files are kept as they were before the
/// look moved into a skin.
pub const BEFORE_FOLDER: &str = "before-skins";

/// The most copies of one skin [`make_custom`] numbers.
const MAX_COPIES: u32 = 99;

/// Whether the skin `id` is never written to: the built-in one. (An
/// imported one joins it with FEAT-0048.)
pub fn is_read_only(id: &str) -> bool {
    id == BUILT_IN_ID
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
