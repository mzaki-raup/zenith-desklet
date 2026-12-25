//! The skins this run has (docs/specs/skin-format.md): the built-in one,
//! read once from the copy inside the exe. Every definition the host, the
//! gallery and the self-test draw from comes through here.

use std::io;
use std::path::Path;
use std::sync::{Arc, OnceLock};

use zenith_core::widget::{Settings, TypeId};
use zenith_render::Definition;
use zenith_skin::{BUILT_IN_ID, Widget};

struct Known {
    type_id: TypeId,
    skin: &'static str,
    widget: Arc<Widget>,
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
                .map(|widget| Known {
                    type_id: TypeId::new(&format!("{BUILT_IN_ID}/{}", widget.id)),
                    skin: BUILT_IN_ID,
                    widget: Arc::new(widget),
                })
                .collect();
            (known, None)
        }
        Err(e) => {
            tracing::error!(target: "skin", "the built-in skin: {e}");
            (Vec::new(), Some(e.to_string()))
        }
    })
}

/// Why the built-in skin did not load, if it didn't.
pub fn load_error() -> Option<&'static str> {
    loaded().1.as_deref()
}

/// Every widget type there is, in the order a new desktop shows them.
pub fn types() -> Vec<TypeId> {
    loaded().0.iter().map(|k| k.type_id.clone()).collect()
}

/// The definition an instance of `type_id` with `settings` is drawn from,
/// with `text` giving the text under a key; `None` for a type no skin
/// has.
pub fn definition_with(
    type_id: &TypeId,
    settings: &Settings,
    text: &dyn Fn(&str) -> Option<String>,
) -> Option<Definition> {
    let known = loaded().0.iter().find(|k| &k.type_id == type_id)?;
    Some(known.widget.definition(known.skin, settings, text))
}

/// [`definition_with`] before any provider has answered: Disk Space is
/// made for the volumes present now, so it starts at the size it will
/// have. A setting with a value its widget cannot have is said once here.
pub fn definition_of(type_id: &TypeId, settings: &Settings) -> Option<Definition> {
    let known = loaded().0.iter().find(|k| &k.type_id == type_id)?;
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
