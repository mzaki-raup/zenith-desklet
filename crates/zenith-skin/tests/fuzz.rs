//! Fuzzing what reads a stranger's files (DESIGN §16, ADR-038): the TOML
//! loaders, the pack importer and the script sandbox. A seeded mutator
//! changes the seed corpus (`tests/corpus/`, the built-in skin's files and
//! a pack exported here) and each target must answer with a value or an
//! error: never a panic, never a file outside the data folder, never a
//! script that outruns its limits.
//!
//! A short run of each target is an ordinary test, the same inputs every
//! time. The long runs are ignored tests, started by hand:
//!
//! ```text
//! ZENITH_FUZZ_SECONDS=300 cargo test -p zenith-skin --test fuzz -- --ignored
//! ```
//!
//! `ZENITH_FUZZ_SEED` repeats a run. An input that fails is written to the
//! temp folder and named in the failure; it goes into `tests/corpus/found/`
//! and `what_was_found_stays_fixed` before its fix.

use std::cell::Cell;
use std::fs;
use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use zenith_core::value::Value;
use zenith_core::widget::Settings;
use zenith_core::{config, layout};
use zenith_skin::pack::{self, Choice, ExportFrom, Kind, Stopped};
use zenith_skin::script::{self, Script, ScriptHost};
use zenith_skin::store::SKINS_FOLDER;
use zenith_skin::{
    Host, PROVIDERS, SENSITIVE, approvals, built_in_files, load_manifest, load_widget,
};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

const LOOK: &str = include_str!("corpus/look.toml");
const LAYOUT: &str = include_str!("corpus/layout.toml");
const CONFIG: &str = include_str!("corpus/config.toml");
const SKIN: &str = include_str!("corpus/skin.toml");
const WIDGET: &str = include_str!("corpus/up.widget.toml");
const UP: &str = include_str!("corpus/up.rhai");
const SERIES: &str = include_str!("corpus/series.rhai");

thread_local! {
    /// How many of this thread's inputs were taken as good ones: a run
    /// that only ever makes rubbish, or never does, tests little.
    static ACCEPTED: Cell<u64> = const { Cell::new(0) };
}

fn accepted() {
    ACCEPTED.with(|count| count.set(count.get() + 1));
}

/// xorshift64*: the same numbers from the same seed, on every machine.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        // Zero is the one state it never leaves.
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// A number below `n`; 0 when `n` is 0.
    fn below(&mut self, n: usize) -> usize {
        if n == 0 {
            0
        } else {
            (self.next() % n as u64) as usize
        }
    }

    fn one_in(&mut self, n: usize) -> bool {
        self.below(n) == 0
    }

    fn pick<'a, T>(&mut self, from: &'a [T]) -> &'a T {
        &from[self.below(from.len())]
    }
}

/// No input grows past this: the loaders refuse larger files anyway.
const MAX_INPUT: usize = 96 * 1024;

/// Changes `bytes`, most often once and a little, sometimes four times
/// and a lot, so that some inputs are still good ones: bits flipped, spans cut, repeated
/// and taken from `others`, `tokens` put in, numbers made extreme.
fn mutate(rng: &mut Rng, bytes: &mut Vec<u8>, others: &[&[u8]], tokens: &[&[u8]]) {
    let times = if rng.one_in(3) { 1 + rng.below(4) } else { 1 };
    for _ in 0..times {
        let len = bytes.len();
        let at = rng.below(len + 1);
        let most = if rng.one_in(4) { 1 + len / 4 } else { 8 };
        let span = (1 + rng.below(most)).min(len - at.min(len));
        match rng.below(10) {
            0 if len > 0 => bytes[at.min(len - 1)] ^= 1 << rng.below(8),
            1 if len > 0 => bytes[at.min(len - 1)] = rng.next() as u8,
            2 => {
                bytes.drain(at..at + span);
            }
            3 => {
                let copy = bytes[at..at + span].to_vec();
                let to = rng.below(bytes.len() + 1);
                bytes.splice(to..to, copy);
            }
            4 | 5 if !tokens.is_empty() => {
                let token = *rng.pick(tokens);
                bytes.splice(at..at, token.iter().copied());
            }
            6 if !others.is_empty() => {
                let other = *rng.pick(others);
                let from = rng.below(other.len() + 1);
                let take = rng.below(other.len() - from + 1);
                bytes.splice(at..at + span, other[from..from + take].iter().copied());
            }
            7 => bytes.truncate(at),
            8 if len >= 4 => {
                let at = at.min(len - 4);
                let wide: [u32; 5] = [0, 1, 0x7FFF_FFFF, 0x8000_0000, 0xFFFF_FFFF];
                bytes[at..at + 4].copy_from_slice(&rng.pick(&wide).to_le_bytes());
            }
            _ => {
                // Two lines change places.
                let mut lines: Vec<&[u8]> = bytes.split(|b| *b == b'\n').collect();
                let (a, b) = (rng.below(lines.len()), rng.below(lines.len()));
                lines.swap(a, b);
                *bytes = lines.join(&b'\n');
            }
        }
        bytes.truncate(MAX_INPUT);
    }
}

/// A changed TOML file: most often as TOML, sometimes as bytes, sometimes
/// both.
fn mutated_toml(rng: &mut Rng, text: &str, others: &[&[u8]]) -> String {
    match rng.below(8) {
        0 => mutated_text(rng, text, others, TOML_TOKENS),
        1 => {
            let text = mutate_toml(rng, text, others);
            mutated_text(rng, &text, others, TOML_TOKENS)
        }
        _ => mutate_toml(rng, text, others),
    }
}

fn mutated_text(rng: &mut Rng, text: &str, others: &[&[u8]], tokens: &[&[u8]]) -> String {
    let mut bytes = text.as_bytes().to_vec();
    mutate(rng, &mut bytes, others, tokens);
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Values to put where a file had one, each good TOML on its own.
const VALUES: &[&str] = &[
    "0",
    "-1",
    "1",
    "7",
    "1e308",
    "-1e308",
    "99999999999999999999",
    "9223372036854775807",
    "0.0000001",
    "nan",
    "-inf",
    "true",
    "false",
    "\"\"",
    "\" \"",
    "\"100%\"",
    "\"-5%\"",
    "\"1e99%\"",
    "\"0s\"",
    "\"99999999999h\"",
    "\"1ms\"",
    "\"{}\"",
    "\"{}{}{}{\"",
    "\"{:.99999}\"",
    "\"{a.b.c}\"",
    "\"{\"",
    "\"a.b > 1\"",
    "\"disks.count\"",
    "\"face\"",
    "\"text\"",
    "\"layers\"",
    "\"arc\"",
    "\"accent\"",
    "\"#12\"",
    "\"#FFFFFFFF\"",
    "\"mine/up\"",
    "\"../x\"",
    "\"CON\"",
    "\"zenith-nova\"",
    "\"scripts/../../x.rhai\"",
    "'C:\\Windows\\win.ini'",
    "\"\\u0000\"",
    "\"\u{202e}\u{fdfa}\"",
    "[]",
    "[0, 0]",
    "[1e9, 1e9]",
    "[-40, nan]",
    "[\"50%\"]",
    "[\"50%\", \"50%\", \"50%\"]",
    "[[1, 2], [3]]",
    "{}",
    "{ radius = 1e9, strength = -1 }",
    "{ ease = \"none\", ms = 99999999999 }",
];

/// Changes `text` as TOML: a value for another, a key for another, lines
/// and whole tables taken out, repeated and brought from `others`. What
/// comes out is most often still TOML, so it is the loader that is asked
/// and not only the parser.
fn mutate_toml(rng: &mut Rng, text: &str, others: &[&[u8]]) -> String {
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    let times = if rng.one_in(3) { 1 + rng.below(4) } else { 1 };
    for _ in 0..times {
        if lines.is_empty() {
            break;
        }
        let at = rng.below(lines.len());
        // The table `at` is in: from its header to the next one.
        let table = |lines: &[String]| {
            let start = (0..=at)
                .rev()
                .find(|i| lines[*i].starts_with('['))
                .unwrap_or(0);
            let end = (at + 1..lines.len())
                .find(|i| lines[*i].starts_with('['))
                .unwrap_or(lines.len());
            start..end
        };
        match rng.below(8) {
            0 | 1 => {
                if let Some((key, _)) = lines[at].split_once('=') {
                    lines[at] = format!("{key}= {}", rng.pick(VALUES));
                }
            }
            2 => {
                let from = String::from_utf8_lossy(rng.pick(others)).into_owned();
                let keys: Vec<&str> = from
                    .lines()
                    .filter_map(|line| line.split_once('='))
                    .map(|(key, _)| key)
                    .collect();
                if let (Some((_, value)), false) =
                    (lines[at].clone().split_once('='), keys.is_empty())
                {
                    lines[at] = format!("{}={value}", rng.pick(&keys));
                }
            }
            3 => {
                lines.remove(at);
            }
            4 => {
                let from = String::from_utf8_lossy(rng.pick(others)).into_owned();
                let theirs: Vec<&str> = from.lines().collect();
                if !theirs.is_empty() {
                    lines.insert(at, (*rng.pick(&theirs)).to_owned());
                }
            }
            5 => {
                let copy = lines[table(&lines)].to_vec();
                let times = if rng.one_in(20) { 80 } else { 1 };
                for _ in 0..times {
                    lines.extend(copy.iter().cloned());
                }
            }
            6 => {
                lines.drain(table(&lines));
            }
            _ => {
                let to = rng.below(lines.len());
                lines.swap(at, to);
            }
        }
    }
    lines.join("\n")
}

const DEEP: &[u8] = &[b'['; 300];
const BRACES: &[u8] = &[b'{'; 300];

const TOML_TOKENS: &[&[u8]] = &[
    b"\n[[element]]\n",
    b"\n[[source]]\n",
    b"\n[[size]]\n",
    b"\n[[resize]]\n",
    b"\n[[instance]]\n",
    b"\n[[provider]]\n",
    b"\n[permissions]\n",
    b"\n[widget]\n",
    b"\n[skin]\n",
    b"\n[appearance]\n",
    b"\nwhen = \"a.b > 1\"\n",
    b"\nrepeat = \"disks.count\"\n",
    b"\nrepeat = 100000000\n",
    b" = 1e308",
    b" = -1",
    b" = 0",
    b" = 99999999999999999999",
    b" = nan",
    b" = -inf",
    b" = \"\"",
    b" = \"\\u0000\"",
    b" = true",
    b" = []",
    b" = {}",
    b"'''",
    b"\"\"\"",
    b"\"{}{}{}{\"",
    b"\"{:.99999}\"",
    b"\"{\"",
    b"\"100%\"",
    b"\"-5%\"",
    b"\"1e99%\"",
    b"\nsize = [0, 0]\n",
    b"\nsize = [1e9, 1e9]\n",
    b"\nsize = [-40, nan]\n",
    b"\npos = [\"50%\"]\n",
    b"\nbind = \"a.b.c\"\n",
    b"\ntype = \"../x\"\n",
    b"\ntype = \"mine/up\"\n",
    b"\ninterval = \"0s\"\n",
    b"\ninterval = \"99999999999h\"\n",
    b"\nscript = \"..\\\\..\\\\x.rhai\"\n",
    b"\nid = \"CON\"\n",
    b"\nformat = 2\n",
    b"\r\n",
    b"#",
    b".",
    b"\"",
    b"\\",
    "\u{202e}\u{fdfa}\u{1f600}".as_bytes(),
    DEEP,
    BRACES,
];

/// A file to read as a skin's `skin.toml` (true) or as one of its widgets.
fn loader_corpus() -> Vec<(&'static str, &'static str, bool)> {
    let mut files: Vec<_> = built_in_files()
        .map(|(file, text)| (file, text, file == "skin.toml"))
        .collect();
    files.push(("skin.toml", SKIN, true));
    files.push(("widgets/up.widget.toml", WIDGET, false));
    files
}

/// An error must say where: the file it was given and a line of it.
fn placed(file: &str, text: &str, error: &zenith_skin::SkinError) {
    assert_eq!(error.file, file);
    assert!(!error.message.is_empty());
    let lines = text.split('\n').count();
    assert!(
        (1..=lines).contains(&error.line),
        "line {} of {lines}: {error}",
        error.line
    );
}

/// Reads `text` as a manifest or a widget and makes what the app would
/// make of it.
fn read_skin_file(file: &str, text: &str, manifest: bool) {
    if manifest {
        // The folder the file came from, so an id that still matches gets
        // past the first check.
        let folder = if text.contains("zenith-nova") {
            "zenith-nova"
        } else {
            "mine"
        };
        match load_manifest(folder, file, text) {
            Ok(loaded) => {
                std::hint::black_box(approvals::asks(&loaded.value));
                accepted();
            }
            Err(error) => placed(file, text, &error),
        }
        return;
    }
    let scripts = ["mine/up".to_owned()];
    let host = Host {
        providers: PROVIDERS,
        held_back: SENSITIVE,
        scripts: &scripts,
    };
    match load_widget(file, text, &host) {
        Ok(loaded) => {
            let made = loaded
                .value
                .definition("mine", &Settings::new(), &|_| Some("C D".to_owned()));
            std::hint::black_box(made);
            accepted();
        }
        Err(error) => placed(file, text, &error),
    }
}

/// Reads `text` as `config.toml` or a look (0) or as a layout (1), from a
/// file under `folder`, as the app does.
fn read_settings_file(folder: &Path, which: usize, text: &str) {
    if which == 1 {
        let file = folder.join(layout::LAYOUT_FILE);
        fs::write(&file, text).expect("written");
        if layout::load(&file).is_ok() {
            accepted();
        }
    } else {
        let file = folder.join(config::CONFIG_FILE);
        fs::write(&file, text).expect("written");
        if config::load(&file).is_ok() {
            accepted();
        }
    }
}

/// A folder of this test's own in the temp folder, emptied.
fn scratch(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("zenith-fuzz-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).expect("made");
    folder
}

const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3];
const APPROVALS: &str = "# the user's own\n[mine]\nscripts = true\n";

/// A data folder with the skin "mine" (a look, a layout, a widget fed by
/// a script, an asset), a backdrop picture, settings and approvals.
fn make_home(data: &Path) {
    let _ = fs::remove_dir_all(data);
    let skin = data.join(SKINS_FOLDER).join("mine");
    for sub in ["widgets", "scripts", "assets"] {
        fs::create_dir_all(skin.join(sub)).expect("made");
    }
    let write = |file: &str, text: &str| fs::write(skin.join(file), text).expect("written");
    write("skin.toml", SKIN);
    write(
        "look.toml",
        &LOOK.replacen(
            "[appearance]\n",
            "[appearance]\nbackdrop_picture = \"wallpapers/pic.png\"\n",
            1,
        ),
    );
    write("layout.toml", LAYOUT);
    write("widgets/up.widget.toml", WIDGET);
    write("scripts/up.rhai", UP);
    write("assets/greeting.txt", "hello");
    fs::create_dir_all(data.join(config::WALLPAPERS)).expect("made");
    fs::write(data.join(config::WALLPAPERS).join("pic.png"), PNG).expect("written");
    fs::write(data.join(config::CONFIG_FILE), CONFIG).expect("written");
    fs::write(data.join(approvals::FILE), APPROVALS).expect("written");
}

/// What a refused import may leave: its staging folder, empty.
const EMPTIED: &[&str] = &["session/", "session/import/"];

/// Every file and folder under `folder`, with each file's size, sorted.
fn listing(folder: &Path) -> Vec<(String, u64)> {
    fn walk(root: &Path, folder: &Path, into: &mut Vec<(String, u64)>) {
        let Ok(entries) = fs::read_dir(folder) else {
            return;
        };
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            let name = path
                .strip_prefix(root)
                .expect("under the root")
                .to_string_lossy()
                .replace('\\', "/");
            let meta = fs::symlink_metadata(&path).expect("is there");
            assert!(!meta.file_type().is_symlink(), "a link was made: {name}");
            if meta.is_dir() {
                into.push((format!("{name}/"), 0));
                walk(root, &path, into);
            } else {
                into.push((name, meta.len()));
            }
        }
    }
    let mut all = Vec::new();
    walk(folder, folder, &mut all);
    // An emptied staging folder is not a change.
    all.retain(|(name, _)| !EMPTIED.iter().any(|emptied| name.ends_with(emptied)));
    all.sort();
    all
}

/// The packs the fuzzing starts from: one of each kind, exported from a
/// folder like the one it imports into.
fn seed_packs(root: &Path) -> Vec<Vec<u8>> {
    let from = root.join("from");
    make_home(&from);
    Kind::ALL
        .into_iter()
        .map(|kind| {
            let exported = pack::export(&ExportFrom {
                data: &from,
                kind,
                skin: Some("mine"),
                picture: true,
                paths: true,
                app: "0.0.0",
                created: "2026-12-26 14:03",
                stamp: kind.as_str(),
            })
            .expect("exported");
            fs::read(exported.file).expect("read")
        })
        .collect()
}

const NAME_PARTS: &[&str] = &[
    "skins",
    "mine",
    "other",
    "zenith-nova",
    "widgets",
    "scripts",
    "assets",
    "wallpapers",
    "..",
    ".",
    "",
    "CON",
    "nul.toml",
    "aux.txt",
    "COM1.png",
    "a b ",
    "x.",
    " x.toml",
    "skin.toml",
    "look.toml",
    "layout.toml",
    "manifest.toml",
    "config.toml",
    "approvals.toml",
    "up.widget.toml",
    "up.rhai",
    "pic.png",
    "pic.PNG",
    "a.exe",
    "a.dll",
    "C:",
    "a\\b.toml",
    "a:b.toml",
    "\u{e9}.toml",
    "Skin.TOML",
];

/// Names a pack may hold.
const GOOD_NAMES: &[&str] = &[
    "skins/mine/assets/notes/hello.txt",
    "skins/mine/assets/read.md",
    "skins/mine/layout.toml",
    "skins/mine/scripts/other.rhai",
    "skins/other/skin.toml",
    "skins/other/look.toml",
    "wallpapers/pic.png",
    "wallpapers/other.png",
    "config.toml",
];

const ZIP_TOKENS: &[&[u8]] = &[
    b"PK\x03\x04",
    b"PK\x01\x02",
    b"PK\x05\x06",
    b"PK\x06\x06",
    b"PK\x06\x07",
    b"PK\x07\x08",
    b"../",
    b"skins/",
    b"manifest.toml",
    b"\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF",
    b"\x00\x00",
];

/// A zip made here: a manifest, usually a good one, and entries whose
/// names are put together from `NAME_PARTS` and whose bytes are changed
/// copies of the corpus.
fn built_pack(rng: &mut Rng) -> Vec<u8> {
    let texts: [&[u8]; 7] = [
        SKIN.as_bytes(),
        LOOK.as_bytes(),
        LAYOUT.as_bytes(),
        WIDGET.as_bytes(),
        UP.as_bytes(),
        CONFIG.as_bytes(),
        PNG,
    ];
    let mut zip = ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let method = if rng.one_in(3) {
        CompressionMethod::Stored
    } else {
        CompressionMethod::Deflated
    };
    let options = SimpleFileOptions::default().compression_method(method);
    let kind = *rng.pick(&[
        "skin",
        "skin",
        "skin-layout",
        "skin-layout",
        "settings",
        "settings",
        "skin",
        "skin-layout",
        "settings",
        "Skin",
        "",
    ]);
    let mut manifest = format!("[pack]\nformat = 1\nkind = \"{kind}\"\napp = \"0.0.0\"\n");
    if rng.one_in(4) {
        manifest = mutated_toml(rng, &manifest, &texts);
    }
    let mut entries = vec![("manifest.toml".to_owned(), manifest.into_bytes())];
    // Often the files a skin must have, so the names are what decides.
    if !rng.one_in(8) {
        for (name, text) in [
            ("skins/mine/skin.toml", SKIN),
            ("skins/mine/look.toml", LOOK),
            ("skins/mine/widgets/up.widget.toml", WIDGET),
            ("skins/mine/scripts/up.rhai", UP),
        ] {
            let bytes = if name.ends_with(".toml") && rng.one_in(3) {
                mutated_toml(rng, text, &texts[..6]).into_bytes()
            } else {
                text.as_bytes().to_vec()
            };
            entries.push((name.to_owned(), bytes));
        }
    }
    // Half the packs name only what a pack may hold, so that what is in
    // the files decides; the others name anything.
    let tame = rng.one_in(2);
    for _ in 0..rng.below(6) {
        let mut name = String::new();
        if tame || rng.one_in(2) {
            name.push_str(rng.pick(GOOD_NAMES));
            let other = SKIN.replace("\"mine\"", "\"other\"");
            let bytes = match name.as_str() {
                "skins/other/skin.toml" => other.as_bytes(),
                "skins/other/look.toml" => LOOK.as_bytes(),
                "skins/mine/layout.toml" => LAYOUT.as_bytes(),
                "config.toml" => CONFIG.as_bytes(),
                name if name.ends_with(".png") => PNG,
                _ => *rng.pick(&texts[..6]),
            };
            entries.push((name, bytes.to_vec()));
            continue;
        }
        for part in 0..=rng.below(9) {
            if part > 0 || rng.one_in(12) {
                name.push(if rng.one_in(10) { '\\' } else { '/' });
            }
            name.push_str(rng.pick(NAME_PARTS));
        }
        let mut bytes = rng.pick(&texts).to_vec();
        mutate(rng, &mut bytes, &texts, TOML_TOKENS);
        entries.push((name, bytes));
    }
    // In any order: the manifest is not always first.
    if rng.one_in(3) {
        let (a, b) = (rng.below(entries.len()), rng.below(entries.len()));
        entries.swap(a, b);
    }
    for (name, bytes) in entries {
        // A name the writer itself refuses is not one a pack can hold.
        if zip.start_file(name, options).is_ok() {
            zip.write_all(&bytes).expect("written to memory");
        }
    }
    zip.finish().expect("finished in memory").into_inner()
}

/// Where a pack's files may land, and nowhere else.
fn allowed(name: &str) -> bool {
    const KINDS: &[&str] = &[
        "toml", "rhai", "txt", "md", "png", "jpg", "jpeg", "ttf", "otf", "ttc",
    ];
    let in_place = name == config::CONFIG_FILE
        || name == approvals::FILE
        || ["skins/", "wallpapers/", "session/"]
            .iter()
            .any(|place| name.starts_with(place));
    let kind = name
        .rsplit('.')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    in_place && !name.contains("..") && (name.ends_with('/') || KINDS.contains(&kind.as_str()))
}

struct Packs {
    root: PathBuf,
    data: PathBuf,
    file: PathBuf,
    seeds: Vec<Vec<u8>>,
    /// The data folder as `make_home` left it.
    clean: Vec<(String, u64)>,
    dirty: bool,
}

impl Packs {
    fn new(name: &str) -> Self {
        let root = scratch(name);
        let seeds = seed_packs(&root);
        fs::remove_dir_all(root.join("from")).expect("removed");
        let data = root.join("data");
        make_home(&data);
        Self {
            file: root.join("fuzz.zdpack"),
            clean: listing(&data),
            root,
            data,
            seeds,
            dirty: false,
        }
    }

    /// Imports `bytes` as a pack and holds the importer to its word.
    fn import(&mut self, rng: &mut Rng, bytes: &[u8]) {
        if self.dirty {
            make_home(&self.data);
            self.dirty = false;
        }
        fs::write(&self.file, bytes).expect("written");
        let skins = self.data.join(SKINS_FOLDER);
        let review = pack::inspect(&self.file, &skins);
        // Reading a pack writes nothing.
        assert_eq!(listing(&self.data), self.clean, "inspect wrote something");
        let choice = if rng.one_in(2) {
            Choice::Replace
        } else {
            Choice::KeepBoth
        };
        let cancel = AtomicBool::new(rng.one_in(16));
        let cancelled = cancel.load(std::sync::atomic::Ordering::Relaxed);
        let imported = pack::import(&self.file, &self.data, choice, &cancel);
        let after = listing(&self.data);
        // Nothing beside the data folder, whatever the pack named.
        let outside = listing(&self.root)
            .into_iter()
            .filter(|(name, _)| !name.starts_with("data/") && name != "fuzz.zdpack")
            .collect::<Vec<_>>();
        assert_eq!(outside, Vec::new(), "something landed outside");
        assert_eq!(
            fs::read_to_string(self.data.join(approvals::FILE)).expect("still there"),
            APPROVALS,
            "a pack changed what the user approved"
        );
        match imported {
            Ok(_) => {
                assert!(review.is_ok(), "imported what the review refused");
                assert!(!cancelled, "a cancelled import went on");
                for (name, _) in &after {
                    assert!(allowed(name), "{name} is not where a pack's file may land");
                }
                self.dirty = true;
                accepted();
            }
            Err(stopped) => {
                if let Stopped::Refused(why) = &stopped {
                    assert!(!why.is_empty());
                }
                // As it was.
                assert_eq!(
                    after, self.clean,
                    "a refused import changed the data folder"
                );
            }
        }
    }

    fn once(&mut self, rng: &mut Rng) -> Vec<u8> {
        // A changed byte most often breaks the zip itself; a pack made
        // here gets as far as its names and its files.
        if !rng.one_in(4) {
            built_pack(rng)
        } else {
            let mut bytes = rng.pick(&self.seeds).clone();
            let others: Vec<&[u8]> = self.seeds.iter().map(Vec::as_slice).collect();
            mutate(rng, &mut bytes, &others, ZIP_TOKENS);
            bytes
        }
    }
}

const SCRIPT_TOKENS: &[&[u8]] = &[
    b"\nloop { }\n",
    b"\nwhile true { state.n = (state.n ?? 0) + 1; }\n",
    b"\nfor i in 0..100000000 { }\n",
    b"\nfn f(n) { f(n + 1) }\nf(0);\n",
    b"\nstate.me = state;\n",
    b"\nstate = ();\n",
    b"\nstate = 5;\n",
    b"\nlet s = \"a\"; loop { s += s; }\n",
    b"\nlet a = []; loop { a.push(a); }\n",
    b"\nlet a = [0]; a.pad(100000000, 0);\n",
    b"\nlet m = #{}; for i in 0..100000 { m[i.to_string()] = i; }\n",
    b"\nthrow \"no\";\n",
    b"read_asset(\"../skin.toml\")",
    b"read_asset(\"C:\\\\Windows\\\\win.ini\")",
    b"http_get(\"https://example.com/?q=1\")",
    b"http_get(\"file:///c:/\")",
    b"http_get(\"http://api.example.com/\")",
    b"value(\"cpu.total\")",
    b"value(\"location.lat\")",
    b"log(\"x\")",
    b"eval(\"1\")",
    b"import \"x\";",
    b"1 / 0",
    b"9223372036854775807 + 1",
    b"-9223372036854775808 / -1",
    b"2 ** 9999",
    b"1.0e308 * 10.0",
    b"0.0 / 0.0",
    b"\"\\u{0}\"",
    b"#{",
    b"}",
    b"[",
    b"(",
    b";",
    b"\"",
    b"`${",
    b"/*",
    b"#{ a: #{ a: #{ a: #{ a: #{ a: [[[[[[1]]]]]] } } } } }",
    b"#{ \"\": 1, \"a b\": 2, \"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\": 3 }",
    &[b'('; 200],
    &[b'-'; 200],
    &[b'!'; 200],
];

/// A host that gives a script something to chew on and nothing real.
struct Stub;

impl ScriptHost for Stub {
    fn now(&self) -> f64 {
        1.7e9
    }

    fn uptime_seconds(&self) -> f64 {
        5.0
    }

    fn value(&self, key: &str) -> Option<Value> {
        match key {
            "cpu.total" => Some(Value::Percent(0.42)),
            "time.text" => Some(Value::Text("12:00".into())),
            _ => None,
        }
    }

    fn read_asset(&self, path: &str) -> Result<String, String> {
        if path == "greeting.txt" {
            Ok("hello".into())
        } else {
            Err("no such file".into())
        }
    }

    fn http_get(&self, url: &str) -> Result<String, String> {
        script::check_url(url, &["api.example.com".to_owned()]).map(|_| "{\"t\": 21}".to_owned())
    }

    fn log(&self, _line: &str) {}
}

/// A sample that takes this long was not stopped by the sandbox: its own
/// limit is `script::MAX_TIME`, and the rest is a busy machine's.
const TOO_LONG: Duration = Duration::from_secs(20);

/// Compiles `text` and runs it three times, as the app samples it.
fn run_script(text: &str) {
    let started = Instant::now();
    let Ok(mut script) = Script::compile(text, Arc::new(Stub)) else {
        assert!(started.elapsed() < TOO_LONG, "compiling took too long");
        return;
    };
    for _ in 0..3 {
        let started = Instant::now();
        let sample = script.sample();
        assert!(started.elapsed() < TOO_LONG, "a sample took too long");
        let Ok(values) = sample else { continue };
        accepted();
        assert!(values.len() <= script::MAX_VALUES);
        for (name, value) in &values {
            assert!(name.len() <= script::MAX_NAME, "{name}");
            match value {
                Value::Text(text) => assert!(text.len() <= script::MAX_TEXT),
                Value::Series(series) => assert!(series.len() <= script::MAX_SERIES),
                _ => {}
            }
        }
    }
}

/// How long a target runs.
#[derive(Clone, Copy)]
enum Budget {
    Times(u64),
    For(Duration),
}

/// Runs `once` with a generator of its own for each round, so a failure
/// is one seed and one round to repeat. `once` gives back the input it
/// used, which is written out when it panics.
fn fuzz(
    name: &str,
    seed: u64,
    budget: Budget,
    mut once: impl FnMut(&mut Rng, &mut Vec<u8>),
) -> u64 {
    ACCEPTED.with(|count| count.set(0));
    let started = Instant::now();
    let mut round = 0u64;
    loop {
        match budget {
            Budget::Times(times) if round >= times => break,
            Budget::For(time) if started.elapsed() >= time => break,
            _ => {}
        }
        let mut rng = Rng::new(seed ^ round.wrapping_mul(0xA24B_AED4_963E_E407));
        let mut input = Vec::new();
        let outcome = catch_unwind(AssertUnwindSafe(|| once(&mut rng, &mut input)));
        if outcome.is_err() {
            let file = std::env::temp_dir().join(format!("zenith-fuzz-{name}-{seed}-{round}.bin"));
            let saved = fs::write(&file, &input).is_ok();
            panic!(
                "{name}: round {round} of seed {seed} failed (see above); its input ({} bytes) {} {}",
                input.len(),
                if saved {
                    "is in"
                } else {
                    "could not be written to"
                },
                file.display()
            );
        }
        round += 1;
    }
    let taken = ACCEPTED.with(Cell::get);
    println!(
        "{name}: {round} rounds of seed {seed} without a failure; {taken} inputs taken as good"
    );
    taken
}

fn loaders(name: &str, seed: u64, budget: Budget) -> u64 {
    let corpus = loader_corpus();
    let others: Vec<&[u8]> = corpus.iter().map(|(_, text, _)| text.as_bytes()).collect();
    let settings: [&str; 3] = [LOOK, LAYOUT, CONFIG];
    let folder = scratch(name);
    let taken = fuzz(name, seed, budget, |rng, input| {
        // The files on disk are slower: one round in eight.
        if rng.one_in(8) {
            let which = rng.below(settings.len());
            let text = mutated_toml(rng, settings[which], &others);
            input.extend_from_slice(text.as_bytes());
            read_settings_file(&folder, which, &text);
        } else {
            let (file, text, manifest) = *rng.pick(&corpus);
            let text = mutated_toml(rng, text, &others);
            input.extend_from_slice(text.as_bytes());
            read_skin_file(file, &text, manifest);
        }
    });
    let _ = fs::remove_dir_all(folder);
    taken
}

fn packs(name: &str, seed: u64, budget: Budget) -> u64 {
    let mut packs = Packs::new(name);
    let taken = fuzz(name, seed, budget, |rng, input| {
        *input = packs.once(rng);
        packs.import(rng, input);
    });
    let _ = fs::remove_dir_all(&packs.root);
    taken
}

fn scripts(name: &str, seed: u64, budget: Budget) -> u64 {
    let others: [&[u8]; 2] = [UP.as_bytes(), SERIES.as_bytes()];
    fuzz(name, seed, budget, |rng, input| {
        let seed_text = if rng.one_in(2) { UP } else { SERIES };
        let text = mutated_text(rng, seed_text, &others, SCRIPT_TOKENS);
        input.extend_from_slice(text.as_bytes());
        run_script(&text);
    })
}

/// The seed every ordinary run uses: the same inputs on every machine.
const SEED: u64 = 0x5EED_2026_1226;

#[test]
fn the_corpus_itself_reads_and_imports() {
    for (file, text, manifest) in loader_corpus() {
        if manifest {
            let folder = if text.contains("zenith-nova") {
                "zenith-nova"
            } else {
                "mine"
            };
            load_manifest(folder, file, text).expect("a seed manifest loads");
        } else {
            let scripts = ["mine/up".to_owned()];
            let host = Host {
                providers: PROVIDERS,
                held_back: &[],
                scripts: &scripts,
            };
            load_widget(file, text, &host).expect("a seed widget loads");
        }
    }
    for text in [UP, SERIES] {
        let mut script = Script::compile(text, Arc::new(Stub)).expect("a seed script compiles");
        assert!(!script.sample().expect("and runs").is_empty());
    }
    let mut packs = Packs::new("corpus");
    let mut rng = Rng::new(SEED);
    for seed in packs.seeds.clone() {
        let skins = packs.data.join(SKINS_FOLDER);
        fs::write(&packs.file, &seed).expect("written");
        pack::inspect(&packs.file, &skins).expect("a seed pack passes the checks");
        packs.import(&mut rng, &seed);
        assert!(packs.dirty, "a seed pack is imported");
    }
    let _ = fs::remove_dir_all(&packs.root);
}

#[test]
fn changed_skin_and_settings_files_never_panic_a_loader() {
    // Each takes some and refuses some, or it is not testing both ways.
    let taken = loaders("loaders", SEED, Budget::Times(4000));
    assert!((800..3600).contains(&taken), "{taken} of 4000 taken");
}

#[test]
fn a_changed_pack_never_writes_outside_or_half_way() {
    let taken = packs("packs", SEED, Budget::Times(300));
    assert!((45..285).contains(&taken), "{taken} of 300 taken");
}

#[test]
fn a_changed_script_ends_in_values_or_an_error() {
    // A script is sampled three times a round.
    let taken = scripts("scripts", SEED, Budget::Times(1500));
    assert!((150..4350).contains(&taken), "{taken} of 4500 taken");
}

/// Inputs the fuzzing found, each kept as it was found: a file in
/// `tests/corpus/found/` and a line here, added before the fix.
#[test]
fn what_was_found_stays_fixed() {
    let scripts: &[&str] = &[];
    for text in scripts {
        run_script(text);
    }
    let skin_files: &[(&str, &str, bool)] = &[];
    for (file, text, manifest) in skin_files {
        read_skin_file(file, text, *manifest);
    }
}

/// The long runs' seed and time, from the environment.
fn long_run() -> (u64, Budget) {
    let number = |name: &str| std::env::var(name).ok().and_then(|text| text.parse().ok());
    let seed = number("ZENITH_FUZZ_SEED").unwrap_or_else(|| {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(1, |since| since.as_nanos() as u64)
    });
    let seconds = number("ZENITH_FUZZ_SECONDS").unwrap_or(60);
    (seed, Budget::For(Duration::from_secs(seconds)))
}

#[test]
#[ignore = "a timed run, started by hand: see the top of this file"]
fn long_loaders() {
    let (seed, budget) = long_run();
    loaders("long-loaders", seed, budget);
}

#[test]
#[ignore = "a timed run, started by hand: see the top of this file"]
fn long_packs() {
    let (seed, budget) = long_run();
    packs("long-packs", seed, budget);
}

#[test]
#[ignore = "a timed run, started by hand: see the top of this file"]
fn long_scripts() {
    let (seed, budget) = long_run();
    scripts("long-scripts", seed, budget);
}
