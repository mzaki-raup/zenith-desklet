//! What Code Scrollers play (docs/specs/code-scroller.md §3): a thread a
//! widget that reads its text a little ahead of what is on the screen and
//! sleeps in between. The UI thread never opens a file.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use crossbeam_channel::{Receiver, Sender, unbounded};
use zenith_core::bus::Bus;
use zenith_core::ipc::CodeInfo;
use zenith_core::value::{Key, Table, Value};
use zenith_core::widget::{Setting, Settings};
use zenith_platform_win::widget;
use zenith_providers::code::{
    Hex, Language, MAX_TEXT, Options, Place, Player, Row, RowKind, Source, Start, columns,
};
use zenith_render::Definition;

/// What the key of a widget's lines starts with: `code.lines` in a
/// definition, which is its instance's own.
pub const PREFIX: &str = "code.";
/// Where pasted texts are kept, in the data folder.
pub const TEXTS: &str = "widgets";
/// How many rows are read ahead of the top of the screen, how few make it
/// read again, and how many stay behind to scroll back to.
const AHEAD: usize = 400;
const FEW: usize = 200;
const BEHIND: usize = 200;

/// What a widget's menu, a click and Ctrl with the wheel ask for.
pub const PAUSE: usize = 0;
pub const RESTART: usize = 1;
pub const FASTER: usize = 2;
pub const SLOWER: usize = 3;
pub const OPEN: usize = 4;

/// The key a widget's lines are under.
pub fn key(instance: &str) -> Key {
    Key::from(format!("{PREFIX}{instance}"))
}

/// Whether `definition` plays a text the user chooses.
pub fn plays(definition: &Definition) -> bool {
    let mut sources = definition.sources.iter();
    sources.any(|s| s.kind == zenith_skin::CODE_SOURCE)
}

/// Where a widget starts to play.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Begin {
    /// As its Start At says.
    New,
    /// The same, but not where it stopped.
    Again,
    /// Where it is now.
    Here,
}

/// What the thread is to play.
struct Play {
    /// Why nothing of the source can be read.
    source: Result<Source, String>,
    approved: bool,
    options: Options,
    begin: Begin,
    /// Where pasted texts are, and one to write there first.
    texts: PathBuf,
    pasted: Option<(String, String)>,
}

enum Ask {
    Play(Box<Play>),
    /// The row at the top of the screen.
    At(u64),
}

/// A widget's feed, shared by the widget and the host: nothing runs until
/// there is something to play, and the thread ends with the last of them.
#[derive(Default)]
pub struct Feed {
    asks: RefCell<Option<Sender<Ask>>>,
    /// Where the top of the screen is in the text.
    place: Arc<Mutex<Option<Place>>>,
    /// It plays a file or a folder, which can be opened.
    opens: Cell<bool>,
}

fn choice<'a>(settings: &'a Settings, key: &str) -> &'a str {
    match settings.get(key) {
        Some(Setting::Text(text)) => text,
        _ => "",
    }
}

/// The instance's `place`, written by [`place_setting`].
fn read_place(settings: &Settings) -> Option<Place> {
    let Some(Setting::Table(table)) = settings.get("place") else {
        return None;
    };
    let number = |key: &str| match table.get(key) {
        Some(Setting::Integer(n)) => u64::try_from(*n).ok(),
        _ => None,
    };
    Some(Place {
        file: choice(table, "file").to_owned(),
        byte: number("byte")?,
        line: number("line")?,
    })
}

fn place_setting(place: &Place) -> Setting {
    let number = |n: u64| Setting::Integer(i64::try_from(n).unwrap_or(0));
    Setting::Table(Settings::from([
        ("file".to_owned(), Setting::Text(place.file.clone())),
        ("byte".to_owned(), number(place.byte)),
        ("line".to_owned(), number(place.line)),
    ]))
}

fn seed() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(1, |d| d.as_nanos() as u64)
}

/// How `settings` say a text is read.
fn options(settings: &Settings) -> Options {
    Options {
        start: match choice(settings, "start") {
            "random" => Start::Random,
            "resume" => read_place(settings).map_or(Start::Top, Start::At),
            _ => Start::Top,
        },
        once: choice(settings, "mode") == "once",
        hex: match choice(settings, "hex") {
            "always" => Hex::Always,
            "never" => Hex::Never,
            _ => Hex::Auto,
        },
        language: match choice(settings, "language") {
            "" | "auto" => None,
            name => Some(Language::by_id(name)),
        },
        tab: match settings.get("tab") {
            Some(Setting::Integer(n)) => (*n).clamp(1, 8) as usize,
            _ => 4,
        },
        seed: seed(),
    }
}

/// The settings that say how a text is read: another value reads it again.
pub fn is_read_with(setting: &str) -> bool {
    matches!(setting, "mode" | "hex" | "language" | "tab")
}

impl Feed {
    /// Plays what `settings` say. `approved` says whether the user allowed
    /// a source by its identity; `pasted` is a text just chosen, by the
    /// name of its file.
    pub fn play(
        &self,
        instance: &str,
        bus: &Arc<Bus>,
        data: &Path,
        settings: &Settings,
        approved: &dyn Fn(&str) -> bool,
        (begin, pasted): (Begin, Option<(String, String)>),
    ) {
        let source = Source::read(settings);
        self.opens.set(matches!(
            source,
            Ok(Source::File(_) | Source::Folder { .. })
        ));
        let mut options = options(settings);
        if begin == Begin::Again && matches!(options.start, Start::At(_)) {
            options.start = Start::Top;
        }
        let allowed = |source: &Source| source.identity().is_none_or(|id| approved(&id));
        let play = Play {
            approved: source.as_ref().is_ok_and(allowed),
            source,
            options,
            begin,
            texts: data.join(TEXTS),
            pasted,
        };
        let mut asks = self.asks.borrow_mut();
        if asks.is_none() {
            let (send, asked) = unbounded();
            let mut reader = Reader::new(instance, bus, &self.place);
            let started = std::thread::Builder::new()
                .name(format!("code-{instance}"))
                .spawn(move || reader.run(&asked));
            match started {
                Ok(_) => *asks = Some(send),
                Err(e) => {
                    tracing::error!(target: "error", "{instance}: its text can't be read, no thread could start: {e}");
                }
            }
        }
        if let Some(asks) = &*asks {
            // Fails only once the thread is gone, with nothing left to tell.
            let _ = asks.send(Ask::Play(Box::new(play)));
        }
    }

    /// The row numbered `row` is at the top of the screen now.
    pub fn at(&self, row: u64) {
        if let Some(asks) = &*self.asks.borrow() {
            let _ = asks.send(Ask::At(row));
        }
    }

    pub fn opens(&self) -> bool {
        self.opens.get()
    }

    /// Where the top of the screen is, as the setting `place` keeps it.
    pub fn place(&self) -> Option<Setting> {
        self.now().as_ref().map(place_setting)
    }

    fn now(&self) -> Option<Place> {
        let place = self.place.lock().unwrap_or_else(PoisonError::into_inner);
        place.clone()
    }

    /// The file on the screen, if `settings` play one.
    pub fn file(&self, settings: &Settings) -> Option<PathBuf> {
        match Source::read(settings).ok()? {
            Source::File(path) => Some(path),
            Source::Folder { path, .. } => {
                let file = self.now()?.file;
                (!file.is_empty()).then(|| path.join(file))
            }
            _ => None,
        }
    }
}

/// The thread of one widget.
struct Reader {
    key: Key,
    bus: Arc<Bus>,
    place: Arc<Mutex<Option<Place>>>,
    player: Option<Player>,
    /// The rows it has, and where each is in the text.
    rows: VecDeque<(Vec<Value>, Option<Place>)>,
    /// The number of the first of them, and of the one on top.
    first: u64,
    top: u64,
}

impl Reader {
    fn new(instance: &str, bus: &Arc<Bus>, place: &Arc<Mutex<Option<Place>>>) -> Self {
        Self {
            key: key(instance),
            bus: Arc::clone(bus),
            place: Arc::clone(place),
            player: None,
            rows: VecDeque::new(),
            first: 0,
            top: 0,
        }
    }

    fn run(&mut self, asked: &Receiver<Ask>) {
        while let Ok(ask) = asked.recv() {
            self.hear(ask);
            // Only the latest of what came meanwhile matters.
            while let Ok(ask) = asked.try_recv() {
                self.hear(ask);
            }
            self.fill();
        }
        // Its widget is gone: so are its lines.
        self.bus
            .publish(vec![(self.key.clone(), Value::Unavailable("".into()))]);
    }

    fn hear(&mut self, ask: Ask) {
        match ask {
            Ask::Play(play) => self.play(*play),
            Ask::At(row) => {
                // One of the text before is no place in this one.
                if (self.first..self.end()).contains(&row) {
                    self.top = row;
                    self.placed();
                }
            }
        }
    }

    fn end(&self) -> u64 {
        self.first + self.rows.len() as u64
    }

    fn play(&mut self, mut play: Play) {
        let mut now = self.place.lock().unwrap_or_else(PoisonError::into_inner);
        if play.begin == Begin::Here
            && let Some(place) = now.take()
        {
            play.options.start = Start::At(place);
        }
        *now = None;
        drop(now);
        // Past every row there was: the widget starts afresh with them.
        self.first = self.end() + 1;
        self.top = self.first;
        self.rows.clear();
        self.player = None;
        let wrong = match (play.source, play.pasted) {
            (Err(why), _) => Some(why),
            (Ok(_), _) if !play.approved => {
                Some("Allow this source in Settings, Desktop to play it".into())
            }
            (Ok(source), pasted) => {
                let kept = pasted.map_or(Ok(()), |(name, text)| keep(&play.texts, &name, &text));
                self.player = Some(Player::new(source, play.options, play.texts));
                kept.err()
                    .map(|e| format!("The pasted text was not saved: {e}"))
            }
        };
        if let Some(why) = wrong {
            self.player = None;
            for (kind, text) in [(RowKind::Note, why.as_str()), (RowKind::End, "")] {
                self.push(&Row::plain(kind, text));
            }
            self.publish();
        }
    }

    fn push(&mut self, row: &Row) {
        let place = matches!(row.kind, RowKind::Line | RowKind::Header).then(|| row.place.clone());
        self.rows.push_back((row.cells(self.end()), place));
    }

    /// Reads on when there is little left ahead.
    fn fill(&mut self) {
        let ahead = |this: &Self| (this.end() - this.top) as usize;
        if ahead(self) >= FEW {
            return;
        }
        let was = self.end();
        while ahead(self) < AHEAD
            && let Some(row) = self.player.as_mut().and_then(Player::next_row)
        {
            self.push(&row);
        }
        if self.end() == was {
            // At its end: the file is let go.
            self.player = None;
            return;
        }
        let old = ((self.top - self.first) as usize).saturating_sub(BEHIND);
        self.rows.drain(..old);
        self.first += old as u64;
        self.placed();
        self.publish();
    }

    /// Notes where the row on top is; one that is in no text keeps the last.
    fn placed(&self) {
        let at = (self.top - self.first) as usize;
        if let Some((_, Some(place))) = self.rows.get(at) {
            let mut now = self.place.lock().unwrap_or_else(PoisonError::into_inner);
            *now = Some(place.clone());
        }
    }

    fn publish(&self) {
        let table = Table {
            columns: columns(),
            rows: self.rows.iter().map(|(cells, _)| cells.clone()).collect(),
        };
        self.bus
            .publish(vec![(self.key.clone(), Value::Table(Arc::new(table)))]);
    }
}

/// Writes a pasted text to its file, which is named by what it holds: one
/// that is there already is the same.
fn keep(folder: &Path, name: &str, text: &str) -> io::Result<()> {
    let file = folder.join(name);
    if file.is_file() {
        return Ok(());
    }
    std::fs::create_dir_all(folder)?;
    std::fs::write(file, text)
}

/// The name of the file a pasted text is kept in: FNV-1a over it.
fn name_of(text: &str) -> String {
    let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{hash:016x}.txt")
}

/// What the settings window chose, to be kept and played.
pub struct Chosen {
    /// The setting `source`; the sample has none.
    pub source: Option<Setting>,
    pub pasted: Option<(String, String)>,
    /// What choosing it approves.
    pub identity: Option<String>,
}

/// Reads what the settings window sent: a `source`, with the text itself
/// for a pasted one.
pub fn chosen(mut source: Settings) -> Result<Chosen, String> {
    let mut pasted = None;
    if choice(&source, "kind") == "text" {
        let Some(Setting::Text(text)) = source.remove("text") else {
            return Err("there is no text to play".into());
        };
        if text.trim().is_empty() {
            return Err("there is no text to play".into());
        }
        if text.len() > MAX_TEXT {
            return Err(format!(
                "the text is longer than {} KB: save it as a file and choose that",
                MAX_TEXT / 1024
            ));
        }
        let name = name_of(&text);
        source.insert("file".into(), Setting::Text(name.clone()));
        pasted = Some((name, text));
    }
    source.retain(|key, _| {
        matches!(
            key.as_str(),
            "kind" | "file" | "path" | "pattern" | "recursive" | "random"
        )
    });
    let setting = Setting::Table(source);
    let read = Source::read(&Settings::from([("source".to_owned(), setting.clone())]))?;
    Ok(Chosen {
        identity: read.identity(),
        source: (read != Source::Sample).then_some(setting),
        pasted,
    })
}

/// What the settings window shows of what a widget plays.
pub fn told(settings: &Settings, approved: &dyn Fn(&str) -> bool) -> CodeInfo {
    let read = Source::read(settings);
    let source = match settings.get("source") {
        Some(Setting::Table(table)) => table.clone(),
        _ => Settings::from([("kind".to_owned(), Setting::Text("sample".into()))]),
    };
    let allowed = |source: Source| source.identity().is_none_or(|id| approved(&id));
    CodeInfo {
        source: zenith_core::ipc::LogLists(source),
        approved: read.map_or(true, allowed),
    }
}

/// The numbers of `definition` that a step `up` in speed changes, and what
/// they are then: those its Motion goes by.
pub fn paces(definition: &Definition, settings: &Settings, up: bool) -> Vec<(String, i64, String)> {
    let names: &[&str] = match choice(settings, "motion") {
        "smooth" => &["speed"],
        "typewriter" => &["typing"],
        _ => &["speed", "typing"],
    };
    definition
        .numbers
        .iter()
        .filter(|number| names.contains(&number.setting.as_str()))
        .map(|number| {
            let now = crate::host::number_now(number, settings) as f64;
            let next = if up {
                (now * 1.25).round().max(now + 1.0)
            } else {
                (now / 1.25).round().min(now - 1.0)
            };
            let next = (next as i64).clamp(number.min, number.max);
            let said = format!("{next}{}", number.unit);
            (number.setting.clone(), next, said)
        })
        .collect()
}

/// Kinds of file that are only ever shown by the program they open in. Any
/// other opens in Notepad: a script would run.
const SHOWN: &[&str] = &[
    "txt", "log", "md", "json", "toml", "yaml", "yml", "xml", "css", "csv", "ini", "rs", "c", "h",
    "cpp", "hpp", "cc", "cs", "java", "kt", "go", "sql", "pdf", "png", "jpg", "jpeg", "gif",
];

/// Whether opening `file` can't run it.
fn is_shown(file: &Path) -> bool {
    let kind = file.extension().map(|e| e.to_string_lossy().to_lowercase());
    kind.is_some_and(|kind| SHOWN.contains(&kind.as_str()))
        && !zenith_platform_win::shell::is_dangerous(file)
}

/// Opens `file`, after asking unless the user was `asked` already. On a
/// thread of its own: the question waits for its answer. `answered` is
/// called when the user has said yes.
pub fn open(file: PathBuf, asked: bool, answered: impl FnOnce() + Send + 'static) {
    let started = std::thread::Builder::new()
        .name("open-file".into())
        .spawn(move || {
            let shown = is_shown(&file);
            let with = if shown {
                "the program Windows uses for it"
            } else {
                "Notepad"
            };
            let question = format!("Open this file in {with}?\n\n{}", file.display());
            if !asked {
                if !widget::ask(&question) {
                    return;
                }
                answered();
            }
            let opened = if shown {
                zenith_platform_win::shell::open(&file)
            } else {
                zenith_platform_win::shell::open_in_notepad(&file)
            };
            if let Err(e) = opened {
                tracing::warn!(target: "error", "the file on the screen did not open: {e}");
            }
        });
    if let Err(e) = started {
        tracing::error!(target: "error", "the file can't be opened, no thread could start: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(value: &str) -> Setting {
        Setting::Text(value.into())
    }

    fn reader() -> (Reader, Arc<Bus>) {
        let bus = Arc::new(Bus::new(Box::new(|| true)));
        (Reader::new("code#1", &bus, &Arc::default()), bus)
    }

    fn play(source: Source, start: Start, begin: Begin) -> Ask {
        let mut options = options(&Settings::new());
        options.start = start;
        Ask::Play(Box::new(Play {
            source: Ok(source),
            approved: true,
            options,
            begin,
            texts: PathBuf::new(),
            pasted: None,
        }))
    }

    fn shown(bus: &Bus) -> Arc<Table> {
        match bus.get("code.code#1") {
            Some(Value::Table(table)) => table,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn it_reads_a_little_ahead_and_lets_go_of_what_is_behind() {
        let folder = std::env::temp_dir().join(format!("zenith-feed-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("long.txt");
        let lines: Vec<String> = (1..=5000).map(|n| format!("line {n}")).collect();
        std::fs::write(&file, lines.join("\n")).unwrap();
        let (mut reader, bus) = reader();
        reader.hear(play(Source::File(file.clone()), Start::Top, Begin::New));
        reader.fill();
        assert_eq!(shown(&bus).rows.len(), AHEAD);
        let first = reader.first;
        // Enough ahead: nothing is read, and the same table stays.
        let before = shown(&bus);
        reader.hear(Ask::At(first + 100));
        reader.fill();
        assert!(Arc::ptr_eq(&before, &shown(&bus)));
        assert_eq!(
            reader.place.lock().unwrap().as_ref().map(|p| p.line),
            Some(101)
        );
        for at in (300..3000).step_by(100) {
            reader.hear(Ask::At(first + at));
            reader.fill();
            let rows = shown(&bus).rows.len();
            assert!(rows <= AHEAD + BEHIND + FEW, "{rows}");
            // Each row keeps its number.
            assert_eq!(shown(&bus).rows[0][0], Value::Number(reader.first as f64));
        }
        // Read another way, it goes on from the line on the screen.
        let end = reader.end();
        reader.hear(play(Source::File(file), Start::Top, Begin::Here));
        reader.fill();
        assert!(reader.first > end);
        assert_eq!(shown(&bus).rows[0][1], Value::Number(2901.0));
        // A row of the text before moves nothing.
        reader.hear(Ask::At(first));
        assert_eq!(reader.top, reader.first);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn nothing_is_opened_until_it_is_approved() {
        let (mut reader, bus) = reader();
        let Ask::Play(mut asked) = play(
            Source::File(PathBuf::from(r"\\nowhere\share\a.rs")),
            Start::Top,
            Begin::New,
        ) else {
            unreachable!()
        };
        asked.approved = false;
        reader.hear(Ask::Play(asked));
        reader.fill();
        assert!(reader.player.is_none());
        let table = shown(&bus);
        assert_eq!(table.rows.len(), 2);
        assert_eq!(table.rows[0][4], Value::Text("note".into()));
        assert_eq!(table.rows[1][4], Value::Text("end".into()));
    }

    #[test]
    fn what_the_window_chose_is_checked_and_a_pasted_text_gets_a_file() {
        let of = |fields: &[(&str, &str)]| {
            chosen(
                fields
                    .iter()
                    .map(|(k, v)| ((*k).to_owned(), text(v)))
                    .collect(),
            )
        };
        let sample = of(&[("kind", "sample")]).unwrap_or_else(|e| panic!("{e}"));
        assert!(sample.source.is_none() && sample.identity.is_none());
        let file = of(&[("kind", "file"), ("path", r"C:\a.rs"), ("evil", "x")]);
        let file = file.unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(file.identity.as_deref(), Some(r"file:C:\a.rs"));
        assert!(matches!(&file.source, Some(Setting::Table(t)) if t.len() == 2));
        let pasted = of(&[("kind", "text"), ("text", "let a;")]).unwrap_or_else(|e| panic!("{e}"));
        let (name, kept) = pasted.pasted.unwrap();
        assert_eq!((name.len(), kept.as_str()), (20, "let a;"));
        let folder = std::env::temp_dir().join(format!("zenith-paste-{}", std::process::id()));
        keep(&folder, &name, &kept).unwrap();
        assert_eq!(std::fs::read_to_string(folder.join(&name)).unwrap(), kept);
        std::fs::remove_dir_all(folder).unwrap();
        let long = "a".repeat(MAX_TEXT + 1);
        for wrong in [
            &[("kind", "text"), ("text", " \n")][..],
            &[("kind", "text"), ("text", long.as_str())],
            &[("kind", "text"), ("file", "0123456789abcdef.txt")],
            &[("kind", "file"), ("path", "a.rs")],
        ] {
            assert!(of(wrong).is_err());
        }
    }

    #[test]
    fn a_place_is_kept_and_read_again() {
        let place = Place {
            file: "src/a.rs".into(),
            byte: 512,
            line: 14,
        };
        let mut settings = Settings::from([
            ("place".to_owned(), place_setting(&place)),
            ("start".to_owned(), text("resume")),
        ]);
        assert_eq!(options(&settings).start, Start::At(place));
        settings.insert("start".into(), text("top"));
        assert_eq!(options(&settings).start, Start::Top);
    }

    #[test]
    fn a_script_never_opens_in_what_would_run_it() {
        for name in [
            "a.py", "a.js", "a.ps1", "a.bat", "a.exe", "a.html", "Makefile", "a.lnk",
        ] {
            assert!(!is_shown(Path::new(name)), "{name}");
        }
        assert!(is_shown(Path::new("a.RS")));
    }

    #[test]
    fn a_step_in_speed_changes_what_the_motion_goes_by() {
        let id = zenith_core::widget::TypeId::new("zenith-nova/code-scroller");
        let of = |motion: &str, up| {
            let settings = Settings::from([("motion".to_owned(), text(motion))]);
            let definition = crate::skins::definition_of(&id, &settings).unwrap();
            let steps = paces(&definition, &settings, up);
            steps
                .into_iter()
                .map(|(name, n, _)| (name, n))
                .collect::<Vec<_>>()
        };
        assert_eq!(of("smooth", true), [("speed".to_owned(), 225)]);
        assert_eq!(of("typewriter", false), [("typing".to_owned(), 48)]);
        assert_eq!(of("both", true).len(), 2);
    }
}
