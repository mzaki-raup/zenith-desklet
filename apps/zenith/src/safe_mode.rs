//! Safe mode (DESIGN §11.3, ADR-052): what the widgets start with after a
//! crash loop, the question the user is asked, and what each answer does.
//! Until one is chosen nothing of the user's is written.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use zenith_core::layout::{self, Placed};
use zenith_core::{config, session};
use zenith_platform_win::dialog::{self, Choice, Question};
use zenith_platform_win::widget::{self, WidgetCommand};
use zenith_platform_win::{console, instance};
use zenith_skin::store;

/// The environment variable that tells a host in safe mode what the crashes
/// were on, as [`Suspect::note`] wrote it.
pub const SUSPECT_ENV: &str = "ZENITH_SUSPECT";
/// Under `session/`: what Restore Last Good replaced.
const REPLACED_FOLDER: &str = "before-restore";
/// Under `session/last-good/`: the skin whose layout is there.
const LAYOUT_OF: &str = "layout-of.txt";
const TITLE: &str = "Zenith Desklet Safe Mode";

/// The widget the host was working on in most of the crashes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suspect {
    /// `clock#1`.
    pub id: String,
    /// `zenith-nova/clock`.
    pub type_id: String,
    /// What the user knows it as.
    pub name: String,
}

impl Suspect {
    /// What the host notes while it works on this widget.
    pub fn note(id: &str, type_id: &str, name: &str) -> String {
        format!("{id}\t{type_id}\t{name}")
    }

    pub fn parse(note: &str) -> Option<Self> {
        let mut parts = note.splitn(3, '\t').map(str::to_owned);
        let (id, type_id, name) = (parts.next()?, parts.next()?, parts.next()?);
        (!id.is_empty() && !type_id.is_empty()).then_some(Self { id, type_id, name })
    }

    /// "the widget Clock (clock#1, zenith-nova/clock)".
    pub fn describe(&self) -> String {
        format!("the widget {} ({}, {})", self.name, self.id, self.type_id)
    }

    fn skin(&self) -> &str {
        self.type_id.split('/').next().unwrap_or_default()
    }
}

/// Which of the user's widgets are shown: those of the built-in skin but the
/// suspect; none when nothing is suspected, since any could be it.
pub fn shown(instances: Vec<Placed>, suspect: Option<&Suspect>) -> Vec<Placed> {
    let Some(suspect) = suspect else {
        return Vec::new();
    };
    let built_in = format!("{}/", zenith_skin::BUILT_IN_ID);
    let mut instances = instances;
    instances.retain(|placed| {
        placed.type_id.as_str().starts_with(&built_in) && placed.id.to_string() != suspect.id
    });
    instances
}

/// The folder of the current skin and its id; `None` for the built-in one.
fn current(data: &Path) -> Option<(PathBuf, String)> {
    let id = config::load(&data.join(config::CONFIG_FILE)).ok()?.skin?;
    if store::is_read_only(&id) {
        return None;
    }
    let folder = store::folder(&data.join(store::SKINS_FOLDER), &id)?;
    folder.is_dir().then_some((folder, id))
}

/// The layout of the current skin, if it has one that reads.
pub fn layout_of_current(data: &Path) -> Option<Vec<Placed>> {
    let (folder, _) = current(data)?;
    let loaded = layout::load(&folder.join(layout::LAYOUT_FILE)).ok()??;
    Some(loaded.instances)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Answer {
    /// Hide the suspect.
    HideWidget,
    /// Make the built-in skin current.
    BuiltInSkin,
    RestoreLastGood,
    TryAgain,
}

/// What can be answered here: only what would change something.
fn answers(data: &Path, suspect: Option<&Suspect>) -> Vec<Answer> {
    let mut answers = Vec::new();
    match suspect {
        Some(suspect) => {
            let on_desktop = layout_of_current(data)
                .is_some_and(|all| all.iter().any(|placed| placed.id.to_string() == suspect.id));
            if on_desktop {
                answers.push(Answer::HideWidget);
            }
        }
        None if current(data).is_some() => answers.push(Answer::BuiltInSkin),
        None => {}
    }
    if last_good(data).is_some_and(|files| files.iter().any(Restored::differs)) {
        answers.push(Answer::RestoreLastGood);
    }
    answers.push(Answer::TryAgain);
    answers
}

fn choice(answer: Answer, suspect: Option<&Suspect>) -> Choice {
    let name = suspect.map_or("", |suspect| suspect.name.as_str());
    let (label, hint) = match answer {
        Answer::HideWidget => (
            "Disable It",
            format!(
                "Hides {name} and starts the rest as usual. You can show it again in Settings, on the Widgets page."
            ),
        ),
        Answer::BuiltInSkin => (
            "Disable Your Skin",
            "Starts with Zenith Nova. Your skin is kept, and you can make it current again in Settings, on the Skins page.".to_owned(),
        ),
        Answer::RestoreLastGood => (
            "Restore Last Good",
            format!(
                "Goes back to the settings and layout of the last run that stayed up. Those you have now are kept in {}\\{REPLACED_FOLDER}.",
                session::SESSION_FOLDER
            ),
        ),
        Answer::TryAgain => ("Try Again", "Starts as usual, with nothing changed.".to_owned()),
    };
    Choice {
        label: label.to_owned(),
        hint,
    }
}

fn question(answers: &[Answer], suspect: Option<&Suspect>) -> Question {
    let why = match suspect {
        Some(suspect) if suspect.skin() == zenith_skin::BUILT_IN_ID => {
            format!("The widget {} kept crashing", suspect.name)
        }
        Some(suspect) => format!(
            "The widget {} from the skin {} kept crashing",
            suspect.name,
            suspect.skin()
        ),
        None => "Zenith kept crashing, and it could not tell which widget caused it".to_owned(),
    };
    let shows = if suspect.is_some() {
        "Only the other built-in widgets are shown"
    } else {
        "No widgets are shown"
    };
    Question {
        title: TITLE.to_owned(),
        heading: "Zenith is in safe mode".to_owned(),
        text: format!(
            "{why}. {shows}, and what you change now is not saved. Your own layout and settings are untouched."
        ),
        footer: "The reports are in the crash folder. To see this again, choose Settings in the tray menu.".to_owned(),
        choices: answers
            .iter()
            .map(|&answer| choice(answer, suspect))
            .collect(),
    }
}

/// A host in safe mode.
pub struct SafeMode {
    data: PathBuf,
    pub suspect: Option<Suspect>,
    asking: Arc<AtomicBool>,
}

impl SafeMode {
    pub fn new(data: &Path) -> Self {
        Self {
            data: data.to_path_buf(),
            suspect: std::env::var(SUSPECT_ENV)
                .ok()
                .and_then(|note| Suspect::parse(&note)),
            asking: Arc::default(),
        }
    }

    /// Asks the user what to do, on a thread of its own, or brings the
    /// question to the front. What is chosen is done there, and the
    /// supervisor then starts the widgets as usual.
    pub fn ask(&self) {
        if self.asking.swap(true, Ordering::AcqRel) {
            instance::bring_to_front(TITLE);
            return;
        }
        let (data, suspect) = (self.data.clone(), self.suspect.clone());
        let asking = Arc::clone(&self.asking);
        let spawned = std::thread::Builder::new()
            .name("safe-mode".into())
            .spawn(move || {
                ask(&data, suspect.as_ref());
                asking.store(false, Ordering::Release);
            });
        if let Err(e) = spawned {
            self.asking.store(false, Ordering::Release);
            tracing::error!(target: "error", "safe mode's question could not be asked: {e}");
        }
    }
}

fn ask(data: &Path, suspect: Option<&Suspect>) {
    loop {
        let answers = answers(data, suspect);
        let answer = match dialog::choose(&question(&answers, suspect)) {
            Ok(Some(n)) => answers[n],
            Ok(None) => {
                tracing::info!(target: "activity", "safe mode: the question was closed");
                return;
            }
            Err(e) => {
                tracing::error!(target: "error", "safe mode's question could not be shown: {e}");
                return;
            }
        };
        match act(data, suspect, answer) {
            Ok(()) => {
                tracing::info!(target: "activity", "safe mode: {answer:?}; starting as usual");
                widget::post(WidgetCommand::StartAgain);
                return;
            }
            Err(e) => {
                tracing::error!(target: "error", "safe mode: {answer:?} could not be done: {e}");
                console::show_error(TITLE, &format!("That could not be done: {e}."));
            }
        }
    }
}

fn act(data: &Path, suspect: Option<&Suspect>, answer: Answer) -> Result<(), String> {
    match (answer, suspect) {
        (Answer::HideWidget, Some(suspect)) => hide(data, suspect),
        (Answer::BuiltInSkin, _) => {
            config::save_current_skin(&data.join(config::CONFIG_FILE), zenith_skin::BUILT_IN_ID)
                .map_err(|e| e.to_string())
        }
        (Answer::RestoreLastGood, _) => restore(data),
        (Answer::HideWidget, None) | (Answer::TryAgain, _) => Ok(()),
    }
}

/// Hides the suspect in the current skin's layout; one that was hidden and
/// crashed all the same is taken off it. An imported skin is never written:
/// the user's own copy of it is made and becomes current, as at any change.
fn hide(data: &Path, suspect: &Suspect) -> Result<(), String> {
    let (mut folder, id) = current(data).ok_or("there is no layout to change")?;
    let skins = data.join(store::SKINS_FOLDER);
    if store::is_imported(&skins, &id) {
        let name = zenith_skin::load_folder(&folder)
            .manifest
            .map_or_else(|| id.clone(), |manifest| manifest.name);
        let (own, _) = store::make_custom(&skins, &id, &name).map_err(|e| e.to_string())?;
        config::save_current_skin(&data.join(config::CONFIG_FILE), &own)
            .map_err(|e| e.to_string())?;
        folder = skins.join(own);
    }
    let file = folder.join(layout::LAYOUT_FILE);
    let mut instances = layout::load(&file)
        .map_err(|e| e.to_string())?
        .ok_or("there is no layout to change")?
        .instances;
    instances.retain_mut(|placed| {
        placed.id.to_string() != suspect.id || std::mem::replace(&mut placed.visible, false)
    });
    layout::save(&file, &instances).map_err(|e| e.to_string())
}

/// A file kept as last good, and the one it goes back to.
struct Restored {
    kept: PathBuf,
    to: PathBuf,
}

impl Restored {
    fn differs(&self) -> bool {
        std::fs::read(&self.kept).ok() != std::fs::read(&self.to).ok()
    }
}

/// What the last run that stayed up left, if its settings read: they, and
/// its layout if that reads and the skin it is of is there to be written.
fn last_good(data: &Path) -> Option<Vec<Restored>> {
    let folder = data
        .join(session::SESSION_FOLDER)
        .join(session::LAST_GOOD_FOLDER);
    let config_kept = folder.join(config::CONFIG_FILE);
    if !config_kept.is_file() {
        return None;
    }
    let of = config::load(&config_kept).ok()?.skin;
    let mut files = vec![Restored {
        kept: config_kept,
        to: data.join(config::CONFIG_FILE),
    }];
    let layout_kept = folder.join(layout::LAYOUT_FILE);
    let skins = data.join(store::SKINS_FOLDER);
    // Another skin may have become current after its layout was kept.
    let of_layout = std::fs::read_to_string(folder.join(LAYOUT_OF)).ok();
    if let Some(id) = of
        && of_layout.is_none_or(|of_layout| of_layout == id)
        && !store::is_read_only(&id)
        && !store::is_imported(&skins, &id)
        && let Some(skin) = store::folder(&skins, &id).filter(|skin| skin.is_dir())
        && matches!(layout::load(&layout_kept), Ok(Some(_)))
    {
        files.push(Restored {
            kept: layout_kept,
            to: skin.join(layout::LAYOUT_FILE),
        });
    }
    Some(files)
}

/// Notes that the layout now in `last_good` is of the skin in `skin`.
pub fn note_layout_of(last_good: &Path, skin: Option<&OsStr>) {
    let id = skin.unwrap_or_default().to_string_lossy();
    if let Err(e) = std::fs::write(last_good.join(LAYOUT_OF), id.as_bytes()) {
        tracing::warn!(target: "config", "whose layout was kept as last good was not noted: {e}");
    }
}

/// Puts the last good files back, after keeping those they replace.
fn restore(data: &Path) -> Result<(), String> {
    let files = last_good(data).ok_or("there is nothing kept as last good")?;
    let replaced = data.join(session::SESSION_FOLDER).join(REPLACED_FOLDER);
    for file in &files {
        session::keep_last_good(&file.to, &replaced).map_err(|e| e.to_string())?;
    }
    for file in &files {
        let folder = file.to.parent().ok_or("a file has no folder")?;
        session::keep_last_good(&file.kept, folder).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use zenith_core::widget::{InstanceId, TypeId};

    fn placed(id: &str, type_id: &str) -> Placed {
        let id = id.parse::<InstanceId>().expect("an id");
        Placed::new(id, TypeId::new(type_id))
    }

    fn clock() -> Suspect {
        Suspect::parse(&Suspect::note("clock#1", "zenith-nova/clock", "Clock")).unwrap()
    }

    fn ids(instances: &[Placed]) -> Vec<String> {
        instances
            .iter()
            .map(|placed| placed.id.to_string())
            .collect()
    }

    /// A data folder whose current skin `mine` has a clock and a cube.
    fn data(name: &str) -> PathBuf {
        let dir = std::path::absolute(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../target/test-scratch"
        ))
        .unwrap()
        .join(format!("safe-mode-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let skins = dir.join(store::SKINS_FOLDER);
        store::make(&skins, "mine", "Mine").unwrap();
        config::save_current_skin(&dir.join(config::CONFIG_FILE), "mine").unwrap();
        save(
            &dir,
            &[
                placed("clock#1", "zenith-nova/clock"),
                placed("cube#1", "zenith-nova/cube"),
            ],
        );
        dir
    }

    fn save(dir: &Path, instances: &[Placed]) {
        let file = dir.join("skins/mine").join(layout::LAYOUT_FILE);
        layout::save(&file, instances).unwrap();
    }

    fn keep(dir: &Path) {
        let last_good = dir.join("session/last-good");
        for file in ["config.toml", "skins/mine/layout.toml"] {
            session::keep_last_good(&dir.join(file), &last_good).unwrap();
        }
        note_layout_of(&last_good, Some(OsStr::new("mine")));
    }

    #[test]
    fn a_note_names_the_widget_and_anything_else_is_no_suspect() {
        assert_eq!(
            clock().describe(),
            "the widget Clock (clock#1, zenith-nova/clock)"
        );
        assert_eq!(Suspect::parse(""), None);
        assert_eq!(Suspect::parse("clock#1"), None);
        assert_eq!(Suspect::parse("\t\t"), None);
    }

    #[test]
    fn safe_mode_shows_the_built_in_widgets_but_the_suspect() {
        let all = vec![
            placed("clock#1", "zenith-nova/clock"),
            placed("clock#2", "zenith-nova/clock"),
            placed("hello#1", "someone/hello"),
        ];
        assert_eq!(ids(&shown(all.clone(), Some(&clock()))), ["clock#2"]);
        assert!(shown(all, None).is_empty());
    }

    #[test]
    fn disable_it_hides_the_widget_and_then_takes_it_off() {
        let dir = data("hide");
        assert_eq!(
            answers(&dir, Some(&clock())),
            [Answer::HideWidget, Answer::TryAgain]
        );
        act(&dir, Some(&clock()), Answer::HideWidget).unwrap();
        let now = layout_of_current(&dir).unwrap();
        assert_eq!(ids(&now), ["clock#1", "cube#1"]);
        assert_eq!((now[0].visible, now[1].visible), (false, true));
        act(&dir, Some(&clock()), Answer::HideWidget).unwrap();
        assert_eq!(ids(&layout_of_current(&dir).unwrap()), ["cube#1"]);
        assert_eq!(answers(&dir, Some(&clock())), [Answer::TryAgain]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn disable_it_leaves_an_imported_skin_as_it_is() {
        let dir = data("imported");
        let manifest = dir.join("skins/mine/skin.toml");
        let text = std::fs::read_to_string(&manifest).unwrap() + "imported = true\n";
        std::fs::write(&manifest, text).unwrap();
        assert!(store::is_imported(&dir.join("skins"), "mine"));
        act(&dir, Some(&clock()), Answer::HideWidget).unwrap();
        let theirs = layout::load(&dir.join("skins/mine/layout.toml")).unwrap();
        assert!(theirs.unwrap().instances[0].visible);
        assert_ne!(current(&dir).unwrap().1, "mine");
        assert!(!layout_of_current(&dir).unwrap()[0].visible);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn with_no_suspect_the_skin_can_be_disabled_and_stays() {
        let dir = data("skin");
        assert_eq!(answers(&dir, None), [Answer::BuiltInSkin, Answer::TryAgain]);
        act(&dir, None, Answer::BuiltInSkin).unwrap();
        assert_eq!(current(&dir), None);
        assert!(dir.join("skins/mine/layout.toml").is_file());
        assert_eq!(answers(&dir, None), [Answer::TryAgain]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn restore_last_good_brings_the_files_back_and_keeps_those_it_replaces() {
        let dir = data("restore");
        keep(&dir);
        let differs = |dir: &Path| answers(dir, None).contains(&Answer::RestoreLastGood);
        assert!(!differs(&dir), "nothing would change");
        save(&dir, &[placed("dock#1", "zenith-nova/dock")]);
        assert!(differs(&dir));
        act(&dir, None, Answer::RestoreLastGood).unwrap();
        assert_eq!(
            ids(&layout_of_current(&dir).unwrap()),
            ["clock#1", "cube#1"]
        );
        let replaced = layout::load(&dir.join("session/before-restore/layout.toml"));
        assert_eq!(ids(&replaced.unwrap().unwrap().instances), ["dock#1"]);
        assert!(dir.join("session/before-restore/config.toml").is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_last_good_layout_never_goes_into_another_skin() {
        let dir = data("other");
        keep(&dir);
        note_layout_of(
            &dir.join("session/last-good"),
            Some(OsStr::new("someone-elses")),
        );
        save(&dir, &[placed("dock#1", "zenith-nova/dock")]);
        restore(&dir).unwrap();
        assert_eq!(ids(&layout_of_current(&dir).unwrap()), ["dock#1"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn try_again_changes_nothing() {
        let dir = data("again");
        let read = |file: &str| std::fs::read(dir.join(file)).unwrap();
        let before = (read("config.toml"), read("skins/mine/layout.toml"));
        act(&dir, Some(&clock()), Answer::TryAgain).unwrap();
        assert_eq!(
            (read("config.toml"), read("skins/mine/layout.toml")),
            before
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
