//! `layout.toml` in the data folder (DESIGN §4.5, §8.2): the widgets on the
//! desktop, each an `[[instance]]` with its place, its state and what it
//! changes about its type.
//!
//! Like `config.toml` the file is the user's: it is edited in place, so a
//! comment, a key this build doesn't know and an instance it can't read
//! stay where they were.

use std::path::Path;

use toml_edit::{
    Array, ArrayOfTables, Document, DocumentMut, InlineTable, Item, Table, TableLike, Value,
};

use crate::config::{Background, ConfigError, OPACITY, Rgb, file_name, line_of, malformed, read};
use crate::entrance::{Easing, Entrance};
use crate::fonts::{FontId, InstanceFonts};
use crate::snap::Rect;
use crate::widget::{InstanceId, OUTLINE_WIDTH_MAX, Outline, Setting, Settings, TypeId};

/// The longest side of a widget, in DIPs: its picture is kept in memory
/// whole, and a layout can come from someone else.
pub const MAX_SIDE: f32 = 4096.0;

/// The file's name inside the data folder.
pub const LAYOUT_FILE: &str = "layout.toml";

/// Where a widget sits among other windows (DESIGN §5.2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ZOrder {
    #[default]
    OnDesktop,
    Normal,
    Topmost,
}

impl ZOrder {
    /// The value written to `layout.toml`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OnDesktop => "desktop",
            Self::Normal => "normal",
            Self::Topmost => "topmost",
        }
    }

    /// Reads what [`ZOrder::as_str`] writes.
    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "desktop" => Self::OnDesktop,
            "normal" => Self::Normal,
            "topmost" => Self::Topmost,
            _ => return None,
        })
    }
}

/// One `[[instance]]`: a widget and where and how it is shown.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub id: InstanceId,
    pub type_id: TypeId,
    /// The user's name for it, if they gave one.
    pub name: Option<String>,
    /// 0 is the primary monitor.
    pub monitor: u32,
    /// The top-left corner, as percentages of the monitor's work area, so
    /// a layout survives another screen.
    pub pos: (f32, f32),
    /// Width and height in DIPs, if the file gives them.
    pub size: Option<(f32, f32)>,
    pub locked: bool,
    pub click_through: bool,
    /// `false` once closed from its menu, until it is shown again.
    pub visible: bool,
    pub z_order: ZOrder,
    /// This instance's own accent (DESIGN §4.4).
    pub accent: Option<Rgb>,
    /// Its own secondary colour, else `[appearance]`'s for its accent.
    pub secondary: Option<Rgb>,
    /// Its own main and label text colours, else `[appearance]`'s.
    pub text: Option<Rgb>,
    pub label: Option<Rgb>,
    /// Its own frame line (`outline`, `outline_width`, `outline_opacity`),
    /// else the theme's.
    pub outline: Option<Outline>,
    /// Its own background, else `[appearance] background`.
    pub background: Option<Background>,
    /// The picture of an `image` background: an absolute path the user
    /// chose, outside the data folder by nature (security.md).
    pub background_image: Option<String>,
    /// How much of a `solid` panel shows, in percent (0 to 100), under
    /// text that stays whole; else the theme's `bg` token decides.
    pub background_opacity: Option<u8>,
    /// Its own opacity in percent, else `[appearance] opacity`.
    pub opacity: Option<u8>,
    /// How it comes in and goes, and how that moves, else `[appearance]`'s.
    pub entrance: Option<Entrance>,
    pub easing: Option<Easing>,
    /// Its own font for each role a widget draws in (DESIGN §13.2).
    pub fonts: InstanceFonts,
    /// Only what this instance sets; the rest follows its type.
    pub settings: Settings,
}

impl Placed {
    /// A new instance at the top-left of the primary monitor, unlocked, on
    /// the desktop, with nothing of its own.
    pub fn new(id: InstanceId, type_id: TypeId) -> Self {
        Self {
            id,
            type_id,
            name: None,
            monitor: 0,
            pos: (0.0, 0.0),
            size: None,
            locked: false,
            click_through: false,
            visible: true,
            z_order: ZOrder::default(),
            accent: None,
            secondary: None,
            text: None,
            label: None,
            outline: None,
            background: None,
            background_image: None,
            background_opacity: None,
            opacity: None,
            entrance: None,
            easing: None,
            fonts: InstanceFonts::default(),
            settings: Settings::new(),
        }
    }
}

/// What [`load`] read, and what it had to say about what it did not take.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Loaded {
    pub instances: Vec<Placed>,
    /// One line per value replaced by its default and per instance left out.
    pub warnings: Vec<String>,
}

const KEYS: [&str; 27] = [
    "id",
    "type",
    "name",
    "monitor",
    "pos",
    "size",
    "locked",
    "click_through",
    "visible",
    "z_order",
    "accent",
    "secondary",
    "text",
    "label",
    "outline",
    "outline_width",
    "outline_opacity",
    "settings",
    "background",
    "background_image",
    "background_opacity",
    "opacity",
    "entrance",
    "entrance_easing",
    "font_text",
    "font_display",
    "font_mono",
];

/// Reads `path`. `None` if there is no file. A value that can't be used is
/// its default and a warning; an instance without a usable `id` and `type`
/// is left out with a warning (and left in the file by [`save`]); a file
/// that isn't TOML is an error naming the file and the line.
pub fn load(path: &Path) -> Result<Option<Loaded>, ConfigError> {
    let Some(text) = read(path)? else {
        return Ok(None);
    };
    let file = file_name(path);
    // Read-only, which keeps where each value is in the text.
    let doc = Document::parse(text.as_str()).map_err(|e| malformed(&file, &text, &e))?;
    let mut loaded = Loaded::default();
    for (name, item) in doc.iter() {
        if name != "instance" && name != crate::migrate::KEY {
            loaded.warnings.push(format!(
                "{file}, line {}: {name} is not something Zenith reads; ignored",
                line_of(&text, item.span())
            ));
        }
    }
    let Some(item) = doc.get("instance") else {
        return Ok(Some(loaded));
    };
    let Some(tables) = item.as_array_of_tables() else {
        loaded.warnings.push(format!(
            "{file}, line {}: instance is not a list of [[instance]] tables; ignored",
            line_of(&text, item.span())
        ));
        return Ok(Some(loaded));
    };
    for table in tables {
        let line = line_of(&text, table.span());
        let at = format!("{file}, line {line}");
        match identity(table) {
            Ok((id, _)) if loaded.instances.iter().any(|p| p.id == id) => loaded
                .warnings
                .push(format!("{at}: a second {id}; left out")),
            Ok((id, type_id)) => {
                let placed = read_instance(table, id, type_id, &file, &text, &mut loaded.warnings);
                loaded.instances.push(placed);
            }
            Err(why) => loaded
                .warnings
                .push(format!("{at}: an instance {why}; left out")),
        }
    }
    Ok(Some(loaded))
}

/// The `id` and `type` of an `[[instance]]`, or why it has none.
fn identity(table: &Table) -> Result<(InstanceId, TypeId), String> {
    let id = table
        .get("id")
        .and_then(Item::as_str)
        .ok_or("without an id like \"clock#1\"")?;
    let id: InstanceId = id.parse().map_err(|e| format!("whose id is wrong ({e})"))?;
    let type_id = table
        .get("type")
        .and_then(Item::as_str)
        .filter(|t| !t.is_empty())
        .ok_or_else(|| format!("({id}) without a type like \"zenith-nova/clock\""))?;
    Ok((id, TypeId::new(type_id)))
}

fn read_instance(
    table: &Table,
    id: InstanceId,
    type_id: TypeId,
    file: &str,
    text: &str,
    warnings: &mut Vec<String>,
) -> Placed {
    let mut placed = Placed::new(id, type_id);
    let label = placed.id.to_string();
    let mut warn = |item: &Item, message: String| {
        warnings.push(format!(
            "{file}, line {}: {label}: {message}",
            line_of(text, item.span())
        ));
    };
    if let Some(item) = table.get("name") {
        match item.as_str() {
            Some(name) => placed.name = Some(name.to_owned()),
            None => warn(item, "name is not text; left unnamed".into()),
        }
    }
    if let Some(item) = table.get("monitor") {
        match item.as_integer().and_then(|n| u32::try_from(n).ok()) {
            Some(n) => placed.monitor = n,
            None => warn(item, "monitor is not a whole number from 0; using 0".into()),
        }
    }
    if let Some(item) = table.get("pos") {
        match pair(item, |v| v.as_str().and_then(parse_percent)) {
            Some(pos) => placed.pos = pos,
            None => warn(
                item,
                "pos is not two percentages like [\"2%\", \"60%\"]; using [\"0%\", \"0%\"]".into(),
            ),
        }
    }
    if let Some(item) = table.get("size") {
        let number = |v: &Value| {
            v.as_float()
                .or_else(|| v.as_integer().map(|n| n as f64))
                .filter(|n| (1.0..=f64::from(MAX_SIDE)).contains(n))
                .map(|n| n as f32)
        };
        match pair(item, number) {
            Some(size) => placed.size = Some(size),
            None => warn(
                item,
                "size is not a width and a height like [420, 220]; using the widget's own".into(),
            ),
        }
    }
    let mut flag = |key: &str, into: &mut bool| {
        if let Some(item) = table.get(key) {
            match item.as_bool() {
                Some(on) => *into = on,
                None => warn(item, format!("{key} is not true or false; using {into}")),
            }
        }
    };
    flag("locked", &mut placed.locked);
    flag("click_through", &mut placed.click_through);
    flag("visible", &mut placed.visible);
    if let Some(item) = table.get("z_order") {
        match item.as_str().and_then(ZOrder::parse) {
            Some(z) => placed.z_order = z,
            None => warn(
                item,
                "z_order is not desktop, normal or topmost; using desktop".into(),
            ),
        }
    }
    if let Some(item) = table.get("accent") {
        match item.as_str().and_then(Rgb::parse) {
            Some(rgb) => placed.accent = Some(rgb),
            None => warn(
                item,
                "accent is not a colour like \"#2EF2A0\"; using the theme's".into(),
            ),
        }
    }
    if let Some(item) = table.get("secondary") {
        match item.as_str().and_then(Rgb::parse) {
            Some(rgb) => placed.secondary = Some(rgb),
            None => warn(
                item,
                "secondary is not a colour like \"#B44CFF\"; using the theme's".into(),
            ),
        }
    }
    if let Some(item) = table.get("text") {
        match item.as_str().and_then(Rgb::parse) {
            Some(rgb) => placed.text = Some(rgb),
            None => warn(
                item,
                "text is not a colour like \"#E6F1FF\"; using the theme's".into(),
            ),
        }
    }
    if let Some(item) = table.get("label") {
        match item.as_str().and_then(Rgb::parse) {
            Some(rgb) => placed.label = Some(rgb),
            None => warn(
                item,
                "label is not a colour like \"#7A8BA8\"; using the theme's".into(),
            ),
        }
    }
    if let Some(item) = table.get("outline") {
        match item.as_str().and_then(Rgb::parse) {
            Some(rgb) => placed.outline = Some(Outline::new(rgb)),
            None => warn(
                item,
                "outline is not a colour like \"#00E5FF\"; using the theme's".into(),
            ),
        }
    }
    // Only an instance with an outline colour has a width and an opacity.
    if let Some(item) = table.get("outline_width") {
        let width = item
            .as_float()
            .or_else(|| item.as_integer().map(|n| n as f64))
            .map(|n| n as f32)
            .filter(|n| (0.0..=OUTLINE_WIDTH_MAX).contains(n));
        match (width, placed.outline.as_mut()) {
            (Some(width), Some(outline)) => outline.width = width,
            (Some(_), None) => {}
            (None, _) => warn(
                item,
                format!("outline_width is not a number from 0 to {OUTLINE_WIDTH_MAX}; using 1"),
            ),
        }
    }
    if let Some(item) = table.get("outline_opacity") {
        let opacity = item
            .as_integer()
            .and_then(|n| u8::try_from(n).ok())
            .filter(|n| *n <= 100);
        match (opacity, placed.outline.as_mut()) {
            (Some(opacity), Some(outline)) => outline.opacity = opacity,
            (Some(_), None) => {}
            (None, _) => warn(
                item,
                "outline_opacity is not a percentage from 0 to 100; using 100".into(),
            ),
        }
    }
    for (role, key) in InstanceFonts::ROLES {
        let Some(item) = table.get(key) else { continue };
        match item.as_str().and_then(FontId::parse) {
            // There is no skin to look in before M3.
            Some(FontId::Skin(_)) | None => warn(
                item,
                format!(
                    "{key} is not default, bundled:<id> or system:<Family Name>; using the app's"
                ),
            ),
            Some(id) => {
                placed.fonts.set(role, id);
            }
        }
    }
    if let Some(item) = table.get("background") {
        match item.as_str().and_then(Background::parse) {
            Some(background) => placed.background = Some(background),
            None => warn(
                item,
                "background is not solid, transparent, image, acrylic or mica; using the default"
                    .into(),
            ),
        }
    }
    if let Some(item) = table.get("background_image") {
        match item.as_str().filter(|p| !p.is_empty()) {
            Some(path) => placed.background_image = Some(path.to_owned()),
            None => warn(
                item,
                "background_image is not a file's path; ignored".into(),
            ),
        }
    }
    if let Some(item) = table.get("background_opacity") {
        match item
            .as_integer()
            .and_then(|n| u8::try_from(n).ok())
            .filter(|n| *n <= 100)
        {
            Some(n) => placed.background_opacity = Some(n),
            None => warn(
                item,
                "background_opacity is not a percentage from 0 to 100; using the theme's".into(),
            ),
        }
    }
    if let Some(item) = table.get("entrance") {
        placed.entrance = item.as_str().and_then(Entrance::parse);
        if placed.entrance.is_none() {
            warn(
                item,
                "entrance is not one Zenith has; using the default".into(),
            );
        }
    }
    if let Some(item) = table.get("entrance_easing") {
        placed.easing = item.as_str().and_then(Easing::parse);
        if placed.easing.is_none() {
            warn(
                item,
                "entrance_easing is not one Zenith has; using the default".into(),
            );
        }
    }
    if let Some(item) = table.get("opacity") {
        match item
            .as_integer()
            .and_then(|n| u8::try_from(n).ok())
            .filter(|n| OPACITY.contains(n))
        {
            Some(n) => placed.opacity = Some(n),
            None => warn(
                item,
                "opacity is not a percentage from 10 to 100; using the default".into(),
            ),
        }
    }
    if let Some(item) = table.get("settings") {
        match item.as_table_like() {
            Some(settings) => {
                for (key, item) in settings.iter() {
                    match setting(item) {
                        Some(value) => {
                            placed.settings.insert(key.to_owned(), value);
                        }
                        None => warn(
                            item,
                            format!(
                                "settings: {key} is a kind of value Zenith doesn't use; ignored"
                            ),
                        ),
                    }
                }
            }
            None => warn(item, "settings is not a table; ignored".into()),
        }
    }
    // Corner Brackets was a switch before Widget Corner was a choice
    // (FEAT-0117): off stays off.
    if let Some(Setting::Bool(on)) = placed.settings.remove("brackets")
        && !on
        && !placed.settings.contains_key("corner")
    {
        placed
            .settings
            .insert("corner".into(), Setting::Text("none".into()));
    }
    for (key, item) in table.iter() {
        if !KEYS.contains(&key) {
            warn(
                item,
                format!("{key} is not something Zenith knows; ignored"),
            );
        }
    }
    placed
}

/// The two values of a two-item array, each read by `read`.
fn pair<T>(item: &Item, read: impl Fn(&Value) -> Option<T>) -> Option<(T, T)> {
    let array = item.as_array()?;
    if array.len() != 2 {
        return None;
    }
    Some((read(array.get(0)?)?, read(array.get(1)?)?))
}

/// `"12.5%"`. A widget may hang a little off its monitor, no further.
fn parse_percent(text: &str) -> Option<f32> {
    let n: f32 = text.strip_suffix('%')?.trim().parse().ok()?;
    (-100.0..=200.0).contains(&n).then_some(n)
}

/// Two decimals at most, and none that say nothing: `2%`, `12.5%`.
fn show_percent(n: f32) -> String {
    let text = format!("{n:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    format!("{}%", if text == "-0" { "0" } else { text })
}

/// A setting as an instance holds it, from the file. `None` for a date or
/// a time, which no setting is.
fn setting(item: &Item) -> Option<Setting> {
    match item {
        Item::Value(value) => setting_value(value),
        Item::Table(table) => settings_of(table),
        Item::ArrayOfTables(tables) => tables
            .iter()
            .map(|t| settings_of(t))
            .collect::<Option<Vec<_>>>()
            .map(Setting::List),
        Item::None => None,
    }
}

fn setting_value(value: &Value) -> Option<Setting> {
    Some(match value {
        Value::Boolean(b) => Setting::Bool(*b.value()),
        Value::Integer(n) => Setting::Integer(*n.value()),
        Value::Float(n) => Setting::Float(*n.value()),
        Value::String(s) => Setting::Text(s.value().clone()),
        Value::Array(array) => Setting::List(
            array
                .iter()
                .map(setting_value)
                .collect::<Option<Vec<_>>>()?,
        ),
        Value::InlineTable(table) => return settings_of(table),
        Value::Datetime(_) => return None,
    })
}

pub(crate) fn settings_of(table: &dyn TableLike) -> Option<Setting> {
    table
        .iter()
        .map(|(key, item)| Some((key.to_owned(), setting(item)?)))
        .collect::<Option<Settings>>()
        .map(Setting::Table)
}

/// A setting as the file holds it. A table inside a setting is written
/// inline, as DESIGN §4.5 shows them.
pub(crate) fn setting_to_value(setting: &Setting) -> Value {
    match setting {
        Setting::Bool(b) => Value::from(*b),
        Setting::Integer(n) => Value::from(*n),
        Setting::Float(n) => Value::from(*n),
        Setting::Text(s) => Value::from(s.as_str()),
        Setting::List(list) => Value::Array(list.iter().map(setting_to_value).collect::<Array>()),
        Setting::Table(table) => {
            let mut inline = InlineTable::new();
            for (key, value) in table {
                inline.insert(key, setting_to_value(value));
            }
            Value::InlineTable(inline)
        }
    }
}

/// Writes `instances` into `path` as its `[[instance]]` tables, in that
/// order. An instance already in the file keeps its comments and any key
/// this build doesn't know; one no longer in `instances` goes; a table
/// [`load`] could not read as an instance stays, at the end. A file that
/// isn't TOML is left alone and reported.
pub fn save(path: &Path, instances: &[Placed]) -> Result<(), ConfigError> {
    let file = file_name(path);
    let text = read(path)?.unwrap_or_default();
    let mut doc: DocumentMut = text.parse().map_err(|e| malformed(&file, &text, &e))?;
    let old: Vec<Table> = match doc.get("instance") {
        None => Vec::new(),
        Some(item) => match item.as_array_of_tables() {
            Some(tables) => tables.iter().cloned().collect(),
            None => {
                return Err(ConfigError::Malformed {
                    line: line_of(&text, item.span()),
                    file,
                    message: "instance is not a list of [[instance]] tables".into(),
                });
            }
        },
    };
    let mut tables = ArrayOfTables::new();
    for placed in instances {
        let mut table = old
            .iter()
            .find(|t| identity(t).is_ok_and(|(id, _)| id == placed.id))
            .cloned()
            .unwrap_or_default();
        write_instance(&mut table, placed);
        tables.push(table);
    }
    for unread in old.iter().filter(|t| identity(t).is_err()) {
        tables.push(unread.clone());
    }
    if tables.is_empty() {
        doc.remove("instance");
    } else {
        doc.insert("instance", Item::ArrayOfTables(tables));
    }
    // Written beside the file and renamed over it, so a crash mid-write
    // leaves the old file whole.
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, doc.to_string())
        .and_then(|()| std::fs::rename(&tmp, path))
        .map_err(|source| ConfigError::Write { file, source })
}

fn write_instance(table: &mut Table, placed: &Placed) {
    put(table, "id", Some(Value::from(placed.id.to_string())));
    put(table, "type", Some(Value::from(placed.type_id.as_str())));
    put(table, "name", placed.name.as_deref().map(Value::from));
    put(
        table,
        "monitor",
        Some(Value::from(i64::from(placed.monitor))),
    );
    let pos: Array = [placed.pos.0, placed.pos.1]
        .into_iter()
        .map(show_percent)
        .collect();
    put(table, "pos", Some(Value::Array(pos)));
    let size = placed.size.map(|(w, h)| {
        Value::Array(
            [w, h]
                .into_iter()
                .map(|n| i64::from(n.round() as i32))
                .collect(),
        )
    });
    put(table, "size", size);
    put(table, "locked", Some(Value::from(placed.locked)));
    // The rest only when it isn't the default, so a plain file stays plain.
    put(
        table,
        "click_through",
        placed.click_through.then(|| Value::from(true)),
    );
    put(
        table,
        "visible",
        (!placed.visible).then(|| Value::from(false)),
    );
    put(
        table,
        "z_order",
        (placed.z_order != ZOrder::default()).then(|| Value::from(placed.z_order.as_str())),
    );
    let accent = placed
        .accent
        .map(|Rgb(r, g, b)| Value::from(format!("#{r:02X}{g:02X}{b:02X}")));
    put(table, "accent", accent);
    put(
        table,
        "secondary",
        placed.secondary.map(|rgb| Value::from(rgb.hex())),
    );
    put(table, "text", placed.text.map(|rgb| Value::from(rgb.hex())));
    put(
        table,
        "label",
        placed.label.map(|rgb| Value::from(rgb.hex())),
    );
    let outline = placed.outline.map(Outline::clamped);
    put(
        table,
        "outline",
        outline.map(|o| Value::from(o.color.hex())),
    );
    put(
        table,
        "outline_width",
        outline.map(|o| Value::from(f64::from(o.width))),
    );
    put(
        table,
        "outline_opacity",
        outline.map(|o| Value::from(i64::from(o.opacity))),
    );
    put(
        table,
        "background",
        placed.background.map(|b| Value::from(b.as_str())),
    );
    put(
        table,
        "background_image",
        placed.background_image.as_deref().map(Value::from),
    );
    put(
        table,
        "background_opacity",
        placed.background_opacity.map(|n| Value::from(i64::from(n))),
    );
    put(
        table,
        "opacity",
        placed.opacity.map(|n| Value::from(i64::from(n))),
    );
    put(
        table,
        "entrance",
        placed.entrance.map(|e| Value::from(e.as_str())),
    );
    put(
        table,
        "entrance_easing",
        placed.easing.map(|e| Value::from(e.as_str())),
    );
    for (role, key) in InstanceFonts::ROLES {
        let own = placed
            .fonts
            .for_role(role)
            .filter(|id| **id != FontId::Default);
        put(table, key, own.map(|id| Value::from(id.to_string())));
    }
    if placed.settings.is_empty() {
        table.remove("settings");
    } else {
        // Whole, as resolving an instance takes them: a setting the
        // instance no longer has must not stay in the file.
        let mut settings = Table::new();
        for (key, value) in &placed.settings {
            settings.insert(key, Item::Value(setting_to_value(value)));
        }
        table.insert("settings", Item::Table(settings));
    }
}

/// Sets `key` to `new`, keeping a comment that follows the old value, or
/// takes the key out.
fn put(table: &mut Table, key: &str, new: Option<Value>) {
    let Some(new) = new else {
        table.remove(key);
        return;
    };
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

/// Which of `work_areas` (the monitors' work areas, the primary first) a
/// widget at `rect` is on, and its top-left corner as percentages of that
/// area: the one it overlaps most, or the nearest if it is on none.
/// Monitor 0 and the pixels as percentages of nothing if there is none.
pub fn locate(rect: Rect, work_areas: &[Rect]) -> (u32, (f32, f32)) {
    let overlap = |w: &Rect| {
        let across = (rect.right.min(w.right) - rect.left.max(w.left)).max(0);
        let down = (rect.bottom.min(w.bottom) - rect.top.max(w.top)).max(0);
        i64::from(across) * i64::from(down)
    };
    let distance = |w: &Rect| {
        let (x, y) = ((rect.left + rect.right) / 2, (rect.top + rect.bottom) / 2);
        let dx = i64::from((w.left - x).max(x - w.right).max(0));
        let dy = i64::from((w.top - y).max(y - w.bottom).max(0));
        dx * dx + dy * dy
    };
    let best = work_areas
        .iter()
        .enumerate()
        // The first of equals: the primary monitor before the others.
        .min_by_key(|(n, w)| (std::cmp::Reverse(overlap(w)), distance(w), *n));
    let Some((n, work)) = best else {
        return (0, (0.0, 0.0));
    };
    let percent = |at: i32, from: i32, span: i32| {
        let p = f64::from(at - from) / f64::from(span.max(1)) * 100.0;
        ((p * 100.0).round() / 100.0) as f32
    };
    (
        n as u32,
        (
            percent(rect.left, work.left, work.width()),
            percent(rect.top, work.top, work.height()),
        ),
    )
}

/// The top-left corner, in pixels, of a widget at `pos` percent of monitor
/// `monitor`'s work area. A monitor that isn't there is the primary one.
pub fn place(monitor: u32, pos: (f32, f32), work_areas: &[Rect]) -> (i32, i32) {
    let Some(work) = work_areas.get(monitor as usize).or(work_areas.first()) else {
        return (0, 0);
    };
    let at = |from: i32, span: i32, percent: f32| {
        from + (f64::from(span) * f64::from(percent) / 100.0).round() as i32
    };
    (
        at(work.left, work.width(), pos.0),
        at(work.top, work.height(), pos.1),
    )
}

/// The most characters a widget's name may have.
pub const NAME_MAX: usize = 40;

/// `name` as a widget may be called: trimmed, 1 to [`NAME_MAX`] characters
/// of any script, none of them a control character. `None` otherwise.
pub fn valid_name(name: &str) -> Option<String> {
    let name = name.trim();
    let count = name.chars().count();
    ((1..=NAME_MAX).contains(&count) && !name.chars().any(char::is_control))
        .then(|| name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_one_to_forty_characters_of_any_script() {
        assert_eq!(valid_name("Clock"), Some("Clock".into()));
        assert_eq!(valid_name("  Game server  "), Some("Game server".into()));
        assert_eq!(valid_name("ساعة 時計 🕐"), Some("ساعة 時計 🕐".into()));
        assert_eq!(valid_name("x"), Some("x".into()));
        // Characters are counted, not bytes.
        let forty = "時".repeat(40);
        assert_eq!(valid_name(&forty), Some(forty.clone()));
        assert_eq!(valid_name(&format!("{forty}時")), None);
        assert_eq!(valid_name(""), None);
        assert_eq!(valid_name("   "), None);
        assert_eq!(valid_name("two\nlines"), None);
    }
    use std::fs;
    use std::path::PathBuf;

    const SCRATCH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/test-scratch");

    /// A fresh scratch folder for one test, and the layout file's path in it.
    fn scratch(name: &str) -> (PathBuf, PathBuf) {
        let dir = std::path::absolute(Path::new(SCRATCH))
            .unwrap()
            .join(format!("layout-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join(LAYOUT_FILE);
        (dir, file)
    }

    fn load_text(name: &str, text: &str) -> Result<Option<Loaded>, ConfigError> {
        let (dir, file) = scratch(name);
        fs::write(&file, text).unwrap();
        let loaded = load(&file);
        fs::remove_dir_all(&dir).unwrap();
        loaded
    }

    fn placed(id: &str, type_id: &str) -> Placed {
        Placed::new(id.parse().unwrap(), TypeId::new(type_id))
    }

    /// DESIGN §4.5's example, with every key an instance can have.
    const EXAMPLE: &str = r##"[[instance]]
id       = "log-scroller#1"
type     = "zenith-nova/log-scroller"
name     = "System events"
monitor  = 0
pos      = ["2%", "60%"]
size     = [420, 220]
locked   = true

[instance.settings]
sources = [{ kind = "eventlog", channel = "System", min_level = "warning" }]
lines = 12
wrap = false
speed = 1.5

[[instance]]
id       = "clock#2"
type     = "zenith-nova/clock"
monitor  = 1
pos      = ["70.25%", "5%"]
locked   = true
click_through = true
visible  = false
z_order  = "topmost"
accent   = "#2EF2A0"          # per-instance accent override
secondary = "#FFB020"
text     = "#FFE9C2"
label    = "#9C8A6B"
outline  = "#FF4D9A"
outline_width = 2.5
outline_opacity = 60
font_text = "system:Georgia"
font_mono = "bundled:fira-code-nf"
background = "image"
background_image = 'D:\Pictures\nebula.png'
background_opacity = 85
opacity  = 70
entrance = "glitch"
entrance_easing = "spring"
"##;

    #[test]
    fn a_missing_file_is_no_layout_and_reading_never_makes_one() {
        let (dir, file) = scratch("missing");
        assert_eq!(load(&file).unwrap(), None);
        assert!(!file.exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    /// FEAT-0117: Corner Brackets was a switch.
    #[test]
    fn corner_brackets_switched_off_is_no_widget_corner() {
        let read = |settings: &str| {
            let text = format!(
                "[[instance]]\nid = \"clock#1\"\ntype = \"zenith-nova/clock\"\nmonitor = 0\npos = [\"2%\", \"6%\"]\n{settings}"
            );
            let loaded = load_text("corners", &text).unwrap().unwrap();
            loaded.instances[0].settings.clone()
        };
        let none = Setting::Text("none".into());
        let off = read("settings = { brackets = false }\n");
        assert_eq!(off, Settings::from([("corner".to_owned(), none)]));
        // On is what a widget is without being told.
        assert_eq!(read("settings = { brackets = true }\n"), Settings::new());
        // What was chosen since is kept.
        let star = Setting::Text("star".into());
        let chosen = read("settings = { brackets = false, corner = \"star\" }\n");
        assert_eq!(chosen, Settings::from([("corner".to_owned(), star)]));
    }

    #[test]
    fn instances_are_read_with_everything_they_hold() {
        let loaded = load_text("read", EXAMPLE).unwrap().unwrap();
        assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
        let source = Settings::from([
            ("kind".to_owned(), Setting::Text("eventlog".into())),
            ("channel".to_owned(), Setting::Text("System".into())),
            ("min_level".to_owned(), Setting::Text("warning".into())),
        ]);
        assert_eq!(
            loaded.instances,
            [
                Placed {
                    name: Some("System events".into()),
                    pos: (2.0, 60.0),
                    size: Some((420.0, 220.0)),
                    locked: true,
                    settings: Settings::from([
                        (
                            "sources".to_owned(),
                            Setting::List(vec![Setting::Table(source)])
                        ),
                        ("lines".to_owned(), Setting::Integer(12)),
                        ("wrap".to_owned(), Setting::Bool(false)),
                        ("speed".to_owned(), Setting::Float(1.5)),
                    ]),
                    ..placed("log-scroller#1", "zenith-nova/log-scroller")
                },
                Placed {
                    monitor: 1,
                    pos: (70.25, 5.0),
                    locked: true,
                    click_through: true,
                    visible: false,
                    z_order: ZOrder::Topmost,
                    accent: Some(Rgb(0x2E, 0xF2, 0xA0)),
                    secondary: Some(Rgb(0xFF, 0xB0, 0x20)),
                    text: Some(Rgb(0xFF, 0xE9, 0xC2)),
                    label: Some(Rgb(0x9C, 0x8A, 0x6B)),
                    outline: Some(Outline {
                        color: Rgb(0xFF, 0x4D, 0x9A),
                        width: 2.5,
                        opacity: 60,
                    }),
                    background: Some(Background::Image),
                    background_image: Some(r"D:\Pictures\nebula.png".into()),
                    background_opacity: Some(85),
                    opacity: Some(70),
                    entrance: Some(Entrance::Glitch),
                    easing: Some(Easing::Spring),
                    fonts: InstanceFonts {
                        text: FontId::System("Georgia".into()),
                        display: FontId::Default,
                        mono: FontId::Bundled(crate::fonts::Bundled::FiraCodeNf),
                    },
                    ..placed("clock#2", "zenith-nova/clock")
                },
            ]
        );
    }

    #[test]
    fn what_is_saved_is_read_back_the_same_and_lands_in_the_data_folder() {
        let (dir, file) = scratch("round-trip");
        let instances = load_text("round-trip-source", EXAMPLE)
            .unwrap()
            .unwrap()
            .instances;
        save(&file, &instances).unwrap();
        // The file and nothing else: the temporary file was renamed.
        let names: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        assert_eq!(names, [LAYOUT_FILE]);
        let again = load(&file).unwrap().unwrap();
        assert!(again.warnings.is_empty(), "{:?}", again.warnings);
        assert_eq!(again.instances, instances);
        // And a second save changes nothing.
        let first = fs::read_to_string(&file).unwrap();
        save(&file, &again.instances).unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), first);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_new_file_is_written_plainly() {
        let (dir, file) = scratch("plain");
        let mut clock = placed("clock#1", "zenith-nova/clock");
        clock.pos = (3.127, 11.0);
        clock.size = Some((272.0, 88.0));
        save(&file, &[clock]).unwrap();
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            "[[instance]]\nid = \"clock#1\"\ntype = \"zenith-nova/clock\"\nmonitor = 0\npos = [\"3.13%\", \"11%\"]\nsize = [272, 88]\nlocked = false\n"
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_save_keeps_comments_unknown_keys_and_instances_it_could_not_read() {
        let (dir, file) = scratch("in-place");
        fs::write(
            &file,
            "# My desk\n[[instance]]\nid = \"clock#1\"\ntype = \"zenith-nova/clock\"\nlocked = false # until I like its place\nglow = \"strong\"\n\n[[instance]]\ntype = \"someone/else\"\nnote = \"no id\"\n\n[[instance]]\nid = \"network#1\"\ntype = \"zenith-nova/network\"\n",
        )
        .unwrap();
        let loaded = load(&file).unwrap().unwrap();
        assert_eq!(
            loaded.warnings,
            [
                "layout.toml, line 6: clock#1: glow is not something Zenith knows; ignored",
                "layout.toml, line 8: an instance without an id like \"clock#1\"; left out",
            ]
        );
        // The clock is locked and moved, the network widget removed, a
        // calendar added.
        let mut clock = loaded.instances[0].clone();
        clock.locked = true;
        clock.pos = (10.0, 20.0);
        save(
            &file,
            &[clock, placed("calendar#1", "zenith-nova/calendar")],
        )
        .unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.starts_with("# My desk\n"), "{text}");
        assert!(
            text.contains("locked = true # until I like its place"),
            "{text}"
        );
        assert!(text.contains("glow = \"strong\""), "{text}");
        assert!(text.contains("note = \"no id\""), "{text}");
        assert!(text.contains("id = \"calendar#1\""), "{text}");
        assert!(!text.contains("network"), "{text}");
        let again = load(&file).unwrap().unwrap();
        let ids: Vec<_> = again.instances.iter().map(|p| p.id.to_string()).collect();
        assert_eq!(ids, ["clock#1", "calendar#1"]);
        assert_eq!(again.instances[0].pos, (10.0, 20.0));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_value_that_cannot_be_used_is_its_default_and_names_its_line() {
        let loaded = load_text(
            "bad-values",
            "theme = \"dark\"\n[[instance]]\nid = \"clock#1\"\ntype = \"zenith-nova/clock\"\nname = 3\nmonitor = -1\npos = [\"2\", \"60%\"]\nsize = [0, 10]\nlocked = \"yes\"\nz_order = \"front\"\naccent = \"blue\"\nsettings = 4\n[[instance]]\nid = \"clock#1\"\ntype = \"zenith-nova/clock\"\n[[instance]]\nid = \"clock\"\ntype = \"zenith-nova/clock\"\n[[instance]]\nid = \"clock#3\"\n",
        )
        .unwrap()
        .unwrap();
        assert_eq!(loaded.instances, [placed("clock#1", "zenith-nova/clock")]);
        assert_eq!(
            loaded.warnings,
            [
                "layout.toml, line 1: theme is not something Zenith reads; ignored",
                "layout.toml, line 5: clock#1: name is not text; left unnamed",
                "layout.toml, line 6: clock#1: monitor is not a whole number from 0; using 0",
                "layout.toml, line 7: clock#1: pos is not two percentages like [\"2%\", \"60%\"]; using [\"0%\", \"0%\"]",
                "layout.toml, line 8: clock#1: size is not a width and a height like [420, 220]; using the widget's own",
                "layout.toml, line 9: clock#1: locked is not true or false; using false",
                "layout.toml, line 10: clock#1: z_order is not desktop, normal or topmost; using desktop",
                "layout.toml, line 11: clock#1: accent is not a colour like \"#2EF2A0\"; using the theme's",
                "layout.toml, line 12: clock#1: settings is not a table; ignored",
                "layout.toml, line 13: a second clock#1; left out",
                "layout.toml, line 16: an instance whose id is wrong (\"clock\" is not a widget id: expected a name, \"#\" and a number from 1, like clock#1); left out",
                "layout.toml, line 19: an instance (clock#3) without a type like \"zenith-nova/clock\"; left out",
            ]
        );
    }

    #[test]
    fn an_entrance_zenith_does_not_have_follows_the_app_with_a_warning() {
        let loaded = load_text(
            "entrance",
            "[[instance]]\nid = \"clock#1\"\ntype = \"zenith-nova/clock\"\nentrance = \"explode\"\nentrance_easing = 3\n",
        )
        .unwrap()
        .unwrap();
        assert_eq!(loaded.instances, [placed("clock#1", "zenith-nova/clock")]);
        assert_eq!(
            loaded.warnings,
            [
                "layout.toml, line 4: clock#1: entrance is not one Zenith has; using the default",
                "layout.toml, line 5: clock#1: entrance_easing is not one Zenith has; using the default",
            ]
        );
    }

    #[test]
    fn a_background_opacity_past_100_is_left_to_the_theme_with_a_warning() {
        let loaded = load_text(
            "fill",
            "[[instance]]\nid = \"clock#1\"\ntype = \"zenith-nova/clock\"\nbackground_opacity = 0\n[[instance]]\nid = \"clock#2\"\ntype = \"zenith-nova/clock\"\nbackground_opacity = 101\n",
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            loaded.instances,
            [
                Placed {
                    background_opacity: Some(0),
                    ..placed("clock#1", "zenith-nova/clock")
                },
                placed("clock#2", "zenith-nova/clock"),
            ]
        );
        assert_eq!(
            loaded.warnings,
            [
                "layout.toml, line 8: clock#2: background_opacity is not a percentage from 0 to 100; using the theme's",
            ]
        );
    }

    #[test]
    fn an_outline_needs_a_colour_and_keeps_its_defaults_for_what_cannot_be_used() {
        let loaded = load_text(
            "outline",
            "[[instance]]\nid = \"clock#1\"\ntype = \"zenith-nova/clock\"\noutline = \"#FF4D9A\"\noutline_width = 9\noutline_opacity = 101\n[[instance]]\nid = \"clock#2\"\ntype = \"zenith-nova/clock\"\noutline = \"pink\"\noutline_width = 3\n[[instance]]\nid = \"clock#3\"\ntype = \"zenith-nova/clock\"\noutline = \"#FF4D9A\"\noutline_width = 3\n",
        )
        .unwrap()
        .unwrap();
        let outline = Outline::new(Rgb(0xFF, 0x4D, 0x9A));
        assert_eq!(
            loaded.instances,
            [
                Placed {
                    outline: Some(outline),
                    ..placed("clock#1", "zenith-nova/clock")
                },
                // A width alone is no outline.
                placed("clock#2", "zenith-nova/clock"),
                // A whole number is a width too.
                Placed {
                    outline: Some(Outline {
                        width: 3.0,
                        ..outline
                    }),
                    ..placed("clock#3", "zenith-nova/clock")
                },
            ]
        );
        assert_eq!(
            loaded.warnings,
            [
                "layout.toml, line 5: clock#1: outline_width is not a number from 0 to 8; using 1",
                "layout.toml, line 6: clock#1: outline_opacity is not a percentage from 0 to 100; using 100",
                "layout.toml, line 10: clock#2: outline is not a colour like \"#00E5FF\"; using the theme's",
            ]
        );
    }

    #[test]
    fn a_file_that_is_not_toml_names_the_file_and_the_line_and_is_not_written_over() {
        let (dir, file) = scratch("malformed");
        let broken = "[[instance]]\nid = \"clock#1\"\ntype = \n";
        fs::write(&file, broken).unwrap();
        let error = load(&file).unwrap_err().to_string();
        assert!(error.starts_with("layout.toml, line 3: "), "{error}");
        let error = save(&file, &[placed("clock#1", "zenith-nova/clock")])
            .unwrap_err()
            .to_string();
        assert!(error.starts_with("layout.toml, line 3: "), "{error}");
        assert_eq!(fs::read_to_string(&file).unwrap(), broken);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_place_is_a_monitor_and_a_percentage_of_its_work_area() {
        let rect = |left, top, right, bottom| Rect {
            left,
            top,
            right,
            bottom,
        };
        // The primary monitor with a taskbar below, and one to its left
        // that starts lower.
        let work = [rect(0, 0, 1920, 1040), rect(-1280, 200, 0, 1224)];
        assert_eq!(place(0, (50.0, 25.0), &work), (960, 260));
        assert_eq!(place(1, (10.0, 0.0), &work), (-1152, 200));
        // A monitor that is gone is the primary one, as far across.
        assert_eq!(place(4, (50.0, 25.0), &work), (960, 260));
        assert_eq!(place(0, (50.0, 25.0), &[]), (0, 0));

        assert_eq!(locate(rect(960, 260, 1232, 348), &work), (0, (50.0, 25.0)));
        assert_eq!(locate(rect(-1152, 200, -880, 288), &work), (1, (10.0, 0.0)));
        // Across two monitors: the one it is mostly on.
        assert_eq!(locate(rect(-100, 300, 200, 400), &work).0, 0);
        assert_eq!(locate(rect(-200, 300, 100, 400), &work).0, 1);
        // On none: the nearest.
        assert_eq!(locate(rect(-3000, 300, -2900, 400), &work).0, 1);
        assert_eq!(locate(rect(5000, 300, 5100, 400), &work).0, 0);
        assert_eq!(locate(rect(10, 10, 20, 20), &[]), (0, (0.0, 0.0)));
        // Where a place puts a widget is where it is found again, to the
        // pixel, on a monitor of another size.
        for pos in [(0.0, 0.0), (2.0, 60.0), (33.33, 99.5)] {
            let wide = [rect(0, 0, 3840, 2112)];
            let (x, y) = place(0, pos, &wide);
            let (_, found) = locate(rect(x, y, x + 300, y + 100), &wide);
            assert_eq!(place(0, found, &wide), (x, y), "{pos:?}");
        }
    }

    #[test]
    fn a_widget_dropped_on_another_monitor_keeps_that_monitor_and_its_percentage() {
        let rect = |left, top, right, bottom| Rect {
            left,
            top,
            right,
            bottom,
        };
        // Dragged in Settings from the primary monitor onto the one at its
        // left, which starts lower and is smaller.
        let here = [rect(0, 0, 2560, 1400), rect(-1280, 200, 0, 1224)];
        for at in [(-1280, 200), (-700, 640), (-300, 1100)] {
            let dropped = rect(at.0, at.1, at.0 + 272, at.1 + 88);
            let (monitor, pos) = locate(dropped, &here);
            assert_eq!(monitor, 1, "{at:?}");
            assert_eq!(place(monitor, pos, &here), at, "{at:?}");
            // Next start, the same monitors arranged otherwise and the
            // second one larger: still the second, as far across and down.
            let there = [rect(0, 0, 1920, 1040), rect(1920, 0, 4480, 1400)];
            let (x, y) = place(monitor, pos, &there);
            let again = locate(rect(x, y, x + 272, y + 88), &there);
            assert_eq!(again.0, 1, "{at:?}");
            assert!((again.1.0 - pos.0).abs() < 0.05 && (again.1.1 - pos.1).abs() < 0.05);
        }
    }

    #[test]
    fn percentages_are_written_short() {
        for (n, text) in [
            (2.0, "2%"),
            (12.5, "12.5%"),
            (33.333, "33.33%"),
            (0.0, "0%"),
            (-0.001, "0%"),
            (100.0, "100%"),
        ] {
            assert_eq!(show_percent(n), text);
        }
        assert_eq!(parse_percent("12.5%"), Some(12.5));
        assert_eq!(parse_percent("12.5"), None);
        assert_eq!(parse_percent("900%"), None);
    }

    #[test]
    fn a_widget_too_large_to_draw_has_its_own_size() {
        let sized = |side: u32| {
            let text = format!(
                "[[instance]]\nid = \"clock#1\"\ntype = \"zenith-nova/clock\"\nsize = [{side}, 100]\n"
            );
            let loaded = load_text(&format!("side-{side}"), &text).unwrap().unwrap();
            loaded.instances[0].size
        };
        assert_eq!(sized(4096), Some((4096.0, 100.0)));
        assert_eq!(sized(4097), None);
    }
}
