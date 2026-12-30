//! The `code` element: text that plays by itself, gliding up, typed out, or
//! both (docs/specs/code-scroller.md §6, docs/specs/elements.md §4.23).

use std::collections::BTreeMap;
use std::ops::RangeInclusive;
use std::sync::Arc;
use std::time::Duration;

use tiny_skia::{Color, FillRule, Pixmap, Rect, Transform};
use zenith_core::fonts::Role;
use zenith_core::value::{Key, Table, Value};
use zenith_core::widget::Setting;

use super::room::Rows;
use super::{Frame, Glow, Px, cut_to_fit, glow_mask, glow_reach, paint_glow, rounded_rect, solid};
use crate::text::{Face, Fonts, Ink};
use crate::theme::{Theme, Token};

/// How long a page stands when nothing may scroll.
pub(super) const PAGE: Duration = Duration::from_secs(6);
/// The longest step one frame moves by: after a wait it does not jump.
const LONGEST_STEP: f32 = 0.25;
/// The end of a line is typed as this many characters are.
const LINE_END: f32 = 3.0;
/// How long the speed is shown after it was changed.
pub(super) const LABEL: Duration = Duration::from_millis(1200);
/// The cursor is on and off for this long while nothing is typed.
pub(super) const BLINK: Duration = Duration::from_millis(500);
pub(super) const GLOW: Glow = Glow {
    radius: 4.0,
    strength: 0.35,
};
/// How much of its colour the band and the scanlines have.
const BAND: f32 = 0.12;
const SCANLINE: f32 = 0.35;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Motion {
    /// Each line is typed while the page glides up.
    #[default]
    Both,
    /// Whole lines glide up.
    Smooth,
    /// Each line is typed, and then the page moves up by one.
    Typewriter,
}

/// What stands where the next letter is typed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Cursor {
    #[default]
    Block,
    Bar,
    Underline,
    Outline,
    Hidden,
}

impl Cursor {
    /// The one the `cursor` setting names.
    pub(super) fn named(name: &str) -> Self {
        match name {
            "bar" => Self::Bar,
            "underline" => Self::Underline,
            "outline" => Self::Outline,
            "hidden" => Self::Hidden,
            _ => Self::Block,
        }
    }

    /// Draws it on the line whose text so far ends at `x` and whose top is
    /// `y`, unless it would reach below `bottom`.
    pub(super) fn paint(
        self,
        (x, y): (f32, f32),
        bottom: f32,
        look: &Look,
        color: Color,
        pixmap: &mut Pixmap,
    ) {
        let thin = (look.size * 0.14).round().max(1.0);
        let (wide, high) = ((look.size * 0.55).round(), (look.step * 0.7).round());
        let (x, y) = (x.round() + 1.0, (y + look.step * 0.15).round());
        if y + high > bottom {
            return;
        }
        let under = (x, y + high - thin, wide, thin);
        let bar = (x, y, thin, high);
        let parts: &[(f32, f32, f32, f32)] = match self {
            Self::Block => &[(x, y, wide, high)],
            Self::Bar => &[bar],
            Self::Underline => &[under],
            Self::Outline => &[
                bar,
                (x + wide - thin, y, thin, high),
                (x, y, wide, thin),
                under,
            ],
            Self::Hidden => &[],
        };
        for (x, y, w, h) in parts {
            if let Some(part) = Rect::from_xywh(*x, *y, *w, *h) {
                pixmap.fill_rect(part, &solid(color), Transform::identity(), None);
            }
        }
    }
}

/// Lines from a `Table` value with the columns `seq`, `number`, `text`,
/// `spans` and `kind`.
#[derive(Clone, Debug, PartialEq)]
pub struct Code {
    pub cursor: Cursor,
    pub bind: Option<Key>,
    pub motion: Motion,
    /// The page's pace, in lines a minute.
    pub speed: f32,
    /// Characters a second.
    pub typing: f32,
    /// Typing starts at a line's first character that shows: the space
    /// before it is there already. Otherwise it is typed too.
    pub skip_blank: bool,
    /// Frames a second while it moves.
    pub fps: u32,
    pub role: Role,
    /// Text size in DIPs.
    pub size: f32,
    pub numbers: bool,
    /// The line being read is marked.
    pub band: bool,
    /// A long line goes on below; otherwise it is cut.
    pub wrap: bool,
    pub fade: bool,
    /// It dwells where a reader would.
    pub pauses: bool,
    /// It stands still under the pointer.
    pub hover_pause: bool,
    pub scanlines: bool,
    pub glow: bool,
}

impl Default for Code {
    fn default() -> Self {
        Self {
            bind: None,
            motion: Motion::Both,
            speed: 180.0,
            typing: 60.0,
            skip_blank: true,
            fps: 30,
            role: Role::WidgetMono,
            size: 11.0,
            numbers: true,
            band: false,
            wrap: false,
            fade: true,
            pauses: false,
            cursor: Cursor::Block,
            hover_pause: true,
            scanlines: false,
            glow: false,
        }
    }
}

impl Code {
    pub const FPS: RangeInclusive<i64> = 10..=60;

    /// Follows the widget's own settings, each by its name; one the widget
    /// does not have, or that is something else, leaves its field as it is.
    pub fn follow(&mut self, value: &dyn Fn(&str) -> Option<Setting>) {
        let number = |name: &str, field: &mut f32, range: RangeInclusive<i64>| {
            if let Some(Setting::Integer(n)) = value(name) {
                *field = n.clamp(*range.start(), *range.end()) as f32;
            }
        };
        number("speed", &mut self.speed, 1..=6000);
        number("typing", &mut self.typing, 1..=1000);
        number("font_size", &mut self.size, 6..=48);
        if let Some(Setting::Integer(n)) = value("fps") {
            self.fps = n.clamp(*Self::FPS.start(), *Self::FPS.end()) as u32;
        }
        if let Some(Setting::Text(motion)) = value("motion") {
            self.motion = match motion.as_str() {
                "smooth" => Motion::Smooth,
                "typewriter" => Motion::Typewriter,
                _ => Motion::Both,
            };
        }
        if let Some(Setting::Text(from)) = value("type_from") {
            self.skip_blank = from != "column";
        }
        if let Some(Setting::Text(cursor)) = value("cursor") {
            self.cursor = Cursor::named(&cursor);
        }
        for (name, field) in [
            ("numbers", &mut self.numbers),
            ("band", &mut self.band),
            ("wrap", &mut self.wrap),
            ("fade", &mut self.fade),
            ("pauses", &mut self.pauses),
            ("hover_pause", &mut self.hover_pause),
            ("scanlines", &mut self.scanlines),
            ("glow", &mut self.glow),
        ] {
            if let Some(Setting::Bool(on)) = value(name) {
                *field = on;
            }
        }
    }
}

/// One line on the screen as a picture: a long row that wraps has several.
pub(super) struct Piece {
    pub pixmap: Pixmap,
    /// Where each of its characters ends, from the text's left edge.
    pub stops: Vec<f32>,
    /// How many of them are the space before the row's text; none in a row
    /// of nothing else.
    blank: usize,
}

/// What the pictures were made for: with another, they are made again.
#[derive(Clone, PartialEq)]
pub(super) struct Look {
    pub size: f32,
    pub step: f32,
    pub width: f32,
    pub gutter: f32,
    /// DIPs a glow reaches, in pixels, above and below a line.
    pub pad: i32,
    pub theme: Theme,
    pub face: Face,
    pub wrap: bool,
    /// The width a line is cut or wrapped at: `width`, or less where a
    /// panel's shape leaves some lines less.
    pub room: f32,
}

/// A place on the page: a row, and how many pixels of it are above.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct At {
    row: u64,
    offset: f32,
}

/// How far a `code` element has got.
#[derive(Default)]
pub(super) struct State {
    table: Option<Arc<Table>>,
    /// The number of the table's first row.
    first: u64,
    top: At,
    /// The row being typed, and how many of its characters are.
    typing: u64,
    typed: f32,
    paused: bool,
    over: bool,
    ended: bool,
    /// Where it stood when the wheel moved it, for typing to go on there.
    home: Option<At>,
    /// The wheel turned this far, in lines, since the last draw.
    wheel: f32,
    /// It dwells until then; the row it last did at, and its pace.
    wait: Option<Duration>,
    read: u64,
    pace: f32,
    seed: u64,
    last: Option<Duration>,
    /// When the page is turned.
    page: Option<Duration>,
    /// Said for a moment, from the draw after it was asked for.
    label: Option<(String, Option<Duration>)>,
    cursor: bool,
    look: Option<Look>,
    /// How wide the line numbers are, for so many digits of this size and
    /// face.
    gutter: Option<(usize, f32, Face, f32)>,
    pieces: BTreeMap<u64, Vec<Piece>>,
    /// How wide the panel is at each line, in one that is no rectangle.
    pub room: Option<Arc<Rows>>,
    /// Raised whenever it looks different.
    pub changes: u32,
}

/// When a `code` element is to be drawn again.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Going {
    /// It moves, at this many frames a second.
    pub rate: Option<u32>,
    /// It waits this long.
    pub wake: Option<Duration>,
}

impl Going {
    pub fn wake_in(&mut self, wait: Duration) {
        let wait = wait.max(Duration::from_millis(1));
        self.wake = Some(self.wake.map_or(wait, |was| was.min(wait)));
    }
}

/// How a `code` element is doing, for its widget to say and to act on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Playing {
    /// The row at the top.
    pub top: u64,
    pub paused: bool,
    /// The end of One Round is on the screen.
    pub ended: bool,
}

/// What a draw needs, for the parts of it.
struct Cx<'a, 'f> {
    code: &'a Code,
    fonts: &'a mut Fonts,
    frame: &'a Frame<'f>,
    height: f32,
}

pub(super) fn cell<'a>(table: &'a Table, row: &'a [Value], name: &str) -> Option<&'a Value> {
    row.get(table.column(name)?)
}

pub(super) fn text<'a>(table: &'a Table, row: &'a [Value], name: &str) -> &'a str {
    match cell(table, row, name) {
        Some(Value::Text(text)) => text,
        _ => "",
    }
}

fn whole(table: &Table, row: &[Value], name: &str) -> Option<u64> {
    match cell(table, row, name) {
        Some(Value::Number(n)) if *n >= 0.0 => Some(*n as u64),
        _ => None,
    }
}

/// The parts of a line, as `3k1p5s` says: three bytes of a keyword, …
pub(super) fn parts(
    spans: &str,
    color: impl Fn(char) -> Option<tiny_skia::Color>,
) -> Vec<(std::ops::Range<usize>, tiny_skia::Color)> {
    let mut parts = Vec::new();
    let (mut at, mut len) = (0_usize, 0_usize);
    for c in spans.chars() {
        if let Some(digit) = c.to_digit(10) {
            len = len.saturating_mul(10).saturating_add(digit as usize);
            continue;
        }
        let end = at.saturating_add(len);
        if let Some(color) = color(c) {
            parts.push((at..end, color));
        }
        (at, len) = (end, 0);
    }
    parts
}

impl State {
    pub fn point(&mut self, over: bool) {
        self.over = over;
    }

    pub fn playing(&self) -> Option<Playing> {
        self.table.as_ref()?;
        Some(Playing {
            top: self.top.row,
            paused: self.paused,
            ended: self.ended,
        })
    }

    /// How far down the page the row being typed ends, once some of it is:
    /// for rows of one line.
    #[cfg(test)]
    pub fn typed_down_to(&self) -> Option<f32> {
        let step = self.look.as_ref()?.step;
        let rows = (self.typing + 1).saturating_sub(self.top.row) as f32;
        (self.typed >= 1.0).then_some(rows * step - self.top.offset)
    }

    /// Pauses, or goes on.
    pub fn toggle(&mut self) -> bool {
        self.paused = !self.paused;
        self.paused
    }

    /// Shows `text` for a moment.
    pub fn say(&mut self, text: &str) {
        self.label = Some((text.to_owned(), None));
    }

    /// The wheel turned `lines` towards what is above; taken only while it
    /// stands still.
    pub fn turn(&mut self, code: &Code, lines: f32) -> bool {
        let still = self.is_still(code);
        if still {
            self.wheel += lines;
        }
        still
    }

    fn is_still(&self, code: &Code) -> bool {
        self.paused || (self.over && (code.hover_pause || self.ended))
    }

    /// Goes on from where `old` stood.
    pub fn go_on_from(&mut self, old: &Self) {
        self.table.clone_from(&old.table);
        (self.first, self.top, self.home) = (old.first, old.top, old.home);
        (self.typing, self.typed) = (old.typing, old.typed);
        (self.paused, self.over) = (old.paused, old.over);
        (self.read, self.seed, self.pace) = (old.read, old.seed, old.pace);
        self.label.clone_from(&old.label);
    }

    fn changed(&mut self) {
        self.changes = self.changes.wrapping_add(1);
    }

    fn follow(&mut self, table: Option<Arc<Table>>) {
        let same = match (&self.table, &table) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        if same {
            return;
        }
        self.changed();
        self.table = table.filter(|t| !t.rows.is_empty());
        let Some(table) = &self.table else {
            return;
        };
        self.first = whole(table, &table.rows[0], "seq").unwrap_or(0);
        let end = self.first + table.rows.len() as u64;
        // Rows it was not at: it was started again, or with another text.
        let here = |row: u64| (self.first..end).contains(&row);
        if !here(self.top.row) || self.typing < self.first || self.typing > end {
            *self = Self {
                table: self.table.take(),
                first: self.first,
                top: At {
                    row: self.first,
                    offset: 0.0,
                },
                typing: self.first,
                read: self.first,
                over: self.over,
                seed: self.seed,
                label: self.label.take(),
                changes: self.changes,
                ..Self::default()
            };
        }
    }

    /// One more than the last row there is.
    fn end(&self) -> u64 {
        self.first + self.table.as_ref().map_or(0, |t| t.rows.len() as u64)
    }

    fn row(&self, row: u64) -> Option<(&Table, &[Value])> {
        let table = self.table.as_ref()?;
        let at = usize::try_from(row.checked_sub(self.first)?).ok()?;
        Some((table, table.rows.get(at)?))
    }

    fn is_end(&self, row: u64) -> bool {
        self.row(row)
            .is_some_and(|(table, cells)| text(table, cells, "kind") == "end")
    }

    /// xorshift: enough to vary a reader's pace.
    fn random(&mut self) -> f32 {
        let mut x = self.seed | 0x5EED;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.seed = x;
        (x >> 40) as f32 / (1_u64 << 24) as f32
    }

    /// The pictures of `row`, made once.
    fn pieces(&mut self, row: u64, cx: &mut Cx) -> &[Piece] {
        if !self.pieces.contains_key(&row) {
            let made = match (&self.look, self.row(row)) {
                (Some(look), Some((table, cells))) => cx.make(look, table, cells),
                _ => Vec::new(),
            };
            self.pieces.insert(row, made);
        }
        self.pieces.get(&row).map_or(&[], Vec::as_slice)
    }

    /// How high `row` is, in pixels.
    fn height(&mut self, row: u64, cx: &mut Cx) -> f32 {
        let step = self.look.as_ref().map_or(1.0, |look| look.step);
        // Only a wrapped row can be more than one line.
        if !cx.code.wrap {
            return step;
        }
        self.pieces(row, cx).len().max(1) as f32 * step
    }

    /// How far below the top of the page `row` starts, as far as `limit`.
    fn below(&mut self, row: u64, limit: f32, cx: &mut Cx) -> f32 {
        let mut y = -self.top.offset;
        for above in self.top.row..row {
            if y >= limit {
                break;
            }
            y += self.height(above, cx);
        }
        y
    }

    /// The first row that starts under the page.
    fn after_page(&mut self, cx: &mut Cx) -> u64 {
        let mut y = -self.top.offset;
        let mut row = self.top.row;
        while row < self.end() && y < cx.height {
            y += self.height(row, cx);
            row += 1;
        }
        row
    }

    /// Moves the page by `px`, up when positive, over the rows there are.
    fn shift(&mut self, px: f32, cx: &mut Cx) {
        self.top.offset += px;
        while self.top.offset < 0.0 && self.top.row > self.first {
            self.top.row -= 1;
            self.top.offset += self.height(self.top.row, cx);
        }
        self.top.offset = self.top.offset.max(0.0);
        while self.top.row + 1 < self.end() {
            let height = self.height(self.top.row, cx);
            if self.top.offset < height {
                break;
            }
            self.top.offset -= height;
            self.top.row += 1;
        }
    }

    /// How much there is under the page, at most about `most`.
    fn rest(&mut self, most: f32, cx: &mut Cx) -> f32 {
        let end = self.end();
        let height = cx.height;
        (self.below(end, height + most + 1.0, cx) - height).max(0.0)
    }

    /// It has come to `row`: how long to dwell there, and at what pace to
    /// go on.
    fn reads(&mut self, row: u64, cx: &Cx) {
        if row <= self.read {
            return;
        }
        self.read = row;
        if !cx.code.pauses {
            self.pace = 1.0;
            return;
        }
        let (some, more) = match self.row(row) {
            Some((table, cells)) => dwell(text(table, cells, "text"), text(table, cells, "spans")),
            None => return,
        };
        self.pace = 0.7 + 0.6 * self.random();
        if more > 0.0 {
            let ms = some + (more - some) * self.random();
            self.wait = Some(cx.frame.now + Duration::from_millis(ms as u64));
        }
    }
}

/// How long a reader dwells at a line, in milliseconds: from, to.
fn dwell(text: &str, spans: &str) -> (f32, f32) {
    let line = text.trim();
    let first = spans.trim_start_matches(|c: char| c.is_ascii_digit());
    let first = match first.strip_prefix('p') {
        // The spaces before it.
        Some(rest) if text.starts_with(' ') => {
            rest.trim_start_matches(|c: char| c.is_ascii_digit())
        }
        _ => first,
    };
    if line.is_empty() {
        (200.0, 600.0)
    } else if first.starts_with('c') {
        (400.0, 1200.0)
    } else if first.starts_with('k') && line.ends_with(['{', ':', '(']) {
        (600.0, 1700.0)
    } else {
        (0.0, 0.0)
    }
}

/// The colours of a line: its own, those of its parts by their bytes, and a
/// glow's.
pub(super) struct Colors {
    pub ink: tiny_skia::Color,
    pub parts: Vec<(std::ops::Range<usize>, tiny_skia::Color)>,
    pub glow: Option<tiny_skia::Color>,
}

/// The pictures of one line of text, with its number if it has one: as many
/// as it takes when it wraps, otherwise one, cut.
pub(super) fn pictures(
    line: &str,
    number: Option<u64>,
    colors: &Colors,
    look: &Look,
    fonts: &mut Fonts,
    frame: &Frame<'_>,
) -> Vec<Piece> {
    let theme = frame.theme;
    let room = (look.room - look.gutter).max(1.0);
    let words = line.trim_start().len();
    let indent = if words == 0 { 0 } else { line.len() - words };
    let mut made = Vec::new();
    let mut from = 0;
    loop {
        let rest = &line[from..];
        let mut shaped = fonts.line(&look.face, rest, look.size, true);
        let mut len = rest.len();
        if fonts.measure(&mut shaped).0 > room + 0.5 {
            let stops = shaped.stops();
            let over = stops.iter().find(|(_, end)| *end > room);
            match over {
                // At least one character to a line.
                Some((at, _)) if look.wrap => {
                    let first = rest.chars().next().map_or(rest.len(), char::len_utf8);
                    len = (*at).max(first);
                    fonts.set(&mut shaped, &rest[..len]);
                }
                _ => {
                    cut_to_fit(fonts, &mut shaped, rest, room);
                }
            }
        }
        let (width, high) = (look.width.ceil(), look.step + 2.0 * look.pad as f32);
        let Some(mut pixmap) = Pixmap::new(width as u32, high as u32) else {
            break;
        };
        let up = |height: f32| look.pad + ((look.step - height) / 2.0).round() as i32;
        let (_, height) = fonts.measure(&mut shaped);
        let (x, y) = (look.gutter.round() as i32, up(height));
        if let Some(glow) = colors.glow {
            let whole = Px {
                x: 0.0,
                y: look.pad as f32,
                w: width,
                h: look.step,
            };
            let ink = theme.color(Token::Text);
            let mask = glow_mask(whole, GLOW, frame.scale, |shape, at| {
                let (x, y) = (at.x as i32 + x, at.y as i32 + y - look.pad);
                fonts.draw(&mut shaped, shape, x, y, ink);
            });
            if let Some(mask) = mask {
                paint_glow(&mask, &mut pixmap, glow, |_, _| true);
            }
        }
        let ink = Ink {
            color: colors.ink,
            parts: colors
                .parts
                .iter()
                .filter(|(at, _)| at.end > from && at.start < from + len)
                .map(|(at, color)| (at.start.saturating_sub(from)..at.end - from, *color))
                .collect(),
        };
        let all = (0, 0, width as i32, high as i32);
        fonts.draw_within(&mut shaped, &mut pixmap, x, y, &ink, all);
        if from == 0
            && look.gutter > 0.0
            && let Some(n) = number
        {
            let mut number = fonts.line(&look.face, &n.to_string(), look.size, true);
            let (wide, height) = fonts.measure(&mut number);
            let x = (look.gutter - look.size - wide).round() as i32;
            let dim = theme.color(Token::CodeComment);
            fonts.draw(&mut number, &mut pixmap, x, up(height), dim);
        }
        let stops = shaped.stops();
        made.push(Piece {
            pixmap,
            blank: stops.iter().filter(|(at, _)| from + at < indent).count(),
            stops: stops.iter().map(|(_, end)| *end).collect(),
        });
        from += len;
        if !look.wrap || from >= line.len() {
            break;
        }
    }
    made
}

impl Cx<'_, '_> {
    /// The pictures of one row: its number and its text.
    fn make(&mut self, look: &Look, table: &Table, cells: &[Value]) -> Vec<Piece> {
        let theme = self.frame.theme;
        let colors = Colors {
            ink: theme.color(match text(table, cells, "kind") {
                "header" => Token::Accent,
                "note" | "end" => Token::TextDim,
                _ => Token::Text,
            }),
            parts: parts(text(table, cells, "spans"), |class| {
                Some(theme.color(match class {
                    'k' => Token::CodeKeyword,
                    't' => Token::CodeType,
                    'f' => Token::CodeFunction,
                    's' => Token::CodeString,
                    'n' => Token::CodeNumber,
                    'c' => Token::CodeComment,
                    'd' => Token::TextDim,
                    'i' => Token::Info,
                    'w' => Token::Warn,
                    'e' => Token::Crit,
                    _ => return None,
                }))
            }),
            glow: self.code.glow.then(|| theme.color(Token::Accent)),
        };
        let number = whole(table, cells, "number");
        let line = text(table, cells, "text");
        pictures(line, number, &colors, look, self.fonts, self.frame)
    }
}

impl Code {
    /// How many characters of a row shown as `pieces` are there before any
    /// is typed.
    fn untyped(&self, pieces: &[Piece]) -> usize {
        if self.skip_blank {
            pieces.iter().map(|p| p.blank).sum()
        } else {
            0
        }
    }

    /// Takes the time since the last draw, and says when the next is due.
    pub(super) fn advance(
        &self,
        state: &mut State,
        face: &Face,
        rect: Px,
        fonts: &mut Fonts,
        frame: &Frame<'_>,
    ) -> Going {
        let mut going = Going::default();
        state.follow(match self.bind.as_deref().and_then(frame.values) {
            Some(Value::Table(table)) => Some(table),
            _ => None,
        });
        if let Some((_, until)) = &mut state.label {
            let until = *until.get_or_insert(frame.now + LABEL);
            if frame.now < until {
                going.wake_in(until - frame.now);
            } else {
                state.label = None;
            }
            // Said, or no longer.
            state.changed();
        }
        if state.table.is_none() || rect.w < 1.0 || rect.h < 1.0 {
            return going;
        }
        self.look(state, face, rect, fonts, frame);
        let cx = &mut Cx {
            code: self,
            fonts,
            frame,
            height: rect.h,
        };
        let was = (
            state.top.row,
            state.top.offset.round() as i64,
            state.typing,
            state.typed as u32,
            state.cursor,
            state.ended,
        );
        self.go(state, cx, &mut going);
        let now = (
            state.top.row,
            state.top.offset.round() as i64,
            state.typing,
            state.typed as u32,
            state.cursor,
            state.ended,
        );
        if was != now {
            state.changed();
        }
        // The pictures of rows long gone are let go.
        let keep = state.top.row.saturating_sub(2)..state.after_page(cx) + 2;
        state.pieces.retain(|row, _| keep.contains(row));
        going
    }

    /// The pictures are made again when what they are made for is another.
    fn look(&self, state: &mut State, face: &Face, rect: Px, fonts: &mut Fonts, frame: &Frame<'_>) {
        let size = self.size * frame.scale;
        let step = (size * 1.45).round().max(1.0);
        let last = state.table.as_ref().and_then(|table| {
            let numbers = table.rows.iter().rev();
            numbers.filter_map(|row| whole(table, row, "number")).next()
        });
        let gutter = match last.filter(|_| self.numbers) {
            Some(n) => {
                let digits = n.to_string().len().max(3);
                // Shaped once, not at every frame.
                match &state.gutter {
                    Some((of, at, by, wide)) if (*of, *at) == (digits, size) && by == face => *wide,
                    _ => {
                        let mut line = fonts.line(face, &"0".repeat(digits), size, true);
                        let wide = fonts.measure(&mut line).0 + size;
                        state.gutter = Some((digits, size, face.clone(), wide));
                        wide
                    }
                }
            }
            None => 0.0,
        };
        let look = Look {
            size,
            step,
            width: rect.w,
            // With no room beside them the text comes first.
            gutter: if gutter < rect.w / 2.0 { gutter } else { 0.0 },
            pad: glow_reach(self.glow.then_some(GLOW), frame.scale),
            theme: *frame.theme,
            face: face.clone(),
            wrap: self.wrap,
            room: match &state.room {
                // What wraps must fit wherever it is.
                Some(rows) if self.wrap => rows.narrowest(),
                _ => rect.w,
            },
        };
        if state.look.as_ref() != Some(&look) {
            // As many lines are above as were.
            if let Some(old) = &state.look {
                let bigger = look.step / old.step;
                state.top.offset *= bigger;
                if let Some(home) = &mut state.home {
                    home.offset *= bigger;
                }
            }
            state.pieces.clear();
            state.look = Some(look);
            state.changed();
        }
    }

    fn go(&self, state: &mut State, cx: &mut Cx, going: &mut Going) {
        let (now, scrolls) = (cx.frame.now, cx.frame.scrolling);
        let typed = scrolls && self.motion != Motion::Smooth;
        let step = state.look.as_ref().map_or(1.0, |look| look.step);
        if typed {
            // Shown whole until now: typing goes on under it.
            if state.typing < state.top.row {
                (state.typing, state.typed) = (state.top.row, 0.0);
            }
        } else {
            state.typing = state.after_page(cx);
            state.typed = 0.0;
        }
        let still = state.is_still(self);
        let wheel = std::mem::take(&mut state.wheel);
        state.cursor = typed;
        if still {
            (state.last, state.page) = (None, None);
            if wheel != 0.0 {
                let home = typed.then(|| *state.home.get_or_insert(state.top));
                let px = (-wheel * step).round();
                let px = px.min(state.rest(px.max(0.0), cx));
                state.shift(px, cx);
                // No further than where typing is.
                if let Some(home) = home
                    && (state.top.row, state.top.offset) > (home.row, home.offset)
                {
                    state.top = home;
                }
            }
            return;
        }
        if let Some(home) = state.home.take() {
            state.top = home;
        }
        if !scrolls {
            self.turn_pages(state, cx, going);
            return;
        }
        state.page = None;
        if let Some(until) = state.wait {
            if now < until {
                state.last = None;
                going.wake_in(until - now);
                if typed {
                    let into = now.as_millis() / BLINK.as_millis();
                    state.cursor = into.is_multiple_of(2);
                    going.wake_in(BLINK * (into as u32 + 1) - now);
                }
                return;
            }
            state.wait = None;
        }
        let passed = state.last.map_or(0.0, |last| {
            now.saturating_sub(last).as_secs_f32().min(LONGEST_STEP)
        });
        let pace = if self.pauses && state.pace > 0.0 {
            state.pace
        } else {
            1.0
        };
        let glide = self.speed / 60.0 * step * passed;
        let moves = if typed {
            self.type_on(state, cx, self.typing * pace * passed);
            let last = state.typing.min(state.end().saturating_sub(1));
            let height = state.height(last, cx);
            let want = state.below(last, f32::MAX, cx) + height - cx.height;
            let px = match self.motion {
                Motion::Typewriter => want,
                _ => want.min(glide),
            };
            state.shift(px.max(0.0), cx);
            state.typing < state.end() || want > px.max(0.0) + 0.5
        } else {
            let px = glide * pace;
            let rest = state.rest(px, cx);
            state.shift(px.min(rest), cx);
            let middle = self.read_row(state, cx);
            state.reads(middle, cx);
            rest > px
        };
        state.ended = !moves && state.is_end(state.end().saturating_sub(1));
        state.cursor &= !state.ended;
        if let Some(until) = state.wait {
            state.last = None;
            going.wake_in(until - now);
        } else if moves {
            state.last = Some(now);
            going.rate = Some(self.fps);
        } else {
            // At the end, or until more rows come.
            state.last = None;
        }
    }

    /// Types `more` characters, in rows the page shows all of: one that is
    /// partly under its edge waits until the page has come up.
    fn type_on(&self, state: &mut State, cx: &mut Cx, more: f32) {
        state.typed += more;
        while state.typing < state.end() {
            let row = state.typing;
            let high = state.height(row, cx).min(cx.height);
            if state.below(row, cx.height, cx) + high > cx.height + 0.5 {
                state.typed = 0.0;
                return;
            }
            let pieces = state.pieces(row, cx);
            let long: usize = pieces.iter().map(|p| p.stops.len()).sum();
            let long = (long - self.untyped(pieces)) as f32 + LINE_END;
            if state.typed < long {
                return;
            }
            state.typed -= long;
            state.typing += 1;
            state.reads(row, cx);
            if state.wait.is_some() {
                state.typed = 0.0;
                return;
            }
        }
        state.typed = 0.0;
    }

    /// Nothing may scroll: a page at a time.
    fn turn_pages(&self, state: &mut State, cx: &mut Cx, going: &mut Going) {
        let now = cx.frame.now;
        let height = cx.height;
        let due = *state.page.get_or_insert(now + PAGE);
        if now >= due {
            // The row the page cuts is the next one's first.
            let next = state
                .after_page(cx)
                .saturating_sub(1)
                .max(state.top.row + 1);
            let px = state.below(next, height, cx).max(1.0);
            let px = px.min(state.rest(px, cx));
            state.shift(px, cx);
            state.page = Some(now + PAGE);
        }
        state.typing = state.after_page(cx);
        state.ended = state.rest(1.0, cx) < 0.5 && state.is_end(state.end().saturating_sub(1));
        if !state.ended {
            going.wake_in(state.page.unwrap_or(now) - now);
        }
    }

    /// The row being read: the one typed, or the one in the middle.
    fn read_row(&self, state: &mut State, cx: &mut Cx) -> u64 {
        if cx.frame.scrolling && self.motion != Motion::Smooth {
            return state.typing.min(state.end().saturating_sub(1));
        }
        let mut y = -state.top.offset;
        for row in state.top.row..state.end() {
            y += state.height(row, cx);
            if y > cx.height / 2.0 {
                return row;
            }
        }
        state.end().saturating_sub(1)
    }

    pub(super) fn paint(
        &self,
        state: &mut State,
        rect: Px,
        fonts: &mut Fonts,
        frame: &Frame<'_>,
        pixmap: &mut Pixmap,
    ) {
        let Some(look) = state.look.clone().filter(|_| state.table.is_some()) else {
            return;
        };
        let cx = &mut Cx {
            code: self,
            fonts,
            frame,
            height: rect.h,
        };
        let typed = frame.scrolling && self.motion != Motion::Smooth;
        let read = self.band.then(|| self.read_row(state, cx));
        let above = state.top.row > state.first || state.top.offset >= 1.0;
        let edge = 2.0 * look.step;
        let within = Shade {
            top: rect.y.round() as i32,
            bottom: (rect.y + rect.h).round() as i32,
            fade_top: if self.fade && above { edge } else { 0.0 },
            // What is being typed is at the bottom.
            fade_bottom: if self.fade && !typed && !state.ended {
                edge
            } else {
                0.0
            },
            light: 1.0,
            right: None,
        };
        let room = state.room.clone();
        let mut y = rect.y.round() as i32 - state.top.offset.round() as i32;
        for row in state.top.row..state.end() {
            if y >= within.bottom || (typed && row > state.typing) {
                break;
            }
            let typing = typed && row == state.typing;
            // Not begun: only the cursor waits there.
            let far = state.typed as usize;
            let cursor = typing && state.cursor;
            let lines = state.pieces(row, cx);
            let mut left = if typing {
                far + self.untyped(lines)
            } else {
                usize::MAX
            };
            if read == Some(row) {
                let top = (y as f32).max(rect.y);
                let bottom = (y as f32 + look.step * lines.len() as f32).min(rect.y + rect.h);
                let (left, right) = match &room {
                    Some(rows) => rows.line(top, bottom - top, rect),
                    None => (rect.x, rect.x + rect.w),
                };
                if let Some(band) = Rect::from_ltrb(left, top, right, bottom) {
                    let mut color = frame.theme.color(Token::Accent);
                    color.apply_opacity(BAND);
                    pixmap.fill_rect(band, &solid(color), Transform::identity(), None);
                }
            }
            for piece in lines {
                let shown = left.min(piece.stops.len());
                let end = match shown.checked_sub(1) {
                    Some(last) => look.gutter + piece.stops[last],
                    None => look.gutter,
                };
                let whole = left > piece.stops.len();
                let right = if whole { f32::MAX } else { end };
                let (start, within) = within.at(&room, y as f32, &look, rect);
                let x = start.round() as i32;
                blit(&piece.pixmap, right, pixmap, (x, y - look.pad), within);
                if cursor && !whole {
                    let color = frame.theme.color(Token::Accent);
                    let at = (start + end, y as f32);
                    self.cursor.paint(at, rect.y + rect.h, &look, color, pixmap);
                }
                y += look.step as i32;
                if !whole {
                    break;
                }
                left = left.saturating_sub(piece.stops.len());
            }
        }
        if self.scanlines {
            paint_scanlines(rect, &room, frame, pixmap);
        }
        if let Some((text, _)) = &state.label {
            let rect = label_place(rect, &room, &look);
            paint_label(text, &look, rect, cx.fonts, frame, pixmap);
        }
    }
}

/// Dark lines across `rect`, as an old screen has.
pub(super) fn paint_scanlines(
    rect: Px,
    room: &Option<Arc<Rows>>,
    frame: &Frame<'_>,
    pixmap: &mut Pixmap,
) {
    let every = (3.0 * frame.scale).round().max(2.0);
    let mut color = frame.theme.color(Token::Bg);
    color.set_alpha(SCANLINE);
    let mut y = rect.y.round();
    while y < rect.y + rect.h {
        let high = (every / 3.0).round();
        let (left, right) = match room {
            Some(rows) => rows.line(y, high, rect),
            None => (rect.x, rect.x + rect.w),
        };
        if let Some(line) = Rect::from_xywh(left, y, right - left, high) {
            pixmap.fill_rect(line, &solid(color), Transform::identity(), None);
        }
        y += every;
    }
}

/// Where a label goes: in a panel that is no rectangle, the room there is
/// at the bottom.
pub(super) fn label_place(rect: Px, room: &Option<Arc<Rows>>, look: &Look) -> Px {
    let Some(rows) = room else { return rect };
    let high = look.step * 2.0;
    let (left, right) = rows.line(rect.y + rect.h - high, high, rect);
    Px {
        x: left,
        w: right - left,
        ..rect
    }
}

/// `text` on a plate in the bottom right corner.
pub(super) fn paint_label(
    text: &str,
    look: &Look,
    rect: Px,
    fonts: &mut Fonts,
    frame: &Frame<'_>,
    pixmap: &mut Pixmap,
) {
    let mut line = fonts.line(&look.face, text, look.size, true);
    let (w, h) = fonts.measure(&mut line);
    let pad = (6.0 * frame.scale).round();
    let (wide, high) = (w + 2.0 * pad, look.step + pad);
    let (x, y) = (rect.x + rect.w - wide, rect.y + rect.h - high);
    if x < rect.x || y < rect.y {
        return;
    }
    if let Some(plate) = rounded_rect(x, y, wide, high, 4.0 * frame.scale) {
        let paint = solid(frame.theme.color(Token::Accent));
        pixmap.fill_path(
            &plate,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    let mut ink = frame.theme.color(Token::Bg);
    ink.set_alpha(1.0);
    let at = (
        (x + pad).round() as i32,
        (y + (high - h) / 2.0).round() as i32,
    );
    fonts.draw(&mut line, pixmap, at.0, at.1, ink);
}

/// The rows of pixels a page has, and how its edges fade.
#[derive(Clone, Copy)]
pub(super) struct Shade {
    pub top: i32,
    pub bottom: i32,
    pub fade_top: f32,
    pub fade_bottom: f32,
    /// How much of all of it shows.
    pub light: f32,
    /// Where a line ends, however long it is, and how far before that it
    /// begins to fade.
    pub right: Option<(i32, i32)>,
}

impl Shade {
    /// Where a line at `y` begins, and this with where it must end.
    pub fn at(self, room: &Option<Arc<Rows>>, y: f32, look: &Look, rect: Px) -> (f32, Self) {
        let Some(rows) = room else {
            return (rect.x, self);
        };
        let (left, right) = rows.line(y, look.step, rect);
        let right = Some((right.floor() as i32, look.size.ceil() as i32));
        (left, Self { right, ..self })
    }

    /// How much of a row of pixels shows, of 255.
    fn of(&self, y: i32) -> u32 {
        let part = |far: i32, fade: f32| {
            if fade > 0.0 {
                ((far as f32 + 0.5) / fade).min(1.0)
            } else {
                1.0
            }
        };
        let shown = part(y - self.top, self.fade_top) * part(self.bottom - 1 - y, self.fade_bottom);
        (shown * self.light * 255.0) as u32
    }
}

/// `from`, left of `right`, over `to` at `at`: both are premultiplied.
pub(super) fn blit(from: &Pixmap, right: f32, to: &mut Pixmap, (x, y): (i32, i32), within: Shade) {
    let (width, to_width) = (from.width() as i32, to.width() as i32);
    let left = (-x).max(0);
    let end = width
        .min(right.ceil().min(width as f32) as i32)
        .min(to_width - x)
        .min(within.right.map_or(i32::MAX, |(right, _)| right - x));
    if end <= left {
        return;
    }
    let to_height = to.height() as i32;
    let source = from.data();
    let target = to.data_mut();
    for row in 0..from.height() as i32 {
        let ty = y + row;
        if ty < within.top.max(0) || ty >= within.bottom.min(to_height) {
            continue;
        }
        let shown = within.of(ty);
        let start = ((row * width + left) * 4) as usize;
        let into = ((ty * to_width + x + left) * 4) as usize;
        let len = ((end - left) * 4) as usize;
        let source = source[start..start + len].as_chunks::<4>().0;
        let target = target[into..into + len].as_chunks_mut::<4>().0;
        for (n, (s, t)) in source.iter().zip(target).enumerate() {
            if s[3] == 0 {
                continue;
            }
            let shown = match within.right {
                // What goes on past the end fades into it.
                Some((right, fade)) if x + width > right => {
                    let left = (right - (x + left + n as i32)).clamp(0, fade.max(1));
                    shown * left as u32 / fade.max(1) as u32
                }
                _ => shown,
            };
            let over = 255 - u32::from(s[3]) * shown / 255;
            for (s, t) in s.iter().zip(t) {
                *t = (u32::from(*s) * shown / 255 + (u32::from(*t) * over + 127) / 255) as u8;
            }
        }
    }
}
