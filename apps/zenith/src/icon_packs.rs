//! Icon packs (docs/specs/dock.md §4.16): folders of pictures named after
//! apps, in `iconpacks/`. A pack is someone else's: its files are only read
//! as pictures, within limits, and links in it are not followed.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, sync_channel};
use std::time::{Duration, Instant};

use zenith_platform_win::image::{self, Decoded};
use zenith_render::svg;

/// Where they are, in the data folder.
pub const FOLDER: &str = "iconpacks";
/// The most packs offered.
const MAX_PACKS: usize = 60;
/// The most files of a pack looked at, and how deep in it.
const MAX_FILES: usize = 20_000;
const MAX_DEPTH: usize = 4;
/// The largest file of one.
const MAX_BYTES: u64 = 4 * 1024 * 1024;
/// How long what is in a pack is taken to be as it was.
const FRESH: Duration = Duration::from_secs(10);
/// The longest an SVG is waited for.
const PATIENCE: Duration = Duration::from_secs(3);

/// An SVG was not done in time. It can't be stopped, so no other is begun.
static GAVE_UP: AtomicBool = AtomicBool::new(false);

/// The packs under `data`, by name.
pub fn names(data: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(data.join(FOLDER))
        .into_iter()
        .flatten()
        .flatten()
        // Not true of a link.
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect();
    names.sort_by_cached_key(|name| name.to_lowercase());
    names.truncate(MAX_PACKS);
    names
}

/// `name` as two are compared: "Visual Studio Code" is `visual-studio-code`.
fn plain(name: &str) -> String {
    let kept = name.chars().filter(|c| c.is_alphanumeric());
    kept.flat_map(char::to_lowercase).collect()
}

/// The files of a pack by their plain names.
type Index = HashMap<String, PathBuf>;

/// What is in the packs that are used.
#[derive(Default)]
pub struct Packs(HashMap<String, (Instant, Index)>);

impl Packs {
    /// The file of the pack `pack` for what goes by one of `called`, the
    /// first of them that has one.
    pub fn find(&mut self, data: &Path, pack: &str, called: &[String]) -> Option<PathBuf> {
        let known = self.0.get(pack);
        if known.is_none_or(|(read, _)| read.elapsed() > FRESH) {
            // A name from elsewhere is no way out of the folder.
            let there = names(data).iter().any(|name| name == pack);
            let files = if there {
                index(&data.join(FOLDER).join(pack))
            } else {
                Index::new()
            };
            self.0.insert(pack.to_owned(), (Instant::now(), files));
        }
        let (_, files) = self.0.get(pack)?;
        let mut names = called.iter().map(|name| plain(name));
        names.find_map(|name| files.get(&name)).cloned()
    }
}

/// The pictures in `pack`: of several for one app an SVG, or else the
/// largest file.
fn index(pack: &Path) -> Index {
    let mut best: HashMap<String, ((bool, u64), PathBuf)> = HashMap::new();
    let mut folders = vec![(pack.to_owned(), 1)];
    let mut left = MAX_FILES;
    while let Some((folder, depth)) = folders.pop() {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            if left == 0 {
                tracing::warn!(target: "render", "an icon pack has more than {MAX_FILES} files: the rest are left out");
                folders.clear();
                break;
            }
            left -= 1;
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if kind.is_dir() && depth < MAX_DEPTH {
                folders.push((path, depth + 1));
                continue;
            }
            let ends = path.extension().map(|e| e.to_ascii_lowercase());
            let vector = ends.as_deref().is_some_and(|e| e == "svg");
            let picture = vector || ends.is_some_and(|e| e == "png" || e == "ico");
            let len = entry.metadata().map_or(0, |m| m.len());
            if !kind.is_file() || !picture || len == 0 || len > MAX_BYTES {
                continue;
            }
            let name = plain(&path.file_stem().unwrap_or_default().to_string_lossy());
            // By path where all else is the same: always the same one.
            let better = |(than, at): &((bool, u64), PathBuf)| {
                (vector, len) > *than || ((vector, len) == *than && path < *at)
            };
            if !name.is_empty() && best.get(&name).is_none_or(better) {
                best.insert(name, ((vector, len), path));
            }
        }
    }
    best.into_iter()
        .map(|(name, (_, path))| (name, path))
        .collect()
}

/// Whether `file` is one by its name.
pub fn is_svg(file: &Path) -> bool {
    file.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("svg"))
}

/// The picture in `file`, an SVG `side` pixels square.
pub fn picture(file: &Path, side: u32) -> Result<Decoded, String> {
    let len = std::fs::metadata(file).map_err(|e| e.to_string())?.len();
    if len > MAX_BYTES {
        return Err("it is too large".into());
    }
    let bytes = std::fs::read(file).map_err(|e| e.to_string())?;
    if !is_svg(file) {
        return image::decode_bytes(&bytes).map_err(|e| e.to_string());
    }
    if GAVE_UP.load(Ordering::Relaxed) {
        return Err("one before it took too long".into());
    }
    // Beside this thread: it may never end, or panic.
    let (tx, rx) = sync_channel(1);
    std::thread::Builder::new()
        .name("svg".into())
        .spawn(move || {
            let _ = tx.send(svg::draw(&bytes, side));
        })
        .map_err(|e| e.to_string())?;
    let rgba = rx.recv_timeout(PATIENCE).map_err(|e| match e {
        RecvTimeoutError::Timeout => {
            GAVE_UP.store(true, Ordering::Relaxed);
            "it took too long; no SVG is drawn until Zenith starts again".to_owned()
        }
        RecvTimeoutError::Disconnected => "it can't be drawn".to_owned(),
    })??;
    Ok(Decoded {
        width: side,
        height: side,
        rgba,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8"><rect width="8" height="8" fill="#00ff00"/></svg>"##;

    fn packs(name: &str) -> PathBuf {
        let data = std::env::temp_dir().join(format!("zenith-packs-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        let pack = data.join(FOLDER).join("Nice Icons");
        std::fs::create_dir_all(pack.join("apps/64")).unwrap();
        std::fs::write(pack.join("apps/64/visual-studio-code.svg"), SVG).unwrap();
        std::fs::write(pack.join("apps/Visual Studio Code.png"), vec![0; 5000]).unwrap();
        std::fs::write(pack.join("chrome.png"), b"small").unwrap();
        std::fs::write(pack.join("apps/Chrome.png"), b"the larger one").unwrap();
        std::fs::write(pack.join("readme.txt"), b"hello").unwrap();
        std::fs::write(data.join("secret.png"), b"not in a pack").unwrap();
        data
    }

    fn find(data: &Path, pack: &str, called: &[&str]) -> Option<PathBuf> {
        let called: Vec<String> = called.iter().map(|c| (*c).to_owned()).collect();
        Packs::default().find(data, pack, &called)
    }

    #[test]
    fn an_app_is_found_by_its_name_however_that_is_written() {
        let data = packs("find");
        let pack = data.join(FOLDER).join("Nice Icons");
        assert_eq!(names(&data), ["Nice Icons"]);
        let found = |called: &[&str]| find(&data, "Nice Icons", called);
        // An SVG goes before a picture, the larger file before the smaller.
        let code = pack.join("apps").join("64").join("visual-studio-code.svg");
        assert_eq!(found(&["Visual Studio Code"]), Some(code.clone()));
        assert_eq!(found(&["Nothing", "visual_studio.code"]), Some(code));
        assert_eq!(
            found(&["CHROME"]),
            Some(pack.join("apps").join("Chrome.png"))
        );
        assert_eq!(found(&["readme"]), None);
        assert_eq!(found(&["", "--"]), None);
        std::fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn a_pack_is_only_a_folder_of_the_packs() {
        let data = packs("out");
        for pack in ["..", "", "Nice Icons/..", "Nice Icons/apps", "Other"] {
            assert_eq!(find(&data, pack, &["secret", "chrome"]), None, "{pack}");
        }
        std::fs::remove_dir_all(data).unwrap();
    }

    #[test]
    fn a_file_is_read_as_the_picture_it_is() {
        let data = packs("read");
        let pack = data.join(FOLDER).join("Nice Icons");
        let code = picture(&pack.join("apps/64/visual-studio-code.svg"), 16).unwrap();
        assert_eq!((code.width, code.height), (16, 16));
        assert_eq!(code.rgba[..4], [0, 255, 0, 255]);
        // Its first bytes say it is none.
        assert!(picture(&pack.join("chrome.png"), 16).is_err());
        let large = pack.join("large.png");
        let file = std::fs::File::create(&large).unwrap();
        file.set_len(MAX_BYTES + 1).unwrap();
        drop(file);
        assert_eq!(picture(&large, 16).unwrap_err(), "it is too large");
        assert_eq!(find(&data, "Nice Icons", &["large"]), None);
        std::fs::remove_dir_all(data).unwrap();
    }
}
