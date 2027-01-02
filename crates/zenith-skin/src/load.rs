//! Reading a skin's files (docs/specs/skin-format.md §4). An error names
//! the file and the line; a key Zenith does not read is a warning.

use std::time::Duration;

use toml_edit::{Document, Item, TableLike};
use zenith_core::config::line_of;
use zenith_core::filler::{EDGE_FILLER, Filler};
use zenith_core::fonts::{FontId, Role};
use zenith_core::format::Format;
use zenith_core::shape::{
    CORNER_RADIUS, CORNER_RADIUS_MAX, DEFAULT, FLIP_ACROSS, FLIP_DOWN, PANEL_SHAPE, Shape as Panel,
};
use zenith_core::value::Key;
use zenith_core::widget::Setting;
use zenith_render::{
    Action, Align, Anim, Animate, ArcMeter, Area, Bar, Brackets, Card, Chart, ChartStyle, Code,
    Column, Console, DataTable, Dial, Direction, Dock, Ease, Effect, Fit, Gauge, Glow, Glyph,
    Graph, GraphStyle, Histogram, Icon, Image, Kind, Layout, Length, Map, Scenery, Shape, SkyLook,
    Slice, Terminal, Text, Thresholds, Ticker, Token, Vista, Wireframe,
};

use crate::built_in::{CODE_SOURCE, DOCK_SOURCE, LOG_SOURCE, TERMINAL_SOURCE};
use crate::resolve::{SMALLEST, Sub, build_leaf};
use crate::schema::{
    Body, Each, Leaf, Loaded, Manifest, Node, PADDING, PADDING_MAX, Permissions, Picked,
    ProviderSpec, Repeat, Resize, SHAPED, SettingKind, SettingSpec, SizeRule, SkinError,
    SourceSpec, TOKENS, When, Widget,
};

/// The format this build reads.
const FORMAT: i64 = 1;
pub(crate) const MAX_FILE: usize = 256 * 1024;
/// The padding, in DIPs, of a widget whose root does not say its own.
const PANEL_PADDING: f32 = 8.0;
const MAX_ELEMENTS: usize = 1024;
const MAX_DEPTH: usize = 16;
const MAX_REPEAT: i64 = 256;
const MAX_LIST: usize = 16;
/// The most settings of a widget, and options of a choice.
const MAX_SETTINGS: usize = 64;
/// The other places a map can mark.
const MAX_PINS: usize = 10;
/// The reach a map's rings have when nothing says: the middle of 1 to 10.
const MAP_REACH: f64 = 5.0;
/// The panel's corner radius when a widget gives none.
const RADIUS: f32 = 10.0;

/// What the app a skin is loaded into has.
#[derive(Clone, Copy, Debug)]
pub struct Host<'a> {
    /// The built-in providers' names: what a `[[source]]` may ask for.
    pub providers: &'a [&'a str],
    /// Providers a `[[source]]` may name without getting: the sensitive
    /// ones, in a skin that is not the built-in one.
    pub held_back: &'a [&'a str],
    /// The skin's own scripted providers, each as `<skin id>/<id>`.
    pub scripts: &'a [String],
}

struct Cx<'a> {
    file: &'a str,
    text: &'a str,
    warnings: Vec<String>,
}

impl Cx<'_> {
    fn err(&self, line: usize, message: impl Into<String>) -> SkinError {
        SkinError {
            file: self.file.into(),
            line,
            message: message.into(),
        }
    }

    fn line(&self, item: &Item) -> usize {
        line_of(self.text, item.span())
    }
}

/// One table, and which of its keys were read.
struct Reader<'a> {
    table: &'a dyn TableLike,
    line: usize,
    used: Vec<&'static str>,
}

impl<'a> Reader<'a> {
    fn new(table: &'a dyn TableLike, line: usize) -> Self {
        Self {
            table,
            line,
            used: Vec::new(),
        }
    }

    fn item(&mut self, key: &'static str) -> Option<&'a Item> {
        self.used.push(key);
        self.table.get(key)
    }

    fn text(&mut self, cx: &Cx, key: &'static str) -> Result<Option<&'a str>, SkinError> {
        match self.item(key) {
            None => Ok(None),
            Some(item) => item
                .as_str()
                .map(Some)
                .ok_or_else(|| cx.err(cx.line(item), format!("{key} must be text in quotes"))),
        }
    }

    fn need(&mut self, cx: &Cx, key: &'static str) -> Result<&'a str, SkinError> {
        let line = self.line;
        self.text(cx, key)?
            .ok_or_else(|| cx.err(line, format!("{key} is missing")))
    }

    fn number(&mut self, cx: &Cx, key: &'static str) -> Result<Option<f64>, SkinError> {
        match self.item(key) {
            None => Ok(None),
            Some(item) => number(item)
                .map(Some)
                .ok_or_else(|| cx.err(cx.line(item), format!("{key} must be a number"))),
        }
    }

    fn dips(&mut self, cx: &Cx, key: &'static str, default: f32) -> Result<f32, SkinError> {
        Ok(self.number(cx, key)?.map_or(default, |n| n as f32))
    }

    fn whole(&mut self, cx: &Cx, key: &'static str) -> Result<Option<i64>, SkinError> {
        match self.item(key) {
            None => Ok(None),
            Some(item) => item
                .as_integer()
                .filter(|n| *n >= 0)
                .map(Some)
                .ok_or_else(|| cx.err(cx.line(item), format!("{key} must be a whole number"))),
        }
    }

    fn flag(&mut self, cx: &Cx, key: &'static str) -> Result<Option<bool>, SkinError> {
        match self.item(key) {
            None => Ok(None),
            Some(item) => item
                .as_bool()
                .map(Some)
                .ok_or_else(|| cx.err(cx.line(item), format!("{key} must be true or false"))),
        }
    }

    fn table(&mut self, cx: &Cx, key: &'static str) -> Result<Option<Reader<'a>>, SkinError> {
        match self.item(key) {
            None => Ok(None),
            Some(item) => item
                .as_table_like()
                .map(|table| Some(Reader::new(table, cx.line(item))))
                .ok_or_else(|| cx.err(cx.line(item), format!("{key} must be a table: {{ … }}"))),
        }
    }

    /// Every `[[key]]` table.
    fn tables(&mut self, cx: &Cx, key: &'static str) -> Result<Vec<Reader<'a>>, SkinError> {
        let Some(item) = self.item(key) else {
            return Ok(Vec::new());
        };
        let tables = item.as_array_of_tables().ok_or_else(|| {
            cx.err(
                cx.line(item),
                format!("{key} must be written as [[{key}]] tables"),
            )
        })?;
        Ok(tables
            .iter()
            .map(|table| Reader::new(table, line_of(cx.text, table.span())))
            .collect())
    }

    /// One of a few words, each with what it means.
    fn word<T: Copy>(
        &mut self,
        cx: &Cx,
        key: &'static str,
        words: &[(&str, T)],
    ) -> Result<Option<T>, SkinError> {
        let Some(item) = self.item(key) else {
            return Ok(None);
        };
        let found = item
            .as_str()
            .and_then(|text| words.iter().find(|(word, _)| *word == text));
        match found {
            Some((_, value)) => Ok(Some(*value)),
            None => {
                let all: Vec<&str> = words.iter().map(|(word, _)| *word).collect();
                Err(cx.err(
                    cx.line(item),
                    format!("{key} must be one of: {}", all.join(", ")),
                ))
            }
        }
    }

    fn token(&mut self, cx: &Cx, key: &'static str) -> Result<Option<Token>, SkinError> {
        self.word(cx, key, TOKENS)
    }

    /// Warns of every key that was not read.
    fn finish(self, cx: &mut Cx) {
        for (key, item) in self.table.iter() {
            if !self.used.contains(&key) {
                let line = match line_of(cx.text, item.span()) {
                    // An item with no place of its own is on its table's.
                    1 if self.line > 1 => self.line,
                    line => line,
                };
                cx.warnings.push(format!(
                    "{}:{line}: {key} is not something Zenith reads here; ignored",
                    cx.file
                ));
            }
        }
    }
}

const ACTIONS: &[(&str, Action)] = &[
    ("toggle-mute", Action::ToggleMute),
    ("change-volume", Action::ChangeVolume),
];

const DIRECTIONS: &[(&str, Direction)] = &[
    ("right", Direction::Right),
    ("left", Direction::Left),
    ("up", Direction::Up),
    ("down", Direction::Down),
];

const GAUGES: &[(&str, Gauge)] = &[
    ("ring", Gauge::Ring),
    ("bars", Gauge::Bars),
    ("bullet", Gauge::Bullet),
    ("needle", Gauge::Needle),
    ("tank", Gauge::Tank),
    ("waffle", Gauge::Waffle),
];

const EASES: &[(&str, Ease)] = &[("linear", Ease::Linear), ("out-cubic", Ease::OutCubic)];

/// The most parts a console writes before its line.
const MAX_PREFIX: usize = 4;

/// The text sizes a table or a console may have, in DIPs.
const TEXT_SIZES: std::ops::RangeInclusive<f32> = 4.0..=200.0;
const MAX_COLUMNS: usize = 16;
const MAX_SLICES: usize = 12;

const ALIGNS: &[(&str, Align)] = &[
    ("start", Align::Start),
    ("center", Align::Center),
    ("end", Align::End),
];

fn number(item: &Item) -> Option<f64> {
    item.as_float()
        .or_else(|| item.as_integer().map(|n| n as f64))
}

/// A skin's or a widget's id: lower-case letters, digits and `-`.
pub(crate) fn is_id(text: &str) -> bool {
    (1..=40).contains(&text.len())
        && text
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn parse<'a>(cx: &Cx<'a>) -> Result<Document<&'a str>, SkinError> {
    if cx.text.len() > MAX_FILE {
        return Err(cx.err(1, "the file is larger than 256 KB"));
    }
    Document::parse(cx.text).map_err(|e| cx.err(line_of(cx.text, e.span()), e.message()))
}

/// `[w, h]` in DIPs.
fn pair(cx: &Cx, reader: &mut Reader, key: &'static str) -> Result<Option<(f32, f32)>, SkinError> {
    let Some(item) = reader.item(key) else {
        return Ok(None);
    };
    let both = item.as_array().filter(|a| a.len() == 2).and_then(|a| {
        let n = |i: usize| {
            a.get(i)
                .and_then(|v| v.as_float().or(v.as_integer().map(|n| n as f64)))
        };
        Some((n(0)? as f32, n(1)? as f32))
    });
    both.map(Some)
        .ok_or_else(|| cx.err(cx.line(item), format!("{key} must be two numbers: [w, h]")))
}

/// A number of DIPs, or `"50%"` of the parent.
fn length(cx: &Cx, reader: &mut Reader, key: &'static str) -> Result<Option<Length>, SkinError> {
    let Some(item) = reader.item(key) else {
        return Ok(None);
    };
    let found = match item.as_str() {
        Some(text) => text
            .strip_suffix('%')
            .and_then(|n| n.trim().parse::<f32>().ok())
            .filter(|n| n.is_finite())
            .map(Length::Percent),
        None => number(item).map(|n| Length::Dip(n as f32)),
    };
    found.map(Some).ok_or_else(|| {
        cx.err(
            cx.line(item),
            format!("{key} must be a number of DIPs or a part of the parent like \"50%\""),
        )
    })
}

/// `66ms`, `1s`, `5m`, `1h`.
fn duration(text: &str) -> Option<Duration> {
    let digits = text.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let n: u64 = digits.parse().ok()?;
    let ms = match &text[digits.len()..] {
        "ms" => n,
        "s" => n.checked_mul(1000)?,
        "m" => n.checked_mul(60_000)?,
        "h" => n.checked_mul(3_600_000)?,
        _ => return None,
    };
    (ms > 0).then(|| Duration::from_millis(ms))
}

fn thresholds(cx: &Cx, reader: &mut Reader) -> Result<Thresholds, SkinError> {
    Ok(Thresholds {
        warn_at: reader.number(cx, "warn_at")?.map(|n| n as f32),
        crit_at: reader.number(cx, "crit_at")?.map(|n| n as f32),
    })
}

fn glow(cx: &mut Cx, reader: &mut Reader) -> Result<Option<Glow>, SkinError> {
    let Some(mut table) = reader.table(cx, "glow")? else {
        return Ok(None);
    };
    let glow = Glow {
        radius: table.dips(cx, "radius", 6.0)?,
        strength: table.dips(cx, "strength", 0.6)?,
    };
    table.finish(cx);
    Ok(Some(glow))
}

fn animate(cx: &mut Cx, reader: &mut Reader) -> Result<Option<Animate>, SkinError> {
    let Some(mut table) = reader.table(cx, "animate")? else {
        return Ok(None);
    };
    let animate = Animate {
        ease: table.word(cx, "ease", EASES)?.unwrap_or_default(),
        ms: table
            .whole(cx, "ms")?
            .map_or(400, |ms| ms.min(60_000) as u32),
    };
    table.finish(cx);
    Ok(Some(animate))
}

/// `when = { face = "analog", date = true }`, as written; checked against
/// the widget's settings once those are known.
fn when(cx: &Cx, reader: &mut Reader) -> Result<When, SkinError> {
    let Some(item) = reader.item("when") else {
        return Ok(When::new());
    };
    let line = cx.line(item);
    let table = item
        .as_table_like()
        .ok_or_else(|| cx.err(line, "when must be a table: { setting = value }"))?;
    let mut when = When::new();
    for (key, value) in table.iter() {
        let one = |value: &toml_edit::Value| match (value.as_bool(), value.as_str()) {
            (Some(on), _) => Some(Setting::Bool(on)),
            (_, Some(text)) => Some(Setting::Text(text.into())),
            _ => None,
        };
        let values: Option<Vec<Setting>> = match value.as_value() {
            Some(toml_edit::Value::Array(list)) => list.iter().map(one).collect(),
            Some(value) => one(value).map(|value| vec![value]),
            None => None,
        };
        let values = match values {
            Some(values) if !values.is_empty() => values,
            _ => {
                return Err(cx.err(
                    line,
                    format!("when's {key} must be true, false, text in quotes or a list of them"),
                ));
            }
        };
        when.push((key.into(), values));
    }
    Ok(when)
}

fn words(text: &str) -> Vec<String> {
    text.split_whitespace().map(str::to_owned).collect()
}

fn repeat(cx: &mut Cx, reader: &mut Reader) -> Result<Option<Repeat>, SkinError> {
    let Some(mut table) = reader.table(cx, "repeat")? else {
        return Ok(None);
    };
    let line = table.line;
    let count = table.whole(cx, "count")?;
    let each = table.text(cx, "each")?;
    let among = table.text(cx, "among")?;
    let default = table.text(cx, "default")?;
    table.finish(cx);
    let repeat = match (count, each) {
        (Some(count), None) if (1..=MAX_REPEAT).contains(&count) => Repeat::Count(count as u32),
        (Some(_), None) => return Err(cx.err(line, "repeat's count must be from 1 to 256")),
        (None, Some(key)) => {
            let among = words(among.ok_or_else(|| {
                cx.err(
                    line,
                    "repeat with each needs among: every word that can appear",
                )
            })?);
            if among.is_empty() || among.len() > MAX_REPEAT as usize {
                return Err(cx.err(line, "repeat's among must hold from 1 to 256 words"));
            }
            let default = words(default.unwrap_or_default());
            if let Some(stray) = default.iter().find(|word| !among.contains(word)) {
                return Err(cx.err(
                    line,
                    format!("repeat's default has {stray}, which is not in among"),
                ));
            }
            Repeat::Each(Each {
                key: key.into(),
                among,
                default,
            })
        }
        _ => {
            return Err(cx.err(line, "repeat needs either count or each, and not both"));
        }
    };
    Ok(Some(repeat))
}

/// The font role an element's text is drawn in.
fn role(cx: &Cx, reader: &mut Reader) -> Result<Option<Role>, SkinError> {
    let Some(item) = reader.item("role") else {
        return Ok(None);
    };
    item.as_str()
        .and_then(Role::parse)
        .map(Some)
        .ok_or_else(|| {
            cx.err(
                cx.line(item),
                "role must be one of: widget_text, widget_display, widget_mono, dock_labels",
            )
        })
}

/// A list written in one line, `key = [{ … }, { … }]`, with from one to
/// `most` tables in it.
fn inline_tables<'a>(
    cx: &Cx,
    reader: &mut Reader<'a>,
    key: &'static str,
    most: usize,
) -> Result<Vec<Reader<'a>>, SkinError> {
    let line = reader.line;
    let wrong = |line| {
        cx.err(
            line,
            format!("{key} must be a list of 1 to {most} tables: {key} = [{{ … }}, …]"),
        )
    };
    let item = reader.item(key).ok_or_else(|| wrong(line))?;
    let line = cx.line(item);
    let tables: Option<Vec<Reader>> = item.as_array().and_then(|array| {
        array
            .iter()
            .map(|value| value.as_inline_table())
            .map(|table| table.map(|table| Reader::new(table, line)))
            .collect()
    });
    tables
        .filter(|tables| (1..=most).contains(&tables.len()))
        .ok_or_else(|| wrong(line))
}

/// A text size and the step from one row to the next, both in DIPs.
fn text_rows(
    cx: &Cx,
    reader: &mut Reader,
    step: &'static str,
    size: f32,
) -> Result<(f32, Option<f32>), SkinError> {
    let line = reader.line;
    let size = reader.dips(cx, "size", size)?;
    let height = reader.number(cx, step)?.map(|n| n as f32);
    if !TEXT_SIZES.contains(&size) || height.is_some_and(|h| !TEXT_SIZES.contains(&h)) {
        return Err(cx.err(line, format!("size and {step} must be from 4 to 200 DIPs")));
    }
    Ok((size, height))
}

/// An element before it is in the tree.
struct Raw {
    id: Option<String>,
    parent: Option<String>,
    /// A group that says its own padding.
    padded: bool,
    node: Node,
}

/// `color`: a token, or `{ setting = "name" }` for a colour setting of the
/// widget's, with `default` the token it has without.
fn color(
    cx: &mut Cx,
    reader: &mut Reader,
    default: Token,
) -> Result<(Token, Option<String>), SkinError> {
    if !reader.table.get("color").is_some_and(Item::is_table_like) {
        return Ok((reader.token(cx, "color")?.unwrap_or(default), None));
    }
    let Some(mut table) = reader.table(cx, "color")? else {
        return Ok((default, None));
    };
    let setting = table.need(cx, "setting")?.to_owned();
    table.finish(cx);
    Ok((default, Some(setting)))
}

/// Whether `n` is a speed a wireframe can have.
fn is_speed(n: f64) -> bool {
    let range = Wireframe::SPEED;
    (*range.start() as f64..=*range.end() as f64).contains(&n)
}

/// A wireframe's speed: a number or `{ setting = "name" }`.
fn speed(
    cx: &mut Cx,
    reader: &mut Reader,
    field: &mut f32,
    follows: &mut Option<String>,
) -> Result<(), SkinError> {
    let Some(item) = reader.item("speed") else {
        return Ok(());
    };
    let line = cx.line(item);
    let wrong = || {
        cx.err(
            line,
            "speed must be from 0 to 60 turns a minute or { setting = \"name\" }",
        )
    };
    if let Some(n) = number(item) {
        if !is_speed(n) {
            return Err(wrong());
        }
        *field = n as f32;
        return Ok(());
    }
    let mut table = Reader::new(item.as_table_like().ok_or_else(wrong)?, line);
    *follows = Some(table.text(cx, "setting")?.ok_or_else(wrong)?.into());
    table.finish(cx);
    Ok(())
}

/// Where a planet's dot is: a place written out or `{ setting = "name" }`.
fn place(
    cx: &mut Cx,
    reader: &mut Reader,
    wireframe: &mut Wireframe,
    follows: &mut Option<String>,
) -> Result<(), SkinError> {
    let Some(item) = reader.item("place") else {
        return Ok(());
    };
    let line = cx.line(item);
    let wrong = || {
        let example = zenith_core::place::EXAMPLE;
        cx.err(
            line,
            format!("place must be a latitude and a longitude such as \"{example}\", or {{ setting = \"name\" }}"),
        )
    };
    if let Some(text) = item.as_str() {
        let (latitude, longitude) = zenith_core::place::parse(text).ok_or_else(wrong)?;
        wireframe.latitude = latitude as f32;
        wireframe.longitude = longitude as f32;
        return Ok(());
    }
    let mut table = Reader::new(item.as_table_like().ok_or_else(wrong)?, line);
    *follows = Some(table.text(cx, "setting")?.ok_or_else(wrong)?.into());
    table.finish(cx);
    Ok(())
}

/// What a wireframe's lines are coloured by, and whether that is the real
/// thing.
const COLORS: [(&str, bool); 2] = [("accent", false), ("real", true)];

/// A wireframe's colours: `"accent"`, `"real"` or `{ setting = "name" }`.
fn colors(
    cx: &mut Cx,
    reader: &mut Reader,
    real: &mut bool,
    follows: &mut Option<String>,
) -> Result<(), SkinError> {
    let table = reader.item("colors").and_then(|item| item.as_table_like());
    if table.is_none() {
        *real = reader.word(cx, "colors", &COLORS)?.unwrap_or(*real);
        return Ok(());
    }
    if let Some(mut table) = reader.table(cx, "colors")? {
        let line = table.line;
        let setting = table.text(cx, "setting")?.ok_or_else(|| {
            cx.err(
                line,
                "colors must be accent, real or { setting = \"name\" }",
            )
        })?;
        *follows = Some(setting.into());
        table.finish(cx);
    }
    Ok(())
}

/// A dial's on/off field: `true`, `false` or `{ setting = "name" }`.
fn switchable(
    cx: &mut Cx,
    reader: &mut Reader,
    key: &'static str,
    field: &mut bool,
    flags: &mut Vec<(&'static str, String)>,
) -> Result<(), SkinError> {
    let Some(item) = reader.item(key) else {
        return Ok(());
    };
    if let Some(on) = item.as_bool() {
        *field = on;
        return Ok(());
    }
    let line = cx.line(item);
    let wrong = || {
        cx.err(
            line,
            format!("{key} must be true, false or {{ setting = \"name\" }}"),
        )
    };
    let mut table = Reader::new(item.as_table_like().ok_or_else(wrong)?, line);
    let setting = table.text(cx, "setting")?.ok_or_else(wrong)?;
    flags.push((key, setting.into()));
    table.finish(cx);
    Ok(())
}

fn element(cx: &mut Cx, mut reader: Reader) -> Result<Raw, SkinError> {
    let line = reader.line;
    let id = reader.text(cx, "id")?.map(str::to_owned);
    let parent = reader.text(cx, "in")?.map(str::to_owned);
    let area = Area {
        x: length(cx, &mut reader, "x")?.unwrap_or_default(),
        y: length(cx, &mut reader, "y")?.unwrap_or_default(),
        w: length(cx, &mut reader, "w")?,
        h: length(cx, &mut reader, "h")?,
    };
    let title = reader.flag(cx, "title")?.unwrap_or(false);
    let when = when(cx, &mut reader)?;
    let repeat = repeat(cx, &mut reader)?;
    let kind = reader
        .text(cx, "type")?
        .ok_or_else(|| cx.err(line, "an element needs a type"))?;
    let mut leaf = Box::new(Leaf {
        kind: Kind::Image(Image::default()),
        bind: reader.text(cx, "bind")?.map(str::to_owned),
        format: None,
        flags: Vec::new(),
        prefix: Vec::new(),
        speed: None,
        place: None,
        colors: None,
        color: None,
        text: None,
        look: None,
        names: Vec::new(),
        pins: Vec::new(),
    });
    let padded = std::cell::Cell::new(false);
    let group = |layout, reader: &mut Reader, cx: &Cx| -> Result<Body, SkinError> {
        let padding = reader.number(cx, "padding")?;
        padded.set(padding.is_some());
        Ok(Body::Group {
            layout,
            padding: padding.map_or(0.0, |n| n as f32),
            gap: reader.dips(cx, "gap", 0.0)?,
            children: Vec::new(),
        })
    };
    let body = match kind {
        "layers" => group(Layout::Absolute, &mut reader, cx)?,
        "row" => group(Layout::Row, &mut reader, cx)?,
        "column" => group(Layout::Column, &mut reader, cx)?,
        "grid" => {
            let columns = reader
                .whole(cx, "columns")?
                .filter(|n| (1..=64).contains(n))
                .ok_or_else(|| cx.err(line, "a grid needs columns, from 1 to 64"))?;
            group(
                Layout::Grid {
                    columns: columns as u32,
                },
                &mut reader,
                cx,
            )?
        }
        "text" => {
            let mut text = Text::new("").map_err(|e| cx.err(line, e.to_string()))?;
            leaf.format = reader.text(cx, "format")?.map(str::to_owned);
            if let Some(mut table) = reader.table(cx, "text")? {
                leaf.text = Some(table.need(cx, "setting")?.to_owned());
                table.finish(cx);
            }
            if leaf.text.is_some() && (leaf.format.is_some() || leaf.bind.is_some()) {
                return Err(cx.err(line, "a text with text has no format and no bind"));
            }
            text.size = reader.dips(cx, "size", text.size)?;
            text.align = reader.word(cx, "align", ALIGNS)?.unwrap_or_default();
            text.role = role(cx, &mut reader)?.unwrap_or(text.role);
            if let Some(item) = reader.item("font") {
                text.font = Some(item.as_str().and_then(FontId::parse).ok_or_else(|| {
                    cx.err(
                        cx.line(item),
                        "font must be default, bundled:<id>, skin:<file> or system:<Family Name>",
                    )
                })?);
            }
            text.color = reader.token(cx, "color")?.unwrap_or(text.color);
            text.thresholds = thresholds(cx, &mut reader)?;
            text.glow = glow(cx, &mut reader)?;
            switchable(cx, &mut reader, "lcd", &mut text.lcd, &mut leaf.flags)?;
            leaf.kind = Kind::Text(text);
            Body::Leaf(leaf)
        }
        "bar" => {
            let mut bar = Bar::default();
            bar.min = reader.number(cx, "min")?.unwrap_or(bar.min);
            bar.max = reader.number(cx, "max")?.unwrap_or(bar.max);
            bar.direction = reader
                .word(cx, "direction", DIRECTIONS)?
                .unwrap_or_default();
            bar.radius = reader.number(cx, "radius")?.map(|n| n as f32);
            bar.color = reader.token(cx, "color")?.unwrap_or(bar.color);
            bar.thresholds = thresholds(cx, &mut reader)?;
            bar.glow = glow(cx, &mut reader)?;
            bar.animate = animate(cx, &mut reader)?;
            leaf.kind = Kind::Bar(bar);
            Body::Leaf(leaf)
        }
        "arc" => {
            let mut arc = ArcMeter::default();
            arc.min = reader.number(cx, "min")?.unwrap_or(arc.min);
            arc.max = reader.number(cx, "max")?.unwrap_or(arc.max);
            arc.start_angle = reader.dips(cx, "start_angle", arc.start_angle)?;
            arc.sweep = reader.dips(cx, "sweep", arc.sweep)?;
            arc.thickness = reader.dips(cx, "thickness", arc.thickness)?;
            arc.segments = reader
                .whole(cx, "segments")?
                .map_or(arc.segments, |n| n.min(360) as u32);
            (arc.color, leaf.color) = color(cx, &mut reader, arc.color)?;
            arc.thresholds = thresholds(cx, &mut reader)?;
            arc.glow = glow(cx, &mut reader)?;
            arc.animate = animate(cx, &mut reader)?;
            arc.style = reader.word(cx, "style", GAUGES)?.unwrap_or_default();
            arc.marks = reader.flag(cx, "marks")?.unwrap_or(true);
            leaf.kind = Kind::Arc(arc);
            Body::Leaf(leaf)
        }
        "dial" => {
            let mut dial = Dial::default();
            switchable(
                cx,
                &mut reader,
                "seconds",
                &mut dial.seconds,
                &mut leaf.flags,
            )?;
            switchable(cx, &mut reader, "marks", &mut dial.marks, &mut leaf.flags)?;
            switchable(
                cx,
                &mut reader,
                "numbers",
                &mut dial.numbers,
                &mut leaf.flags,
            )?;
            dial.hands = reader.token(cx, "hands")?.unwrap_or(dial.hands);
            dial.second = reader.token(cx, "second")?.unwrap_or(dial.second);
            dial.ticks = reader.token(cx, "ticks")?.unwrap_or(dial.ticks);
            dial.numerals = reader.token(cx, "numerals")?.unwrap_or(dial.numerals);
            leaf.kind = Kind::Dial(dial);
            Body::Leaf(leaf)
        }
        "graph" => {
            let mut graph = Graph::default();
            let styles = [("line", GraphStyle::Line), ("area", GraphStyle::Area)];
            graph.style = reader.word(cx, "style", &styles)?.unwrap_or_default();
            graph.min = reader.number(cx, "min")?.map(|n| n as f32);
            graph.max = reader.number(cx, "max")?.map(|n| n as f32);
            graph.stroke = reader.dips(cx, "stroke", graph.stroke)?;
            graph.color = reader.token(cx, "color")?.unwrap_or(graph.color);
            leaf.kind = Kind::Graph(graph);
            Body::Leaf(leaf)
        }
        "histogram" => {
            let mut histogram = Histogram::default();
            histogram.min = reader.number(cx, "min")?.map(|n| n as f32);
            histogram.max = reader.number(cx, "max")?.map(|n| n as f32);
            histogram.gap = reader.dips(cx, "gap", histogram.gap)?;
            histogram.color = reader.token(cx, "color")?.unwrap_or(histogram.color);
            leaf.kind = Kind::Histogram(histogram);
            Body::Leaf(leaf)
        }
        "image" => {
            let fits = [
                ("contain", Fit::Contain),
                ("cover", Fit::Cover),
                ("stretch", Fit::Stretch),
            ];
            leaf.kind = Kind::Image(Image {
                bind: None,
                fit: reader.word(cx, "fit", &fits)?.unwrap_or_default(),
                tint: reader.token(cx, "tint")?,
            });
            Body::Leaf(leaf)
        }
        "table" => {
            let mut table = DataTable::default();
            for mut column in inline_tables(cx, &mut reader, "columns", MAX_COLUMNS)? {
                let key = column.need(cx, "key")?;
                let format = Format::parse(column.text(cx, "format")?.unwrap_or("{}"))
                    .map_err(|e| cx.err(column.line, e.to_string()))?;
                if format.keys().next().is_some() {
                    return Err(cx.err(
                        column.line,
                        "a column's format shows its own cell: write {} or {:spec}, with no key",
                    ));
                }
                table.columns.push(Column {
                    key: Key::from(key),
                    title: column.text(cx, "title")?.unwrap_or(key).to_owned(),
                    width: length(cx, &mut column, "w")?,
                    align: column.word(cx, "align", ALIGNS)?.unwrap_or_default(),
                    format,
                    color: column.token(cx, "color")?,
                });
                column.finish(cx);
            }
            table.header = reader.flag(cx, "header")?.unwrap_or(table.header);
            table.role = role(cx, &mut reader)?.unwrap_or(table.role);
            (table.size, table.row_height) = text_rows(cx, &mut reader, "row_height", table.size)?;
            table.color = reader.token(cx, "color")?.unwrap_or(table.color);
            table.header_color = reader
                .token(cx, "header_color")?
                .unwrap_or(table.header_color);
            leaf.kind = Kind::Table(table);
            Body::Leaf(leaf)
        }
        "ticker" => {
            let mut ticker = Ticker::default();
            // A speed of 1 is four DIPs a second.
            let mut pace = ticker.speed / 4.0;
            speed(cx, &mut reader, &mut pace, &mut leaf.speed)?;
            ticker.speed = pace * 4.0;
            ticker.list = reader.flag(cx, "list")?.unwrap_or(ticker.list);
            ticker.sources = reader.flag(cx, "sources")?.unwrap_or(ticker.sources);
            ticker.role = role(cx, &mut reader)?.unwrap_or(ticker.role);
            (ticker.size, ticker.row_height) =
                text_rows(cx, &mut reader, "row_height", ticker.size)?;
            ticker.color = reader.token(cx, "color")?.unwrap_or(ticker.color);
            ticker.source_color = reader
                .token(cx, "source_color")?
                .unwrap_or(ticker.source_color);
            leaf.kind = Kind::Ticker(ticker);
            Body::Leaf(leaf)
        }
        "console" => {
            let mut console = Console::new("{text}").map_err(|e| cx.err(line, e.to_string()))?;
            leaf.format = reader.text(cx, "format")?.map(str::to_owned);
            console.level = reader.text(cx, "level")?.map_or(console.level, Key::from);
            console.role = role(cx, &mut reader)?.unwrap_or(console.role);
            (console.size, console.line_height) =
                text_rows(cx, &mut reader, "line_height", console.size)?;
            console.color = reader.token(cx, "color")?.unwrap_or(console.color);
            console.tint = reader.text(cx, "tint")?.map(Key::from);
            console.bar = reader.text(cx, "bar")?.map(Key::from);
            switchable(
                cx,
                &mut reader,
                "newest_first",
                &mut console.newest_first,
                &mut leaf.flags,
            )?;
            if reader.table.contains_key("prefix") {
                for mut part in inline_tables(cx, &mut reader, "prefix", MAX_PREFIX)? {
                    leaf.prefix.push((
                        part.need(cx, "format")?.to_owned(),
                        part.text(cx, "setting")?.map(str::to_owned),
                    ));
                    part.finish(cx);
                }
            }
            leaf.kind = Kind::Console(console);
            Body::Leaf(leaf)
        }
        "chart" => {
            if leaf.bind.is_some() {
                return Err(cx.err(line, "a chart has no bind of its own: each slice has one"));
            }
            let mut chart = Chart::default();
            for mut slice in inline_tables(cx, &mut reader, "slices", MAX_SLICES)? {
                let slice_line = slice.line;
                chart.slices.push(Slice {
                    bind: Key::from(slice.need(cx, "bind")?),
                    color: slice
                        .token(cx, "color")?
                        .ok_or_else(|| cx.err(slice_line, "color is missing"))?,
                });
                slice.finish(cx);
            }
            let styles = [
                ("pie", ChartStyle::Pie),
                ("donut", ChartStyle::Donut),
                ("bar", ChartStyle::Bar),
            ];
            chart.style = reader.word(cx, "style", &styles)?.unwrap_or_default();
            chart.thickness = reader.dips(cx, "thickness", chart.thickness)?;
            chart.start_angle = reader.dips(cx, "start_angle", chart.start_angle)?;
            chart.direction = reader
                .word(cx, "direction", DIRECTIONS)?
                .unwrap_or_default();
            chart.radius = reader.number(cx, "radius")?.map(|n| n as f32);
            leaf.kind = Kind::Chart(chart);
            Body::Leaf(leaf)
        }
        "brackets" => {
            if leaf.bind.is_some() {
                return Err(cx.err(line, "brackets show no value: they have no bind"));
            }
            let mut brackets = Brackets::default();
            brackets.length = reader.dips(cx, "length", brackets.length)?;
            brackets.thickness = reader.dips(cx, "thickness", brackets.thickness)?;
            brackets.inset = reader.dips(cx, "inset", brackets.inset)?;
            brackets.color = reader.token(cx, "color")?.unwrap_or(brackets.color);
            let mark = reader.word(cx, "mark", &zenith_render::Mark::NAMES)?;
            brackets.mark = mark.unwrap_or(brackets.mark);
            let line = reader.word(cx, "outline", &zenith_render::MarkLine::NAMES)?;
            brackets.line = line.unwrap_or(brackets.line);
            brackets.shine = reader.word(cx, "shine", &zenith_render::Compass::NAMES)?;
            leaf.kind = Kind::Brackets(brackets);
            Body::Leaf(leaf)
        }
        "card" => {
            if leaf.bind.is_some() {
                return Err(cx.err(line, "a card shows no value: it has no bind"));
            }
            let mut card = Card::default();
            card.radius = reader.dips(cx, "radius", card.radius)?;
            leaf.kind = Kind::Card(card);
            Body::Leaf(leaf)
        }
        "scenery" => {
            if leaf.bind.is_some() {
                return Err(cx.err(line, "a scenery shows no value: it has no bind"));
            }
            let vista = reader.word(cx, "scene", &Vista::ALL)?.ok_or_else(|| {
                let names = Vista::ALL.map(|(name, _)| name).join(", ");
                cx.err(line, format!("scene is missing, one of {names}"))
            })?;
            let mut scenery = Scenery::new(vista);
            speed(cx, &mut reader, &mut scenery.speed, &mut leaf.speed)?;
            scenery.thickness = reader.dips(cx, "thickness", scenery.thickness)?;
            scenery.color = reader.token(cx, "color")?.unwrap_or(scenery.color);
            scenery.light = reader.token(cx, "light")?.unwrap_or(scenery.light);
            leaf.kind = Kind::Scenery(scenery);
            Body::Leaf(leaf)
        }
        "map" => {
            let mut map = Map::default();
            map.place = reader.text(cx, "place")?.map(Key::from);
            switchable(cx, &mut reader, "grid", &mut map.grid, &mut leaf.flags)?;
            switchable(
                cx,
                &mut reader,
                "daylight",
                &mut map.daylight,
                &mut leaf.flags,
            )?;
            switchable(cx, &mut reader, "dot", &mut map.dot, &mut leaf.flags)?;
            switchable(cx, &mut reader, "land", &mut map.land, &mut leaf.flags)?;
            map.thickness = reader.dips(cx, "thickness", map.thickness)?;
            map.color = reader.token(cx, "color")?.unwrap_or(map.color);
            // A colour, a number or a count of its own, or a setting's.
            for key in ["dot_color", "ring_color", "reach", "count"] {
                if reader.table.get(key).is_some_and(Item::is_table_like) {
                    if let Some(mut table) = reader.table(cx, key)? {
                        leaf.names
                            .push((key, table.need(cx, "setting")?.to_owned()));
                        table.finish(cx);
                    }
                    continue;
                }
                match key {
                    "dot_color" => {
                        map.light.token = reader.token(cx, key)?.unwrap_or(map.light.token);
                    }
                    "ring_color" => {
                        map.ring.token = reader.token(cx, key)?.unwrap_or(map.ring.token);
                    }
                    "reach" => {
                        let n = reader.number(cx, key)?.unwrap_or(MAP_REACH);
                        if !(1.0..=10.0).contains(&n) {
                            return Err(cx.err(line, "reach must be from 1 to 10"));
                        }
                        map.reach = (n / MAP_REACH) as f32;
                    }
                    // Every place in `pins`, unless a setting says how many.
                    _ => {}
                }
            }
            if reader.table.get("pins").is_some() {
                for mut pin in inline_tables(cx, &mut reader, "pins", MAX_PINS)? {
                    let mut names = [const { String::new() }; 4];
                    for (name, key) in names.iter_mut().zip(["place", "dot", "ring", "reach"]) {
                        *name = pin.need(cx, key)?.to_owned();
                    }
                    pin.finish(cx);
                    leaf.pins.push(names);
                }
            }
            leaf.kind = Kind::Map(map);
            Body::Leaf(leaf)
        }
        "wireframe" => {
            let shape = reader.word(cx, "shape", &Shape::ALL)?.ok_or_else(|| {
                let names = Shape::ALL.map(|(name, _)| name).join(", ");
                cx.err(line, format!("shape is missing, one of {names}"))
            })?;
            let mut wireframe = Wireframe::new(shape);
            speed(cx, &mut reader, &mut wireframe.speed, &mut leaf.speed)?;
            place(cx, &mut reader, &mut wireframe, &mut leaf.place)?;
            colors(cx, &mut reader, &mut wireframe.real, &mut leaf.colors)?;
            switchable(cx, &mut reader, "dot", &mut wireframe.dot, &mut leaf.flags)?;
            if (wireframe.dot || !leaf.flags.is_empty()) && !shape.is_planet() {
                return Err(cx.err(line, "only a planet or the earth has a dot"));
            }
            // The place its dot follows, and nothing else.
            if leaf.bind.is_some() && !shape.is_planet() {
                return Err(cx.err(
                    line,
                    "a wireframe shows no value: it has no bind, but for the place a planet's dot follows",
                ));
            }
            wireframe.dot_color = reader
                .token(cx, "dot_color")?
                .unwrap_or(wireframe.dot_color);
            wireframe.angle = reader
                .number(cx, "angle")?
                .map_or(wireframe.angle, |n| n as f32);
            wireframe.thickness = reader.dips(cx, "thickness", wireframe.thickness)?;
            wireframe.color = reader.token(cx, "color")?.unwrap_or(wireframe.color);
            leaf.kind = Kind::Wireframe(wireframe);
            Body::Leaf(leaf)
        }
        "icon" => {
            // One that follows a value needs no name: the value has it.
            let glyph = match reader.word(cx, "name", &Glyph::NAMES)? {
                Some(glyph) => glyph,
                None if leaf.bind.is_some() => Glyph::Cloud,
                None => {
                    let names = Glyph::NAMES.map(|(name, _)| name).join(", ");
                    return Err(cx.err(line, format!("name is missing, one of {names}")));
                }
            };
            let mut icon = Icon::new(glyph);
            icon.thickness = reader.dips(cx, "thickness", icon.thickness)?;
            (icon.color, leaf.color) = color(cx, &mut reader, icon.color)?;
            // One of the weather's in its own colours: a look, or the
            // choice that has it.
            if reader.item("look").is_some_and(Item::is_table_like) {
                if let Some(mut table) = reader.table(cx, "look")? {
                    leaf.look = Some(table.need(cx, "setting")?.to_owned());
                    table.finish(cx);
                }
            } else {
                icon.sky = reader.word(cx, "look", &SkyLook::NAMES)?;
            }
            icon.moving = reader.flag(cx, "moving")?.unwrap_or(false);
            leaf.kind = Kind::Icon(icon);
            Body::Leaf(leaf)
        }
        "code" => {
            // How it plays follows the widget's own settings, by name.
            let mut code = Code::default();
            code.role = role(cx, &mut reader)?.unwrap_or(code.role);
            leaf.kind = Kind::Code(code);
            Body::Leaf(leaf)
        }
        "terminal" => {
            // The same.
            let mut terminal = Terminal::default();
            terminal.role = role(cx, &mut reader)?.unwrap_or(terminal.role);
            leaf.kind = Kind::Terminal(terminal);
            Body::Leaf(leaf)
        }
        "dock" => {
            // Its edge, icon size and labels follow the widget's settings.
            leaf.kind = Kind::Dock(Dock::default());
            Body::Leaf(leaf)
        }
        "anim" => {
            let effects = [
                ("pulse", Effect::Pulse),
                ("sweep", Effect::Sweep),
                ("scanline", Effect::Scanline),
                ("rotate", Effect::Rotate),
            ];
            let effect = reader.word(cx, "effect", &effects)?.ok_or_else(|| {
                cx.err(line, "effect is missing: pulse, sweep, scanline or rotate")
            })?;
            let mut anim = Anim::new(effect);
            // With nothing to change, appearing is all that can play it.
            anim.appear = reader.flag(cx, "appear")?.unwrap_or(leaf.bind.is_none());
            if let Some(ms) = reader.whole(cx, "ms")? {
                anim.ms = u32::try_from(ms)
                    .ok()
                    .filter(|ms| Anim::MS.contains(ms))
                    .ok_or_else(|| cx.err(line, "ms must be from 50 to 5000"))?;
            }
            anim.ease = reader.word(cx, "ease", EASES)?.unwrap_or(anim.ease);
            anim.thickness = reader.dips(cx, "thickness", anim.thickness)?;
            anim.color = reader.token(cx, "color")?.unwrap_or(anim.color);
            leaf.kind = Kind::Anim(anim);
            Body::Leaf(leaf)
        }
        other => {
            return Err(cx.err(
                line,
                format!(
                    "{other} is not an element: text, bar, arc, dial, graph, histogram, image, \
                     table, console, chart, anim, brackets, wireframe, icon, code, terminal, dock, row, column, grid or layers"
                ),
            ));
        }
    };
    reader.finish(cx);
    Ok(Raw {
        id,
        parent,
        padded: padded.get(),
        node: Node {
            area,
            title,
            when,
            repeat,
            body,
            line,
        },
    })
}

/// The flat list as trees: each element inside the group its `in` names.
fn assemble(cx: &Cx, raws: Vec<Raw>) -> Result<Vec<Node>, SkinError> {
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); raws.len()];
    let mut roots = Vec::new();
    for (index, raw) in raws.iter().enumerate() {
        let line = raw.node.line;
        if let Some(id) = &raw.id
            && raws[..index].iter().any(|r| r.id.as_ref() == Some(id))
        {
            return Err(cx.err(line, format!("a second element with the id {id}")));
        }
        let Some(parent) = &raw.parent else {
            roots.push(index);
            continue;
        };
        let Some(at) = raws.iter().position(|r| r.id.as_ref() == Some(parent)) else {
            return Err(cx.err(line, format!("in names {parent}, which is no element's id")));
        };
        if !matches!(raws[at].node.body, Body::Group { .. }) {
            return Err(cx.err(
                line,
                format!("in names {parent}, which is not a row, column, grid or layers"),
            ));
        }
        children[at].push(index);
    }
    let Some((last, others)) = roots.split_last() else {
        return Err(cx.err(1, "no element is the root: one must have no `in`"));
    };
    if let Some(&plain) = others.iter().find(|&&i| raws[i].node.when.is_empty()) {
        return Err(cx.err(
            raws[plain].node.line,
            "a second root: an element with no `in` needs a `when`, unless it is the last one",
        ));
    }
    if !raws[*last].node.when.is_empty() {
        return Err(cx.err(
            raws[*last].node.line,
            "the last element with no `in` must have no `when`, so one always holds",
        ));
    }
    // The panel's padding: a root that doesn't say its own gets it, so
    // the plainest widget is not drawn against its panel's edge.
    let mut raws = raws;
    for &root in &roots {
        let raw = &mut raws[root];
        match &mut raw.node.body {
            Body::Group { padding, .. } => {
                if !raw.padded {
                    *padding = PANEL_PADDING;
                }
            }
            Body::Leaf(_) => {
                // A lone element fills what the padding leaves.
                let mut inner = raw.node.clone();
                inner.when = When::new();
                inner.area.w.get_or_insert(Length::Percent(100.0));
                inner.area.h.get_or_insert(Length::Percent(100.0));
                raw.node.area = Area::default();
                raw.node.repeat = None;
                raw.node.body = Body::Group {
                    layout: Layout::Absolute,
                    padding: PANEL_PADDING,
                    gap: 0.0,
                    children: vec![inner],
                };
            }
        }
    }
    let mut slots: Vec<Option<Node>> = raws.into_iter().map(|raw| Some(raw.node)).collect();
    let mut trees = Vec::with_capacity(roots.len());
    for root in roots {
        trees.push(take(cx, root, &mut slots, &children, 1)?);
    }
    // What is left names itself, or a group that names it, as its parent.
    if let Some(node) = slots.iter().flatten().next() {
        return Err(cx.err(node.line, "this element is inside itself"));
    }
    Ok(trees)
}

fn take(
    cx: &Cx,
    index: usize,
    slots: &mut [Option<Node>],
    children: &[Vec<usize>],
    depth: usize,
) -> Result<Node, SkinError> {
    let Some(mut node) = slots[index].take() else {
        return Err(cx.err(1, "an element is inside itself"));
    };
    if depth > MAX_DEPTH {
        return Err(cx.err(node.line, "groups are more than 16 deep"));
    }
    if let Body::Group {
        children: inside, ..
    } = &mut node.body
    {
        for &child in &children[index] {
            inside.push(take(cx, child, slots, children, depth + 1)?);
        }
    }
    Ok(node)
}

/// What is checked once the settings and the tree are both known.
struct Checker<'a> {
    cx: &'a Cx<'a>,
    settings: &'a [SettingSpec],
    /// Whether a `when` may ask if the panel is `shaped`.
    shapeable: bool,
    eaches: Vec<Each>,
}

impl Checker<'_> {
    fn when(&self, when: &When, line: usize) -> Result<(), SkinError> {
        for (key, value) in when
            .iter()
            .flat_map(|(k, all)| all.iter().map(move |v| (k, v)))
        {
            let Some(spec) = self.settings.iter().find(|spec| &spec.key == key) else {
                if self.shapeable && key == SHAPED && matches!(value, Setting::Bool(_)) {
                    continue;
                }
                return Err(self.cx.err(
                    line,
                    format!("when names {key}, which is not a [[setting]]"),
                ));
            };
            let fits = match (&spec.kind, value) {
                (SettingKind::Switch { .. }, Setting::Bool(_)) => true,
                (SettingKind::Choice { options, .. }, Setting::Text(text)) => {
                    options.iter().any(|(value, _)| value == text)
                }
                (SettingKind::Number { min, max, .. }, Setting::Integer(n)) => {
                    (min..=max).contains(&n)
                }
                _ => false,
            };
            if !fits {
                return Err(self
                    .cx
                    .err(line, format!("when gives {key} a value it cannot have")));
            }
        }
        Ok(())
    }

    /// Checks `node` and what is inside it; returns how many elements it
    /// can become.
    fn node(&mut self, node: &Node, around: Option<&Repeat>) -> Result<usize, SkinError> {
        self.when(&node.when, node.line)?;
        if node.repeat.is_some() && around.is_some() {
            return Err(self.cx.err(node.line, "a repeat inside a repeat"));
        }
        if let Some(Repeat::Each(each)) = &node.repeat {
            match self.eaches.iter().find(|known| known.key == each.key) {
                Some(known) if known != each => {
                    return Err(self.cx.err(
                        node.line,
                        format!(
                            "{} is repeated over with another among or default",
                            each.key
                        ),
                    ));
                }
                Some(_) => {}
                None => self.eaches.push(each.clone()),
            }
        }
        let repeat = node.repeat.as_ref().or(around);
        let inside = match &node.body {
            Body::Leaf(leaf) => {
                self.leaf(leaf, repeat, node.line)?;
                1
            }
            Body::Group { children, .. } => {
                let mut count = 1;
                for child in children {
                    count += self.node(child, repeat)?;
                }
                count
            }
        };
        let turns = match &node.repeat {
            None => 1,
            Some(Repeat::Count(count)) => *count as usize,
            Some(Repeat::Each(each)) => each.among.len(),
        };
        Ok(inside * turns)
    }

    /// Builds `leaf` once for every turn its repeat can have, so nothing
    /// fails later.
    fn leaf(&self, leaf: &Leaf, repeat: Option<&Repeat>, line: usize) -> Result<(), SkinError> {
        let prefixes = leaf
            .prefix
            .iter()
            .filter_map(|(_, setting)| Some((&"prefix", setting.as_ref()?)));
        let flags = leaf.flags.iter().map(|(field, setting)| (field, setting));
        for (field, setting) in flags.chain(prefixes) {
            let switch = self.settings.iter().any(|spec| {
                spec.key == *setting && matches!(spec.kind, SettingKind::Switch { .. })
            });
            if !switch {
                return Err(self.cx.err(
                    line,
                    format!("{field} names {setting}, which is not a switch [[setting]]"),
                ));
            }
        }
        if let Some(setting) = &leaf.speed {
            let fits = self.settings.iter().any(|spec| {
                &spec.key == setting
                    && matches!(spec.kind, SettingKind::Number { min, max, .. }
                        if is_speed(min as f64) && is_speed(max as f64))
            });
            if !fits {
                return Err(self.cx.err(
                    line,
                    format!(
                        "speed names {setting}, which is not a number [[setting]] within 0 to 60"
                    ),
                ));
            }
        }
        if let Some(setting) = &leaf.color {
            let fits = self
                .settings
                .iter()
                .any(|spec| &spec.key == setting && matches!(spec.kind, SettingKind::Color { .. }));
            if !fits {
                return Err(self.cx.err(
                    line,
                    format!("color names {setting}, which is not a color [[setting]]"),
                ));
            }
        }
        // A map's colours, reach and count, and those of its other places.
        let reach = |kind: &SettingKind| matches!(kind, SettingKind::Number { min, max, .. } if *min >= 1 && *max <= 10);
        let color = |kind: &SettingKind| matches!(kind, SettingKind::Color { .. });
        let count = |kind: &SettingKind| match kind {
            SettingKind::Choice { options, .. } => options
                .iter()
                .all(|(value, _)| value.parse::<usize>().is_ok_and(|n| n <= MAX_PINS)),
            _ => false,
        };
        let place = |kind: &SettingKind| matches!(kind, SettingKind::Place { .. });
        let pins = leaf.pins.iter().flat_map(|pin| {
            ["place", "dot_color", "ring_color", "reach"]
                .into_iter()
                .zip(pin)
        });
        for (field, setting) in leaf.names.iter().map(|(f, s)| (*f, s)).chain(pins) {
            let kind = self.settings.iter().find(|spec| &spec.key == setting);
            let fits = kind.is_some_and(|spec| match field {
                "place" => place(&spec.kind),
                "reach" => reach(&spec.kind),
                "count" => count(&spec.kind),
                _ => color(&spec.kind),
            });
            if !fits {
                let wanted = match field {
                    "place" => "a place",
                    "reach" => "a number from 1 to 10",
                    "count" => "a choice of numbers up to 10",
                    _ => "a color",
                };
                return Err(self.cx.err(
                    line,
                    format!("{field} names {setting}, which is not {wanted} [[setting]]"),
                ));
            }
        }
        if let Some(setting) = &leaf.place {
            let fits = |spec: &SettingSpec| {
                &spec.key == setting && matches!(spec.kind, SettingKind::Place { .. })
            };
            if !self.settings.iter().any(fits) {
                return Err(self.cx.err(
                    line,
                    format!("place names {setting}, which is not a place [[setting]]"),
                ));
            }
        }
        if let Some(setting) = &leaf.colors {
            let known = |(value, _): &(String, String)| COLORS.iter().any(|(c, _)| c == value);
            let fits = |spec: &SettingSpec| match &spec.kind {
                SettingKind::Choice { options, .. } => {
                    &spec.key == setting && options.iter().all(known)
                }
                _ => false,
            };
            if !self.settings.iter().any(fits) {
                return Err(self.cx.err(
                    line,
                    format!("colors names {setting}, which is not a choice of accent and real"),
                ));
            }
        }
        if let Some(setting) = &leaf.text {
            let fits = |spec: &SettingSpec| {
                &spec.key == setting && matches!(spec.kind, SettingKind::Text { .. })
            };
            if !self.settings.iter().any(fits) {
                return Err(self.cx.err(
                    line,
                    format!("text names {setting}, which is not a text [[setting]]"),
                ));
            }
        }
        let build = |sub| {
            let choice = |key: &str| {
                let spec = self.settings.iter().find(|spec| spec.key == key)?;
                matches!(spec.kind, SettingKind::Choice { .. }).then(|| spec.default())
            };
            build_leaf(leaf, sub, &choice)
                .map(drop)
                .map_err(|message| self.cx.err(line, message))
        };
        match repeat {
            None => build(None),
            Some(Repeat::Count(count)) => {
                build(Some(Sub { n: 0, item: None }))?;
                build(Some(Sub {
                    n: *count as usize - 1,
                    item: None,
                }))
            }
            Some(Repeat::Each(each)) => each.among.iter().enumerate().try_for_each(|(n, item)| {
                build(Some(Sub {
                    n,
                    item: Some(item),
                }))
            }),
        }
    }
}

fn setting(cx: &mut Cx, mut reader: Reader) -> Result<SettingSpec, SkinError> {
    let line = reader.line;
    let key = reader.need(cx, "key")?.to_owned();
    let title = reader.need(cx, "title")?.to_owned();
    let group = reader.text(cx, "group")?.map(str::to_owned);
    let when = when(cx, &mut reader)?;
    let kind = match reader.need(cx, "type")? {
        "switch" => SettingKind::Switch {
            default: reader
                .flag(cx, "default")?
                .ok_or_else(|| cx.err(line, "a switch needs default = true or false"))?,
        },
        "choice" => {
            let default = reader.need(cx, "default")?.to_owned();
            let item = reader
                .item("options")
                .ok_or_else(|| cx.err(line, "a choice needs options"))?;
            let wrong = || {
                cx.err(
                    cx.line(item),
                    "options must be a list of { value = \"…\", name = \"…\" }",
                )
            };
            let mut options = Vec::new();
            for option in item.as_array().ok_or_else(wrong)?.iter() {
                let table = option.as_inline_table().ok_or_else(wrong)?;
                let text = |key| table.get(key).and_then(|v| v.as_str()).ok_or_else(wrong);
                options.push((text("value")?.to_owned(), text("name")?.to_owned()));
            }
            if options.is_empty() || options.len() > MAX_SETTINGS {
                return Err(cx.err(line, "a choice needs from 1 to 32 options"));
            }
            if !options.iter().any(|(value, _)| value == &default) {
                return Err(cx.err(
                    line,
                    format!("default is {default}, which is not an option"),
                ));
            }
            SettingKind::Choice { options, default }
        }
        "number" => {
            let mut whole = |key| {
                let item = reader.item(key);
                item.and_then(Item::as_integer).ok_or_else(|| {
                    cx.err(
                        item.map_or(line, |item| cx.line(item)),
                        format!("a number needs {key}, a whole number"),
                    )
                })
            };
            let (min, max, default) = (whole("min")?, whole("max")?, whole("default")?);
            if min >= max {
                return Err(cx.err(line, "min must be less than max"));
            }
            if !(min..=max).contains(&default) {
                return Err(cx.err(
                    line,
                    format!("default is {default}, which is not from {min} to {max}"),
                ));
            }
            SettingKind::Number {
                min,
                max,
                default,
                unit: reader.text(cx, "unit")?.unwrap_or_default().to_owned(),
            }
        }
        "color" => {
            let default = reader.need(cx, "default")?;
            // A colour of its own would not follow the user's accent.
            if !matches!(Picked::parse(default), Some(Picked::Token(_))) {
                return Err(cx.err(
                    line,
                    format!("default is {default}, which is not a theme colour such as accent"),
                ));
            }
            SettingKind::Color {
                default: default.to_owned(),
            }
        }
        "text" => {
            let default = reader.need(cx, "default")?;
            if default.is_empty() || !zenith_core::widget::is_line(default) {
                return Err(cx.err(line, "default must be from 1 to 60 characters on one line"));
            }
            SettingKind::Text {
                default: default.to_owned(),
            }
        }
        "place" => {
            let default = reader.need(cx, "default")?;
            if zenith_core::place::parse(default).is_none() {
                let example = zenith_core::place::EXAMPLE;
                return Err(cx.err(
                    line,
                    format!("default is {default}, which is not a place such as {example}"),
                ));
            }
            SettingKind::Place {
                default: default.to_owned(),
            }
        }
        "address" => {
            let default = reader.text(cx, "default")?.unwrap_or_default();
            if !default.is_empty() && !zenith_core::widget::is_address(default) {
                return Err(cx.err(
                    line,
                    "default must be an https:// address of at most 300 characters, or left out",
                ));
            }
            SettingKind::Address {
                default: default.to_owned(),
            }
        }
        other => {
            return Err(cx.err(
                line,
                format!(
                    "{other} is not a setting type: switch, choice, number, color, text, place or address"
                ),
            ));
        }
    };
    reader.finish(cx);
    Ok(SettingSpec {
        key,
        title,
        kind,
        group,
        when,
    })
}

fn big_enough(cx: &Cx, size: (f32, f32), line: usize) -> Result<(), SkinError> {
    let largest = zenith_core::layout::MAX_SIDE;
    if size.0 >= SMALLEST.0 && size.1 >= SMALLEST.1 && size.0 <= largest && size.1 <= largest {
        Ok(())
    } else if size.0 > largest || size.1 > largest {
        Err(cx.err(line, "a size can be 4096 × 4096 DIPs at most"))
    } else {
        Err(cx.err(line, "a size must be at least 40 × 24 DIPs"))
    }
}

/// Reads one widget file. `file` is its path inside the skin's folder
/// (`widgets/clock.widget.toml`); the widget's id is the file's name.
pub fn load_widget(file: &str, text: &str, host: &Host) -> Result<Loaded<Widget>, SkinError> {
    let mut cx = Cx {
        file,
        text,
        warnings: Vec::new(),
    };
    let name = file.rsplit(['/', '\\']).next().unwrap_or(file);
    let id = name
        .strip_suffix(".widget.toml")
        .filter(|id| is_id(id))
        .ok_or_else(|| {
            cx.err(
                1,
                "a widget file is named <id>.widget.toml, the id in lower-case letters, digits and -",
            )
        })?;
    let doc = parse(&cx)?;
    let mut top = Reader::new(doc.as_table(), 1);

    let mut head = top
        .table(&cx, "widget")?
        .ok_or_else(|| cx.err(1, "there is no [widget] table"))?;
    let head_line = head.line;
    let name = head.need(&cx, "name")?.to_owned();
    let description = head
        .text(&cx, "description")?
        .unwrap_or_default()
        .to_owned();
    let size = pair(&cx, &mut head, "size")?
        .ok_or_else(|| cx.err(head_line, "size is missing: [w, h] in DIPs"))?;
    let min_size = pair(&cx, &mut head, "min_size")?.unwrap_or(size);
    big_enough(&cx, size, head_line)?;
    big_enough(&cx, min_size, head_line)?;
    let radius = head.dips(&cx, "radius", RADIUS)?;
    let shape = match head.text(&cx, "shape")? {
        None => Panel::Rounded,
        Some(name) => Panel::parse(name).unwrap_or_else(|| {
            cx.warnings.push(format!(
                "{}:{head_line}: {name} is not a shape a panel can have; using rounded",
                cx.file
            ));
            Panel::Rounded
        }),
    };
    let on_click = head.word(&cx, "on_click", ACTIONS)?;
    let on_scroll = head.word(&cx, "on_scroll", ACTIONS)?;
    head.finish(&mut cx);

    let mut sources = Vec::new();
    let mut held_back = Vec::new();
    for mut reader in top.tables(&cx, "source")? {
        let line = reader.line;
        let kind = reader.need(&cx, "type")?;
        let held = host.held_back.contains(&kind);
        let scripted = host.scripts.iter().any(|script| script == kind);
        if !held && !scripted && !host.providers.contains(&kind) {
            return Err(cx.err(line, format!("{kind} is not a provider Zenith has")));
        }
        // A widget's own lines come when they are written, or needed.
        let interval = if [LOG_SOURCE, CODE_SOURCE, TERMINAL_SOURCE, DOCK_SOURCE].contains(&kind) {
            Duration::ZERO
        } else {
            duration(reader.need(&cx, "interval")?)
                .ok_or_else(|| cx.err(line, "interval must be a time like 66ms, 1s, 5m or 1h"))?
        };
        reader.finish(&mut cx);
        if held {
            cx.warnings.push(format!(
                "{}:{line}: {kind} needs your approval, which Zenith cannot ask for yet; its values are unavailable",
                cx.file
            ));
            held_back.push(kind.to_owned());
            continue;
        }
        sources.push(SourceSpec {
            kind: kind.into(),
            interval,
        });
    }

    let mut settings: Vec<SettingSpec> = Vec::new();
    for reader in top.tables(&cx, "setting")? {
        let line = reader.line;
        let spec = setting(&mut cx, reader)?;
        if settings.iter().any(|known| known.key == spec.key) {
            return Err(cx.err(line, format!("a second setting with the key {}", spec.key)));
        }
        settings.push(spec);
    }
    if sources.len() > MAX_LIST || settings.len() > MAX_SETTINGS {
        return Err(cx.err(1, "more than 16 sources or 64 settings"));
    }

    let mut sizes = Vec::new();
    let mut size_lines = Vec::new();
    for mut reader in top.tables(&cx, "size")? {
        let line = reader.line;
        let size = pair(&cx, &mut reader, "size")?
            .ok_or_else(|| cx.err(line, "size is missing: [w, h] in DIPs"))?;
        let min_size = pair(&cx, &mut reader, "min_size")?.unwrap_or(size);
        big_enough(&cx, size, line)?;
        big_enough(&cx, min_size, line)?;
        sizes.push(SizeRule {
            when: when(&cx, &mut reader)?,
            size,
            min_size,
        });
        size_lines.push(line);
        reader.finish(&mut cx);
    }
    let mut resizes = Vec::new();
    let mut resize_lines = Vec::new();
    for mut reader in top.tables(&cx, "resize")? {
        let line = reader.line;
        resizes.push(Resize {
            when: when(&cx, &mut reader)?,
            each: reader.text(&cx, "each")?.map(str::to_owned),
            add: pair(&cx, &mut reader, "add")?
                .ok_or_else(|| cx.err(line, "add is missing: [w, h] in DIPs"))?,
        });
        resize_lines.push(line);
        reader.finish(&mut cx);
    }

    let mut raws = Vec::new();
    for reader in top.tables(&cx, "element")? {
        raws.push(element(&mut cx, reader)?);
    }
    top.finish(&mut cx);
    let roots = assemble(&cx, raws)?;
    // Every panel but a dock's bar has a shape and a radius to set.
    let own = roots.last().and_then(Node::panel_padding);
    let shapeable = own.is_some() && settings.iter().all(|spec| spec.key != PANEL_SHAPE);
    if shapeable {
        shape_settings(&mut settings, radius);
    }

    let mut checker = Checker {
        cx: &cx,
        settings: &settings,
        shapeable,
        eaches: Vec::new(),
    };
    for spec in &settings {
        checker.when(&spec.when, head_line)?;
    }
    for (rule, line) in sizes.iter().zip(&size_lines) {
        checker.when(&rule.when, *line)?;
    }
    let mut most = 0;
    for root in &roots {
        most = most.max(checker.node(root, None)?);
    }
    if most > MAX_ELEMENTS {
        return Err(cx.err(1, "more than 1,024 elements once every repeat is made"));
    }
    for (resize, line) in resizes.iter().zip(&resize_lines) {
        checker.when(&resize.when, *line)?;
        if let Some(key) = &resize.each
            && !checker.eaches.iter().any(|each| &each.key == key)
        {
            return Err(cx.err(
                *line,
                format!("each names {key}, which no element repeats over"),
            ));
        }
    }
    let eaches = checker.eaches;
    // Every widget's padding can be set, beside what its file offers.
    let padded = own.filter(|_| settings.iter().all(|spec| spec.key != PADDING));
    if let Some(own) = padded {
        let default = own.round() as i64;
        settings.push(SettingSpec {
            key: PADDING.into(),
            title: "Padding".into(),
            kind: SettingKind::Number {
                min: 0,
                max: PADDING_MAX.max(default),
                default,
                unit: " px".into(),
            },
            group: None,
            when: When::new(),
        });
    }

    Ok(Loaded {
        value: Widget {
            id: id.into(),
            name,
            description,
            size,
            min_size,
            radius,
            shape,
            shapeable,
            on_click,
            on_scroll,
            sources,
            held_back,
            settings,
            sizes,
            resizes,
            eaches,
            roots,
            padded: padded.is_some(),
        },
        warnings: cx.warnings,
    })
}

/// Adds the settings of a panel's shape to a widget's own.
fn shape_settings(settings: &mut Vec<SettingSpec>, radius: f32) {
    let default = (DEFAULT.to_owned(), "Default".to_owned());
    let shapes = Panel::ALL.map(|s| (s.as_str().to_owned(), s.title().to_owned()));
    let radius = radius.round() as i64;
    let of = |flips: fn(Panel) -> bool| -> When {
        let which = Panel::ALL.into_iter().filter(|shape| flips(*shape));
        let names = which.map(|shape| Setting::Text(shape.as_str().into()));
        vec![(PANEL_SHAPE.to_owned(), names.collect())]
    };
    let mut add = |key: &str, title: &str, when, kind| {
        if settings.iter().all(|spec| spec.key != key) {
            settings.push(SettingSpec {
                key: key.into(),
                title: title.into(),
                kind,
                group: Some("Panel Shape".into()),
                when,
            });
        }
    };
    add(
        PANEL_SHAPE,
        "Shape",
        When::new(),
        SettingKind::Choice {
            options: std::iter::once(default.clone()).chain(shapes).collect(),
            default: DEFAULT.into(),
        },
    );
    let off = || SettingKind::Switch { default: false };
    add(
        FLIP_ACROSS,
        "Flip Left to Right",
        of(Panel::flips_across),
        off(),
    );
    add(FLIP_DOWN, "Flip Upside Down", of(Panel::flips_down), off());
    add(
        CORNER_RADIUS,
        "Corner Radius",
        When::new(),
        SettingKind::Number {
            min: 0,
            max: CORNER_RADIUS_MAX.max(radius),
            default: radius,
            unit: " px".into(),
        },
    );
    let fillers = Filler::ALL.map(|f| (f.as_str().to_owned(), f.title().to_owned()));
    add(
        EDGE_FILLER,
        "Edge Filler",
        When::new(),
        SettingKind::Choice {
            options: std::iter::once(default).chain(fillers).collect(),
            default: DEFAULT.into(),
        },
    );
}

/// Whether this build is at least the `>=X.Y[.Z]` a skin asks for.
fn engine_met(engine: &str) -> Option<bool> {
    let parts = |text: &str| -> Option<[u64; 3]> {
        let mut out = [0; 3];
        let mut split = text.split('.');
        for slot in &mut out {
            match split.next() {
                Some(part) => *slot = part.trim().parse().ok()?,
                None => break,
            }
        }
        split.next().is_none().then_some(out)
    };
    let wanted = parts(engine.trim().strip_prefix(">=")?)?;
    let have = parts(env!("CARGO_PKG_VERSION").split(['-', '+']).next()?)?;
    Some(have >= wanted)
}

/// Reads `skin.toml` for the skin in the folder named `folder`.
pub fn load_manifest(folder: &str, file: &str, text: &str) -> Result<Loaded<Manifest>, SkinError> {
    let mut cx = Cx {
        file,
        text,
        warnings: Vec::new(),
    };
    let doc = parse(&cx)?;
    let mut top = Reader::new(doc.as_table(), 1);
    let mut skin = top
        .table(&cx, "skin")?
        .ok_or_else(|| cx.err(1, "there is no [skin] table"))?;
    let line = skin.line;
    match skin.whole(&cx, "format")? {
        Some(FORMAT) => {}
        Some(newer) if newer > FORMAT => {
            return Err(cx.err(
                line,
                format!(
                    "format {newer} is newer than this Zenith reads; update Zenith to use this skin"
                ),
            ));
        }
        _ => return Err(cx.err(line, "format is missing: format = 1")),
    }
    let id = skin.need(&cx, "id")?;
    if !is_id(id) {
        return Err(cx.err(
            line,
            "id must be lower-case letters, digits and -, up to 40",
        ));
    }
    if id != folder {
        return Err(cx.err(
            line,
            format!("id is {id}, but the skin's folder is named {folder}"),
        ));
    }
    let name = skin.need(&cx, "name")?.to_owned();
    let version = skin.text(&cx, "version")?.map(str::to_owned);
    let author = skin.text(&cx, "author")?.map(str::to_owned);
    let imported = skin.flag(&cx, "imported")?.unwrap_or(false);
    if let Some(engine) = skin.text(&cx, "engine")? {
        match engine_met(engine) {
            Some(true) => {}
            Some(false) => {
                return Err(cx.err(
                    line,
                    format!(
                        "this skin needs Zenith {engine}; this is {}",
                        env!("CARGO_PKG_VERSION")
                    ),
                ));
            }
            None => return Err(cx.err(line, "engine must be written like \">=0.3\"")),
        }
    }
    skin.finish(&mut cx);

    let mut permissions = Permissions::default();
    if let Some(mut table) = top.table(&cx, "permissions")? {
        if let Some(item) = table.item("network") {
            let wrong = || cx.err(cx.line(item), "network must be a list of host names");
            for host in item.as_array().ok_or_else(wrong)?.iter() {
                permissions
                    .network
                    .push(host.as_str().ok_or_else(wrong)?.to_owned());
            }
        }
        if let Some(wrong) = permissions
            .network
            .iter()
            .find(|host| !crate::approvals::is_name(host))
        {
            return Err(cx.err(
                table.line,
                format!(
                    "{wrong:?} is not a host name: letters, digits, - and . only, no wildcards"
                ),
            ));
        }
        for name in crate::folder::SENSITIVE {
            if table.flag(&cx, name)?.unwrap_or(false) {
                permissions.sensitive.push((*name).to_owned());
            }
        }
        if let Some(item) = table.item("providers") {
            let wrong = || cx.err(cx.line(item), "providers must be a list of provider names");
            for name in item.as_array().ok_or_else(wrong)?.iter() {
                let name = name.as_str().ok_or_else(wrong)?;
                let known = crate::built_in::PROVIDERS.contains(&name)
                    || crate::folder::SENSITIVE.contains(&name);
                if !known {
                    return Err(cx.err(
                        cx.line(item),
                        format!("{name} is not a provider Zenith has"),
                    ));
                }
                permissions.providers.push(name.to_owned());
            }
        }
        table.finish(&mut cx);
    }
    let mut providers: Vec<ProviderSpec> = Vec::new();
    for mut reader in top.tables(&cx, "provider")? {
        let line = reader.line;
        let id = reader.need(&cx, "id")?;
        if !is_id(id) || id.len() > 32 {
            return Err(cx.err(
                line,
                "a provider's id must be lower-case letters, digits and -, up to 32",
            ));
        }
        if providers.iter().any(|p| p.id == id) {
            return Err(cx.err(line, format!("there are two providers named {id}")));
        }
        let script = reader.need(&cx, "script")?;
        let name = script
            .strip_prefix("scripts/")
            .and_then(|name| name.strip_suffix(".rhai"));
        if !name.is_some_and(is_id) {
            return Err(cx.err(
                line,
                "script must be a file of this skin like scripts/uptime.rhai",
            ));
        }
        let interval = duration(reader.need(&cx, "interval")?)
            .filter(|interval| *interval >= Duration::from_secs(1))
            .ok_or_else(|| cx.err(line, "interval must be a time of 1s or more, like 5s or 1m"))?;
        reader.finish(&mut cx);
        providers.push(ProviderSpec {
            id: id.to_owned(),
            script: script.to_owned(),
            interval,
        });
    }
    top.finish(&mut cx);

    Ok(Loaded {
        value: Manifest {
            id: id.into(),
            name,
            version,
            author,
            imported,
            permissions,
            providers,
        },
        warnings: cx.warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_instance_sets_the_padding_of_its_panel() {
        use zenith_core::widget::{Setting, Settings};
        let column = "[[element]]\nid = \"all\"\ntype = \"column\"\npadding = 5\n";
        let framed = "[[element]]\nid = \"frame\"\ntype = \"layers\"\npadding = 0\n\
            [[element]]\nin = \"frame\"\ntype = \"brackets\"\n\
            [[element]]\nin = \"frame\"\ntype = \"column\"\npadding = 12\n";
        let group = |element: &zenith_render::Element| match &element.kind {
            Kind::Group(group) => group.clone(),
            other => panic!("a group, not {other:?}"),
        };
        let with = |body: &str, padding: Option<i64>| {
            let set = padding.map(|n| (PADDING.to_owned(), Setting::Integer(n)));
            let settings: Settings = set.into_iter().collect();
            let made = widget(body)
                .expect("loads")
                .value
                .resolve(&settings, &|_| None);
            (group(&made.root), made.min_size)
        };
        // The root's own; unset, or one it cannot be, is the file's.
        let (plain, least) = with(column, None);
        assert_eq!(plain.padding, 5.0);
        for (set, padding, more) in [
            (0, 0.0, 0.0),
            (5, 5.0, 0.0),
            (32, 32.0, 54.0),
            (33, 5.0, 0.0),
            (-1, 5.0, 0.0),
        ] {
            let (root, min) = with(column, Some(set));
            assert_eq!(root.padding, padding, "{set}");
            // Padding past the file's makes the smallest size larger.
            assert_eq!(min, (least.0 + more, least.1 + more), "{set}");
        }
        // Inside a frame, the brackets stay at the panel's edge.
        let (root, _) = with(framed, Some(3));
        assert_eq!(root.padding, 0.0);
        assert_eq!(group(&root.children[1]).padding, 3.0);
        assert_eq!(group(&with(framed, None).0.children[1]).padding, 12.0);
        // A dock has none to set, and a file's own setting is its own.
        let offers = |body: &str| {
            let settings = widget(body).expect("loads").value.settings;
            settings.iter().filter(|spec| spec.key == PADDING).count()
        };
        assert_eq!(offers(column), 1);
        assert_eq!(offers("[[element]]\ntype = \"dock\"\n"), 0);
        let own = format!(
            "[[setting]]\nkey = \"padding\"\ntype = \"number\"\ntitle = \"Mine\"\n\
             min = 1\nmax = 9\ndefault = 2\n{column}"
        );
        assert_eq!(offers(&own), 1);
        assert_eq!(with(&own, Some(7)).0.padding, 5.0);
    }

    #[test]
    fn an_edge_filler_is_the_instances_then_the_apps() {
        use crate::schema::APP_FILLER;
        use zenith_core::widget::Settings;
        let made = |body: &str, pairs: &[(&str, &str)]| {
            let settings: Settings = pairs
                .iter()
                .map(|(key, value)| ((*key).to_owned(), Setting::Text((*value).into())))
                .collect();
            let file =
                format!("[widget]\nname = \"T\"\nsize = [100, 80]\nmin_size = [60, 40]\n\n{body}");
            let loaded = load_widget("widgets/t.widget.toml", &file, &HOST).expect("loads");
            loaded.value.definition("s", &settings, &|_| None)
        };
        let column = "[[element]]\ntype = \"column\"\n";
        let filler = |pairs: &[(&str, &str)]| made(column, pairs).filler;
        assert_eq!(filler(&[]), Filler::None);
        let app = (APP_FILLER, "rings");
        assert_eq!(filler(&[app]), Filler::Rings);
        assert_eq!(filler(&[app, (EDGE_FILLER, "binary")]), Filler::Binary);
        assert_eq!(filler(&[app, (EDGE_FILLER, "none")]), Filler::None);
        assert_eq!(filler(&[app, (EDGE_FILLER, DEFAULT)]), Filler::Rings);
        // It is one of a shaped widget's settings, under its shape's, and
        // none of its looks.
        let shaped = made(column, &[]);
        let choice = shaped.choices.iter().find(|c| c.setting == EDGE_FILLER);
        let choice = choice.expect("the setting");
        assert_eq!(choice.options.len(), Filler::ALL.len() + 1);
        assert_eq!(choice.options[0].0, DEFAULT);
        assert!(shaped.looks.is_none());
        let group = shaped.groups.iter().find(|(key, _)| key == EDGE_FILLER);
        assert_eq!(group.map(|(_, group)| group.as_str()), Some("Panel Shape"));
        // A dock is only a bar.
        let dock = made("[[element]]\ntype = \"dock\"\n", &[app]);
        assert_eq!(dock.filler, Filler::None);
        assert!(dock.choices.iter().all(|c| c.setting != EDGE_FILLER));
    }

    #[test]
    fn a_panels_shape_is_the_instances_then_the_apps_then_the_files() {
        use crate::schema::APP_SHAPE;
        use zenith_core::widget::Settings;
        let column = "[[element]]\ntype = \"column\"\n";
        let made = |head: &str, body: &str, pairs: &[(&str, Setting)]| {
            let settings: Settings = pairs
                .iter()
                .map(|(key, value)| ((*key).to_owned(), value.clone()))
                .collect();
            let file = format!(
                "[widget]\nname = \"T\"\nsize = [100, 80]\nmin_size = [60, 40]\n{head}\n{body}"
            );
            let loaded = load_widget("widgets/t.widget.toml", &file, &HOST).expect("loads");
            let made = loaded.value.definition("s", &settings, &|_| None);
            (made, loaded.warnings)
        };
        let named = |name: &str| Setting::Text(name.into());
        let leaf = "shape = \"leaf\"";
        let shape = |head: &str, pairs: &[(&str, Setting)]| made(head, column, pairs).0.shape;
        assert_eq!(shape("", &[]), Panel::Rounded);
        assert_eq!(shape(leaf, &[]), Panel::Leaf);
        let app = (APP_SHAPE, named("oval"));
        assert_eq!(shape(leaf, std::slice::from_ref(&app)), Panel::Oval);
        let own = (PANEL_SHAPE, named("rounded"));
        assert_eq!(shape(leaf, &[app.clone(), own]), Panel::Rounded);
        let default = (PANEL_SHAPE, named(DEFAULT));
        assert_eq!(shape(leaf, &[app.clone(), default]), Panel::Oval);
        // One there is no such shape for is said, and is passed over.
        let (blob, warnings) = made("shape = \"blob\"", column, &[]);
        assert_eq!(blob.shape, Panel::Rounded);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("blob is not a shape"), "{warnings:?}");
        // Another shape is another size, unless the file has one for it.
        assert_eq!(
            made(leaf, column, &[]).0.size,
            Panel::Leaf.grown((100.0, 80.0))
        );
        let sized = format!(
            "[[size]]\nwhen = {{ shaped = true }}\nsize = [200, 90]\nmin_size = [90, 50]\n{column}"
        );
        assert_eq!(made(leaf, &sized, &[]).0.size, (200.0, 90.0));
        assert_eq!(made("", &sized, &[]).0.size, (100.0, 80.0));
        // The corners' radius, and that none at all still is a panel.
        let radius = |n| {
            made("", column, &[(CORNER_RADIUS, Setting::Integer(n))])
                .0
                .radius
        };
        assert_eq!(radius(24), 24.0);
        assert!(radius(0) > 0.0 && radius(0) < 0.1);
        assert_eq!(made("radius = 7", column, &[]).0.radius, 7.0);
        // The other way round, for a shape that has another way.
        let both = [
            (FLIP_ACROSS, Setting::Bool(true)),
            (FLIP_DOWN, Setting::Bool(true)),
        ];
        let flips = |name: &str| {
            let one = made(&format!("shape = \"{name}\""), column, &both).0;
            let offered: Vec<String> = one.switches.into_iter().map(|s| s.setting).collect();
            ((one.flip.across, one.flip.down), offered)
        };
        let two = vec![FLIP_ACROSS.to_owned(), FLIP_DOWN.to_owned()];
        assert_eq!(flips("corner-band"), ((true, true), two.clone()));
        assert_eq!(flips("triangle"), ((false, true), two[1..].to_vec()));
        assert_eq!(flips("circle"), ((false, false), Vec::new()));
        // A dock is only a bar.
        let dock = made(leaf, "[[element]]\ntype = \"dock\"\n", &[app]).0;
        assert_eq!(dock.shape, Panel::Rounded);
        assert!(dock.choices.iter().all(|c| c.setting != PANEL_SHAPE));
    }

    #[test]
    fn a_root_that_does_not_say_its_padding_gets_the_panels() {
        let root = |body: &str| {
            let loaded = widget(body).expect("loads");
            loaded
                .value
                .resolve(&zenith_core::widget::Settings::new(), &|_| None)
                .root
        };
        let padding = |element: &zenith_render::Element| match &element.kind {
            Kind::Group(group) => group.padding,
            _ => panic!("a group"),
        };
        // A group as the root: the panel's padding unless it says its own,
        // which may be none.
        let column = "[[element]]\nid = \"all\"\ntype = \"column\"\n";
        let inside = "[[element]]\nin = \"all\"\nid = \"in\"\ntype = \"row\"\n";
        assert_eq!(padding(&root(column)), 8.0);
        assert_eq!(padding(&root(&format!("{column}padding = 0\n"))), 0.0);
        assert_eq!(padding(&root(&format!("{column}padding = 5\n"))), 5.0);
        // A group inside it has none of its own accord.
        let nested = root(&format!("{column}{inside}"));
        let Kind::Group(group) = &nested.kind else {
            panic!("a group");
        };
        assert_eq!(padding(&group.children[0]), 0.0);
        // A lone element is put inside the padding and fills what is left.
        let lone = root("[[element]]\ntype = \"text\"\nformat = \"hi\"\n");
        assert_eq!(padding(&lone), 8.0);
        let Kind::Group(group) = &lone.kind else {
            panic!("a group");
        };
        assert_eq!(group.children.len(), 1);
        assert!(matches!(group.children[0].kind, Kind::Text(_)));
        assert_eq!(group.children[0].area.w, Some(Length::Percent(100.0)));
        assert_eq!(group.children[0].area.h, Some(Length::Percent(100.0)));
    }

    const HOST: Host = Host {
        providers: &["time", "cpu"],
        held_back: &[],
        scripts: &[],
    };

    /// A widget file with `body` after a valid head.
    fn widget(body: &str) -> Result<Loaded<Widget>, SkinError> {
        let text = format!("[widget]\nname = \"Test\"\nsize = [100, 50]\n{body}");
        load_widget("widgets/test.widget.toml", &text, &HOST)
    }

    fn error(body: &str) -> SkinError {
        widget(body).expect_err("the file is wrong")
    }

    #[test]
    fn a_file_that_is_not_toml_fails_with_its_line_and_never_panics() {
        let e = error("[[element]]\ntype = \"text\"\nformat = \n");
        assert_eq!(e.file, "widgets/test.widget.toml");
        assert_eq!(e.line, 6);
    }

    #[test]
    fn an_unknown_element_type_names_its_line() {
        let e = error("[[element]]\ntype = \"spinner\"\n");
        assert_eq!(e.line, 4);
        assert!(e.message.starts_with("spinner is not an element"), "{e}");
        assert_eq!(
            e.to_string().split(": ").next(),
            Some("widgets/test.widget.toml:4")
        );
    }

    #[test]
    fn an_unknown_key_warns_with_its_line_and_the_file_still_loads() {
        let loaded = widget("[[element]]\ntype = \"text\"\nformat = \"hi\"\nwobble = 3\n")
            .expect("it loads");
        assert_eq!(
            loaded.warnings,
            ["widgets/test.widget.toml:7: wobble is not something Zenith reads here; ignored"]
        );
    }

    #[test]
    fn a_hex_colour_is_refused_the_look_is_the_themes() {
        let e = error("[[element]]\ntype = \"text\"\ncolor = \"#FF0000\"\n");
        assert_eq!(e.line, 6);
        assert!(e.message.starts_with("color must be one of: bg,"), "{e}");
    }

    #[test]
    fn a_format_that_is_wrong_fails_when_the_file_loads() {
        let e = error("[[element]]\ntype = \"text\"\nformat = \"{cpu.total\"\n");
        assert_eq!(e.line, 4);
    }

    #[test]
    fn the_tree_must_have_one_root_and_no_strays() {
        let two = "[[element]]\ntype = \"row\"\n[[element]]\ntype = \"row\"\n";
        assert!(error(two).message.starts_with("a second root"));
        let none = "";
        assert!(error(none).message.starts_with("no element is the root"));
        let lost = "[[element]]\ntype = \"row\"\n[[element]]\nin = \"nowhere\"\ntype = \"row\"\n";
        assert!(error(lost).message.contains("which is no element's id"));
        let in_leaf =
            "[[element]]\nid = \"a\"\ntype = \"text\"\n[[element]]\nin = \"a\"\ntype = \"text\"\n";
        assert!(error(in_leaf).message.contains("which is not a row"));
        let own =
            "[[element]]\ntype = \"row\"\n[[element]]\nid = \"a\"\nin = \"a\"\ntype = \"row\"\n";
        assert_eq!(error(own).message, "this element is inside itself");
    }

    #[test]
    fn a_when_must_name_a_setting_and_a_value_it_can_have() {
        let setting =
            "[[setting]]\nkey = \"date\"\ntype = \"switch\"\ntitle = \"Date\"\ndefault = true\n";
        let wrong = format!(
            "{setting}[[element]]\nid = \"r\"\ntype = \"row\"\n[[element]]\nin = \"r\"\nwhen = {{ date = \"yes\" }}\ntype = \"text\"\n"
        );
        assert_eq!(
            error(&wrong).message,
            "when gives date a value it cannot have"
        );
        let missing = "[[element]]\nid = \"r\"\ntype = \"row\"\n[[element]]\nin = \"r\"\nwhen = { date = true }\ntype = \"text\"\n";
        assert_eq!(
            error(missing).message,
            "when names date, which is not a [[setting]]"
        );
    }

    #[test]
    fn a_repeat_fills_its_strings_and_nothing_else_may_use_them() {
        let outside = "[[element]]\ntype = \"text\"\nformat = \"{cpu.core.${n}}\"\n";
        assert!(
            error(outside)
                .message
                .contains("no repeat around it fills in")
        );
        let nested = "[[element]]\nid = \"r\"\ntype = \"row\"\n[[element]]\nid = \"a\"\nin = \"r\"\nrepeat = { count = 2 }\ntype = \"row\"\n[[element]]\nin = \"a\"\nrepeat = { count = 2 }\ntype = \"text\"\n";
        assert_eq!(error(nested).message, "a repeat inside a repeat");
        let many = "[[element]]\nid = \"r\"\ntype = \"row\"\n[[element]]\nin = \"r\"\nrepeat = { count = 257 }\ntype = \"text\"\n";
        assert_eq!(error(many).message, "repeat's count must be from 1 to 256");
        let body = "[[element]]\nid = \"r\"\ntype = \"row\"\n[[element]]\nin = \"r\"\nrepeat = { count = 3 }\ntype = \"text\"\nformat = \"{cpu.core.${n}}\"\n";
        let widget = widget(body).expect("it loads").value;
        let resolved = widget.resolve(&Default::default(), &|_| None);
        assert_eq!(
            resolved
                .root
                .keys()
                .iter()
                .map(|k| &**k)
                .collect::<Vec<_>>(),
            ["cpu.core.0", "cpu.core.1", "cpu.core.2"]
        );
    }

    /// The one element of a widget whose body is `element`, resolved.
    fn only(element: &str) -> Kind {
        let body = format!("[[element]]\n{element}");
        let widget = widget(&body).expect("it loads").value;
        // A lone element is in a group that gives it the panel's padding.
        match widget.resolve(&Default::default(), &|_| None).root.kind {
            Kind::Group(mut group) if group.children.len() == 1 => group.children.remove(0).kind,
            kind => kind,
        }
    }

    #[test]
    fn a_table_and_a_console_load_with_their_columns_and_their_defaults() {
        let Kind::Table(table) = only(
            "type = \"table\"\nbind = \"cpu.rows\"\nsize = 11\nheader = false\ncolumns = [\n  { key = \"name\" },\n  { key = \"load\", title = \"Load\", w = \"30%\", align = \"end\", format = \"{:.0}%\", color = \"accent\" },\n]\n",
        ) else {
            panic!("not a table");
        };
        assert_eq!(table.bind.as_deref(), Some("cpu.rows"));
        assert_eq!(
            (table.size, table.header, table.row_height),
            (11.0, false, None)
        );
        assert_eq!((table.role, table.color), (Role::WidgetText, Token::Text));
        let [name, load] = &table.columns[..] else {
            panic!("{:?}", table.columns);
        };
        // A column's title is its key until one is given.
        assert_eq!(
            (&*name.key, name.title.as_str(), name.width),
            ("name", "name", None)
        );
        assert_eq!((name.align, name.color), (Align::Start, None));
        assert_eq!(
            (load.title.as_str(), load.width),
            ("Load", Some(Length::Percent(30.0)))
        );
        assert_eq!((load.align, load.color), (Align::End, Some(Token::Accent)));

        let Kind::Console(console) = only("type = \"console\"\nbind = \"cpu.rows\"\n") else {
            panic!("not a console");
        };
        assert_eq!(
            (&*console.level, console.role, console.size),
            ("level", Role::WidgetMono, 12.0)
        );
        assert_eq!(console.format, Format::parse("{text}").unwrap());
        let Kind::Console(console) = only(
            "type = \"console\"\nbind = \"cpu.rows\"\nformat = \"{time} {text}\"\nlevel = \"kind\"\nline_height = 15\ncolor = \"text_dim\"\n",
        ) else {
            panic!("not a console");
        };
        assert_eq!(console.format, Format::parse("{time} {text}").unwrap());
        assert_eq!((&*console.level, console.line_height), ("kind", Some(15.0)));
        assert_eq!(console.color, Token::TextDim);

        for (body, message) in [
            (
                "type = \"table\"\n",
                "columns must be a list of 1 to 16 tables",
            ),
            (
                "type = \"table\"\ncolumns = []\n",
                "columns must be a list of 1 to 16 tables",
            ),
            (
                "type = \"table\"\ncolumns = [\"name\"]\n",
                "columns must be a list",
            ),
            (
                "type = \"table\"\ncolumns = [{ title = \"x\" }]\n",
                "key is missing",
            ),
            (
                "type = \"table\"\ncolumns = [{ key = \"a\", format = \"{b}\" }]\n",
                "a column's format shows its own cell",
            ),
            (
                "type = \"table\"\nsize = 2\ncolumns = [{ key = \"a\" }]\n",
                "from 4 to 200 DIPs",
            ),
            (
                "type = \"console\"\nline_height = 900\n",
                "from 4 to 200 DIPs",
            ),
            ("type = \"console\"\nformat = \"{text\"\n", ""),
        ] {
            let e = error(&format!("[[element]]\n{body}"));
            assert!(e.message.contains(message), "{body}: {}", e.message);
        }
        let many = format!(
            "[[element]]\ntype = \"table\"\ncolumns = [{}]\n",
            "{ key = \"a\" }, ".repeat(17)
        );
        assert!(error(&many).message.contains("1 to 16"));
        // A key Zenith does not read in a column is a warning, as anywhere.
        let odd = widget("[[element]]\ntype = \"table\"\ncolumns = [{ key = \"a\", wide = 3 }]\n")
            .expect("it loads");
        assert!(
            odd.warnings
                .iter()
                .any(|w| w.contains("wide is not something"))
        );
    }

    #[test]
    fn a_chart_and_an_anim_load_and_a_repeat_fills_a_slice_s_bind() {
        let Kind::Chart(chart) = only(
            "type = \"chart\"\nstyle = \"pie\"\nstart_angle = 0\nslices = [\n  { bind = \"cpu.user\", color = \"accent\" },\n  { bind = \"cpu.kernel\", color = \"warn\" },\n]\n",
        ) else {
            panic!("not a chart");
        };
        assert_eq!(
            (chart.style, chart.start_angle, chart.thickness),
            (ChartStyle::Pie, 0.0, 10.0)
        );
        let slices: Vec<_> = chart.slices.iter().map(|s| (&*s.bind, s.color)).collect();
        assert_eq!(
            slices,
            [("cpu.user", Token::Accent), ("cpu.kernel", Token::Warn)]
        );
        let Kind::Chart(chart) =
            only("type = \"chart\"\nslices = [{ bind = \"cpu.a\", color = \"text\" }]\n")
        else {
            panic!("not a chart");
        };
        assert_eq!((chart.style, chart.start_angle), (ChartStyle::Donut, -90.0));

        // Each copy a repeat makes has its own keys, and the widget asks
        // for every one of them.
        let body = "[[element]]\nid = \"r\"\ntype = \"row\"\n[[element]]\nin = \"r\"\nrepeat = { count = 2 }\ntype = \"chart\"\nslices = [{ bind = \"cpu.core.${n}\", color = \"accent\" }, { bind = \"cpu.idle.${n}\", color = \"panel_line\" }]\n";
        let widget = widget(body).expect("it loads").value;
        let resolved = widget.resolve(&Default::default(), &|_| None);
        let keys = resolved.root.keys();
        let mut keys: Vec<&str> = keys.iter().map(|k| &**k).collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            ["cpu.core.0", "cpu.core.1", "cpu.idle.0", "cpu.idle.1"]
        );

        let Kind::Anim(anim) = only("type = \"anim\"\neffect = \"sweep\"\nbind = \"cpu.total\"\n")
        else {
            panic!("not an anim");
        };
        assert_eq!(
            (anim.effect, anim.appear, anim.ms),
            (Effect::Sweep, false, 600)
        );
        assert_eq!(
            (anim.bind.as_deref(), anim.color),
            (Some("cpu.total"), Token::Accent)
        );
        // With nothing bound, appearing is what plays it.
        let Kind::Anim(anim) =
            only("type = \"anim\"\neffect = \"pulse\"\nms = 5000\nease = \"linear\"\n")
        else {
            panic!("not an anim");
        };
        assert_eq!(
            (anim.appear, anim.ms, anim.ease),
            (true, 5000, Ease::Linear)
        );

        for (body, message) in [
            (
                "type = \"chart\"\n",
                "slices must be a list of 1 to 12 tables",
            ),
            (
                "type = \"chart\"\nbind = \"cpu.total\"\nslices = [{ bind = \"cpu.a\", color = \"text\" }]\n",
                "a chart has no bind of its own",
            ),
            (
                "type = \"chart\"\nslices = [{ bind = \"cpu.a\" }]\n",
                "color is missing",
            ),
            (
                "type = \"chart\"\nslices = [{ color = \"text\" }]\n",
                "bind is missing",
            ),
            (
                "type = \"chart\"\nslices = [{ bind = \"cpu.core.${n}\", color = \"text\" }]\n",
                "no repeat around it fills in",
            ),
            ("type = \"anim\"\n", "effect is missing"),
            (
                "type = \"anim\"\neffect = \"spin\"\n",
                "effect must be one of: pulse, sweep, scanline, rotate",
            ),
            (
                "type = \"anim\"\neffect = \"pulse\"\nms = 20\n",
                "ms must be from 50 to 5000",
            ),
            (
                "type = \"anim\"\neffect = \"pulse\"\nms = 60000\n",
                "ms must be from 50 to 5000",
            ),
        ] {
            let e = error(&format!("[[element]]\n{body}"));
            assert!(e.message.contains(message), "{body}: {}", e.message);
        }
    }

    #[test]
    fn brackets_load_with_their_defaults_and_take_no_bind() {
        let Kind::Brackets(brackets) = only("type = \"brackets\"\n") else {
            panic!("not brackets");
        };
        assert_eq!(brackets, Brackets::default());
        let Kind::Brackets(brackets) = only(
            "type = \"brackets\"\nlength = 14\nthickness = 1\ninset = 3\ncolor = \"accent_alt\"\n",
        ) else {
            panic!("not brackets");
        };
        assert_eq!((brackets.length, brackets.thickness), (14.0, 1.0));
        assert_eq!((brackets.inset, brackets.color), (3.0, Token::AccentAlt));
        let e = error("[[element]]\ntype = \"brackets\"\nbind = \"cpu.total\"\n");
        assert!(e.message.contains("they have no bind"), "{}", e.message);
    }

    #[test]
    fn an_icon_needs_a_name_and_follows_only_a_colour_setting() {
        let Kind::Icon(plain) = only("type = \"icon\"\nname = \"cpu\"\n") else {
            panic!("not an icon");
        };
        assert_eq!(plain, Icon::new(Glyph::Cpu));
        let Kind::Icon(own) =
            only("type = \"icon\"\nname = \"drive\"\ncolor = \"warn\"\nthickness = 2\n")
        else {
            panic!("not an icon");
        };
        assert_eq!(
            (own.glyph, own.color, own.thickness),
            (Glyph::Drive, Token::Warn, 2.0)
        );
        // One that follows a value takes its name from it.
        let Kind::Icon(bound) = only("type = \"icon\"\nbind = \"weather.icon\"\n") else {
            panic!("not an icon");
        };
        assert_eq!(bound.bind.as_deref(), Some("weather.icon"));
        for written in [
            "",
            "name = \"toaster\"\n",
            "name = \"cpu\"\ncolor = { setting = \"nowhere\" }\n",
        ] {
            let e = error(&format!("[[element]]\ntype = \"icon\"\n{written}"));
            assert!(e.line >= 1, "{written}");
        }
        // A colour setting starts as one of the theme's, not one that
        // would stay when the user's accent changes.
        let e = error(
            "[[setting]]\nkey = \"tint\"\ntype = \"color\"\ntitle = \"Tint\"\ndefault = \"#FF0000\"\n",
        );
        assert!(e.message.contains("theme colour"), "{e}");
    }

    #[test]
    fn a_wireframe_needs_a_shape_and_a_speed_it_can_turn_at() {
        let Kind::Wireframe(plain) = only("type = \"wireframe\"\nshape = \"torus\"\n") else {
            panic!("not a wireframe");
        };
        assert_eq!(plain, Wireframe::new(Shape::Torus));
        let Kind::Wireframe(own) = only(
            "type = \"wireframe\"\nshape = \"cube\"\nspeed = 2.5\nangle = 90\nthickness = 3\ncolor = \"accent_alt\"\n",
        ) else {
            panic!("not a wireframe");
        };
        assert_eq!((own.speed, own.angle), (2.5, 90.0));
        assert_eq!((own.thickness, own.color), (3.0, Token::AccentAlt));
        let Kind::Wireframe(earth) = only(
            "type = \"wireframe\"\nshape = \"earth\"\ndot = true\nplace = \"33.9° S, 151.2° E\"\ndot_color = \"warn\"\n",
        ) else {
            panic!("not a wireframe");
        };
        assert!(earth.dot);
        assert_eq!((earth.latitude, earth.longitude), (-33.9, 151.2));
        assert_eq!(earth.dot_color, Token::Warn);
        let Kind::Wireframe(real) =
            only("type = \"wireframe\"\nshape = \"flag\"\ncolors = \"real\"\n")
        else {
            panic!("not a wireframe");
        };
        assert!(real.real && !earth.real);
        for (written, wanted) in [
            ("", "shape is missing"),
            ("shape = \"ball\"\n", "shape"),
            ("shape = \"cube\"\nbind = \"cpu.total\"\n", "it has no bind"),
            ("shape = \"cube\"\nspeed = 61\n", "from 0 to 60"),
            ("shape = \"cube\"\nspeed = -1\n", "from 0 to 60"),
            ("shape = \"cube\"\nspeed = \"fast\"\n", "from 0 to 60"),
            (
                "shape = \"cube\"\nspeed = { setting = \"pace\" }\n",
                "speed names pace",
            ),
            ("shape = \"earth\"\nplace = \"91, 0\"\n", "place must be"),
            ("shape = \"earth\"\nplace = 5\n", "place must be"),
            (
                "shape = \"flag\"\ncolors = \"mine\"\n",
                "colors must be one of",
            ),
            (
                "shape = \"flag\"\ncolors = { setting = \"look\" }\n",
                "colors names look",
            ),
            (
                "shape = \"earth\"\nplace = { setting = \"home\" }\n",
                "place names home",
            ),
            ("shape = \"cube\"\ndot = true\n", "only a planet"),
        ] {
            let e = error(&format!("[[element]]\ntype = \"wireframe\"\n{written}"));
            assert!(e.message.contains(wanted), "{written}: {}", e.message);
        }
    }

    #[test]
    fn a_number_setting_has_bounds_and_a_default_within_them() {
        let element =
            "[[element]]\ntype = \"wireframe\"\nshape = \"cube\"\nspeed = { setting = \"pace\" }\n";
        for (bounds, wanted) in [
            ("max = 9\ndefault = 3\n", "a number needs min"),
            ("min = 1\nmax = 9.5\ndefault = 3\n", "a number needs max"),
            (
                "min = 9\nmax = 9\ndefault = 9\n",
                "min must be less than max",
            ),
            (
                "min = 1\nmax = 9\ndefault = 10\n",
                "default is 10, which is not from 1 to 9",
            ),
            // Bounds the element it drives can't follow.
            ("min = 1\nmax = 99\ndefault = 3\n", "within 0 to 60"),
        ] {
            let e = error(&format!(
                "[[setting]]\nkey = \"pace\"\ntitle = \"Pace\"\ntype = \"number\"\n{bounds}{element}"
            ));
            assert!(e.message.contains(wanted), "{bounds}: {}", e.message);
        }
    }

    #[test]
    fn the_limits_hold() {
        let mut deep = String::from("[[element]]\nid = \"g0\"\ntype = \"row\"\n");
        for n in 1..=16 {
            deep += &format!(
                "[[element]]\nid = \"g{n}\"\nin = \"g{}\"\ntype = \"row\"\n",
                n - 1
            );
        }
        assert_eq!(error(&deep).message, "groups are more than 16 deep");
        let many = "[[element]]\nid = \"r\"\ntype = \"row\"\n[[element]]\nid = \"a\"\nin = \"r\"\nrepeat = { count = 256 }\ntype = \"row\"\n".to_owned()
            + "[[element]]\nin = \"a\"\ntype = \"text\"\n".repeat(4).as_str();
        assert_eq!(
            error(&many).message,
            "more than 1,024 elements once every repeat is made"
        );
        let big = format!("# {}\n", "x".repeat(MAX_FILE));
        let e = load_widget("widgets/test.widget.toml", &big, &HOST).expect_err("too large");
        assert_eq!(e.message, "the file is larger than 256 KB");
    }

    #[test]
    fn a_source_must_be_a_provider_zenith_has_with_a_real_interval() {
        let root = "[[element]]\ntype = \"row\"\n";
        let unknown = format!("[[source]]\ntype = \"weather\"\ninterval = \"1s\"\n{root}");
        assert_eq!(
            error(&unknown).message,
            "weather is not a provider Zenith has"
        );
        let never = format!("[[source]]\ntype = \"cpu\"\ninterval = \"fast\"\n{root}");
        assert!(error(&never).message.starts_with("interval must be a time"));
        assert_eq!(duration("66ms"), Some(Duration::from_millis(66)));
        assert_eq!(duration("1h"), Some(Duration::from_secs(3600)));
        assert_eq!(duration("0s"), None);
    }

    #[test]
    fn a_widgets_name_is_its_files() {
        let text = "[widget]\nname = \"T\"\nsize = [100, 50]\n[[element]]\ntype = \"row\"\n";
        let loaded = load_widget("widgets/my-clock.widget.toml", text, &HOST).expect("loads");
        assert_eq!(loaded.value.id, "my-clock");
        for wrong in ["widgets/My Clock.widget.toml", "widgets/clock.toml"] {
            assert!(load_widget(wrong, text, &HOST).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_manifest_is_checked_against_its_folder_its_format_and_this_build() {
        let good = "[skin]\nformat = 1\nid = \"mine\"\nname = \"Mine\"\nengine = \">=0.0\"\n";
        let loaded = load_manifest("mine", "skin.toml", good).expect("loads");
        assert_eq!(loaded.value.name, "Mine");
        assert!(loaded.warnings.is_empty());
        let e = load_manifest("other", "skin.toml", good).expect_err("wrong folder");
        assert_eq!(
            e.message,
            "id is mine, but the skin's folder is named other"
        );
        let newer = good.replace("format = 1", "format = 2");
        let e = load_manifest("mine", "skin.toml", &newer).expect_err("newer");
        assert!(e.message.starts_with("format 2 is newer"), "{e}");
        let future = good.replace(">=0.0", ">=99.0");
        let e = load_manifest("mine", "skin.toml", &future).expect_err("too new");
        assert!(
            e.message.starts_with("this skin needs Zenith >=99.0"),
            "{e}"
        );
    }
}
