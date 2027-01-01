//! Packs (docs/specs/packs.md, ADR-037): a `.zdpack` is a zip that
//! carries a skin, a skin with its layout, or a backup of every setting.
//!
//! A pack somebody else made is hostile until checked. [`inspect`] reads
//! it whole and writes nothing; [`import`] checks it again, extracts into
//! `session/import/` and only then moves what it made into place. The
//! zip crate never chooses a path: every entry's name goes through
//! [`check_name`]. All of it reads and writes files: call it off the UI
//! thread.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use toml_edit::TableLike;
use zenith_core::{config, layout, session};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::approvals::{self, Approvals, Grants};
use crate::built_in::BUILT_IN_ID;
use crate::load::{is_id, load_manifest};
use crate::store::{self, SKINS_FOLDER};

/// A pack's file extension.
pub const EXTENSION: &str = "zdpack";
/// `[pack] format`.
pub const FORMAT: i64 = 1;
/// The largest pack file read.
pub const MAX_PACK: u64 = 64 << 20;
/// The most entries a pack may have.
pub const MAX_ENTRIES: usize = 2000;
/// The largest one entry may be, unpacked.
pub const MAX_ENTRY: u64 = 20 << 20;
/// The largest a `.toml` entry may be, unpacked.
pub const MAX_TOML: u64 = 256 << 10;
/// The most all entries together may be, unpacked.
pub const MAX_TOTAL: u64 = 256 << 20;
/// The most parts (`a/b/c` has three) an entry's name may have.
const MAX_PARTS: usize = 8;
/// The longest an entry's name may be.
const MAX_NAME: usize = 200;
/// What a pack may carry: what a skin uses, so never a program.
const EXTENSIONS: &[&str] = &[
    "toml", "rhai", "txt", "md", "png", "jpg", "jpeg", "ttf", "otf", "ttc",
];
const PICTURES: &[&str] = &["png", "jpg", "jpeg"];
const MANIFEST: &str = "manifest.toml";
/// Under `session/`: where a pack is extracted before it is moved in.
pub const IMPORT_FOLDER: &str = "import";
/// Under `session/`: what the last import replaced.
pub const BEFORE_FOLDER: &str = "before-import";
/// The keys of a layout that hold a path the user chose outside the data
/// folder.
const USER_PATHS: &[&str] = &["background_image"];
/// Where pasted texts are, in the data folder and in a pack.
const TEXTS: &str = "widgets";
/// The largest pasted text (docs/specs/code-scroller.md §3).
const MAX_TEXT: u64 = 48 << 10;
/// Where the user's Console Runner collections are, in the data folder and
/// in a pack.
pub const CONSOLES: &str = "consoles";
/// The largest of them (docs/specs/console-runner.md §4.2).
const MAX_CONSOLE: u64 = 256 << 10;
/// The setting that says which collection a widget plays, and what that
/// starts with when it is one of those.
pub const CONSOLE_SETTING: &str = "collection";
pub const USER_CONSOLE: &str = "user:";
/// The order of the list a widget plays; an entry that is off begins with
/// [`CONSOLE_OFF`] (docs/specs/console-runner.md §8).
pub const CONSOLE_LIST: &str = "playlist";
pub const CONSOLE_OFF: char = '-';
/// The most levels of folders walked under a skin's folder.
const MAX_DEPTH: usize = 6;

pub use zenith_core::ipc::PackKind as Kind;

/// Where in a pack an entry is.
#[derive(Debug, PartialEq, Eq)]
pub enum Place<'a> {
    Manifest,
    Config,
    /// `skins/<id>/<rest>`.
    Skin {
        id: &'a str,
        rest: &'a str,
    },
    /// `wallpapers/<file>`.
    Wallpaper(&'a str),
    /// `widgets/<hash>.txt`: a text pasted into a Code Scroller.
    Text(&'a str),
    /// `consoles/<name>.toml`: a collection a Console Runner plays.
    Console(&'a str),
}

/// `name` for a message: it is a stranger's text.
fn shown(name: &str) -> String {
    name.chars().take(80).flat_map(char::escape_debug).collect()
}

fn extension(name: &str) -> Option<String> {
    let (stem, extension) = name.rsplit_once('.')?;
    (!stem.is_empty()).then(|| extension.to_ascii_lowercase())
}

/// Whether `part` is a name Windows gives a device whatever follows its
/// first dot: `NUL`, `con.txt`, `COM1.tar.gz`.
fn is_device(part: &str) -> bool {
    let stem = part.split('.').next().unwrap_or_default().trim_end();
    let upper = stem.to_ascii_uppercase();
    matches!(
        upper.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || (upper.len() == 4
        && (upper.starts_with("COM") || upper.starts_with("LPT"))
        && upper.ends_with(|c: char| c.is_ascii_digit() && c != '0'))
}

/// Checks an entry's name (docs/specs/packs.md §4.3) and says where in a
/// pack it is, or why the pack is refused. Nothing that passes can name a
/// file outside the folder it is extracted into.
pub fn check_name(name: &str) -> Result<Place<'_>, String> {
    let refuse = |why: &str| Err(format!("{}: {why}", shown(name)));
    if name.is_empty() || name.chars().count() > MAX_NAME {
        return refuse("its name is empty or longer than 200 characters");
    }
    if name
        .chars()
        .any(|c| c.is_control() || matches!(c, '\\' | ':' | '<' | '>' | '"' | '|' | '?' | '*'))
    {
        return refuse("its name has a character a pack's file may not have");
    }
    let parts: Vec<&str> = name.split('/').collect();
    if parts.len() > MAX_PARTS {
        return refuse("it is more than 8 folders deep");
    }
    for part in &parts {
        if part.is_empty() || *part == "." || *part == ".." {
            return refuse("its name has an empty part, a . or a ..");
        }
        if part.ends_with(['.', ' ']) || part.starts_with(' ') {
            return refuse("a part of its name starts or ends with a space or a dot");
        }
        if is_device(part) {
            return refuse("a part of its name is a Windows device name");
        }
    }
    let Some(kind) = extension(parts[parts.len() - 1]).filter(|e| EXTENSIONS.contains(&e.as_str()))
    else {
        return refuse("a pack does not carry this kind of file");
    };
    match parts.as_slice() {
        [MANIFEST] => Ok(Place::Manifest),
        [config::CONFIG_FILE] => Ok(Place::Config),
        [config::WALLPAPERS, file] if PICTURES.contains(&kind.as_str()) => {
            Ok(Place::Wallpaper(file))
        }
        [TEXTS, file] if is_text(file) => Ok(Place::Text(file)),
        [CONSOLES, file] if is_console(file) => Ok(Place::Console(file)),
        [SKINS_FOLDER, id, first, more @ ..] if is_id(id) && *id != BUILT_IN_ID => {
            let folder = matches!(*first, "widgets" | "scripts" | "assets") && !more.is_empty();
            let file = more.is_empty()
                && matches!(
                    *first,
                    "skin.toml" | config::LOOK_FILE | layout::LAYOUT_FILE
                );
            if folder || file {
                let rest = &name[SKINS_FOLDER.len() + id.len() + 2..];
                Ok(Place::Skin { id, rest })
            } else {
                refuse("it is not one of a skin's files")
            }
        }
        _ => refuse("it is not in a place a pack has"),
    }
}

/// A skin in a pack, for the review.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewSkin {
    pub id: String,
    pub name: String,
    /// What it would ask the user for. Importing grants none of it.
    pub asks: Grants,
    /// The user has a skin with this id.
    pub exists: bool,
}

/// What a pack is and holds, read without writing anything.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    pub kind: Kind,
    /// The version that wrote it, as it says.
    pub app: String,
    /// When, as it says.
    pub created: String,
    pub skins: Vec<ReviewSkin>,
    /// Every file and its size unpacked, as the pack declares it.
    pub files: Vec<(String, u64)>,
    /// It carries `config.toml`.
    pub config: bool,
}

/// Whether `file` is what a pasted text's file is called.
fn is_text(file: &str) -> bool {
    let hash = file.strip_suffix(".txt").unwrap_or_default();
    hash.len() == 16 && hash.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Whether `file` can be what a collection of the user's is called: a plain
/// name of a `.toml` file, so it is directly in `consoles/`.
pub fn is_console(file: &str) -> bool {
    let plain = |c: char| !c.is_control() && !r#"\/:<>"|?*"#.contains(c);
    file.chars().count() <= 100
        && file.chars().all(plain)
        && extension(file).as_deref() == Some("toml")
        && !file.starts_with([' ', '.'])
        && !is_device(file)
}

fn limit_of(name: &str) -> u64 {
    if name.starts_with("consoles/") {
        return MAX_CONSOLE;
    }
    if name.starts_with("widgets/") {
        return MAX_TEXT;
    }
    if extension(name).as_deref() == Some("toml") {
        MAX_TOML
    } else {
        MAX_ENTRY
    }
}

/// Reads the entry `name`, never more than `limit` bytes whatever the
/// pack declares.
fn read_entry(archive: &mut ZipArchive<File>, name: &str, limit: u64) -> Result<String, String> {
    let entry = archive
        .by_name(name)
        .map_err(|e| format!("{}: {e}", shown(name)))?;
    let mut bytes = Vec::new();
    entry
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("{}: {e}", shown(name)))?;
    if bytes.len() as u64 > limit {
        return Err(format!("{}: it is larger than a pack allows", shown(name)));
    }
    String::from_utf8(bytes).map_err(|_| format!("{}: it is not text", shown(name)))
}

/// The checks of §4.3: the pack's review and the open zip, or why it is
/// refused. `skins` is the user's `skins/`, to say which ids are taken.
fn open(pack: &Path, skins: &Path) -> Result<(Review, ZipArchive<File>), String> {
    let meta = fs::symlink_metadata(pack).map_err(|e| format!("the file cannot be read: {e}"))?;
    if !meta.is_file() {
        return Err("it is not a file".into());
    }
    if meta.len() > MAX_PACK {
        return Err("the file is larger than 64 MiB".into());
    }
    let file = File::open(pack).map_err(|e| format!("the file cannot be read: {e}"))?;
    let mut archive =
        ZipArchive::new(file).map_err(|e| format!("it is not a pack Zenith can read: {e}"))?;
    if archive.len() > MAX_ENTRIES {
        return Err(format!("it has more than {MAX_ENTRIES} files"));
    }
    let mut files = Vec::new();
    let mut seen = BTreeSet::new();
    let mut total = 0u64;
    let mut ids = BTreeSet::new();
    let (mut manifest, mut config_there) = (false, false);
    for index in 0..archive.len() {
        let entry = archive
            .by_index_raw(index)
            .map_err(|e| format!("entry {index}: {e}"))?;
        let name = entry
            .name()
            .map_err(|e| format!("entry {index}: {e}"))?
            .into_owned();
        if entry.is_dir() {
            continue;
        }
        if entry.is_symlink() {
            return Err(format!("{}: a pack does not carry links", shown(&name)));
        }
        if entry.encrypted() {
            return Err(format!("{}: it is encrypted", shown(&name)));
        }
        if !matches!(
            entry.compression(),
            CompressionMethod::Stored | CompressionMethod::Deflated
        ) {
            return Err(format!(
                "{}: Zenith does not read its compression",
                shown(&name)
            ));
        }
        match check_name(&name)? {
            Place::Manifest => manifest = true,
            Place::Config => config_there = true,
            Place::Skin { id, .. } => {
                ids.insert(id.to_owned());
            }
            Place::Wallpaper(_) | Place::Text(_) | Place::Console(_) => {}
        }
        if !seen.insert(name.to_lowercase()) {
            return Err(format!("{}: it is in the pack twice", shown(&name)));
        }
        let size = entry.size();
        total = total.saturating_add(size);
        if size > limit_of(&name) || total > MAX_TOTAL {
            return Err(format!("{}: it is larger than a pack allows", shown(&name)));
        }
        files.push((name, size));
    }
    if !manifest {
        return Err(format!("it has no {MANIFEST}"));
    }
    let text = read_entry(&mut archive, MANIFEST, MAX_TOML)?;
    let doc: toml_edit::DocumentMut = text
        .parse()
        .map_err(|e| format!("{MANIFEST} does not read: {e}"))?;
    let table = doc
        .get("pack")
        .and_then(toml_edit::Item::as_table_like)
        .ok_or_else(|| format!("{MANIFEST} has no [pack] table"))?;
    match table.get("format").and_then(toml_edit::Item::as_integer) {
        Some(FORMAT) => {}
        Some(newer) if newer > FORMAT => {
            return Err("it was made by a newer version of Zenith Desklet".into());
        }
        _ => return Err(format!("{MANIFEST}: format is missing")),
    }
    let said = |key: &str| {
        table
            .get(key)
            .and_then(toml_edit::Item::as_str)
            .map(|text| text.chars().take(40).filter(|c| !c.is_control()).collect())
            .unwrap_or_default()
    };
    let kind: String = said("kind");
    let kind =
        Kind::parse(&kind).ok_or_else(|| format!("{MANIFEST}: kind is not one Zenith knows"))?;
    if config_there && kind != Kind::Settings {
        return Err(format!(
            "it carries {}, which a skin's pack may not",
            config::CONFIG_FILE
        ));
    }
    if ids.is_empty() {
        return Err("it has no skin".into());
    }
    let mut found = Vec::new();
    for id in ids {
        let name = format!("{SKINS_FOLDER}/{id}/skin.toml");
        if !files.iter().any(|(file, _)| *file == name) {
            return Err(format!("the skin {id} has no skin.toml"));
        }
        if kind == Kind::Skin
            && files
                .iter()
                .any(|(file, _)| *file == format!("{SKINS_FOLDER}/{id}/{}", layout::LAYOUT_FILE))
        {
            return Err(format!(
                "the skin {id} carries a layout, which a skin-only pack may not"
            ));
        }
        let text = read_entry(&mut archive, &name, MAX_TOML)?;
        let loaded = load_manifest(&id, &name, &text)
            .map_err(|e| format!("{}, line {}: {}", e.file, e.line, e.message))?;
        found.push(ReviewSkin {
            exists: skins.join(&id).exists(),
            asks: approvals::asks(&loaded.value),
            name: loaded.value.name,
            id,
        });
    }
    let review = Review {
        kind,
        app: said("app"),
        created: said("created"),
        skins: found,
        files,
        config: config_there,
    };
    Ok((review, archive))
}

/// Reads the pack `pack` whole and checks it (§4.3), writing nothing.
pub fn inspect(pack: &Path, skins: &Path) -> Result<Review, String> {
    open(pack, skins).map(|(review, _)| review)
}

/// What to do with a skin whose id the user has, and with a backup's
/// `config.toml`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    /// The pack's skin takes the place of the user's; a backup's
    /// `config.toml` too.
    Replace,
    /// The pack's skin arrives beside the user's under a numbered id; a
    /// backup's `config.toml` is left out (Merge).
    KeepBoth,
}

/// What an import brought.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Imported {
    /// The skins that arrived: id and name.
    pub skins: Vec<(String, String)>,
    /// `config.toml` was replaced.
    pub config: bool,
    /// What was left out or renamed, for the user.
    pub notices: Vec<String>,
}

/// Why an import brought nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stopped {
    Cancelled,
    Refused(String),
}

fn failed(what: &str, e: io::Error) -> Stopped {
    Stopped::Refused(format!("{what}: {e}"))
}

fn is_picture(file: &Path) -> bool {
    let mut start = [0u8; 8];
    let read = File::open(file).and_then(|mut f| f.read(&mut start));
    read.is_ok_and(|n| {
        start[..n].starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A])
            || start[..n].starts_with(&[0xFF, 0xD8, 0xFF])
    })
}

/// Removes the folder `folder` if it is there. A link is removed, never
/// followed.
fn clear(folder: &Path) -> io::Result<()> {
    match fs::symlink_metadata(folder) {
        Ok(meta) if meta.is_dir() => fs::remove_dir_all(folder),
        Ok(_) => fs::remove_file(folder),
        Err(_) => Ok(()),
    }
}

/// Imports the pack `pack` into the data folder `data` (§4.5): checked
/// again, extracted into `session/import/`, and moved into place only
/// when whole. `cancel` is looked at between files and between blocks; a
/// cancelled or refused import leaves the data folder as it was.
pub fn import(
    pack: &Path,
    data: &Path,
    choice: Choice,
    cancel: &AtomicBool,
) -> Result<Imported, Stopped> {
    import_telling(pack, data, choice, cancel, &|_| {})
}

/// [`import`], which calls `replacing` with the ids of the skins it is
/// about to replace, before any of their files changes. What they were
/// allowed is gone from `approvals.toml` by then; whoever keeps it in
/// memory forgets it too (§7).
pub fn import_telling(
    pack: &Path,
    data: &Path,
    choice: Choice,
    cancel: &AtomicBool,
    replacing: &dyn Fn(&[String]),
) -> Result<Imported, Stopped> {
    let skins = data.join(SKINS_FOLDER);
    let (review, mut archive) = open(pack, &skins).map_err(Stopped::Refused)?;
    let session = data.join(session::SESSION_FOLDER);
    let staging = session.join(IMPORT_FOLDER);
    clear(&staging).map_err(|e| failed("session/import could not be emptied", e))?;
    let done = extract(&mut archive, &staging, cancel)
        .and_then(|()| settle(&review, data, &staging, choice, cancel, replacing));
    let _ = clear(&staging);
    done
}

/// Writes every file of `archive` under `staging`, each created new from
/// its checked name and read through a counter that does not trust the
/// size the pack declares.
fn extract(
    archive: &mut ZipArchive<File>,
    staging: &Path,
    cancel: &AtomicBool,
) -> Result<(), Stopped> {
    let mut total = 0u64;
    let mut block = vec![0u8; 64 * 1024];
    for index in 0..archive.len() {
        if cancel.load(Ordering::Relaxed) {
            return Err(Stopped::Cancelled);
        }
        let mut entry = archive
            .by_index(index)
            .map_err(|e| Stopped::Refused(format!("entry {index}: {e}")))?;
        if entry.is_dir() {
            continue;
        }
        let name = entry
            .name()
            .map_err(|e| Stopped::Refused(format!("entry {index}: {e}")))?
            .into_owned();
        // Checked by `open` already; never extracted without it.
        check_name(&name).map_err(Stopped::Refused)?;
        let target = name
            .split('/')
            .fold(staging.to_path_buf(), |at, part| at.join(part));
        let wrote = |e| failed(&shown(&name), e);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(wrote)?;
        }
        let mut out = File::create_new(&target).map_err(wrote)?;
        let limit = limit_of(&name);
        let mut size = 0u64;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(Stopped::Cancelled);
            }
            let n = entry.read(&mut block).map_err(wrote)?;
            if n == 0 {
                break;
            }
            size += n as u64;
            total += n as u64;
            if size > limit || total > MAX_TOTAL {
                return Err(Stopped::Refused(format!(
                    "{}: it is larger than the pack says",
                    shown(&name)
                )));
            }
            out.write_all(&block[..n]).map_err(wrote)?;
        }
    }
    Ok(())
}

/// An id and a name for a skin arriving beside one with its id: `-2`,
/// `-3`, free among the user's skins and among those arriving.
fn beside(id: &str, name: &str, taken: &[&Path]) -> Result<(String, String), Stopped> {
    (2..=99u32)
        .map(|n| {
            let base: String = id.chars().take(36).collect();
            let name: String = name.chars().take(store::NAME_MAX - 3).collect();
            (
                format!("{}-{n}", base.trim_end_matches('-')),
                format!("{name} {n}"),
            )
        })
        .find(|(id, _)| is_id(id) && taken.iter().all(|skins| !skins.join(id).exists()))
        .ok_or_else(|| Stopped::Refused(format!("there are 99 skins with the id {id} already")))
}

/// `[appearance] backdrop_picture` of the look `file`: the picture's name
/// in `wallpapers/`, if it names one.
fn picture_of(file: &Path) -> Option<String> {
    let doc: toml_edit::DocumentMut = fs::read_to_string(file).ok()?.parse().ok()?;
    let path = doc.get("appearance")?.get("backdrop_picture")?.as_str()?;
    config::is_backdrop_picture(path).then(|| path[config::WALLPAPERS.len() + 1..].to_owned())
}

/// Sets, or with `None` removes, `[appearance] backdrop_picture` in the
/// look `file`.
fn set_picture(file: &Path, picture: Option<&str>) -> io::Result<()> {
    let mut doc: toml_edit::DocumentMut = fs::read_to_string(file)?
        .parse()
        .map_err(io::Error::other)?;
    if let Some(table) = doc
        .get_mut("appearance")
        .and_then(toml_edit::Item::as_table_like_mut)
    {
        match picture {
            Some(name) => {
                table.insert(
                    "backdrop_picture",
                    toml_edit::value(format!("{}/{name}", config::WALLPAPERS)),
                );
            }
            None => {
                table.remove("backdrop_picture");
            }
        }
    }
    fs::write(file, doc.to_string())
}

/// What the file `from` can be called in `folder`: `file`, or that with a
/// number if there is one that says something else.
fn free_name(folder: &Path, file: &str, from: &Path) -> Option<String> {
    let same = |at: &Path| {
        fs::read(at)
            .ok()
            .zip(fs::read(from).ok())
            .is_some_and(|(a, b)| a == b)
    };
    let (stem, kind) = file.rsplit_once('.')?;
    (1..=99u32)
        .map(|n| match n {
            1 => file.to_owned(),
            n => format!("{stem}-{n}.{kind}"),
        })
        .find(|name| !folder.join(name).exists() || same(&folder.join(name)))
}

/// Sets `[skin] imported = true` in `file`.
fn mark_imported(file: &Path) -> io::Result<()> {
    let mut doc: toml_edit::DocumentMut = fs::read_to_string(file)?
        .parse()
        .map_err(io::Error::other)?;
    if let Some(skin) = doc
        .get_mut("skin")
        .and_then(toml_edit::Item::as_table_like_mut)
    {
        skin.insert("imported", toml_edit::value(true));
    }
    fs::write(file, doc.to_string())
}

/// Makes what was extracted ready under `staging` and then moves it into
/// `data`: nothing of `data` changes before every skin is ready.
fn settle(
    review: &Review,
    data: &Path,
    staging: &Path,
    choice: Choice,
    cancel: &AtomicBool,
    replacing: &dyn Fn(&[String]),
) -> Result<Imported, Stopped> {
    let skins = data.join(SKINS_FOLDER);
    let staged = staging.join(SKINS_FOLDER);
    let pictures = staging.join(config::WALLPAPERS);
    let wallpapers = data.join(config::WALLPAPERS);
    let mut out = Imported::default();
    // (the id it arrives under, whether it takes the place of one there)
    let mut arriving = Vec::new();
    let mut moves: Vec<(PathBuf, PathBuf)> = Vec::new();
    for skin in &review.skins {
        let folder = crate::load_folder(&staged.join(&skin.id));
        if folder.manifest.is_none() {
            let why = folder.errors.first().map_or_else(
                || "its skin.toml does not read".to_owned(),
                |e| format!("{}, line {}: {}", e.file, e.line, e.message),
            );
            return Err(Stopped::Refused(why));
        }
        let (id, name, replaces) = if skin.exists && choice == Choice::KeepBoth {
            let (id, name) = beside(&skin.id, &skin.name, &[&skins, &staged])?;
            store::copy_skin(&staged, &skin.id, &id, &name)
                .and_then(|()| fs::remove_dir_all(staged.join(&skin.id)))
                .map_err(|e| failed(&skin.id, e))?;
            out.notices.push(format!(
                "You have a skin with the id {}: this one arrived as {name}.",
                skin.id
            ));
            (id, name, false)
        } else {
            (skin.id.clone(), skin.name.clone(), skin.exists)
        };
        let folder = staged.join(&id);
        if review.kind != Kind::Settings {
            mark_imported(&folder.join("skin.toml")).map_err(|e| failed(&id, e))?;
        }
        // Its Log Scrollers never bring a program to run; the rest wait
        // for the user's approval.
        let layout = folder.join(layout::LAYOUT_FILE);
        if layout.exists() {
            let (mut network, mut many, mut feeds) = (false, false, false);
            let clean = edited(&layout, |doc| {
                keep_log_sources(doc, &["zenith", "eventlog", "file", "folder"]);
                feeds = drop_addresses(doc);
                network = drop_network_paths(doc);
                many = keep_first_of_each_type(doc);
            });
            if feeds {
                out.notices.push(format!(
                    "{name} came with feed addresses: they were left out. Add the ones you want in each Feed Ticker's settings."
                ));
            }
            if network {
                out.notices.push(format!(
                    "{name} pointed at another computer: those Dock items and pictures were left out."
                ));
            }
            if many {
                out.notices.push(format!(
                    "{name} had more widgets of one type than there can be: the rest were left out."
                ));
            }
            match clean {
                Some(clean) => fs::write(&layout, clean),
                None => {
                    out.notices.push(format!(
                        "{name}'s widgets were left out: its layout.toml does not read."
                    ));
                    fs::remove_file(&layout)
                }
            }
            .map_err(|e| failed(&id, e))?;
        }
        // Its backdrop picture, if the pack brought it and it is one.
        let look = folder.join(config::LOOK_FILE);
        if let Some(picture) = picture_of(&look) {
            let from = pictures.join(&picture);
            let to = if !is_picture(&from) {
                if from.exists() {
                    out.notices.push(format!(
                        "{picture} is not a PNG or JPEG picture and was left out."
                    ));
                }
                None
            } else {
                free_name(&wallpapers, &picture, &from)
            };
            match &to {
                Some(name) if !wallpapers.join(name).exists() => {
                    // Two looks may name one picture: it is copied, and
                    // the staging folder goes at the end.
                    moves.push((from, wallpapers.join(name)));
                }
                _ => {}
            }
            if to.as_deref() != Some(picture.as_str()) {
                set_picture(&look, to.as_deref()).map_err(|e| failed(&id, e))?;
            }
        }
        arriving.push((id, name, replaces));
    }
    // Named by what they hold: one that is there already is the same.
    let texts = data.join(TEXTS);
    for (name, _) in &review.files {
        if let Ok(Place::Text(file)) = check_name(name)
            && !texts.join(file).exists()
        {
            moves.push((staging.join(TEXTS).join(file), texts.join(file)));
        }
    }
    // A collection of the same name that says something else is the user's:
    // this one gets a number, in the layouts that came with it too.
    let consoles = data.join(CONSOLES);
    let mut renamed = Vec::new();
    for (name, _) in &review.files {
        let Ok(Place::Console(file)) = check_name(name) else {
            continue;
        };
        let from = staging.join(CONSOLES).join(file);
        let to = free_name(&consoles, file, &from);
        let taken = |to: &String| !moves.iter().any(|(_, at)| *at == consoles.join(to));
        let Some(to) = to.filter(taken) else {
            out.notices
                .push(format!("{file} was left out: that name is taken."));
            continue;
        };
        if to != file {
            renamed.push((
                format!("{USER_CONSOLE}{file}"),
                format!("{USER_CONSOLE}{to}"),
            ));
        }
        moves.push((from, consoles.join(to)));
    }
    if !renamed.is_empty() {
        for (id, ..) in &arriving {
            let layout = staged.join(id).join(layout::LAYOUT_FILE);
            let new = edited(&layout, |doc| {
                each_settings(doc, &mut |settings| {
                    let now = settings.get(CONSOLE_SETTING).and_then(|c| c.as_str());
                    let to = renamed.iter().find(|(from, _)| Some(from.as_str()) == now);
                    if let Some((_, to)) = to {
                        settings.insert(CONSOLE_SETTING, toml_edit::value(to));
                    }
                    let list = settings.get_mut(CONSOLE_LIST);
                    for one in list
                        .and_then(|l| l.as_array_mut())
                        .into_iter()
                        .flat_map(|l| l.iter_mut())
                    {
                        let now = one.as_str().unwrap_or_default();
                        let id = now.trim_start_matches(CONSOLE_OFF);
                        if let Some((_, to)) = renamed.iter().find(|(from, _)| from == id) {
                            *one = format!("{}{to}", &now[..now.len() - id.len()]).into();
                        }
                    }
                });
            });
            if let Some(new) = new {
                fs::write(&layout, new).map_err(|e| failed(id, e))?;
            }
        }
    }
    let config_file = data.join(config::CONFIG_FILE);
    let new_config = staging.join(config::CONFIG_FILE);
    let takes_config = review.config && choice == Choice::Replace;
    if takes_config {
        config::load(&new_config).map_err(|e| Stopped::Refused(format!("the pack's {e}")))?;
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(Stopped::Cancelled);
    }

    // From here the data folder changes.
    let before = data.join(session::SESSION_FOLDER).join(BEFORE_FOLDER);
    clear(&before).map_err(|e| failed("session/before-import could not be emptied", e))?;
    fs::create_dir_all(&skins).map_err(|e| failed(SKINS_FOLDER, e))?;
    let replaced = arriving.iter().filter(|(_, _, replaces)| *replaces);
    let replaced: Vec<String> = replaced.map(|(id, ..)| id.clone()).collect();
    if !replaced.is_empty() {
        let file = data.join(approvals::FILE);
        // A file that does not read allows nothing as it is.
        if let Ok(mut allowed) = Approvals::load(&file) {
            let had = allowed.clone();
            replaced.iter().for_each(|id| allowed.remove(id));
            if allowed != had {
                allowed
                    .save(&file)
                    .map_err(|e| failed(approvals::FILE, e))?;
            }
        }
        replacing(&replaced);
    }
    let partly = |out: &Imported, what: &str, e: io::Error| {
        let arrived: Vec<&str> = out.skins.iter().map(|(_, name)| name.as_str()).collect();
        Stopped::Refused(format!(
            "{what}: {e}. Arrived before that: {}.",
            if arrived.is_empty() {
                "nothing".to_owned()
            } else {
                arrived.join(", ")
            }
        ))
    };
    for (id, name, replaces) in arriving {
        if replaces {
            let kept = before.join(SKINS_FOLDER);
            fs::create_dir_all(&kept)
                .and_then(|()| fs::rename(skins.join(&id), kept.join(&id)))
                .map_err(|e| partly(&out, &id, e))?;
        }
        fs::rename(staged.join(&id), skins.join(&id)).map_err(|e| partly(&out, &id, e))?;
        out.skins.push((id, name));
    }
    for (from, to) in moves {
        if !to.exists() {
            let folder = to.parent().unwrap_or(data);
            fs::create_dir_all(folder)
                .and_then(|()| fs::copy(&from, &to).map(drop))
                .map_err(|e| partly(&out, "a picture or a text", e))?;
        }
    }
    if takes_config {
        if config_file.is_file() {
            fs::create_dir_all(&before)
                .and_then(|()| fs::copy(&config_file, before.join(config::CONFIG_FILE)).map(drop))
                .map_err(|e| partly(&out, config::CONFIG_FILE, e))?;
        }
        fs::rename(&new_config, &config_file).map_err(|e| partly(&out, config::CONFIG_FILE, e))?;
        out.config = true;
    }
    Ok(out)
}

/// What to export.
pub struct ExportFrom<'a> {
    /// The data folder.
    pub data: &'a Path,
    pub kind: Kind,
    /// The skin's id, for the kinds that carry one.
    pub skin: Option<&'a str>,
    /// Carry the backdrop pictures the looks name.
    pub picture: bool,
    /// Keep the paths outside the data folder a layout names.
    pub paths: bool,
    /// This version, for the manifest.
    pub app: &'a str,
    /// The local date and time, for the manifest: `2026-12-26 14:03`.
    pub created: &'a str,
    /// The date and time for the file's name: `2026-12-26-140312`.
    pub stamp: &'a str,
}

/// What an export wrote.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exported {
    pub file: PathBuf,
    /// Files it did not carry, and why.
    pub left_out: Vec<String>,
}

/// The entries of a pack being written.
struct Writing {
    zip: ZipWriter<File>,
    entries: usize,
    total: u64,
    left_out: Vec<String>,
}

impl Writing {
    /// Adds `bytes` as `name`, if an import would take it.
    fn add(&mut self, name: &str, bytes: &[u8]) -> io::Result<()> {
        if let Err(why) = check_name(name) {
            self.left_out.push(why);
            return Ok(());
        }
        if bytes.len() as u64 > limit_of(name) {
            self.left_out
                .push(format!("{name}: it is larger than a pack allows"));
            return Ok(());
        }
        self.entries += 1;
        self.total += bytes.len() as u64;
        if self.entries > MAX_ENTRIES || self.total > MAX_TOTAL {
            return Err(io::Error::other(
                "there is more here than one pack may carry",
            ));
        }
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        self.zip
            .start_file(name, options)
            .map_err(io::Error::other)?;
        self.zip.write_all(bytes)
    }

    /// Adds the regular file `file` as `name`; a link or a folder is not
    /// one and is skipped.
    fn add_file(&mut self, name: &str, file: &Path) -> io::Result<()> {
        let Ok(meta) = fs::symlink_metadata(file) else {
            return Ok(());
        };
        if !meta.is_file() {
            return Ok(());
        }
        if meta.len() > limit_of(name) {
            self.left_out
                .push(format!("{name}: it is larger than a pack allows"));
            return Ok(());
        }
        self.add(name, &fs::read(file)?)
    }

    /// Adds every regular file under `folder` as `name/…`, in the order
    /// of their names.
    fn add_tree(&mut self, name: &str, folder: &Path, depth: usize) -> io::Result<()> {
        let Ok(entries) = fs::read_dir(folder) else {
            return Ok(());
        };
        let mut names: Vec<String> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        for file in names {
            let (path, entry) = (folder.join(&file), format!("{name}/{file}"));
            match fs::symlink_metadata(&path) {
                Ok(meta) if meta.is_dir() && depth > 0 => {
                    self.add_tree(&entry, &path, depth - 1)?
                }
                Ok(meta) if meta.is_file() => self.add_file(&entry, &path)?,
                _ => {}
            }
        }
        Ok(())
    }
}

/// The TOML file `file` with `change` made to it, or `None` if it is not
/// there, is too large or does not read.
fn edited(file: &Path, change: impl FnOnce(&mut toml_edit::DocumentMut)) -> Option<String> {
    let meta = fs::symlink_metadata(file).ok()?;
    if !meta.is_file() || meta.len() > MAX_TOML {
        return None;
    }
    let mut doc: toml_edit::DocumentMut = fs::read_to_string(file).ok()?.parse().ok()?;
    change(&mut doc);
    Some(doc.to_string())
}

/// Leaves out of a layout the log sources that `keep` says no to, by their
/// `kind` (docs/specs/log-scroller.md §7). Anything of a kind it does not
/// know is one of them.
fn keep_log_sources(doc: &mut toml_edit::DocumentMut, keep: &[&str]) {
    let Some(instances) = doc
        .get_mut("instance")
        .and_then(toml_edit::Item::as_array_of_tables_mut)
    else {
        return;
    };
    for instance in instances.iter_mut() {
        let Some(settings) = instance
            .get_mut("settings")
            .and_then(toml_edit::Item::as_table_like_mut)
        else {
            continue;
        };
        let kept = |kind: Option<&str>| kind.is_some_and(|kind| keep.contains(&kind));
        match settings.get_mut("sources") {
            Some(toml_edit::Item::Value(toml_edit::Value::Array(list))) => {
                list.retain(|source| {
                    let table = source.as_inline_table();
                    kept(table.and_then(|t| t.get("kind")).and_then(|k| k.as_str()))
                });
            }
            Some(toml_edit::Item::ArrayOfTables(list)) => {
                list.retain(|table| kept(table.get("kind").and_then(|k| k.as_str())));
            }
            Some(_) => {
                settings.remove("sources");
            }
            None => {}
        }
    }
}

/// Calls `f` with each widget's own settings in a layout.
fn each_settings(doc: &mut toml_edit::DocumentMut, f: &mut dyn FnMut(&mut dyn TableLike)) {
    let instances = doc
        .get_mut("instance")
        .and_then(toml_edit::Item::as_array_of_tables_mut);
    for instance in instances.into_iter().flat_map(|list| list.iter_mut()) {
        let settings = instance.get_mut("settings");
        if let Some(settings) = settings.and_then(toml_edit::Item::as_table_like_mut) {
            f(settings);
        }
    }
}

/// Leaves out of a layout the files and folders its Code Scrollers play,
/// and where each stopped, which names one.
fn drop_code_paths(doc: &mut toml_edit::DocumentMut) {
    each_settings(doc, &mut |settings| {
        settings.remove("place");
        let source = settings.get("source").and_then(|s| s.as_table_like());
        if source.is_some_and(|source| source.contains_key("path")) {
            settings.remove("source");
        }
    });
}

/// Takes `[privacy] manual_location` out of a `config.toml`.
fn drop_manual_location(doc: &mut toml_edit::DocumentMut) {
    if let Some(privacy) = doc
        .get_mut("privacy")
        .and_then(toml_edit::Item::as_table_like_mut)
    {
        privacy.remove("manual_location");
    }
}

/// The setting that holds the name of an instance's own place
/// (docs/specs/weather.md §3).
const PLACE_NAME: &str = "place_name";

/// Leaves out of a layout every place on the earth, which may be where the
/// user lives, whatever a skin calls the setting that holds it.
fn drop_places(doc: &mut toml_edit::DocumentMut) {
    each_settings(doc, &mut |settings| {
        let is_place = |item: &toml_edit::Item| {
            item.as_str()
                .is_some_and(|text| zenith_core::place::parse(text).is_some())
        };
        let places: Vec<String> = settings
            .iter()
            .filter(|(_, item)| is_place(item))
            .map(|(key, _)| key.to_owned())
            .collect();
        // What such a place is called says as much.
        if !places.is_empty() {
            settings.remove(PLACE_NAME);
        }
        for key in places {
            settings.remove(&key);
        }
    });
}

/// Leaves out of a layout every feed's address: one may hold a private
/// token, and one a pack brought would be asked without the user having
/// chosen it. Whether any was there.
fn drop_addresses(doc: &mut toml_edit::DocumentMut) -> bool {
    let mut any = false;
    each_settings(doc, &mut |settings| {
        let is_address =
            |item: &toml_edit::Item| item.as_str().is_some_and(zenith_core::widget::is_address);
        let addresses: Vec<String> = settings
            .iter()
            .filter(|(_, item)| is_address(item))
            .map(|(key, _)| key.to_owned())
            .collect();
        any |= !addresses.is_empty();
        for key in addresses {
            settings.remove(&key);
        }
    });
    any
}

/// Whether `path` is on another computer, or a device: Windows signs in
/// there with the user's name as soon as it looks.
fn is_network(path: &str) -> bool {
    let path = path.trim_start();
    let path = path.strip_prefix("shell:").unwrap_or(path);
    path.starts_with(['\\', '/']) && path[1..].starts_with(['\\', '/'])
}

/// Leaves out of a layout what would be looked for on another computer
/// before the user was asked anything: a dock's items and a widget's
/// picture. Whether there was any.
fn drop_network_paths(doc: &mut toml_edit::DocumentMut) -> bool {
    let mut any = false;
    each_settings(doc, &mut |settings| {
        let away = |item: &dyn TableLike| {
            item.iter()
                .any(|(_, value)| value.as_str().is_some_and(is_network))
        };
        match settings.get_mut("items") {
            Some(toml_edit::Item::Value(toml_edit::Value::Array(list))) => {
                let had = list.len();
                list.retain(|item| item.as_inline_table().is_none_or(|item| !away(item)));
                any |= list.len() < had;
            }
            Some(toml_edit::Item::ArrayOfTables(list)) => {
                let had = list.len();
                list.retain(|item| !away(item));
                any |= list.len() < had;
            }
            _ => {}
        }
    });
    let instances = doc
        .get_mut("instance")
        .and_then(toml_edit::Item::as_array_of_tables_mut);
    for instance in instances.into_iter().flat_map(|list| list.iter_mut()) {
        for key in USER_PATHS {
            let path = instance.get(key).and_then(|path| path.as_str());
            if path.is_some_and(is_network) {
                instance.remove(key);
                any = true;
            }
        }
    }
    any
}

/// Leaves in a layout as many widgets of each type as the user could have
/// added. Whether there were more.
fn keep_first_of_each_type(doc: &mut toml_edit::DocumentMut) -> bool {
    let instances = doc
        .get_mut("instance")
        .and_then(toml_edit::Item::as_array_of_tables_mut);
    let Some(instances) = instances else {
        return false;
    };
    let had = instances.len();
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    instances.retain(|instance| {
        let of = instance.get("type").and_then(|of| of.as_str());
        let of = of.unwrap_or_default();
        let count = seen.entry(of.to_owned()).or_default();
        *count += 1;
        *count <= zenith_core::ipc::most_of(of)
    });
    instances.len() < had
}

/// The pasted texts a layout's Code Scrollers play.
fn texts_of(doc: &mut toml_edit::DocumentMut) -> BTreeSet<String> {
    let mut texts = BTreeSet::new();
    each_settings(doc, &mut |settings| {
        let source = settings.get("source").and_then(|s| s.as_table_like());
        let file = source.and_then(|s| s.get("file")).and_then(|f| f.as_str());
        texts.extend(file.filter(|file| is_text(file)).map(str::to_owned));
    });
    texts
}

/// The user's collections a layout's Console Runners play, for a list all
/// in `folder` but those that are off in it.
fn consoles_of(doc: &mut toml_edit::DocumentMut, folder: &Path) -> BTreeSet<String> {
    let mut consoles = BTreeSet::new();
    each_settings(doc, &mut |settings| {
        let text = |key: &str| settings.get(key).and_then(|c| c.as_str());
        let file = text(CONSOLE_SETTING).and_then(|now| now.strip_prefix(USER_CONSOLE));
        consoles.extend(file.filter(|file| is_console(file)).map(str::to_owned));
        if text("plays") != Some("list") || text("from") == Some("built-in") {
            return;
        }
        let list = settings.get(CONSOLE_LIST).and_then(|l| l.as_array());
        let off: Vec<&str> = list
            .into_iter()
            .flatten()
            .filter_map(|one| one.as_str()?.strip_prefix(CONSOLE_OFF))
            .filter_map(|id| id.strip_prefix(USER_CONSOLE))
            .collect();
        let files = fs::read_dir(folder).into_iter().flatten().flatten();
        consoles.extend(
            files
                .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
                .filter_map(|entry| entry.file_name().into_string().ok())
                .filter(|file| is_console(file) && !off.contains(&file.as_str())),
        );
    });
    consoles
}

/// Removes every key of [`USER_PATHS`] from `item` and the tables in it.
fn drop_user_paths(item: &mut toml_edit::Item) {
    if let Some(list) = item.as_array_of_tables_mut() {
        for table in list.iter_mut() {
            for key in USER_PATHS {
                table.remove(key);
            }
            for (_, child) in table.iter_mut() {
                drop_user_paths(child);
            }
        }
    } else if let Some(table) = item.as_table_like_mut() {
        for key in USER_PATHS {
            table.remove(key);
        }
        for (_, child) in table.iter_mut() {
            drop_user_paths(child);
        }
    }
}

/// Writes the pack `from` describes to `exports/` in the data folder
/// (§4.2), beside itself and renamed when whole, so a failure leaves no
/// half-made file.
pub fn export(from: &ExportFrom<'_>) -> io::Result<Exported> {
    let refused = |why: String| io::Error::new(io::ErrorKind::InvalidInput, why);
    let skins = from.data.join(SKINS_FOLDER);
    let ids: Vec<String> = match (from.kind, from.skin) {
        (Kind::Settings, _) => {
            let mut ids: Vec<String> = fs::read_dir(&skins)
                .map(|entries| {
                    entries
                        .filter_map(Result::ok)
                        .map(|entry| entry.file_name().to_string_lossy().into_owned())
                        .collect()
                })
                .unwrap_or_default();
            ids.retain(|id| {
                is_id(id)
                    && id != BUILT_IN_ID
                    && fs::symlink_metadata(skins.join(id).join("skin.toml"))
                        .is_ok_and(|meta| meta.is_file())
            });
            ids.sort();
            ids
        }
        (_, Some(id)) if is_id(id) && id != BUILT_IN_ID && skins.join(id).is_dir() => {
            vec![id.to_owned()]
        }
        _ => return Err(refused("Choose a skin of your own to export.".into())),
    };
    if ids.is_empty() {
        return Err(refused(
            "There is no skin of your own to export yet.".into(),
        ));
    }
    let exports = from.data.join("exports");
    fs::create_dir_all(&exports)?;
    let base = match from.kind {
        Kind::Settings => "settings".to_owned(),
        _ => ids[0].clone(),
    };
    let mut done = exports.join(format!("{base}-{}.{EXTENSION}", from.stamp));
    let mut n = 2;
    while done.exists() {
        done = exports.join(format!("{base}-{}-{n}.{EXTENSION}", from.stamp));
        n += 1;
    }
    let part = done.with_extension(format!("{EXTENSION}.part"));
    let written = write_pack(&part, from, &ids).and_then(|left_out| {
        fs::rename(&part, &done)?;
        Ok(left_out)
    });
    match written {
        Ok(left_out) => Ok(Exported {
            file: done,
            left_out,
        }),
        Err(e) => {
            let _ = fs::remove_file(&part);
            Err(e)
        }
    }
}

fn write_pack(part: &Path, from: &ExportFrom<'_>, ids: &[String]) -> io::Result<Vec<String>> {
    let mut pack = Writing {
        zip: ZipWriter::new(File::create(part)?),
        entries: 0,
        total: 0,
        left_out: Vec::new(),
    };
    let manifest = format!(
        "[pack]\nformat = {FORMAT}\nkind = {}\napp = {}\ncreated = {}\n",
        toml_edit::Value::from(from.kind.as_str()),
        toml_edit::Value::from(from.app),
        toml_edit::Value::from(from.created),
    );
    pack.add(MANIFEST, manifest.as_bytes())?;
    let mut pictures = BTreeSet::new();
    let mut texts = BTreeSet::new();
    let mut consoles = BTreeSet::new();
    for id in ids {
        let folder = from.data.join(SKINS_FOLDER).join(id);
        let name = |rest: &str| format!("{SKINS_FOLDER}/{id}/{rest}");
        // Whether it is imported is the importer's to say.
        let manifest = edited(&folder.join("skin.toml"), |doc| {
            if let Some(skin) = doc
                .get_mut("skin")
                .and_then(toml_edit::Item::as_table_like_mut)
            {
                skin.remove("imported");
            }
        })
        .ok_or_else(|| io::Error::other(format!("{id}: its skin.toml does not read")))?;
        pack.add(&name("skin.toml"), manifest.as_bytes())?;
        let look_file = folder.join(config::LOOK_FILE);
        if from.picture {
            pictures.extend(picture_of(&look_file));
        }
        let look = edited(&look_file, |doc| {
            if !from.picture
                && let Some(table) = doc
                    .get_mut("appearance")
                    .and_then(toml_edit::Item::as_table_like_mut)
            {
                table.remove("backdrop_picture");
            }
        });
        if let Some(look) = look {
            pack.add(&name(config::LOOK_FILE), look.as_bytes())?;
        }
        if from.kind != Kind::Skin {
            let layout = edited(&folder.join(layout::LAYOUT_FILE), |doc| {
                if !from.paths {
                    drop_user_paths(doc.as_item_mut());
                    keep_log_sources(doc, &["zenith"]);
                    drop_code_paths(doc);
                    // An empty list: the dock must not fill itself anew.
                    each_settings(doc, &mut |settings| {
                        if settings.contains_key("items") {
                            settings.insert("items", toml_edit::value(toml_edit::Array::new()));
                        }
                    });
                    drop_places(doc);
                    drop_addresses(doc);
                }
                texts.append(&mut texts_of(doc));
                consoles.append(&mut consoles_of(doc, &from.data.join(CONSOLES)));
            });
            if let Some(layout) = layout {
                pack.add(&name(layout::LAYOUT_FILE), layout.as_bytes())?;
            }
        }
        for sub in ["widgets", "scripts", "assets"] {
            pack.add_tree(&name(sub), &folder.join(sub), MAX_DEPTH)?;
        }
    }
    for picture in pictures {
        pack.add_file(
            &format!("{}/{picture}", config::WALLPAPERS),
            &from.data.join(config::WALLPAPERS).join(&picture),
        )?;
    }
    for text in texts {
        pack.add_file(
            &format!("{TEXTS}/{text}"),
            &from.data.join(TEXTS).join(&text),
        )?;
    }
    for console in consoles {
        pack.add_file(
            &format!("{CONSOLES}/{console}"),
            &from.data.join(CONSOLES).join(&console),
        )?;
    }
    if from.kind == Kind::Settings {
        let file = from.data.join(config::CONFIG_FILE);
        // Where the user is stays at home unless it was asked for
        // (docs/specs/location.md §7).
        let without_place = (!from.paths)
            .then(|| edited(&file, drop_manual_location))
            .flatten();
        match without_place {
            Some(text) => pack.add(config::CONFIG_FILE, text.as_bytes())?,
            None if from.paths => pack.add_file(config::CONFIG_FILE, &file)?,
            // It could not be read to take the place out: it stays out whole.
            None if file.is_file() => pack.left_out.push(format!(
                "{}: it could not be read, so it was left out",
                config::CONFIG_FILE
            )),
            None => {}
        }
    }
    pack.zip.finish().map_err(io::Error::other)?;
    Ok(pack.left_out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let data = std::env::temp_dir().join(format!("zenith-pack-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&data);
        fs::create_dir_all(&data).expect("made");
        data
    }

    const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3];

    /// A data folder with the skin "mine": a look that names a backdrop
    /// picture, a layout on a second monitor with a picture of the
    /// user's, a widget fed by a script, and an asset.
    fn home(name: &str) -> PathBuf {
        let data = scratch(name);
        let skin = data.join(SKINS_FOLDER).join("mine");
        for sub in ["widgets", "scripts", "assets/notes"] {
            fs::create_dir_all(skin.join(sub)).expect("made");
        }
        let write = |file: &str, text: &str| fs::write(skin.join(file), text).expect("written");
        write(
            "skin.toml",
            "[skin]\nformat = 1\nid = \"mine\"\nname = \"Mine\"\n\n[[provider]]\nid = \"up\"\nscript = \"scripts/up.rhai\"\ninterval = \"1s\"\n",
        );
        write(
            "look.toml",
            "[appearance]\nopacity = 70\nbackdrop_picture = \"wallpapers/pic.png\"\n",
        );
        write(
            "layout.toml",
            "[[instance]]\nid = \"up#1\"\ntype = \"mine/up\"\nmonitor = 1\npos = [\"50%\", \"50%\"]\nbackground = \"image\"\nbackground_image = 'D:\\Pictures\\nebula.png'\n",
        );
        write(
            "widgets/up.widget.toml",
            "[widget]\nname = \"Up\"\ndescription = \"Uptime\"\nsize = [200, 80]\n\n[[source]]\ntype = \"mine/up\"\ninterval = \"1s\"\n\n[[element]]\ntype = \"text\"\nformat = \"Up {}\"\nbind = \"mine.up.seconds\"\n",
        );
        write("scripts/up.rhai", "#{ seconds: uptime_seconds() }");
        write("assets/notes/hello.txt", "hello");
        // Not what a skin uses: left at home.
        write("assets/tool.exe", "MZ");
        fs::create_dir_all(data.join(config::WALLPAPERS)).expect("made");
        fs::write(data.join(config::WALLPAPERS).join("pic.png"), PNG).expect("written");
        fs::write(
            data.join(config::CONFIG_FILE),
            "[skin]\ncurrent = \"mine\"\n",
        )
        .expect("written");
        data
    }

    fn exported(data: &Path, kind: Kind, picture: bool, paths: bool) -> Exported {
        export(&ExportFrom {
            data,
            kind,
            skin: Some("mine"),
            picture,
            paths,
            app: "0.0.0",
            created: "2026-12-26 14:03",
            stamp: "2026-12-26-140312",
        })
        .expect("exported")
    }

    fn go() -> AtomicBool {
        AtomicBool::new(false)
    }

    /// A zip with one entry named `name`, and a manifest.
    fn zip_with(folder: &Path, name: &str, bytes: &[u8]) -> PathBuf {
        let file = folder.join("made.zdpack");
        let mut zip = ZipWriter::new(File::create(&file).expect("made"));
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        zip.start_file(MANIFEST, options).expect("started");
        zip.write_all(b"[pack]\nformat = 1\nkind = \"skin\"\n")
            .expect("written");
        zip.start_file(name, options).expect("started");
        zip.write_all(bytes).expect("written");
        zip.finish().expect("finished");
        file
    }

    #[test]
    fn a_name_is_placed_or_refused() {
        assert_eq!(check_name("manifest.toml"), Ok(Place::Manifest));
        assert_eq!(check_name("config.toml"), Ok(Place::Config));
        assert_eq!(
            check_name("wallpapers/a.PNG"),
            Ok(Place::Wallpaper("a.PNG"))
        );
        assert_eq!(
            check_name("widgets/0123456789abcdef.txt"),
            Ok(Place::Text("0123456789abcdef.txt"))
        );
        assert_eq!(
            check_name("consoles/My Show 2.toml"),
            Ok(Place::Console("My Show 2.toml"))
        );
        for bad in [
            "widgets/a.txt",
            "widgets/0123456789abcdef.exe",
            "consoles/a.txt",
            "consoles/sub/a.toml",
            "consoles/../a.toml",
            "consoles/con.toml",
            "consoles/.toml",
        ] {
            assert!(check_name(bad).is_err(), "{bad}");
        }
        assert_eq!(
            check_name("skins/mine/assets/fonts/a.ttf"),
            Ok(Place::Skin {
                id: "mine",
                rest: "assets/fonts/a.ttf"
            })
        );
        assert_eq!(
            check_name("skins/mine/skin.toml"),
            Ok(Place::Skin {
                id: "mine",
                rest: "skin.toml"
            })
        );
        for bad in [
            // Out of the folder.
            "../evil.toml",
            "skins/mine/../../evil.toml",
            "skins/mine/assets/../../../evil.toml",
            "/evil.toml",
            "C:/evil.toml",
            "skins\\mine\\skin.toml",
            "skins/mine//skin.toml",
            "skins/mine/./skin.toml",
            // Devices, whatever follows the first dot and in any case.
            "skins/mine/assets/NUL.txt",
            "skins/mine/assets/con.tar.txt",
            "skins/mine/assets/Com1.png",
            "skins/mine/assets/lpt9.txt",
            "skins/aux/skin.toml",
            // Names Windows changes.
            "skins/mine/assets/a.txt.",
            "skins/mine/assets/a .txt/b.txt ",
            "skins/mine/assets/a\u{0}.txt",
            "skins/mine/assets/a?.txt",
            // Not what a skin uses, or not where a pack has it.
            "skins/mine/assets/tool.exe",
            "skins/mine/assets/run.bat",
            "skins/mine/assets/noextension",
            "skins/mine/assets/.toml",
            "skins/mine/other.toml",
            "skins/mine/widgets",
            "skins/Mine/skin.toml",
            "skins/zenith-nova/skin.toml",
            "approvals.toml",
            "session/state.toml",
            "wallpapers/a.toml",
            "wallpapers/deep/a.png",
            "skins/mine/assets/1/2/3/4/5/6/a.txt",
            "",
        ] {
            assert!(check_name(bad).is_err(), "{bad:?} must be refused");
        }
        assert!(check_name(&format!("skins/mine/assets/{}.txt", "a".repeat(200))).is_err());
    }

    #[test]
    fn a_pack_that_names_a_file_outside_is_refused_and_nothing_lands() {
        let data = scratch("slip");
        let inside = data.join("data");
        fs::create_dir_all(&inside).expect("made");
        for name in [
            "../evil.toml",
            "skins/mine/../../../evil.toml",
            "skins/mine/assets/NUL.txt",
        ] {
            let pack = zip_with(&data, name, b"x = 1\n");
            assert!(
                inspect(&pack, &inside.join(SKINS_FOLDER)).is_err(),
                "{name}"
            );
            let stopped = import(&pack, &inside, Choice::Replace, &go()).expect_err("refused");
            assert!(matches!(stopped, Stopped::Refused(_)), "{name}");
        }
        // Where nothing landed: beside the data folder, in it, above it.
        assert!(!data.join("evil.toml").exists());
        assert!(!inside.join("evil.toml").exists());
        assert!(!inside.join(SKINS_FOLDER).exists());
        assert!(
            !inside
                .join(session::SESSION_FOLDER)
                .join(IMPORT_FOLDER)
                .exists()
        );
        fs::remove_dir_all(&data).expect("removed");
    }

    /// Every kind of log source, written both ways TOML allows.
    const LOGS: &str = r#"
[[instance]]
id = "log-scroller#1"
type = "zenith-nova/log-scroller"
[instance.settings]
sources = [
    { kind = "zenith" }, { kind = "file", path = 'D:\web.log' },
    { kind = "command", command = "calc" }, { kind = "new-kind" }, "text",
]

[[instance]]
id = "log-scroller#2"
type = "zenith-nova/log-scroller"
[[instance.settings.sources]]
kind = "eventlog"
channel = "System"
[[instance.settings.sources]]
kind = "wsl"
path = "/a"
[[instance.settings.sources]]
kind = "ssh"
host = "web"
path = "/a"

[[instance]]
id = "log-scroller#3"
type = "zenith-nova/log-scroller"
settings = { sources = { kind = "command", command = "calc" } }
"#;

    #[test]
    fn a_pack_never_brings_a_log_source_that_starts_a_program() {
        let from = home("logs-from");
        let file = from
            .join(SKINS_FOLDER)
            .join("mine")
            .join(layout::LAYOUT_FILE);
        fs::write(&file, LOGS).expect("written");
        let kinds = |file: &Path| -> Vec<String> {
            let text = fs::read_to_string(file).expect("read");
            [
                "zenith", "file", "folder", "eventlog", "wsl", "ssh", "command", "new-kind",
            ]
            .into_iter()
            .filter(|kind| text.contains(&format!("kind = \"{kind}\"")))
            .map(str::to_owned)
            .collect()
        };
        for (paths, wanted) in [
            (false, &["zenith"][..]),
            (true, &["zenith", "file", "eventlog"]),
        ] {
            // Even one that was exported with everything in it.
            let pack = exported(&from, Kind::SkinLayout, false, paths);
            let to = scratch("logs-to");
            import(&pack.file, &to, Choice::Replace, &go()).expect("imported");
            let arrived = to.join(SKINS_FOLDER).join("mine").join(layout::LAYOUT_FILE);
            assert_eq!(kinds(&arrived), wanted);
            assert!(!fs::read_to_string(&arrived).expect("read").contains("calc"));
            // The one exported from is as it was.
            assert_eq!(fs::read_to_string(&file).expect("read"), LOGS);
            fs::remove_file(&pack.file).expect("removed");
            fs::remove_dir_all(&to).expect("removed");
        }
        fs::remove_dir_all(&from).expect("removed");
    }

    #[test]
    fn a_pack_brings_a_pasted_text_but_not_the_file_a_code_scroller_plays() {
        let from = home("code-from");
        let text = "0123456789abcdef.txt";
        fs::create_dir_all(from.join(TEXTS)).expect("made");
        fs::write(from.join(TEXTS).join(text), "fn a() {}").expect("written");
        let layout = format!(
            "[[instance]]\nid = \"code-scroller#1\"\n\
             settings = {{ start = \"resume\", place = {{ file = 'C:\\me\\a.rs', byte = 1 }}, \
             source = {{ kind = \"file\", path = 'C:\\me\\a.rs' }} }}\n\
             [[instance]]\nid = \"code-scroller#2\"\n\
             [instance.settings]\nsource = {{ kind = \"text\", file = \"{text}\" }}\n\
             [[instance]]\nid = \"code-scroller#3\"\n\
             [instance.settings]\nsource = {{ kind = \"text\", file = \"../config.toml\" }}\n"
        );
        let file = from
            .join(SKINS_FOLDER)
            .join("mine")
            .join(layout::LAYOUT_FILE);
        fs::write(&file, layout).expect("written");
        for paths in [false, true] {
            let pack = exported(&from, Kind::SkinLayout, false, paths);
            let to = scratch("code-to");
            import(&pack.file, &to, Choice::Replace, &go()).expect("imported");
            let arrived = to.join(SKINS_FOLDER).join("mine").join(layout::LAYOUT_FILE);
            let arrived = fs::read_to_string(arrived).expect("read");
            assert_eq!(arrived.contains("a.rs"), paths, "{arrived}");
            assert!(arrived.contains(text) && arrived.contains("resume"));
            let landed: Vec<_> = fs::read_dir(to.join(TEXTS))
                .expect("made")
                .map(|entry| entry.expect("read").file_name())
                .collect();
            assert_eq!(landed, [text]);
            let landed = to.join(TEXTS).join(text);
            assert_eq!(fs::read_to_string(&landed).expect("read"), "fn a() {}");
            // One that is there already is left as it is.
            fs::write(&landed, "mine").expect("written");
            import(&pack.file, &to, Choice::Replace, &go()).expect("imported");
            assert_eq!(fs::read_to_string(&landed).expect("read"), "mine");
            fs::remove_file(&pack.file).expect("removed");
            fs::remove_dir_all(&to).expect("removed");
        }
        fs::remove_dir_all(&from).expect("removed");
    }

    #[test]
    fn a_pack_brings_the_users_collection_and_never_writes_over_one() {
        let from = home("console-from");
        fs::create_dir_all(from.join(CONSOLES)).expect("made");
        for name in ["show.toml", "other.toml"] {
            fs::write(from.join(CONSOLES).join(name), name).expect("written");
        }
        let layout = "[[instance]]\nid = \"console-runner#1\"\n\
             settings = { collection = \"user:show.toml\" }\n\
             [[instance]]\nid = \"console-runner#2\"\n\
             settings = { collection = \"user:../config.toml\" }\n\
             [[instance]]\nid = \"console-runner#3\"\n\
             settings = { collection = \"vault\" }\n";
        let mine = Path::new(SKINS_FOLDER).join("mine");
        fs::write(from.join(&mine).join(layout::LAYOUT_FILE), layout).expect("written");
        let pack = exported(&from, Kind::SkinLayout, false, false);
        let to = scratch("console-to");
        let landed = || {
            let mut names: Vec<_> = fs::read_dir(to.join(CONSOLES))
                .expect("made")
                .map(|entry| entry.expect("read").file_name())
                .collect();
            names.sort();
            names
        };
        // Only what a widget plays, and once however often it comes.
        for _ in 0..2 {
            import(&pack.file, &to, Choice::Replace, &go()).expect("imported");
            assert_eq!(landed(), ["show.toml"]);
        }
        // The user's own of that name stays, and the widget plays the other.
        fs::write(to.join(CONSOLES).join("show.toml"), "mine").expect("written");
        import(&pack.file, &to, Choice::Replace, &go()).expect("imported");
        assert_eq!(landed(), ["show-2.toml", "show.toml"]);
        let text = |file: &str| fs::read_to_string(to.join(CONSOLES).join(file)).expect("read");
        assert_eq!(
            (text("show.toml"), text("show-2.toml")),
            ("mine".into(), "show.toml".into())
        );
        let arrived = fs::read_to_string(to.join(&mine).join(layout::LAYOUT_FILE)).expect("read");
        assert!(arrived.contains("user:show-2.toml"), "{arrived}");
        assert!(arrived.contains("\"vault\""), "{arrived}");
        for folder in [from, to] {
            fs::remove_dir_all(folder).expect("removed");
        }
    }

    #[test]
    fn a_pack_brings_what_a_list_plays() {
        let from = home("playlist-from");
        fs::create_dir_all(from.join(CONSOLES)).expect("made");
        for name in ["on.toml", "off.toml", "unnamed.toml", "no.txt"] {
            fs::write(from.join(CONSOLES).join(name), name).expect("written");
        }
        let mine = Path::new(SKINS_FOLDER).join("mine");
        let layout = from.join(&mine).join(layout::LAYOUT_FILE);
        let plays = |kind: &str| {
            let text = format!(
                "[[instance]]\nid = \"console-runner#1\"\n\
                 settings = {{ plays = \"list\", from = \"{kind}\", \
                 playlist = [\"user:on.toml\", \"-vault\", \"-user:off.toml\"] }}\n"
            );
            fs::write(&layout, text).expect("written");
            exported(&from, Kind::SkinLayout, false, false)
        };
        let to = scratch("playlist-to");
        import(&plays("built-in").file, &to, Choice::Replace, &go()).expect("imported");
        assert!(!to.join(CONSOLES).join("on.toml").exists());
        // The user's own of that name stays, and the list has the other.
        fs::create_dir_all(to.join(CONSOLES)).expect("made");
        fs::write(to.join(CONSOLES).join("on.toml"), "mine").expect("written");
        import(&plays("both").file, &to, Choice::Replace, &go()).expect("imported");
        let mut landed: Vec<_> = fs::read_dir(to.join(CONSOLES))
            .expect("made")
            .map(|entry| entry.expect("read").file_name())
            .collect();
        landed.sort();
        assert_eq!(landed, ["on-2.toml", "on.toml", "unnamed.toml"]);
        let arrived = fs::read_to_string(to.join(&mine).join(layout::LAYOUT_FILE)).expect("read");
        for id in ["\"user:on-2.toml\"", "\"-vault\"", "\"-user:off.toml\""] {
            assert!(arrived.contains(id), "{arrived}");
        }
        for folder in [from, to] {
            fs::remove_dir_all(folder).expect("removed");
        }
    }

    #[test]
    fn a_pack_brings_a_docks_items_only_with_the_paths() {
        let from = home("dock-from");
        let file = from
            .join(SKINS_FOLDER)
            .join("mine")
            .join(layout::LAYOUT_FILE);
        let layout = "[[instance]]\nid = \"dock#1\"\n\
             [instance.settings]\nedge = \"left\"\n\
             items = [{ kind = \"app\", target = 'C:\\me\\a.exe' }]\n";
        fs::write(&file, layout).expect("written");
        for paths in [false, true] {
            let pack = exported(&from, Kind::SkinLayout, false, paths);
            let to = scratch("dock-to");
            import(&pack.file, &to, Choice::Replace, &go()).expect("imported");
            let arrived = to.join(SKINS_FOLDER).join("mine").join(layout::LAYOUT_FILE);
            let arrived = fs::read_to_string(arrived).expect("read");
            assert_eq!(arrived.contains("a.exe"), paths, "{arrived}");
            // There, if empty: a dock with none fills itself.
            assert!(arrived.contains("items") && arrived.contains("left"));
            fs::remove_file(&pack.file).expect("removed");
            fs::remove_dir_all(&to).expect("removed");
        }
        fs::remove_dir_all(&from).expect("removed");
    }

    #[test]
    fn an_entry_too_large_and_a_pack_of_another_shape_are_refused() {
        let data = scratch("large");
        let skins = data.join(SKINS_FOLDER);
        let big = vec![b'#'; MAX_TOML as usize + 1];
        let pack = zip_with(&data, "skins/mine/skin.toml", &big);
        let why = inspect(&pack, &skins).expect_err("refused");
        assert!(why.contains("larger than a pack allows"), "{why}");
        assert!(matches!(
            import(&pack, &data, Choice::Replace, &go()),
            Err(Stopped::Refused(_))
        ));
        assert!(!skins.exists());
        // No skin at all; a skin whose skin.toml says another id; not a zip.
        let pack = zip_with(&data, "wallpapers/a.png", PNG);
        assert!(
            inspect(&pack, &skins)
                .expect_err("refused")
                .contains("no skin")
        );
        let pack = zip_with(
            &data,
            "skins/mine/skin.toml",
            b"[skin]\nformat = 1\nid = \"other\"\nname = \"Other\"\n",
        );
        assert!(inspect(&pack, &skins).is_err());
        let pack = zip_with(&data, "config.toml", b"");
        assert!(inspect(&pack, &skins).is_err());
        fs::write(data.join("not.zdpack"), "hello").expect("written");
        assert!(inspect(&data.join("not.zdpack"), &skins).is_err());
        fs::remove_dir_all(&data).expect("removed");
    }

    #[test]
    fn a_skin_with_its_layout_arrives_in_a_fresh_folder_without_what_is_personal() {
        let from = home("trip-from");
        let pack = exported(&from, Kind::SkinLayout, false, false);
        assert_eq!(
            pack.file,
            from.join("exports").join("mine-2026-12-26-140312.zdpack")
        );
        assert_eq!(pack.left_out.len(), 1, "{:?}", pack.left_out);
        assert!(pack.left_out[0].contains("tool.exe"));
        assert!(
            !from
                .join("exports")
                .join("mine-2026-12-26-140312.zdpack.part")
                .exists()
        );

        let to = scratch("trip-to");
        let review = inspect(&pack.file, &to.join(SKINS_FOLDER)).expect("reads");
        assert_eq!(review.kind, Kind::SkinLayout);
        assert_eq!(
            (review.app.as_str(), review.created.as_str()),
            ("0.0.0", "2026-12-26 14:03")
        );
        assert_eq!(review.skins.len(), 1);
        assert_eq!(
            (review.skins[0].id.as_str(), review.skins[0].name.as_str()),
            ("mine", "Mine")
        );
        assert!(review.skins[0].asks.scripts && !review.skins[0].exists && !review.config);
        let names: Vec<&str> = review.files.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(
            names,
            [
                "manifest.toml",
                "skins/mine/skin.toml",
                "skins/mine/look.toml",
                "skins/mine/layout.toml",
                "skins/mine/widgets/up.widget.toml",
                "skins/mine/scripts/up.rhai",
                "skins/mine/assets/notes/hello.txt",
            ]
        );
        // Reading it wrote nothing.
        assert!(!to.join(SKINS_FOLDER).exists());

        let got = import(&pack.file, &to, Choice::Replace, &go()).expect("imported");
        assert_eq!(got.skins, [("mine".to_owned(), "Mine".to_owned())]);
        assert!(!got.config);
        // Where it landed.
        let skin = to.join(SKINS_FOLDER).join("mine");
        for file in names.iter().skip(1) {
            assert!(to.join(file).is_file(), "{file}");
        }
        assert_eq!(
            fs::read_to_string(skin.join("assets/notes/hello.txt")).expect("read"),
            "hello"
        );
        assert!(
            !to.join(session::SESSION_FOLDER)
                .join(IMPORT_FOLDER)
                .exists()
        );
        assert!(!to.join(config::WALLPAPERS).exists());
        assert!(!to.join(config::CONFIG_FILE).exists());
        // Read-only, and loads with its script and its widget.
        assert!(store::is_imported(&to.join(SKINS_FOLDER), "mine"));
        assert!(!store::is_imported(&from.join(SKINS_FOLDER), "mine"));
        let folder = crate::load_folder(&skin);
        assert!(folder.errors.is_empty(), "{:?}", folder.errors);
        assert_eq!((folder.widgets.len(), folder.scripts.len()), (1, 1));
        // What is personal stayed home.
        assert_eq!(picture_of(&skin.join(config::LOOK_FILE)), None);
        let look = config::load(&skin.join(config::LOOK_FILE)).expect("reads");
        assert_eq!(look.backdrop_picture, None);
        let layout = layout::load(&skin.join(layout::LAYOUT_FILE))
            .expect("reads")
            .expect("is there");
        assert_eq!(layout.instances.len(), 1);
        assert_eq!(layout.instances[0].background_image, None);
        // It was on a second monitor; here there is one, and it is on it.
        let placed = &layout.instances[0];
        assert_eq!((placed.monitor, placed.pos), (1, (50.0, 50.0)));
        let one = [zenith_core::snap::Rect {
            left: 0,
            top: 0,
            right: 1280,
            bottom: 720,
        }];
        assert_eq!(layout::place(placed.monitor, placed.pos, &one), (640, 360));
        fs::remove_dir_all(&from).expect("removed");
        fs::remove_dir_all(&to).expect("removed");
    }

    #[test]
    fn a_skin_only_pack_has_no_layout_and_ticked_things_travel() {
        let from = home("ticked");
        let pack = exported(&from, Kind::Skin, true, true);
        let to = scratch("ticked-to");
        let review = inspect(&pack.file, &to.join(SKINS_FOLDER)).expect("reads");
        assert!(
            review
                .files
                .iter()
                .all(|(name, _)| !name.ends_with("layout.toml"))
        );
        assert!(
            review
                .files
                .iter()
                .any(|(name, _)| name == "wallpapers/pic.png")
        );
        import(&pack.file, &to, Choice::Replace, &go()).expect("imported");
        assert_eq!(fs::read(to.join("wallpapers/pic.png")).expect("read"), PNG);
        assert_eq!(
            picture_of(&to.join("skins/mine/look.toml")).as_deref(),
            Some("pic.png")
        );
        // With the layout and the paths kept, the path's text travels.
        let pack = exported(&from, Kind::SkinLayout, false, true);
        let to2 = scratch("ticked-to2");
        import(&pack.file, &to2, Choice::Replace, &go()).expect("imported");
        let layout = layout::load(&to2.join("skins/mine/layout.toml"))
            .expect("reads")
            .expect("is there");
        assert_eq!(
            layout.instances[0].background_image.as_deref(),
            Some(r"D:\Pictures\nebula.png")
        );
        for folder in [from, to, to2] {
            fs::remove_dir_all(folder).expect("removed");
        }
    }

    #[test]
    fn a_cancelled_import_leaves_nothing_behind() {
        let from = home("cancel-from");
        let pack = exported(&from, Kind::SkinLayout, true, false);
        let to = scratch("cancel-to");
        let cancel = AtomicBool::new(true);
        assert_eq!(
            import(&pack.file, &to, Choice::Replace, &cancel),
            Err(Stopped::Cancelled)
        );
        assert!(!to.join(SKINS_FOLDER).exists());
        assert!(!to.join(config::WALLPAPERS).exists());
        assert!(
            !to.join(session::SESSION_FOLDER)
                .join(IMPORT_FOLDER)
                .exists()
        );
        // Extracted whole, then cancelled before anything moved.
        let staging = to.join(session::SESSION_FOLDER).join(IMPORT_FOLDER);
        let (review, mut archive) = open(&pack.file, &to.join(SKINS_FOLDER)).expect("reads");
        extract(&mut archive, &staging, &go()).expect("extracted");
        assert!(staging.join("skins/mine/skin.toml").is_file());
        assert_eq!(
            settle(&review, &to, &staging, Choice::Replace, &cancel, &|_| {}),
            Err(Stopped::Cancelled)
        );
        assert!(!to.join(SKINS_FOLDER).exists());
        assert!(!to.join(config::WALLPAPERS).exists());
        fs::remove_dir_all(&from).expect("removed");
        fs::remove_dir_all(&to).expect("removed");
    }

    #[test]
    fn a_skin_the_user_has_is_replaced_or_kept_beside_the_new_one() {
        let from = home("same-from");
        let pack = exported(&from, Kind::SkinLayout, false, false);
        let to = home("same-to");
        fs::write(to.join("skins/mine/mark.txt"), "mine").expect("written");
        assert!(
            inspect(&pack.file, &to.join(SKINS_FOLDER))
                .expect("reads")
                .skins[0]
                .exists
        );

        let got = import(&pack.file, &to, Choice::KeepBoth, &go()).expect("imported");
        assert_eq!(got.skins, [("mine-2".to_owned(), "Mine 2".to_owned())]);
        assert_eq!(got.notices.len(), 1);
        assert!(to.join("skins/mine/mark.txt").is_file());
        // The copy names itself everywhere it named the other.
        let beside = crate::load_folder(&to.join("skins/mine-2"));
        assert!(beside.errors.is_empty(), "{:?}", beside.errors);
        assert_eq!(beside.scripts[0].name, "mine-2/up");
        let layout = fs::read_to_string(to.join("skins/mine-2/layout.toml")).expect("read");
        assert!(layout.contains("type = \"mine-2/up\""), "{layout}");
        assert!(store::is_imported(&to.join(SKINS_FOLDER), "mine-2"));

        let got = import(&pack.file, &to, Choice::Replace, &go()).expect("imported");
        assert_eq!(got.skins, [("mine".to_owned(), "Mine".to_owned())]);
        assert!(!to.join("skins/mine/mark.txt").exists());
        assert!(store::is_imported(&to.join(SKINS_FOLDER), "mine"));
        // What was replaced is kept until the next import.
        let before = to.join(session::SESSION_FOLDER).join(BEFORE_FOLDER);
        assert!(before.join("skins/mine/mark.txt").is_file());
        // The user's config.toml is never a skin pack's to touch.
        assert_eq!(
            fs::read_to_string(to.join(config::CONFIG_FILE)).expect("read"),
            "[skin]\ncurrent = \"mine\"\n"
        );
        fs::remove_dir_all(&from).expect("removed");
        fs::remove_dir_all(&to).expect("removed");
    }

    #[test]
    fn a_backup_merges_or_restores_and_never_carries_approvals() {
        let from = home("backup-from");
        fs::write(from.join(approvals::FILE), "[skin.mine]\nscripts = true\n").expect("written");
        let pack = export(&ExportFrom {
            data: &from,
            kind: Kind::Settings,
            skin: None,
            picture: true,
            paths: false,
            app: "0.0.0",
            created: "2026-12-26 14:03",
            stamp: "s",
        })
        .expect("exported");
        assert_eq!(pack.file, from.join("exports").join("settings-s.zdpack"));
        let to = scratch("backup-to");
        fs::write(
            to.join(config::CONFIG_FILE),
            "[skin]\ncurrent = \"zenith-nova\"\n",
        )
        .expect("written");
        let review = inspect(&pack.file, &to.join(SKINS_FOLDER)).expect("reads");
        assert!(review.config && review.kind == Kind::Settings);
        assert!(
            review
                .files
                .iter()
                .all(|(name, _)| !name.contains("approvals"))
        );

        // Merge: the skins and pictures, not config.toml.
        let got = import(&pack.file, &to, Choice::KeepBoth, &go()).expect("imported");
        assert!(!got.config);
        assert!(to.join("skins/mine/skin.toml").is_file());
        assert!(to.join("wallpapers/pic.png").is_file());
        assert!(!to.join(approvals::FILE).exists());
        // A backup's skins are the user's own, as they were.
        assert!(!store::is_imported(&to.join(SKINS_FOLDER), "mine"));
        assert_eq!(
            fs::read_to_string(to.join(config::CONFIG_FILE)).expect("read"),
            "[skin]\ncurrent = \"zenith-nova\"\n"
        );

        // Replace: config.toml too, with the one before kept.
        let got = import(&pack.file, &to, Choice::Replace, &go()).expect("imported");
        assert!(got.config);
        assert_eq!(
            fs::read_to_string(to.join(config::CONFIG_FILE)).expect("read"),
            "[skin]\ncurrent = \"mine\"\n"
        );
        let before = to.join(session::SESSION_FOLDER).join(BEFORE_FOLDER);
        assert_eq!(
            fs::read_to_string(before.join(config::CONFIG_FILE)).expect("read"),
            "[skin]\ncurrent = \"zenith-nova\"\n"
        );
        assert!(before.join("skins/mine/skin.toml").is_file());
        // The same picture is there once.
        assert!(!to.join("wallpapers/pic-2.png").exists());
        fs::remove_dir_all(&from).expect("removed");
        fs::remove_dir_all(&to).expect("removed");
    }

    #[test]
    fn a_pack_brings_nothing_on_another_computer_and_no_more_of_a_type_than_there_can_be() {
        let from = home("network-from");
        let file = from
            .join(SKINS_FOLDER)
            .join("mine")
            .join(layout::LAYOUT_FILE);
        let mut layout = r#"[[instance]]
id = "dock#1"
type = "zenith-nova/dock"
background_image = '\\evil\s\a.png'
[instance.settings]
items = [
  { kind = "app", target = 'C:\me\good.exe' },
  { kind = "app", target = '\\evil\s\a.exe' },
  { kind = "file", target = '//evil/s/b.txt' },
  { kind = "folder", target = '\/evil/s' },
  { kind = "command", target = 'shell:\\evil\s' },
  { kind = "app", target = 'C:\me\c.exe', folder = '\\evil\s' },
]
"#
        .to_owned();
        for n in 1..=7 {
            layout += &format!("[[instance]]\nid = \"clock#{n}\"\ntype = \"zenith-nova/clock\"\n");
        }
        for n in 1..=16 {
            layout += &format!("[[instance]]\nid = \"w#{n}\"\ntype = \"zenith-nova/wireframe\"\n");
        }
        fs::write(&file, layout).expect("written");
        let pack = exported(&from, Kind::SkinLayout, false, true);
        let to = scratch("network-to");
        let done = import(&pack.file, &to, Choice::Replace, &go()).expect("imported");
        assert_eq!(done.notices.len(), 2, "{:?}", done.notices);
        let arrived = to.join(SKINS_FOLDER).join("mine").join(layout::LAYOUT_FILE);
        let arrived = fs::read_to_string(arrived).expect("read");
        assert!(!arrived.contains("evil"), "{arrived}");
        assert!(arrived.contains("good.exe"), "{arrived}");
        assert_eq!(arrived.matches("zenith-nova/clock").count(), 5);
        assert_eq!(arrived.matches("zenith-nova/wireframe").count(), 15);
        fs::remove_file(&pack.file).expect("removed");
        fs::remove_dir_all(&to).expect("removed");
        fs::remove_dir_all(&from).expect("removed");
    }

    #[test]
    fn a_place_goes_into_a_pack_only_when_asked() {
        let from = home("place-from");
        let file = from.join("skins/mine/layout.toml");
        let mut layout = fs::read_to_string(&file).expect("reads");
        layout.push_str(
            "[instance.settings]\ncoordinates = \"2.9228° N, 101.6572° E\"\nplace_name = \"Putrajaya\"\ntitle = \"Home\"\nfeed_1 = \"https://news.example/rss?token=secret\"\n",
        );
        fs::write(&file, layout).expect("written");
        for paths in [false, true] {
            let pack = exported(&from, Kind::SkinLayout, false, paths);
            let mut zip =
                zip::ZipArchive::new(File::open(&pack.file).expect("there")).expect("zip");
            let mut entry = zip.by_name("skins/mine/layout.toml").expect("a layout");
            let mut packed = String::new();
            entry.read_to_string(&mut packed).expect("reads");
            assert_eq!(packed.contains("2.9228"), paths);
            assert_eq!(packed.contains("Putrajaya"), paths);
            // A feed's address may hold a token of the user's.
            assert_eq!(packed.contains("news.example"), paths);
            assert!(packed.contains("Home"));
        }
    }

    #[test]
    fn the_place_the_user_set_goes_into_a_backup_only_when_asked() {
        let from = home("my-place-from");
        fs::write(
            from.join(config::CONFIG_FILE),
            "[skin]\ncurrent = \"mine\"\n\n[privacy]\nlocation = \"manual\"\nmanual_location = { name = \"Putrajaya\", lat = 2.9228, lon = 101.6572 }\n\n[snap]\ngrid = false\n",
        )
        .expect("written");
        for paths in [false, true] {
            let pack = exported(&from, Kind::Settings, false, paths);
            let mut zip =
                zip::ZipArchive::new(File::open(&pack.file).expect("there")).expect("zip");
            let mut entry = zip.by_name(config::CONFIG_FILE).expect("a config");
            let mut packed = String::new();
            entry.read_to_string(&mut packed).expect("reads");
            assert_eq!(packed.contains("2.9228"), paths, "{packed}");
            assert_eq!(packed.contains("Putrajaya"), paths, "{packed}");
            assert!(packed.contains("location = \"manual\""), "{packed}");
            assert!(packed.contains("grid = false"), "{packed}");
            drop(entry);
            drop(zip);
            fs::remove_file(&pack.file).expect("removed");
        }
        fs::remove_dir_all(&from).expect("removed");
    }

    #[test]
    fn a_replaced_skin_loses_what_it_was_allowed_before_it_is_replaced() {
        let from = home("allowed-from");
        let pack = exported(&from, Kind::SkinLayout, false, false);
        let to = home("allowed-to");
        let file = to.join(approvals::FILE);
        let scripts = approvals::Grants {
            scripts: true,
            ..approvals::Grants::default()
        };
        let mut allowed = Approvals::default();
        allowed.set("mine", scripts.clone());
        allowed.set("other", scripts.clone());
        allowed.save(&file).expect("saved");
        let has = |id: &str| {
            let allowed = Approvals::load(&file).expect("reads");
            allowed.granted(id, &scripts).scripts
        };
        // Beside it, both keep what they have, and the new one has nothing.
        import(&pack.file, &to, Choice::KeepBoth, &go()).expect("imported");
        assert_eq!(
            [has("mine"), has("other"), has("mine-2")],
            [true, true, false]
        );
        fs::write(to.join("skins/mine/mark.txt"), "mine").expect("written");
        let told = std::cell::RefCell::new(Vec::new());
        import_telling(&pack.file, &to, Choice::Replace, &go(), &|ids| {
            assert!(to.join("skins/mine/mark.txt").exists(), "told too late");
            assert!(!has("mine"));
            told.borrow_mut().extend(ids.to_vec());
        })
        .expect("imported");
        assert_eq!(told.into_inner(), ["mine"]);
        assert_eq!([has("mine"), has("other")], [false, true]);
        fs::remove_file(&pack.file).expect("removed");
        fs::remove_dir_all(&to).expect("removed");
        fs::remove_dir_all(&from).expect("removed");
    }
}
