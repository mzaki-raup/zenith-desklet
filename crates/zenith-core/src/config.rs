//! `config.toml` in the data folder (DESIGN §8.3). `[appearance]` and
//! `[fonts]` are read so far, and `[appearance] theme` written (FEAT-0018,
//! FEAT-0019); the other tables arrive with FEAT-0025.
//!
//! The file is the user's: it is edited in place with `toml_edit`, so a
//! comment or a key this code doesn't know stays where it was.

use std::path::Path;

use toml_edit::{Document, DocumentMut, Item, Table, TableLike, Value, value};

use crate::fonts::{EmojiStyle, FontId, UserFonts};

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
}

/// `[appearance]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Appearance {
    pub accent_mode: AccentMode,
    /// The accent in fixed mode.
    pub accent: Rgb,
    pub theme: AppTheme,
    /// Off, and meters jump to their values instead of moving there.
    pub animations: bool,
}

impl Default for Appearance {
    /// Zenith Nova's cyan, fixed, the dark app theme, and animations on.
    fn default() -> Self {
        Self {
            accent_mode: AccentMode::Fixed,
            accent: Rgb(0x00, 0xE5, 0xFF),
            theme: AppTheme::Dark,
            animations: true,
        }
    }
}

/// What [`load`] read, and what it had to say about values it did not take.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Loaded {
    pub appearance: Appearance,
    pub fonts: UserFonts,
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
    Ok(Loaded {
        appearance,
        fonts,
        warnings,
    })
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
    fonts
}

/// Writes `[appearance] theme` into `path` and leaves the rest of the file
/// as it was. A file that isn't TOML is left alone and reported.
pub fn save_theme(path: &Path, theme: AppTheme) -> Result<(), ConfigError> {
    let file = file_name(path);
    let text = read(path)?.unwrap_or_default();
    let mut doc: DocumentMut = text.parse().map_err(|e| malformed(&file, &text, &e))?;
    let section = doc
        .entry("appearance")
        .or_insert_with(|| Item::Table(Table::new()));
    let Some(table) = section.as_table_like_mut() else {
        return Err(ConfigError::Malformed {
            file,
            line: 1,
            message: "appearance is not a table".into(),
        });
    };
    set_string(table, "theme", theme.as_str());
    // Written beside the file and renamed over it, so a crash mid-write
    // leaves the old file whole.
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, doc.to_string())
        .and_then(|()| std::fs::rename(&tmp, path))
        .map_err(|source| ConfigError::Write { file, source })
}

/// Sets `key` to `text`, keeping a comment that follows the old value.
fn set_string(table: &mut dyn TableLike, key: &str, text: &str) {
    match table.get_mut(key).and_then(Item::as_value_mut) {
        Some(old) => {
            let decor = old.decor().clone();
            *old = Value::from(text);
            *old.decor_mut() = decor;
        }
        None => {
            table.insert(key, value(text));
        }
    }
}

/// The file's text, or `None` if there is no file.
fn read(path: &Path) -> Result<Option<String>, ConfigError> {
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
fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| CONFIG_FILE.into())
}

fn malformed(file: &str, text: &str, e: &toml_edit::TomlError) -> ConfigError {
    ConfigError::Malformed {
        file: file.into(),
        line: line_of(text, e.span()),
        message: e.message().into(),
    }
}

/// The 1-based line `span` starts on.
fn line_of(text: &str, span: Option<std::ops::Range<usize>>) -> usize {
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
            }
        );
        assert!(loaded.warnings.is_empty());
        // Reading never creates the file.
        assert!(!file.exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn appearance_is_read() {
        let loaded = load_text(
            "read",
            "[appearance]\naccent_mode = \"windows\"\naccent = \"#ffb020\"\ntheme = \"system\"\nanimations = false\n",
        )
        .unwrap();
        assert_eq!(
            loaded.appearance,
            Appearance {
                accent_mode: AccentMode::Windows,
                accent: Rgb(0xFF, 0xB0, 0x20),
                theme: AppTheme::System,
                animations: false,
            }
        );
        assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    }

    #[test]
    fn a_value_that_cannot_be_used_is_its_default_and_a_warning_with_its_line() {
        let loaded = load_text(
            "bad-values",
            "# mine\n[appearance]\naccent_mode = \"gradient\"\naccent = \"cyan\"\ntheme = 3\nanimations = \"no\"\n",
        )
        .unwrap();
        assert_eq!(loaded.appearance, Appearance::default());
        assert_eq!(loaded.warnings.len(), 4, "{:?}", loaded.warnings);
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
}
