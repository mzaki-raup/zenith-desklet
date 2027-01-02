//! What the updater trusts and how it swaps the exe (DESIGN §10,
//! docs/specs/updater.md §4 to §6). No network and no Windows code: the
//! bytes come from `zenith-providers::update`, and the files are plain
//! renames, which Windows allows on an exe that is running.

use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use minisign_verify::{PublicKey, Signature};
pub use semver::Version;
use sha2::{Digest, Sha256};

/// `product` in a manifest of ours.
pub const PRODUCT: &str = "ZenithDesklet";
/// The manifest's name for the bare exe.
pub const ASSET: &str = "windows-x64";
/// The most a manifest, a signature and an exe may be.
pub const MAX_MANIFEST: u64 = 64 * 1024;
pub const MAX_SIGNATURE: u64 = 4 * 1024;
pub const MAX_EXE: u64 = 256 * 1024 * 1024;
/// The folder in the data folder a download is kept in.
pub const FOLDER: &str = "update";

const STAGED: &str = "staged.txt";
const FAILED: &str = "failed.txt";

/// Why a release, or a file of one, is not used. The sentences are shown
/// to the user and logged.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum Refused {
    #[error("the key in this copy of Zenith cannot be read")]
    Key,
    #[error("the release is not signed by Zenith's key")]
    Signature,
    #[error("the release's manifest cannot be used: {0}")]
    Manifest(String),
    #[error("the download is {got} bytes, and the release says {want}")]
    Size { got: u64, want: u64 },
    #[error("the download is not the file the release names: its SHA-256 is different")]
    Hash,
    #[error("{0}")]
    Io(String),
}

impl From<io::Error> for Refused {
    fn from(e: io::Error) -> Self {
        Self::Io(e.to_string())
    }
}

/// A release's manifest, every field checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub version: Version,
    /// `stable` or `beta`.
    pub channel: String,
    /// The release's page.
    pub notes_url: String,
    /// A copy older than this cannot update in place.
    pub min_supported: Version,
    /// Where the exe is, how large, and its SHA-256 in lower-case hex.
    pub url: String,
    pub size: u64,
    pub sha256: String,
}

/// The manifest in `body`, if `signature` over it is by `key` (the text of a
/// minisign public key file) and every field is one that can be used. The
/// signature is checked first: nothing of an unsigned manifest is read.
pub fn read(body: &[u8], signature: &str, key: &str) -> Result<Manifest, Refused> {
    let key = PublicKey::decode(key.trim()).map_err(|_| Refused::Key)?;
    let signature = Signature::decode(signature).map_err(|_| Refused::Signature)?;
    key.verify(body, &signature, false)
        .map_err(|_| Refused::Signature)?;
    parse(body).map_err(Refused::Manifest)
}

fn parse(body: &[u8]) -> Result<Manifest, String> {
    let json: serde_json::Value =
        serde_json::from_slice(body).map_err(|_| "it is not JSON".to_owned())?;
    let text = |name: &str| {
        let found = json.get(name).and_then(|v| v.as_str());
        found.ok_or_else(|| format!("it has no {name}"))
    };
    let version = |name: &str| {
        Version::parse(text(name)?).map_err(|_| format!("its {name} is not a version"))
    };
    if json.get("schema").and_then(|v| v.as_u64()) != Some(1) {
        return Err("its schema is not 1".into());
    }
    if text("product")? != PRODUCT {
        return Err("it is for another product".into());
    }
    let asset = json.get("assets").and_then(|a| a.get(ASSET));
    let asset = asset.ok_or_else(|| format!("it has no {ASSET} asset"))?;
    let of_asset = |name: &str| asset.get(name).and_then(|v| v.as_str());
    let size = asset.get("size").and_then(|v| v.as_u64());
    let size = size
        .filter(|s| (1..=MAX_EXE).contains(s))
        .ok_or("the size of its exe is not one an exe has")?;
    let sha256 = of_asset("sha256")
        .filter(|h| h.len() == 64 && h.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
        .ok_or("the SHA-256 of its exe is not one")?;
    let url = of_asset("url").ok_or("its exe has no address")?;
    let channel = text("channel")?;
    if !matches!(channel, "stable" | "beta") {
        return Err("its channel is neither stable nor beta".into());
    }
    Ok(Manifest {
        version: version("version")?,
        channel: channel.to_owned(),
        notes_url: text("notes_url")?.to_owned(),
        min_supported: version("min_supported_version")?,
        url: url.to_owned(),
        size,
        sha256: sha256.to_owned(),
    })
}

impl Manifest {
    /// Whether the exe and the release's page are on the forge at `source`,
    /// the repository's address without a slash at its end.
    pub fn is_from(&self, source: &str) -> bool {
        let under = |url: &str| {
            url.strip_prefix(source)
                .is_some_and(|rest| rest.starts_with('/'))
        };
        under(&self.url) && under(&self.notes_url)
    }
}

/// What a manifest means for the copy that read it (updater.md §4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Offer {
    /// Nothing newer, or a beta for a copy on the stable channel.
    UpToDate,
    /// Newer, and it can be installed.
    Update,
    /// Newer, but this copy is too old to update in place.
    ByHand,
    /// Newer, but it was installed here and taken back.
    Failed,
}

/// What `manifest` offers a copy of version `current` that takes betas or
/// not, and that rolled back each of `failed`.
pub fn offer(manifest: &Manifest, current: &Version, betas: bool, failed: &[Version]) -> Offer {
    let beta = manifest.channel == "beta" || !manifest.version.pre.is_empty();
    if manifest.version <= *current || (beta && !betas) {
        Offer::UpToDate
    } else if failed.contains(&manifest.version) {
        Offer::Failed
    } else if *current < manifest.min_supported {
        Offer::ByHand
    } else {
        Offer::Update
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// A download that is what its manifest says, kept in the update folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Staged {
    pub version: Version,
    pub file: PathBuf,
    pub size: u64,
    pub sha256: String,
}

/// Keeps `exe`, the download `manifest` names, in the update folder `dir`.
/// A download of another size or hash is refused and nothing is kept.
pub fn stage(dir: &Path, manifest: &Manifest, exe: &[u8]) -> Result<Staged, Refused> {
    let got = exe.len() as u64;
    if got != manifest.size {
        return Err(Refused::Size {
            got,
            want: manifest.size,
        });
    }
    if hex(&Sha256::digest(exe)) != manifest.sha256 {
        return Err(Refused::Hash);
    }
    clear(dir);
    fs::create_dir_all(dir)?;
    let file = dir.join(format!("{PRODUCT}-{}.exe", manifest.version));
    let part = file.with_extension("part");
    fs::write(&part, exe)?;
    fs::rename(&part, &file)?;
    let record = format!("{}\n{}\n{}\n", manifest.version, got, manifest.sha256);
    fs::write(dir.join(STAGED), record)?;
    Ok(Staged {
        version: manifest.version.clone(),
        file,
        size: got,
        sha256: manifest.sha256.clone(),
    })
}

/// The download kept in `dir`, if there is one.
pub fn staged(dir: &Path) -> Option<Staged> {
    let record = fs::read_to_string(dir.join(STAGED)).ok()?;
    let mut lines = record.lines();
    let version = Version::parse(lines.next()?).ok()?;
    let size = lines.next()?.parse().ok()?;
    let sha256 = lines.next()?.to_owned();
    let file = dir.join(format!("{PRODUCT}-{version}.exe"));
    file.is_file().then_some(Staged {
        version,
        file,
        size,
        sha256,
    })
}

/// Whether the kept file is still the one that was checked.
fn check(staged: &Staged) -> Result<(), Refused> {
    let mut file = fs::File::open(&staged.file)?;
    let got = file.metadata()?.len();
    if got != staged.size {
        return Err(Refused::Size {
            got,
            want: staged.size,
        });
    }
    let mut hash = Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
    }
    if hex(&hash.finalize()) == staged.sha256 {
        Ok(())
    } else {
        Err(Refused::Hash)
    }
}

/// Removes a kept download and its record.
pub fn clear(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let ours = name.starts_with(PRODUCT) && (name.ends_with(".exe") || name.ends_with(".part"));
        if ours || name == STAGED {
            // One that stays is written over by the next download.
            let _ = fs::remove_file(entry.path());
        }
    }
}

fn beside(exe: &Path, ending: &str) -> PathBuf {
    let mut name = exe.as_os_str().to_owned();
    name.push(ending);
    PathBuf::from(name)
}

/// Where the exe before an update is kept while the new one is on trial.
pub fn old_of(exe: &Path) -> PathBuf {
    beside(exe, ".old")
}

/// Where an exe that was taken back is put until it can be deleted.
pub fn bad_of(exe: &Path) -> PathBuf {
    beside(exe, ".bad")
}

/// Puts the kept download in the place of `exe`, which moves to
/// [`old_of`]. The file is hashed once more first. If the new exe cannot
/// be put in place, the old one is put back.
pub fn swap(exe: &Path, staged: &Staged) -> Result<(), Refused> {
    check(staged)?;
    // Beside the exe first: a data folder may be on another drive, and only
    // a rename on one drive is a single step.
    let new = beside(exe, ".new");
    fs::copy(&staged.file, &new)?;
    let old = old_of(exe);
    // One from an update whose trial was never finished.
    let _ = fs::remove_file(&old);
    if let Err(e) = fs::rename(exe, &old) {
        let _ = fs::remove_file(&new);
        return Err(e.into());
    }
    if let Err(e) = fs::rename(&new, exe) {
        let back = fs::rename(&old, exe);
        let _ = fs::remove_file(&new);
        return Err(match back {
            Ok(()) => e.into(),
            Err(worse) => Refused::Io(format!(
                "{e}; and the old exe could not be put back: {worse}"
            )),
        });
    }
    if let Some(dir) = staged.file.parent() {
        clear(dir);
    }
    Ok(())
}

/// Whether an update is on trial: the exe before it is still kept.
pub fn on_trial(exe: &Path) -> bool {
    old_of(exe).is_file()
}

/// The trial is over: the exe before the update is deleted.
pub fn settle(exe: &Path) -> io::Result<()> {
    fs::remove_file(old_of(exe))
}

/// Takes an update back: `exe` moves to [`bad_of`] and the one before it
/// returns. If that cannot be done, `exe` stays what it is.
pub fn roll_back(exe: &Path) -> io::Result<()> {
    let (old, bad) = (old_of(exe), bad_of(exe));
    if !old.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "the exe before the update is not there",
        ));
    }
    let _ = fs::remove_file(&bad);
    fs::rename(exe, &bad)?;
    fs::rename(&old, exe).inspect_err(|_| {
        let _ = fs::rename(&bad, exe);
    })
}

/// Deletes an exe that was taken back. `Ok(true)` if there was one.
pub fn tidy(exe: &Path) -> io::Result<bool> {
    match fs::remove_file(bad_of(exe)) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

/// The versions that were installed here and taken back.
pub fn failed(dir: &Path) -> Vec<Version> {
    let list = fs::read_to_string(dir.join(FAILED)).unwrap_or_default();
    list.lines()
        .filter_map(|line| Version::parse(line.trim()).ok())
        .collect()
}

/// Adds `version` to the ones that are not offered again.
pub fn add_failed(dir: &Path, version: &Version) -> io::Result<()> {
    let mut all = failed(dir);
    if !all.contains(version) {
        all.push(version.clone());
    }
    fs::create_dir_all(dir)?;
    let text: String = all.iter().map(|v| format!("{v}\n")).collect();
    fs::write(dir.join(FAILED), text)
}

/// The name of the copy of `file` that `version` makes before it changes
/// the file's format.
pub fn backup_of(file: &Path, version: &Version) -> PathBuf {
    beside(file, &format!(".bak-{version}"))
}

/// Puts back each of `files` that `version` made a backup of before it
/// changed it. Gives the ones that were put back.
pub fn restore(files: &[PathBuf], version: &Version) -> Vec<PathBuf> {
    let back = |file: &&PathBuf| {
        let backup = backup_of(file, version);
        backup.is_file() && fs::copy(&backup, file).is_ok()
    };
    files.iter().filter(back).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = include_str!("../tests/fixtures/update/test.pub");
    const OTHER_KEY: &str = include_str!("../tests/fixtures/update/other.pub");
    const MANIFEST: &[u8] = include_bytes!("../tests/fixtures/update/latest.json");
    const SIGNATURE: &str = include_str!("../tests/fixtures/update/latest.json.minisig");
    /// The exe the fixture's manifest names.
    const EXE: &[u8] = b"a new ZenithDesklet.exe, for the tests\n";

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("zenith-update-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn version(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    #[test]
    fn a_signed_manifest_is_read_and_anything_else_is_refused() {
        let manifest = read(MANIFEST, SIGNATURE, KEY).unwrap();
        assert_eq!(manifest.version, version("9.1.0"));
        assert_eq!(manifest.min_supported, version("0.0.0"));
        assert_eq!((manifest.channel.as_str(), manifest.size), ("stable", 39));
        assert!(manifest.is_from("https://forge.example/owner/zenith-desklet"));
        assert!(!manifest.is_from("https://forge.example/owner/zenith"));
        assert!(!manifest.is_from("https://other.example/owner/zenith-desklet"));
        // Signed by another key.
        assert_eq!(
            read(MANIFEST, SIGNATURE, OTHER_KEY),
            Err(Refused::Signature)
        );
        // One byte changed after it was signed.
        let mut changed = MANIFEST.to_vec();
        let at = changed.iter().position(|b| *b == b'9').unwrap();
        changed[at] = b'8';
        assert_eq!(read(&changed, SIGNATURE, KEY), Err(Refused::Signature));
        // No signature, and no key.
        assert_eq!(read(MANIFEST, "", KEY), Err(Refused::Signature));
        assert_eq!(read(MANIFEST, SIGNATURE, "not a key"), Err(Refused::Key));
    }

    #[test]
    fn a_manifest_with_a_field_that_cannot_be_is_not_used() {
        let good = String::from_utf8(MANIFEST.to_vec()).unwrap();
        assert!(parse(good.as_bytes()).is_ok());
        for (from, to) in [
            ("\"schema\": 1", "\"schema\": 2"),
            ("\"ZenithDesklet\"", "\"Another\""),
            ("\"9.1.0\"", "\"nine\""),
            ("\"stable\"", "\"nightly\""),
            ("\"windows-x64\"", "\"linux\""),
            ("\"size\": 39", "\"size\": 0"),
            ("\"size\": 39", "\"size\": 999999999999"),
            ("\"sha256\": \"", "\"sha256\": \"XYZ"),
        ] {
            assert!(good.contains(from), "{from}");
            let bad = good.replacen(from, to, 1);
            assert!(parse(bad.as_bytes()).is_err(), "{to}");
        }
        assert!(parse(b"not json").is_err());
    }

    #[test]
    fn what_is_offered_follows_the_versions_the_channel_and_what_failed() {
        let mut manifest = parse(MANIFEST).unwrap();
        let offer_to = |m: &Manifest, current: &str, betas: bool| {
            offer(m, &version(current), betas, &[version("9.0.5")])
        };
        assert_eq!(offer_to(&manifest, "9.0.0", false), Offer::Update);
        assert_eq!(offer_to(&manifest, "9.1.0", false), Offer::UpToDate);
        assert_eq!(offer_to(&manifest, "9.2.0", false), Offer::UpToDate);
        // A release is newer than its own betas.
        assert_eq!(offer_to(&manifest, "9.1.0-beta.2", true), Offer::Update);
        manifest.min_supported = version("9.0.0");
        assert_eq!(offer_to(&manifest, "8.9.9", false), Offer::ByHand);
        manifest.version = version("9.0.5");
        assert_eq!(offer_to(&manifest, "9.0.0", false), Offer::Failed);
        manifest.version = version("9.2.0-beta.1");
        manifest.channel = "beta".into();
        assert_eq!(offer_to(&manifest, "9.1.0", false), Offer::UpToDate);
        assert_eq!(offer_to(&manifest, "9.1.0", true), Offer::Update);
    }

    #[test]
    fn a_download_is_kept_only_if_it_is_the_file_the_manifest_names() {
        let dir = scratch("stage").join(FOLDER);
        let manifest = parse(MANIFEST).unwrap();
        // A short file, and one of the right size with another content.
        let short = &EXE[..EXE.len() - 1];
        assert_eq!(
            stage(&dir, &manifest, short),
            Err(Refused::Size { got: 38, want: 39 })
        );
        let mut other = EXE.to_vec();
        other[0] = b'A';
        assert_eq!(stage(&dir, &manifest, &other), Err(Refused::Hash));
        assert_eq!(staged(&dir), None);
        assert!(!dir.exists() || fs::read_dir(&dir).unwrap().next().is_none());

        let kept = stage(&dir, &manifest, EXE).unwrap();
        assert_eq!(kept.file, dir.join("ZenithDesklet-9.1.0.exe"));
        assert_eq!(fs::read(&kept.file).unwrap(), EXE);
        assert_eq!(staged(&dir), Some(kept));
        clear(&dir);
        assert_eq!(staged(&dir), None);
        assert!(fs::read_dir(&dir).unwrap().next().is_none());
        fs::remove_dir_all(dir.parent().unwrap()).unwrap();
    }

    #[test]
    fn the_swap_keeps_the_old_exe_and_a_rollback_brings_it_back() {
        let home = scratch("swap");
        let (exe, dir) = (
            home.join("ZenithDesklet.exe"),
            home.join("data").join(FOLDER),
        );
        fs::write(&exe, b"the old exe").unwrap();
        let manifest = parse(MANIFEST).unwrap();
        let kept = stage(&dir, &manifest, EXE).unwrap();
        assert!(!on_trial(&exe));

        swap(&exe, &kept).unwrap();
        assert_eq!(fs::read(&exe).unwrap(), EXE);
        assert_eq!(fs::read(old_of(&exe)).unwrap(), b"the old exe");
        assert_eq!(old_of(&exe), home.join("ZenithDesklet.exe.old"));
        assert!(on_trial(&exe));
        // Nothing of the download is left, and nothing else beside the exe.
        assert_eq!(staged(&dir), None);
        assert_eq!(fs::read_dir(&home).unwrap().count(), 3);

        roll_back(&exe).unwrap();
        assert_eq!(fs::read(&exe).unwrap(), b"the old exe");
        assert_eq!(fs::read(bad_of(&exe)).unwrap(), EXE);
        assert!(!on_trial(&exe));
        assert!(tidy(&exe).unwrap());
        assert!(!tidy(&exe).unwrap());
        // With no exe kept there is nothing to go back to.
        assert!(roll_back(&exe).is_err());
        assert_eq!(fs::read(&exe).unwrap(), b"the old exe");

        // A trial that ends well lets the old exe go.
        let kept = stage(&dir, &manifest, EXE).unwrap();
        swap(&exe, &kept).unwrap();
        settle(&exe).unwrap();
        assert!(!on_trial(&exe));
        assert_eq!(fs::read(&exe).unwrap(), EXE);
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn a_kept_file_that_was_changed_is_not_swapped_in() {
        let home = scratch("changed");
        let (exe, dir) = (home.join("ZenithDesklet.exe"), home.join(FOLDER));
        fs::write(&exe, b"the old exe").unwrap();
        let kept = stage(&dir, &parse(MANIFEST).unwrap(), EXE).unwrap();
        let mut other = EXE.to_vec();
        other[3] = b'X';
        fs::write(&kept.file, &other).unwrap();
        assert_eq!(swap(&exe, &kept), Err(Refused::Hash));
        fs::write(&kept.file, b"short").unwrap();
        assert!(matches!(swap(&exe, &kept), Err(Refused::Size { .. })));
        assert_eq!(fs::read(&exe).unwrap(), b"the old exe");
        assert!(!on_trial(&exe));
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn a_version_that_failed_is_remembered_and_its_backups_are_put_back() {
        let home = scratch("failed");
        let dir = home.join(FOLDER);
        assert!(failed(&dir).is_empty());
        add_failed(&dir, &version("9.1.0")).unwrap();
        add_failed(&dir, &version("9.1.0")).unwrap();
        add_failed(&dir, &version("9.2.0-beta.1")).unwrap();
        assert_eq!(failed(&dir), [version("9.1.0"), version("9.2.0-beta.1")]);

        let (config, layout) = (home.join("config.toml"), home.join("layout.toml"));
        fs::write(&config, "format = 2\n").unwrap();
        fs::write(&layout, "as it was\n").unwrap();
        let backup = backup_of(&config, &version("9.1.0"));
        assert_eq!(backup, home.join("config.toml.bak-9.1.0"));
        fs::write(&backup, "format = 1\n").unwrap();
        let files = [config.clone(), layout.clone()];
        // Another version's backup is not this one's.
        assert!(restore(&files, &version("9.0.0")).is_empty());
        assert_eq!(
            restore(&files, &version("9.1.0")),
            std::slice::from_ref(&config)
        );
        assert_eq!(fs::read_to_string(&config).unwrap(), "format = 1\n");
        assert_eq!(fs::read_to_string(&layout).unwrap(), "as it was\n");
        fs::remove_dir_all(home).unwrap();
    }
}
