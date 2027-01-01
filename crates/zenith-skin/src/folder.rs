//! A skin read from its folder under `skins/` (docs/specs/skin-format.md
//! §4.1, §7, §8). Such a folder is untrusted: every file is size-checked
//! before it is read, only regular files are read, and a mistake in one
//! file leaves the others of the skin intact.

use std::path::Path;

use crate::built_in::PROVIDERS;
use crate::load::{Host, MAX_FILE, is_id, load_manifest, load_widget};
use crate::schema::{Manifest, SkinError, Widget};

/// The providers a skin other than the built-in one may not use until
/// the user has approved them (DESIGN §6.5): a `[[source]]` naming one
/// loads, and its values stay unavailable.
pub const SENSITIVE: &[&str] = &[
    "location",
    "eventlog",
    "public_ip",
    // It asks the addresses a skin has its settings start with.
    "feed",
    "clipboard",
    "input_activity",
    "file_tail",
    "folder_tail",
];

/// The most widget files read from one skin.
pub const MAX_WIDGETS: usize = 64;

/// The parts of a skin Zenith does not read yet (DESIGN §6.2).
const NOT_READ_YET: &[&str] = &["theme.toml"];

/// A scripted provider and the text of its script.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptFile {
    /// `<skin id>/<provider id>`: what a `[[source]]` asks for.
    pub name: String,
    pub interval: std::time::Duration,
    pub text: String,
}

/// What a skin's folder held.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Folder {
    /// The folder's name, which is the skin's id.
    pub id: String,
    /// `skin.toml`, when it is right. Without it the skin has no widgets.
    pub manifest: Option<Manifest>,
    /// The widgets that loaded, in the order of their files' names.
    pub widgets: Vec<Widget>,
    /// The scripted providers whose script was read. Nothing of one runs
    /// until the user has approved the skin's scripts.
    pub scripts: Vec<ScriptFile>,
    /// What stopped `skin.toml` or a widget file.
    pub errors: Vec<SkinError>,
    pub warnings: Vec<String>,
}

impl Folder {
    /// Why the widget `id` of this skin did not load, if something said.
    pub fn why_not(&self, id: &str) -> Option<&SkinError> {
        let file = format!("/widgets/{id}.widget.toml");
        self.errors
            .iter()
            .find(|e| e.file.ends_with(&file))
            .or_else(|| self.errors.iter().find(|e| e.file.ends_with("/skin.toml")))
    }
}

/// The text of `path`, a regular file of at most [`MAX_FILE`] bytes;
/// messages call it `shown`.
fn read(path: &Path, shown: &str) -> Result<String, SkinError> {
    let err = |message: String| SkinError {
        file: shown.to_owned(),
        line: 1,
        message,
    };
    // Not followed: a link could name any file on the PC.
    let meta = std::fs::symlink_metadata(path)
        .map_err(|e| err(format!("the file could not be read: {e}")))?;
    if !meta.is_file() {
        return Err(err("this is not a file".into()));
    }
    if meta.len() > MAX_FILE as u64 {
        return Err(err(format!(
            "the file is larger than {} KB",
            MAX_FILE / 1024
        )));
    }
    std::fs::read_to_string(path).map_err(|e| err(format!("the file could not be read: {e}")))
}

/// Reads the skin in `folder`, a folder directly under `skins/`. Never
/// fails as a whole: what is wrong is in the answer's `errors`, each
/// naming its file as `skins/<id>/...` and its line.
pub fn load_folder(folder: &Path) -> Folder {
    let id = folder
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let shown = format!("skins/{id}");
    let mut out = Folder {
        id: id.clone(),
        ..Folder::default()
    };
    if !is_id(&id) {
        out.errors.push(SkinError {
            file: shown,
            line: 1,
            message: "a skin's folder is named in lower-case letters, digits and -, up to 40"
                .into(),
        });
        return out;
    }
    let manifest_file = format!("{shown}/skin.toml");
    let manifest = read(&folder.join("skin.toml"), &manifest_file)
        .and_then(|text| load_manifest(&id, &manifest_file, &text));
    match manifest {
        Ok(loaded) => {
            out.warnings.extend(loaded.warnings);
            out.manifest = Some(loaded.value);
        }
        Err(e) => {
            out.errors.push(e);
            return out;
        }
    }
    for name in NOT_READ_YET {
        if folder.join(name).exists() {
            out.warnings.push(format!(
                "{shown}/{name}: Zenith does not read this yet; ignored"
            ));
        }
    }
    let specs = out
        .manifest
        .as_ref()
        .map(|manifest| manifest.providers.clone())
        .unwrap_or_default();
    for spec in specs {
        let file = format!("{shown}/{}", spec.script);
        let text = read(&folder.join(&spec.script), &file).and_then(|text| {
            if text.len() > crate::script::MAX_SCRIPT {
                return Err(SkinError {
                    file: file.clone(),
                    line: 1,
                    message: format!(
                        "the script is larger than {} KB",
                        crate::script::MAX_SCRIPT / 1024
                    ),
                });
            }
            Ok(text)
        });
        match text {
            Ok(text) => out.scripts.push(ScriptFile {
                name: format!("{id}/{}", spec.id),
                interval: spec.interval,
                text,
            }),
            // Its widgets then name a provider that is not there.
            Err(e) => out.errors.push(e),
        }
    }
    let scripts: Vec<String> = out.scripts.iter().map(|s| s.name.clone()).collect();
    let host = Host {
        providers: PROVIDERS,
        held_back: SENSITIVE,
        scripts: &scripts,
    };
    let mut names: Vec<String> = match std::fs::read_dir(folder.join("widgets")) {
        Ok(entries) => entries
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect(),
        Err(_) => {
            // A skin that is a look and a layout needs no widgets of
            // its own (docs/specs/skins-hold-the-look.md §4.2).
            let holds_a_look = ["look.toml", "layout.toml"]
                .iter()
                .any(|name| folder.join(name).is_file());
            if !holds_a_look {
                out.warnings.push(format!(
                    "{shown}/widgets: there is no such folder; the skin has no widgets"
                ));
            }
            return out;
        }
    };
    names.sort();
    let mut read_so_far = 0;
    for name in names {
        let file = format!("{shown}/widgets/{name}");
        if !name.ends_with(".widget.toml") {
            out.warnings.push(format!(
                "{file}: not a widget file (<id>.widget.toml); ignored"
            ));
            continue;
        }
        if read_so_far == MAX_WIDGETS {
            out.warnings.push(format!(
                "{shown}/widgets: more than {MAX_WIDGETS} widget files; the rest are ignored"
            ));
            break;
        }
        read_so_far += 1;
        let loaded = read(&folder.join("widgets").join(&name), &file)
            .and_then(|text| load_widget(&file, &text, &host));
        match loaded {
            Ok(loaded) => {
                out.warnings.extend(loaded.warnings);
                out.widgets.push(loaded.value);
            }
            Err(e) => out.errors.push(e),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_skins_script_is_read_and_its_widget_may_ask_for_it() {
        let skins = scratch("scripts");
        let mine = skins.join("mine");
        std::fs::write(
            mine.join("skin.toml"),
            format!(
                "{MANIFEST}\n[[provider]]\nid = \"uptime\"\nscript = \"scripts/uptime.rhai\"\ninterval = \"5s\"\n\n[[provider]]\nid = \"gone\"\nscript = \"scripts/gone.rhai\"\ninterval = \"1m\"\n"
            ),
        )
        .expect("written");
        std::fs::create_dir_all(mine.join("scripts")).expect("made");
        std::fs::write(mine.join("scripts").join("uptime.rhai"), "#{ seconds: 1 }")
            .expect("written");
        let asks = |kind: &str| WIDGET.replace("type = \"time\"", &format!("type = \"{kind}\""));
        put(&skins, "up.widget.toml", &asks("mine/uptime"));
        put(&skins, "gone.widget.toml", &asks("mine/gone"));
        put(&skins, "theirs.widget.toml", &asks("other/uptime"));

        let read = load_folder(&mine);
        assert_eq!(
            read.scripts,
            vec![ScriptFile {
                name: "mine/uptime".into(),
                interval: std::time::Duration::from_secs(5),
                text: "#{ seconds: 1 }".into(),
            }]
        );
        let ids: Vec<&str> = read.widgets.iter().map(|w| w.id.as_str()).collect();
        assert_eq!(ids, ["up"]);
        assert_eq!(read.widgets[0].sources[0].kind, "mine/uptime");
        // The script that is not there, and the two widgets that ask for
        // a provider the skin does not have.
        assert_eq!(read.errors.len(), 3, "{:?}", read.errors);
        assert!(read.errors[0].file.ends_with("scripts/gone.rhai"));
        let _ = std::fs::remove_dir_all(skins.parent().expect("has a parent"));
    }

    #[test]
    fn a_provider_must_name_a_script_of_its_own_skin() {
        for (bad, says) in [
            (
                "script = \"../other/scripts/x.rhai\"",
                "scripts/uptime.rhai",
            ),
            ("script = \"scripts/../skin.toml\"", "scripts/uptime.rhai"),
            ("script = \"C:/x.rhai\"", "scripts/uptime.rhai"),
            (
                "script = \"scripts/x.rhai\"\ninterval = \"100ms\"",
                "1s or more",
            ),
        ] {
            let interval = if bad.contains("interval") {
                ""
            } else {
                "interval = \"5s\"\n"
            };
            let text = format!("{MANIFEST}\n[[provider]]\nid = \"x\"\n{bad}\n{interval}");
            let e = load_manifest("mine", "skin.toml", &text).expect_err(bad);
            assert!(e.message.contains(says), "{bad}: {e:?}");
        }
    }

    const MANIFEST: &str = "[skin]\nformat = 1\nid = \"mine\"\nname = \"Mine\"\n";
    const WIDGET: &str = "[widget]\nname = \"Hello\"\nsize = [120, 60]\n\n[[source]]\ntype = \"time\"\ninterval = \"1s\"\n\n[[element]]\ntype = \"text\"\nformat = \"{}\"\nbind = \"time.now\"\n";

    /// A scratch `skins/` with the skin `mine` in it.
    fn scratch(name: &str) -> std::path::PathBuf {
        let skins = std::env::temp_dir()
            .join(format!("zenith-skin-folder-{name}-{}", std::process::id()))
            .join("skins");
        let _ = std::fs::remove_dir_all(&skins);
        std::fs::create_dir_all(skins.join("mine").join("widgets")).expect("made");
        std::fs::write(skins.join("mine").join("skin.toml"), MANIFEST).expect("written");
        skins
    }

    fn put(skins: &Path, file: &str, text: &str) {
        std::fs::write(skins.join("mine").join("widgets").join(file), text).expect("written");
    }

    #[test]
    fn a_folder_loads_its_widgets_and_one_broken_file_leaves_the_others() {
        let skins = scratch("loads");
        put(&skins, "hello.widget.toml", WIDGET);
        put(&skins, "again.widget.toml", WIDGET);
        put(
            &skins,
            "broken.widget.toml",
            "[widget]\nname = \"Broken\"\nsize = 5\n",
        );
        put(&skins, "notes.txt", "mine");
        let folder = load_folder(&skins.join("mine"));
        assert_eq!(folder.id, "mine");
        assert_eq!(
            folder.manifest.as_ref().map(|m| m.name.as_str()),
            Some("Mine")
        );
        let ids: Vec<&str> = folder.widgets.iter().map(|w| w.id.as_str()).collect();
        assert_eq!(ids, ["again", "hello"]);
        // The broken one is named by its path from the data folder and
        // its line, and is what is said of that widget alone.
        assert_eq!(folder.errors.len(), 1);
        let e = &folder.errors[0];
        assert_eq!(e.file, "skins/mine/widgets/broken.widget.toml");
        assert_eq!(e.line, 3);
        assert_eq!(folder.why_not("broken"), Some(e));
        assert_eq!(folder.why_not("hello"), None);
        assert_eq!(
            folder.warnings,
            ["skins/mine/widgets/notes.txt: not a widget file (<id>.widget.toml); ignored"]
        );
        let _ = std::fs::remove_dir_all(skins);
    }

    #[test]
    fn a_wrong_manifest_or_folder_name_leaves_the_whole_skin_out() {
        let skins = scratch("manifest");
        put(&skins, "hello.widget.toml", WIDGET);
        // The id is the folder's name.
        std::fs::write(
            skins.join("mine").join("skin.toml"),
            MANIFEST.replace("mine", "other"),
        )
        .expect("written");
        let folder = load_folder(&skins.join("mine"));
        assert!(folder.manifest.is_none() && folder.widgets.is_empty());
        assert_eq!(folder.errors.len(), 1);
        assert_eq!(folder.errors[0].file, "skins/mine/skin.toml");
        // And it is why any widget of it is missing.
        assert_eq!(folder.why_not("hello"), Some(&folder.errors[0]));
        // No skin.toml at all.
        std::fs::remove_file(skins.join("mine").join("skin.toml")).expect("removed");
        let folder = load_folder(&skins.join("mine"));
        assert!(folder.errors[0].message.contains("could not be read"));
        // A folder that cannot be a skin's id.
        let odd = skins.join("My Skin");
        std::fs::create_dir_all(&odd).expect("made");
        let folder = load_folder(&odd);
        assert!(folder.manifest.is_none());
        assert_eq!(folder.errors[0].file, "skins/My Skin");
        let _ = std::fs::remove_dir_all(skins);
    }

    #[test]
    fn a_file_too_large_is_not_read_and_what_is_not_read_yet_warns() {
        let skins = scratch("limits");
        put(&skins, "hello.widget.toml", WIDGET);
        put(&skins, "huge.widget.toml", &"#".repeat(MAX_FILE + 1));
        std::fs::create_dir_all(skins.join("mine").join("scripts")).expect("made");
        std::fs::write(skins.join("mine").join("theme.toml"), "").expect("written");
        let folder = load_folder(&skins.join("mine"));
        assert_eq!(folder.widgets.len(), 1);
        assert_eq!(folder.errors.len(), 1);
        assert_eq!(folder.errors[0].message, "the file is larger than 256 KB");
        // `scripts/` is read since FEAT-0047: a script no `[[provider]]`
        // names is not run and says nothing.
        assert_eq!(
            folder.warnings,
            ["skins/mine/theme.toml: Zenith does not read this yet; ignored"]
        );
        assert!(folder.scripts.is_empty());
        // More files than a skin may have: the first 64 by name.
        for n in 0..=MAX_WIDGETS {
            put(&skins, &format!("w{n:03}.widget.toml"), WIDGET);
        }
        std::fs::remove_file(skins.join("mine/widgets/huge.widget.toml")).expect("removed");
        let folder = load_folder(&skins.join("mine"));
        assert_eq!(folder.widgets.len(), MAX_WIDGETS);
        assert!(folder.warnings.iter().any(|w| w.contains("more than 64")));
        let _ = std::fs::remove_dir_all(skins);
    }

    #[test]
    fn a_sensitive_provider_loads_held_back_and_an_unknown_one_is_an_error() {
        let skins = scratch("sensitive");
        put(
            &skins,
            "where.widget.toml",
            &WIDGET.replace("type = \"time\"", "type = \"location\""),
        );
        put(
            &skins,
            "what.widget.toml",
            &WIDGET.replace("type = \"time\"", "type = \"shell\""),
        );
        let folder = load_folder(&skins.join("mine"));
        assert_eq!(folder.widgets.len(), 1);
        let widget = &folder.widgets[0];
        // It asks for nothing: its values never arrive.
        assert!(widget.sources.is_empty());
        assert_eq!(widget.held_back, ["location"]);
        assert_eq!(
            folder.warnings,
            [
                "skins/mine/widgets/where.widget.toml:5: location needs your approval, which Zenith cannot ask for yet; its values are unavailable"
            ]
        );
        assert_eq!(folder.errors.len(), 1);
        assert_eq!(
            folder.errors[0].message,
            "shell is not a provider Zenith has"
        );
        // The built-in skin is not asked: nothing of it is held back.
        let built_in = crate::built_in().expect("loads");
        assert!(built_in.value.1.iter().all(|w| w.held_back.is_empty()));
        let _ = std::fs::remove_dir_all(skins);
    }
}
