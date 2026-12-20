//! `config.toml` in the data folder (DESIGN §8.3): `[fonts]`,
//! `[appearance]`, `[snap]`, `[startup]`, `[recovery]` and `[logging]` are
//! read and checked; `[appearance] theme` and `[startup]
//! start_with_windows` are written. `[behaviour]`,
//! `[privacy]` and `[update]` arrive with what uses them.
//!
//! The file is the user's: it is edited in place with `toml_edit`, so a
//! comment or a key this code doesn't know stays where it was.

use std::collections::BTreeMap;
use std::ops::RangeInclusive;
use std::path::Path;
use std::time::Duration;

use toml_edit::{Document, DocumentMut, Item, Table, TableLike, Value};

use crate::fonts::{EmojiStyle, FontId, UserFonts};
use crate::snap::SnapSettings;

/// The file's name inside the data folder.
pub const CONFIG_FILE: &str = "config.toml";

/// A colour as `config.toml` writes it: `#RRGGBB`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    /// Reads `#RRGGBB`.
    pub fn parse(text: &str) -> Option<Self> {
        let hex = text.strip_prefix('#')?;
        if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let n = u32::from_str_radix(hex, 16).ok()?;
        let [_, r, g, b] = n.to_be_bytes();
        Some(Self(r, g, b))
    }
}

/// Where the `accent` token comes from (DESIGN §4.4). Gradient and palette
/// arrive with the skin format (M3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccentMode {
    /// `[appearance] accent`.
    Fixed,
    /// Windows' accent colour, followed live.
    Windows,
}

/// The theme of Zenith's own menus and, from M2, its settings window.
/// Widgets keep their skin's palette.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppTheme {
    Dark,
    Light,
    /// Windows' app mode, followed live.
    System,
}

impl AppTheme {
    /// The value written to `config.toml`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
            Self::System => "system",
        }
    }

    /// The theme [`Self::as_str`] names.
    pub fn parse(text: &str) -> Option<Self> {
        [Self::Dark, Self::Light, Self::System]
            .into_iter()
            .find(|theme| theme.as_str() == text)
    }
}

/// How a widget's panel is drawn (DESIGN §5.1, docs/specs/settings-app.md
/// §4.3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Background {
    /// The `bg` token's panel.
    #[default]
    Solid,
    /// No panel.
    Transparent,
    /// A picture the user chose.
    Image,
    /// The wallpaper behind it, blurred and tinted, with a fine noise.
    Acrylic,
    /// The wallpaper behind it, blurred more and tinted more lightly.
    Mica,
}

impl Background {
    pub const ALL: [Self; 5] = [
        Self::Solid,
        Self::Transparent,
        Self::Image,
        Self::Acrylic,
        Self::Mica,
    ];

    /// The value written to the files.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Solid => "solid",
            Self::Transparent => "transparent",
            Self::Image => "image",
            Self::Acrylic => "acrylic",
            Self::Mica => "mica",
        }
    }

    /// Reads what [`Background::as_str`] writes.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|b| b.as_str() == text)
    }

    /// Drawn from the wallpaper behind the widget.
    pub fn is_wallpaper(self) -> bool {
        matches!(self, Self::Acrylic | Self::Mica)
    }
}

/// The opacities a widget may have, in percent.
pub const OPACITY: RangeInclusive<u8> = 10..=100;

/// `[appearance]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Appearance {
    pub accent_mode: AccentMode,
    /// The accent in fixed mode.
    pub accent: Rgb,
    pub theme: AppTheme,
    /// Off, and meters jump to their values instead of moving there.
    pub animations: bool,
    /// Each widget's background unless it has its own.
    pub background: Background,
    /// Each widget's opacity in percent ([`OPACITY`]) unless it has its own.
    pub opacity: u8,
}

impl Default for Appearance {
    /// Zenith Nova's cyan, fixed, the dark app theme, animations on, and a
    /// solid, opaque panel.
    fn default() -> Self {
        Self {
            accent_mode: AccentMode::Fixed,
            accent: Rgb(0x00, 0xE5, 0xFF),
            theme: AppTheme::Dark,
            animations: true,
            background: Background::Solid,
            opacity: 100,
        }
    }
}

/// `[startup]` (DESIGN §11).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Startup {
    pub start_with_windows: bool,
    /// The wait after logon before the widgets appear.
    pub start_delay: Duration,
    pub restore_session: bool,
    pub show_cached_values: bool,
}

impl Default for Startup {
    fn default() -> Self {
        Self {
            start_with_windows: false,
            start_delay: Duration::from_secs(5),
            restore_session: true,
            show_cached_values: true,
        }
    }
}

/// `[recovery]`: what the supervisor does about a crash or a hang
/// (DESIGN §11.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Recovery {
    pub auto_restart: bool,
    /// Restarts inside `crash_window` before safe mode.
    pub max_restarts: u32,
    pub crash_window: Duration,
    /// No heartbeat for this long is a hang.
    pub hang_timeout: Duration,
    pub write_minidump: bool,
}

impl Default for Recovery {
    fn default() -> Self {
        Self {
            auto_restart: true,
            max_restarts: 3,
            crash_window: Duration::from_secs(120),
            hang_timeout: Duration::from_secs(30),
            write_minidump: false,
        }
    }
}

/// How much a log category writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogLevel {
    Off,
    Error,
    Warn,
    Info,
    Debug,
    Trace,
}

impl LogLevel {
    fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "off" => Self::Off,
            "error" => Self::Error,
            "warn" => Self::Warn,
            "info" => Self::Info,
            "debug" => Self::Debug,
            "trace" => Self::Trace,
            _ => return None,
        })
    }
}

/// `[logging]` and `[logging.categories]` (DESIGN §12).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Logging {
    /// For every category that has no level of its own, when written;
    /// unwritten, each keeps its default (DESIGN §12.1).
    pub level: Option<LogLevel>,
    /// Bytes before a file rolls over.
    pub max_file: u64,
    pub keep_files: u32,
    pub keep_days: u32,
    pub redact: bool,
    /// By category name, as written; the log setup knows which exist.
    pub categories: BTreeMap<String, LogLevel>,
}

impl Default for Logging {
    fn default() -> Self {
        Self {
            level: None,
            max_file: 2 * 1024 * 1024,
            keep_files: 5,
            keep_days: 14,
            redact: true,
            categories: BTreeMap::new(),
        }
    }
}

/// What [`load`] read, and what it had to say about values it did not take.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Loaded {
    pub appearance: Appearance,
    pub fonts: UserFonts,
    pub snap: SnapSettings,
    pub startup: Startup,
    pub recovery: Recovery,
    pub logging: Logging,
    /// One line per value that was replaced by its default.
    pub warnings: Vec<String>,
}

/// `config.toml` could not be used.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("{file} could not be read: {source}")]
    Read {
        file: String,
        source: std::io::Error,
    },
    #[error("{file}, line {line}: {message}")]
    Malformed {
        file: String,
        line: usize,
        message: String,
    },
    #[error("{file} could not be written: {source}")]
    Write {
        file: String,
        source: std::io::Error,
    },
}

/// Reads `path`. A missing file is every default; a value that can't be
/// used is its default and a warning; a file that isn't TOML is an error
/// naming the file and the line.
pub fn load(path: &Path) -> Result<Loaded, ConfigError> {
    let Some(text) = read(path)? else {
        return Ok(Loaded::default());
    };
    let file = file_name(path);
    let doc = Document::parse(text.as_str()).map_err(|e| malformed(&file, &text, &e))?;
    let mut warnings = Vec::new();
    let appearance = match section(&doc, "appearance", &file, &text, &mut warnings) {
        Some(table) => read_appearance(table, &file, &text, &mut warnings),
        None => Appearance::default(),
    };
    let fonts = match section(&doc, "fonts", &file, &text, &mut warnings) {
        Some(table) => read_fonts(table, &file, &text, &mut warnings),
        None => UserFonts::default(),
    };
    let mut snap = SnapSettings::default();
    let mut startup = Startup::default();
    let mut recovery = Recovery::default();
    let mut logging = Logging::default();
    if let Some(table) = section(&doc, "snap", &file, &text, &mut warnings) {
        let mut s = Reader::new(table, "snap", &file, &text, &mut warnings);
        s.bool("grid", &mut snap.grid);
        s.int("grid_size", 1..=256, &mut snap.grid_size);
        s.bool("edges", &mut snap.edges);
        s.int("edge_gap", 0..=256, &mut snap.edge_gap);
        s.bool("widgets", &mut snap.widgets);
        s.int("widget_gap", 0..=256, &mut snap.widget_gap);
        s.int("threshold", 0..=256, &mut snap.threshold);
        s.unknown();
    }
    if let Some(table) = section(&doc, "startup", &file, &text, &mut warnings) {
        let mut s = Reader::new(table, "startup", &file, &text, &mut warnings);
        s.bool("start_with_windows", &mut startup.start_with_windows);
        s.duration("start_delay", 0..=600, &mut startup.start_delay);
        s.bool("restore_session", &mut startup.restore_session);
        s.bool("show_cached_values", &mut startup.show_cached_values);
        s.unknown();
    }
    if let Some(table) = section(&doc, "recovery", &file, &text, &mut warnings) {
        let mut s = Reader::new(table, "recovery", &file, &text, &mut warnings);
        s.bool("auto_restart", &mut recovery.auto_restart);
        s.int("max_restarts", 1..=20, &mut recovery.max_restarts);
        s.duration("crash_window", 10..=3600, &mut recovery.crash_window);
        s.duration("hang_timeout", 5..=600, &mut recovery.hang_timeout);
        s.bool("write_minidump", &mut recovery.write_minidump);
        s.unknown();
    }
    if let Some(table) = section(&doc, "logging", &file, &text, &mut warnings) {
        let mut s = Reader::new(table, "logging", &file, &text, &mut warnings);
        s.level("level", &mut logging.level);
        s.size(
            "max_file",
            64 * 1024..=100 * 1024 * 1024,
            &mut logging.max_file,
        );
        s.int("keep_files", 1..=50, &mut logging.keep_files);
        s.int("keep_days", 1..=365, &mut logging.keep_days);
        s.bool("redact", &mut logging.redact);
        s.categories(&mut logging.categories);
        s.unknown();
    }
    for (name, item) in doc.iter() {
        if !TABLES.contains(&name) {
            warnings.push(format!(
                "{file}, line {}: {name} is not something Zenith reads; ignored",
                line_of(&text, item.span())
            ));
        }
    }
    Ok(Loaded {
        appearance,
        fonts,
        snap,
        startup,
        recovery,
        logging,
        warnings,
    })
}

/// Every table `config.toml` may hold (DESIGN §8.3), read yet or not.
const TABLES: [&str; 9] = [
    "fonts",
    "appearance",
    "behaviour",
    "snap",
    "startup",
    "recovery",
    "logging",
    "privacy",
    "update",
];

/// Reads one table key by key: a value that can't be used keeps its
/// default and leaves a warning, and so does a key nothing asked for.
struct Reader<'a> {
    table: &'a dyn TableLike,
    name: &'a str,
    file: &'a str,
    text: &'a str,
    warnings: &'a mut Vec<String>,
    asked: Vec<&'static str>,
}

impl<'a> Reader<'a> {
    fn new(
        table: &'a dyn TableLike,
        name: &'a str,
        file: &'a str,
        text: &'a str,
        warnings: &'a mut Vec<String>,
    ) -> Self {
        Self {
            table,
            name,
            file,
            text,
            warnings,
            asked: Vec::new(),
        }
    }

    fn get(&mut self, key: &'static str) -> Option<&'a Item> {
        self.asked.push(key);
        self.table.get(key)
    }

    fn warn(&mut self, item: &Item, message: String) {
        self.warnings.push(format!(
            "{}, line {}: [{}] {message}",
            self.file,
            line_of(self.text, item.span()),
            self.name
        ));
    }

    fn bool(&mut self, key: &'static str, into: &mut bool) {
        let Some(item) = self.get(key) else { return };
        match item.as_bool() {
            Some(on) => *into = on,
            None => self.warn(item, format!("{key} is not true or false; using {into}")),
        }
    }

    fn int(&mut self, key: &'static str, range: RangeInclusive<u32>, into: &mut u32) {
        let Some(item) = self.get(key) else { return };
        match item
            .as_integer()
            .and_then(|n| u32::try_from(n).ok())
            .filter(|n| range.contains(n))
        {
            Some(n) => *into = n,
            None => self.warn(
                item,
                format!(
                    "{key} is not a whole number from {} to {}; using {into}",
                    range.start(),
                    range.end()
                ),
            ),
        }
    }

    /// A time like `"5s"`, between `seconds`.
    fn duration(&mut self, key: &'static str, seconds: RangeInclusive<u64>, into: &mut Duration) {
        let Some(item) = self.get(key) else { return };
        let limits = Duration::from_secs(*seconds.start())..=Duration::from_secs(*seconds.end());
        match item
            .as_str()
            .and_then(parse_duration)
            .filter(|d| limits.contains(d))
        {
            Some(d) => *into = d,
            None => self.warn(
                item,
                format!(
                    "{key} is not a time like \"30s\" or \"2m\" from {} to {}; using {}",
                    show_duration(*limits.start()),
                    show_duration(*limits.end()),
                    show_duration(*into)
                ),
            ),
        }
    }

    /// A size like `"2MB"`, between `bytes`.
    fn size(&mut self, key: &'static str, bytes: RangeInclusive<u64>, into: &mut u64) {
        let Some(item) = self.get(key) else { return };
        match item
            .as_str()
            .and_then(parse_size)
            .filter(|n| bytes.contains(n))
        {
            Some(n) => *into = n,
            None => self.warn(
                item,
                format!(
                    "{key} is not a size like \"2MB\" from {} KB to {} MB; using {} KB",
                    bytes.start() / 1024,
                    bytes.end() / (1024 * 1024),
                    *into / 1024
                ),
            ),
        }
    }

    fn level(&mut self, key: &'static str, into: &mut Option<LogLevel>) {
        let Some(item) = self.get(key) else { return };
        match item.as_str().and_then(LogLevel::parse) {
            Some(level) => *into = Some(level),
            None => self.warn(item, format!("{key} {NOT_A_LEVEL}; using the default")),
        }
    }

    /// `[logging.categories]`: a level for each category named.
    fn categories(&mut self, into: &mut BTreeMap<String, LogLevel>) {
        let Some(item) = self.get("categories") else {
            return;
        };
        let Some(table) = item.as_table_like() else {
            self.warn(item, "categories is not a table; ignored".into());
            return;
        };
        for (category, item) in table.iter() {
            match item.as_str().and_then(LogLevel::parse) {
                Some(level) => {
                    into.insert(category.to_owned(), level);
                }
                None => self.warn(
                    item,
                    format!("categories: {category} {NOT_A_LEVEL}; using the default"),
                ),
            }
        }
    }

    /// A warning for every key in the table that nothing asked for.
    fn unknown(&mut self) {
        for (key, item) in self.table.iter() {
            if !self.asked.contains(&key) {
                self.warn(
                    item,
                    format!("{key} is not a setting Zenith knows; ignored"),
                );
            }
        }
    }
}

const NOT_A_LEVEL: &str = "is not off, error, warn, info, debug or trace";

/// `"500ms"`, `"5s"`, `"2m"` or `"1h"`.
fn parse_duration(text: &str) -> Option<Duration> {
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    let n: u64 = text[..digits].parse().ok()?;
    Some(match &text[digits..] {
        "ms" => Duration::from_millis(n),
        "s" => Duration::from_secs(n),
        "m" => Duration::from_secs(n.checked_mul(60)?),
        "h" => Duration::from_secs(n.checked_mul(3600)?),
        _ => return None,
    })
}

fn show_duration(d: Duration) -> String {
    let s = d.as_secs();
    match s {
        0 => format!("{}ms", d.as_millis()),
        s if s % 3600 == 0 => format!("{}h", s / 3600),
        s if s % 60 == 0 => format!("{}m", s / 60),
        s => format!("{s}s"),
    }
}

/// `"512KB"`, `"2MB"` or `"1GB"`, in bytes.
fn parse_size(text: &str) -> Option<u64> {
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    let n: u64 = text[..digits].parse().ok()?;
    let unit: u64 = match &text[digits..] {
        "KB" => 1024,
        "MB" => 1024 * 1024,
        "GB" => 1024 * 1024 * 1024,
        _ => return None,
    };
    n.checked_mul(unit)
}

/// A warning for every key of `table` that is not in `known`.
fn warn_unknown(
    table: &dyn TableLike,
    name: &str,
    known: &[&str],
    file: &str,
    text: &str,
    warnings: &mut Vec<String>,
) {
    for (key, item) in table.iter() {
        if !known.contains(&key) {
            warnings.push(format!(
                "{file}, line {}: [{name}] {key} is not a setting Zenith knows; ignored",
                line_of(text, item.span())
            ));
        }
    }
}

/// The table `name`, if the file has one. Something else under that name
/// is a warning, and the table's defaults.
fn section<'a>(
    doc: &'a Document<&str>,
    name: &str,
    file: &str,
    text: &str,
    warnings: &mut Vec<String>,
) -> Option<&'a dyn TableLike> {
    let item = doc.get(name)?;
    let table = item.as_table_like();
    if table.is_none() {
        warnings.push(format!(
            "{file}, line {}: {name} is not a table; using the defaults",
            line_of(text, item.span())
        ));
    }
    table
}

fn read_appearance(
    table: &dyn TableLike,
    file: &str,
    text: &str,
    warnings: &mut Vec<String>,
) -> Appearance {
    let mut warn = |item: &Item, message: String| {
        warnings.push(format!(
            "{file}, line {}: [appearance] {message}",
            line_of(text, item.span())
        ));
    };
    let mut appearance = Appearance::default();
    if let Some(item) = table.get("accent_mode") {
        match item.as_str() {
            Some("fixed") => appearance.accent_mode = AccentMode::Fixed,
            Some("windows") => appearance.accent_mode = AccentMode::Windows,
            Some(mode @ ("gradient" | "palette")) => warn(
                item,
                format!("accent_mode = \"{mode}\" arrives with the skin format; using fixed"),
            ),
            _ => warn(
                item,
                "accent_mode is not fixed or windows; using fixed".into(),
            ),
        }
    }
    if let Some(item) = table.get("accent") {
        match item.as_str().and_then(Rgb::parse) {
            Some(rgb) => appearance.accent = rgb,
            None => warn(
                item,
                "accent is not a colour like \"#00E5FF\"; using #00E5FF".into(),
            ),
        }
    }
    if let Some(item) = table.get("theme") {
        match item.as_str() {
            Some("dark") => appearance.theme = AppTheme::Dark,
            Some("light") => appearance.theme = AppTheme::Light,
            Some("system") => appearance.theme = AppTheme::System,
            _ => warn(
                item,
                "theme is not dark, light or system; using dark".into(),
            ),
        }
    }
    if let Some(item) = table.get("animations") {
        match item.as_bool() {
            Some(on) => appearance.animations = on,
            None => warn(item, "animations is not true or false; using true".into()),
        }
    }
    if let Some(item) = table.get("background") {
        match item.as_str().and_then(Background::parse) {
            Some(background) => appearance.background = background,
            None => warn(
                item,
                "background is not solid, transparent, image, acrylic or mica; using solid".into(),
            ),
        }
    }
    if let Some(item) = table.get("opacity") {
        match item
            .as_integer()
            .and_then(|n| u8::try_from(n).ok())
            .filter(|n| OPACITY.contains(n))
        {
            Some(n) => appearance.opacity = n,
            None => warn(
                item,
                "opacity is not a percentage from 10 to 100; using 100".into(),
            ),
        }
    }
    warn_unknown(
        table,
        "appearance",
        &[
            "accent_mode",
            "accent",
            "theme",
            "animations",
            "background",
            "opacity",
        ],
        file,
        text,
        warnings,
    );
    appearance
}

fn read_fonts(
    table: &dyn TableLike,
    file: &str,
    text: &str,
    warnings: &mut Vec<String>,
) -> UserFonts {
    let mut warn = |item: &Item, message: String| {
        warnings.push(format!(
            "{file}, line {}: [fonts] {message}",
            line_of(text, item.span())
        ));
    };
    let mut fonts = UserFonts::default();
    let roles: [(&str, &mut FontId); 5] = [
        ("settings", &mut fonts.settings),
        ("widget_text", &mut fonts.widget_text),
        ("widget_display", &mut fonts.widget_display),
        ("widget_mono", &mut fonts.widget_mono),
        ("dock_labels", &mut fonts.dock_labels),
    ];
    for (key, font) in roles {
        let Some(item) = table.get(key) else { continue };
        match item.as_str().and_then(FontId::parse) {
            // A skin's font belongs to that skin; there is no skin to look in here.
            Some(FontId::Skin(_)) => warn(
                item,
                format!("{key} names a skin's font, which only a skin can use; using default"),
            ),
            Some(id) => *font = id,
            None => warn(
                item,
                format!(
                    "{key} is not default, bundled:<id> or system:<Family Name>; using default"
                ),
            ),
        }
    }
    if let Some(item) = table.get("emoji") {
        match item.as_str().and_then(EmojiStyle::parse) {
            Some(style) => fonts.emoji = style,
            None => warn(
                item,
                "emoji is not emoji:noto-color, emoji:twemoji or plain; using emoji:noto-color"
                    .into(),
            ),
        }
    }
    if let Some(item) = table.get("use_my_fonts_in_every_skin") {
        match item.as_bool() {
            Some(on) => fonts.use_my_fonts_in_every_skin = on,
            None => warn(
                item,
                "use_my_fonts_in_every_skin is not true or false; using false".into(),
            ),
        }
    }
    warn_unknown(
        table,
        "fonts",
        &[
            "settings",
            "widget_text",
            "widget_display",
            "widget_mono",
            "dock_labels",
            "emoji",
            "use_my_fonts_in_every_skin",
        ],
        file,
        text,
        warnings,
    );
    fonts
}

/// Writes `[appearance] theme` into `path` and leaves the rest of the file
/// as it was. A file that isn't TOML is left alone and reported.
pub fn save_theme(path: &Path, theme: AppTheme) -> Result<(), ConfigError> {
    save_value(path, "appearance", "theme", Value::from(theme.as_str()))
}

/// Writes `[startup] start_with_windows` into `path` and leaves the rest of
/// the file as it was. A file that isn't TOML is left alone and reported.
pub fn save_start_with_windows(path: &Path, on: bool) -> Result<(), ConfigError> {
    save_value(path, "startup", "start_with_windows", Value::from(on))
}

/// Sets `[section] key` in `path` to `new`, keeping everything else.
fn save_value(path: &Path, section: &str, key: &str, new: Value) -> Result<(), ConfigError> {
    let file = file_name(path);
    let text = read(path)?.unwrap_or_default();
    let mut doc: DocumentMut = text.parse().map_err(|e| malformed(&file, &text, &e))?;
    let item = doc
        .entry(section)
        .or_insert_with(|| Item::Table(Table::new()));
    let Some(table) = item.as_table_like_mut() else {
        return Err(ConfigError::Malformed {
            file,
            line: 1,
            message: format!("{section} is not a table"),
        });
    };
    set_value(table, key, new);
    // Written beside the file and renamed over it, so a crash mid-write
    // leaves the old file whole.
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, doc.to_string())
        .and_then(|()| std::fs::rename(&tmp, path))
        .map_err(|source| ConfigError::Write { file, source })
}

/// Sets `key` to `new`, keeping a comment that follows the old value.
fn set_value(table: &mut dyn TableLike, key: &str, new: Value) {
    match table.get_mut(key).and_then(Item::as_value_mut) {
        Some(old) => {
            let decor = old.decor().clone();
            *old = new;
            *old.decor_mut() = decor;
        }
        None => {
            table.insert(key, Item::Value(new));
        }
    }
}

/// The file's text, or `None` if there is no file.
pub(crate) fn read(path: &Path) -> Result<Option<String>, ConfigError> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(ConfigError::Read {
            file: file_name(path),
            source,
        }),
    }
}

/// The name only: the folder is the user's path, which messages and logs
/// don't need.
pub(crate) fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| CONFIG_FILE.into())
}

pub(crate) fn malformed(file: &str, text: &str, e: &toml_edit::TomlError) -> ConfigError {
    ConfigError::Malformed {
        file: file.into(),
        line: line_of(text, e.span()),
        message: e.message().into(),
    }
}

/// The 1-based line `span` starts on.
pub(crate) fn line_of(text: &str, span: Option<std::ops::Range<usize>>) -> usize {
    let start = span.map_or(0, |s| s.start).min(text.len());
    text.as_bytes()[..start]
        .iter()
        .filter(|&&b| b == b'\n')
        .count()
        + 1
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    const SCRATCH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/test-scratch");

    /// A fresh scratch folder for one test, and the config file's path in it.
    fn scratch(name: &str) -> (PathBuf, PathBuf) {
        let dir = std::path::absolute(Path::new(SCRATCH))
            .unwrap()
            .join(format!("config-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join(CONFIG_FILE);
        (dir, file)
    }

    fn load_text(name: &str, text: &str) -> Result<Loaded, ConfigError> {
        let (dir, file) = scratch(name);
        fs::write(&file, text).unwrap();
        let loaded = load(&file);
        fs::remove_dir_all(&dir).unwrap();
        loaded
    }

    #[test]
    fn a_missing_file_is_the_defaults() {
        let (dir, file) = scratch("missing");
        let loaded = load(&file).unwrap();
        assert_eq!(
            loaded.appearance,
            Appearance {
                accent_mode: AccentMode::Fixed,
                accent: Rgb(0x00, 0xE5, 0xFF),
                theme: AppTheme::Dark,
                animations: true,
                background: Background::Solid,
                opacity: 100,
            }
        );
        assert!(loaded.warnings.is_empty());
        // Reading never creates the file.
        assert!(!file.exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn snap_startup_recovery_and_logging_are_read() {
        let loaded = load_text(
            "tables",
            r#"
[snap]
grid = false
grid_size = 16
edges = false
edge_gap = 0
widgets = false
widget_gap = 4
threshold = 12

[startup]
start_with_windows = true
start_delay = "500ms"
restore_session = false
show_cached_values = false

[recovery]
auto_restart = false
max_restarts = 5
crash_window = "5m"
hang_timeout = "45s"
write_minidump = true

[logging]
level = "debug"
max_file = "512KB"
keep_files = 3
keep_days = 7
redact = false

[logging.categories]
animation = "off"
perf = "trace"

[behaviour]
pause_fullscreen = true
"#,
        )
        .unwrap();
        assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
        assert_eq!(
            loaded.snap,
            SnapSettings {
                grid: false,
                grid_size: 16,
                edges: false,
                edge_gap: 0,
                widgets: false,
                widget_gap: 4,
                threshold: 12,
            }
        );
        assert_eq!(
            loaded.startup,
            Startup {
                start_with_windows: true,
                start_delay: Duration::from_millis(500),
                restore_session: false,
                show_cached_values: false,
            }
        );
        assert_eq!(
            loaded.recovery,
            Recovery {
                auto_restart: false,
                max_restarts: 5,
                crash_window: Duration::from_secs(300),
                hang_timeout: Duration::from_secs(45),
                write_minidump: true,
            }
        );
        assert_eq!(
            loaded.logging,
            Logging {
                level: Some(LogLevel::Debug),
                max_file: 512 * 1024,
                keep_files: 3,
                keep_days: 7,
                redact: false,
                categories: BTreeMap::from([
                    ("animation".to_owned(), LogLevel::Off),
                    ("perf".to_owned(), LogLevel::Trace),
                ]),
            }
        );
    }

    #[test]
    fn a_value_that_cannot_be_used_keeps_its_default_and_names_its_line() {
        let loaded = load_text(
            "bad-tables",
            "[snap]\ngrid_size = 0\ngrid = \"yes\"\n[recovery]\nhang_timeout = \"1s\"\ncrash_window = 120\n[logging]\nlevel = \"loud\"\nmax_file = \"2 MB\"\n[logging.categories]\nperf = 3\n",
        )
        .unwrap();
        assert_eq!(loaded.snap, SnapSettings::default());
        assert_eq!(loaded.recovery, Recovery::default());
        assert_eq!(loaded.logging, Logging::default());
        assert_eq!(
            loaded.warnings,
            [
                "config.toml, line 3: [snap] grid is not true or false; using true",
                "config.toml, line 2: [snap] grid_size is not a whole number from 1 to 256; using 8",
                "config.toml, line 6: [recovery] crash_window is not a time like \"30s\" or \"2m\" from 10s to 1h; using 2m",
                "config.toml, line 5: [recovery] hang_timeout is not a time like \"30s\" or \"2m\" from 5s to 10m; using 30s",
                "config.toml, line 8: [logging] level is not off, error, warn, info, debug or trace; using the default",
                "config.toml, line 9: [logging] max_file is not a size like \"2MB\" from 64 KB to 100 MB; using 2048 KB",
                "config.toml, line 11: [logging] categories: perf is not off, error, warn, info, debug or trace; using the default",
            ]
        );
    }

    #[test]
    fn a_key_or_a_table_zenith_does_not_know_is_a_warning() {
        let loaded = load_text(
            "unknown",
            "colour = \"red\"\n[appearance]\naccent_colour = \"#112233\"\n[fonts]\nheadings = \"default\"\n[snap]\nmagnet = true\n[startup]\nfast = true\n[recovery]\nretries = 2\n[logging]\nverbose = true\n[plugins]\nx = 1\n",
        )
        .unwrap();
        // Nothing known was touched.
        assert_eq!(loaded.appearance, Appearance::default());
        assert_eq!(loaded.snap, SnapSettings::default());
        assert_eq!(
            loaded.warnings,
            [
                "config.toml, line 3: [appearance] accent_colour is not a setting Zenith knows; ignored",
                "config.toml, line 5: [fonts] headings is not a setting Zenith knows; ignored",
                "config.toml, line 7: [snap] magnet is not a setting Zenith knows; ignored",
                "config.toml, line 9: [startup] fast is not a setting Zenith knows; ignored",
                "config.toml, line 11: [recovery] retries is not a setting Zenith knows; ignored",
                "config.toml, line 13: [logging] verbose is not a setting Zenith knows; ignored",
                "config.toml, line 1: colour is not something Zenith reads; ignored",
                "config.toml, line 14: plugins is not something Zenith reads; ignored",
            ]
        );
    }

    #[test]
    fn times_and_sizes_are_read_in_their_units() {
        assert_eq!(parse_duration("500ms"), Some(Duration::from_millis(500)));
        assert_eq!(parse_duration("5s"), Some(Duration::from_secs(5)));
        assert_eq!(parse_duration("2m"), Some(Duration::from_secs(120)));
        assert_eq!(parse_duration("1h"), Some(Duration::from_secs(3600)));
        for bad in ["", "s", "5", "5 s", "-5s", "5sec", "1.5s"] {
            assert_eq!(parse_duration(bad), None, "{bad}");
        }
        assert_eq!(parse_size("2MB"), Some(2 * 1024 * 1024));
        assert_eq!(parse_size("64KB"), Some(64 * 1024));
        for bad in ["2", "2mb", "2 MB", "MB"] {
            assert_eq!(parse_size(bad), None, "{bad}");
        }
        for (d, text) in [
            (500, "500ms"),
            (5_000, "5s"),
            (120_000, "2m"),
            (3_600_000, "1h"),
        ] {
            assert_eq!(show_duration(Duration::from_millis(d)), text);
        }
    }

    #[test]
    fn appearance_is_read() {
        let loaded = load_text(
            "read",
            "[appearance]\naccent_mode = \"windows\"\naccent = \"#ffb020\"\ntheme = \"system\"\nanimations = false\nbackground = \"mica\"\nopacity = 80\n",
        )
        .unwrap();
        assert_eq!(
            loaded.appearance,
            Appearance {
                accent_mode: AccentMode::Windows,
                accent: Rgb(0xFF, 0xB0, 0x20),
                theme: AppTheme::System,
                animations: false,
                background: Background::Mica,
                opacity: 80,
            }
        );
        assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    }

    #[test]
    fn a_value_that_cannot_be_used_is_its_default_and_a_warning_with_its_line() {
        let loaded = load_text(
            "bad-values",
            "# mine\n[appearance]\naccent_mode = \"gradient\"\naccent = \"cyan\"\ntheme = 3\nanimations = \"no\"\nbackground = \"glass\"\nopacity = 5\n",
        )
        .unwrap();
        assert_eq!(loaded.appearance, Appearance::default());
        assert_eq!(loaded.warnings.len(), 6, "{:?}", loaded.warnings);
        assert!(loaded.warnings[4].starts_with("config.toml, line 7: [appearance] background"));
        assert!(loaded.warnings[5].starts_with("config.toml, line 8: [appearance] opacity"));
        assert!(loaded.warnings[0].starts_with("config.toml, line 3: [appearance] accent_mode"));
        assert!(loaded.warnings[1].starts_with("config.toml, line 4: [appearance] accent"));
        assert!(loaded.warnings[2].starts_with("config.toml, line 5: [appearance] theme"));
        assert!(loaded.warnings[3].starts_with("config.toml, line 6: [appearance] animations"));
    }

    #[test]
    fn fonts_are_read() {
        let loaded = load_text(
            "fonts",
            "[fonts]\nwidget_text = \"system:Segoe UI\"\nwidget_display = \"bundled:fira-code-nf\"\nwidget_mono = \"default\"\nemoji = \"emoji:twemoji\"\nuse_my_fonts_in_every_skin = true\n",
        )
        .unwrap();
        assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
        assert_eq!(
            loaded.fonts,
            UserFonts {
                widget_text: FontId::System("Segoe UI".into()),
                widget_display: FontId::Bundled(crate::fonts::Bundled::FiraCodeNf),
                emoji: EmojiStyle::Twemoji,
                use_my_fonts_in_every_skin: true,
                ..UserFonts::default()
            }
        );
        // The other table is untouched by this one.
        assert_eq!(loaded.appearance, Appearance::default());
    }

    #[test]
    fn a_font_that_cannot_be_used_is_default_and_a_warning_with_its_line() {
        let loaded = load_text(
            "bad-fonts",
            "[fonts]\nwidget_text = \"Segoe UI\"\nwidget_mono = \"skin:fonts/a.ttf\"\nemoji = \"bundled:orbitron\"\nuse_my_fonts_in_every_skin = \"yes\"\n",
        )
        .unwrap();
        assert_eq!(loaded.fonts, UserFonts::default());
        assert_eq!(loaded.warnings.len(), 4, "{:?}", loaded.warnings);
        assert!(loaded.warnings[0].starts_with("config.toml, line 2: [fonts] widget_text"));
        assert!(loaded.warnings[1].starts_with("config.toml, line 3: [fonts] widget_mono"));
        assert!(loaded.warnings[2].starts_with("config.toml, line 4: [fonts] emoji"));
        assert!(loaded.warnings[3].starts_with("config.toml, line 5: [fonts] use_my_fonts"));
    }

    #[test]
    fn a_table_that_is_not_a_table_is_its_defaults_and_a_warning() {
        let loaded = load_text("not-a-table", "fonts = 3\nappearance = \"dark\"\n").unwrap();
        assert_eq!(loaded.fonts, UserFonts::default());
        assert_eq!(loaded.appearance, Appearance::default());
        assert_eq!(loaded.warnings.len(), 2, "{:?}", loaded.warnings);
    }

    #[test]
    fn a_malformed_file_names_the_file_and_the_line() {
        let e = load_text("malformed", "[appearance]\ntheme = \"dark\"\naccent = \n").unwrap_err();
        let message = e.to_string();
        assert!(message.starts_with("config.toml, line 3: "), "{message}");
    }

    #[test]
    fn colours_are_six_hex_digits_after_a_hash() {
        assert_eq!(Rgb::parse("#00E5FF"), Some(Rgb(0, 0xE5, 0xFF)));
        assert_eq!(Rgb::parse("00E5FF"), None);
        assert_eq!(Rgb::parse("#0EF"), None);
        assert_eq!(Rgb::parse("#00E5FG"), None);
        assert_eq!(Rgb::parse("#+0E5FF"), None);
    }

    #[test]
    fn the_theme_is_saved_in_the_file_asked_for_and_read_back() {
        let (dir, file) = scratch("save-new");
        save_theme(&file, AppTheme::Light).unwrap();
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            "[appearance]\ntheme = \"light\"\n"
        );
        assert_eq!(load(&file).unwrap().appearance.theme, AppTheme::Light);
        // Nothing else was left in the folder.
        let names: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, [CONFIG_FILE]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn saving_the_theme_keeps_the_rest_of_the_file() {
        let (dir, file) = scratch("save-keep");
        let before = "# my settings\n[snap]\ngrid = false\n\n[appearance]\naccent = \"#B44CFF\" # violet\ntheme = \"dark\"   # menus\n\n[future]\nkey = 1\n";
        fs::write(&file, before).unwrap();
        save_theme(&file, AppTheme::System).unwrap();
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            before.replace("theme = \"dark\"", "theme = \"system\"")
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_malformed_file_is_not_written_over() {
        let (dir, file) = scratch("save-malformed");
        let before = "[appearance\ntheme = \"dark\"\n";
        fs::write(&file, before).unwrap();
        let e = save_theme(&file, AppTheme::Light).unwrap_err();
        assert!(e.to_string().starts_with("config.toml, line 1: "), "{e}");
        assert_eq!(fs::read_to_string(&file).unwrap(), before);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn start_with_windows_is_saved_keeping_the_rest_and_read_back() {
        let (dir, file) = scratch("save-startup");
        let before = "[startup]\nstart_with_windows = false # Run value\nstart_delay = \"5s\"\n";
        fs::write(&file, before).unwrap();
        save_start_with_windows(&file, true).unwrap();
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            before.replace("= false", "= true")
        );
        assert!(load(&file).unwrap().startup.start_with_windows);
        fs::remove_dir_all(&dir).unwrap();
    }
}
