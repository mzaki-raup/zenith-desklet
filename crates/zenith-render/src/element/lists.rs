//! The elements that show rows of a `Table` value: `table` and `console`
//! (docs/specs/elements.md §4.14, §4.15).

use std::ops::Range;
use std::sync::Arc;

use tiny_skia::{FillRule, Pixmap, Rect, Transform};
use zenith_core::fonts::Role;
use zenith_core::format::{Format, FormatError, Locale};
use zenith_core::loglevel::{self, Level};
use zenith_core::value::{Key, Table, Value};

use super::room::Rows;
use super::{Align, Frame, Length, Px, cut_to_fit, rounded_rect, solid};
use crate::text::{Face, Fonts, Ink, Line};
use crate::theme::Token;

/// DIPs between two columns of a table.
const COLUMN_GAP: f32 = 8.0;
/// The bar before a console's line, and the room it takes, in DIPs.
const BAR_WIDTH: f32 = 2.0;
const BAR_ROOM: f32 = 6.0;

/// One column of a [`DataTable`].
#[derive(Clone, Debug, PartialEq)]
pub struct Column {
    /// The value's column it shows.
    pub key: Key,
    /// The header's text.
    pub title: String,
    /// Its width; columns without one share what is left.
    pub width: Option<Length>,
    pub align: Align,
    /// How a cell is written: its `{}` is the cell.
    pub format: Format,
    /// The cells' colour, when not the table's.
    pub color: Option<Token>,
}

/// Rows and columns of a `Table` value, with a header.
#[derive(Clone, Debug, PartialEq)]
pub struct DataTable {
    pub bind: Option<Key>,
    pub columns: Vec<Column>,
    pub header: bool,
    pub role: Role,
    /// Text size in DIPs.
    pub size: f32,
    /// DIPs from one row to the next; `None` is 1.6 × `size`.
    pub row_height: Option<f32>,
    pub color: Token,
    pub header_color: Token,
}

impl Default for DataTable {
    fn default() -> Self {
        Self {
            bind: None,
            columns: Vec::new(),
            header: true,
            role: Role::WidgetText,
            size: 12.0,
            row_height: None,
            color: Token::Text,
            header_color: Token::TextDim,
        }
    }
}

/// Lines of text from a `Table` value, newest at the bottom, the word of
/// each one's level in its colour. Under the pointer they stand still, the wheel moves through them
/// and a click copies one ([`super::Scene::wheel`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Console {
    pub bind: Option<Key>,
    /// The line: its keys are the value's columns.
    pub format: Format,
    /// What is written before it, each with a space after it unless it
    /// comes out blank.
    pub prefix: Vec<Format>,
    /// The column that holds a row's level.
    pub level: Key,
    /// The column that names a token to draw the whole row in, its level's
    /// word too.
    pub tint: Option<Key>,
    /// The column that names the token of a bar before the row.
    pub bar: Option<Key>,
    /// The newest on the top line.
    pub newest_first: bool,
    pub role: Role,
    /// Text size in DIPs.
    pub size: f32,
    /// DIPs from one line to the next; `None` is 1.4 × `size`.
    pub line_height: Option<f32>,
    /// A line, but for its level's word.
    pub color: Token,
}

impl Console {
    /// A console in the mono role at 12 DIPs whose line is `format`.
    pub fn new(format: &str) -> Result<Self, FormatError> {
        Ok(Self {
            bind: None,
            format: Format::parse(format)?,
            prefix: Vec::new(),
            level: Key::from("level"),
            tint: None,
            bar: None,
            newest_first: false,
            role: Role::WidgetMono,
            size: 12.0,
            line_height: None,
            color: Token::Text,
        })
    }
}

/// A text shaped for a cell or a line, kept so the same text in the same
/// room is not shaped again.
pub(super) struct Shaped {
    text: String,
    /// The pixel size and the width it was shaped and cut for.
    size: f32,
    room: f32,
    line: Line,
    /// Its size as drawn: cut to `room` when it was wider.
    drawn: (f32, f32),
}

/// A shaped line for each of `wanted` (a text and the width it has),
/// taking from `old` the ones that are as they were and reusing the
/// buffers of the others.
pub(super) fn shape_all(
    mut old: Vec<Shaped>,
    wanted: Vec<(String, f32)>,
    face: &Face,
    size: f32,
    fonts: &mut Fonts,
) -> Vec<Shaped> {
    let mut kept: Vec<Option<Shaped>> = wanted
        .iter()
        .map(|(text, room)| {
            old.iter()
                .position(|was| was.size == size && was.room == *room && was.text == *text)
                .map(|at| old.swap_remove(at))
        })
        .collect();
    old.retain(|was| was.size == size);
    for (slot, (text, room)) in kept.iter_mut().zip(wanted) {
        if slot.is_some() {
            continue;
        }
        let mut line = match old.pop() {
            Some(spare) => {
                let mut line = spare.line;
                fonts.set(&mut line, &text);
                line
            }
            None => fonts.line(face, &text, size, true),
        };
        let mut drawn = fonts.measure(&mut line);
        if drawn.0 > room + 0.5 {
            drawn.0 = cut_to_fit(fonts, &mut line, &text, room);
        }
        *slot = Some(Shaped {
            text,
            size,
            room,
            line,
            drawn,
        });
    }
    kept.into_iter().flatten().collect()
}

/// Draws `shaped` in `cell`, by `align` across and centred down, touching
/// nothing outside `cell` or `within`.
fn draw(
    fonts: &mut Fonts,
    shaped: &mut Shaped,
    cell: Px,
    within: Px,
    align: Align,
    ink: &Ink,
    pixmap: &mut Pixmap,
) {
    let x = cell.x
        + match align {
            Align::Start => 0.0,
            Align::Center => (cell.w - shaped.drawn.0) / 2.0,
            Align::End => cell.w - shaped.drawn.0,
        };
    let y = cell.y + (cell.h - shaped.drawn.1) / 2.0;
    let clip = (
        cell.x.max(within.x).floor() as i32,
        cell.y.max(within.y).floor() as i32,
        (cell.x + cell.w).min(within.x + within.w).ceil() as i32,
        (cell.y + cell.h).min(within.y + within.h).ceil() as i32,
    );
    fonts.draw_within(
        &mut shaped.line,
        pixmap,
        x.round() as i32,
        y.round() as i32,
        ink,
        clip,
    );
}

impl DataTable {
    fn row_px(&self, scale: f32) -> f32 {
        (self.row_height.unwrap_or(self.size * 1.6) * scale).max(1.0)
    }

    /// Where each column is across `rect`: its left edge and its width.
    fn columns_px(&self, rect: Px, scale: f32) -> Vec<(f32, f32)> {
        let gap = COLUMN_GAP * scale;
        let gaps = gap * self.columns.len().saturating_sub(1) as f32;
        let own = |column: &Column| column.width.map(|w| w.px(rect.w, scale));
        let taken: f32 = self.columns.iter().filter_map(own).sum();
        let sharing = self.columns.iter().filter(|c| c.width.is_none()).count();
        let share = ((rect.w - taken - gaps) / sharing.max(1) as f32).max(0.0);
        let mut at = rect.x;
        self.columns
            .iter()
            .map(|column| {
                let width = own(column).unwrap_or(share);
                let placed = (at, width);
                at += width + gap;
                placed
            })
            .collect()
    }

    /// The titles and the line under them: the static layer's part.
    pub(super) fn paint_header(
        &self,
        face: &Face,
        rect: Px,
        fonts: &mut Fonts,
        frame: &Frame<'_>,
        pixmap: &mut Pixmap,
    ) {
        if !self.header {
            return;
        }
        let row = self.row_px(frame.scale);
        let columns = self.columns_px(rect, frame.scale);
        let wanted = self
            .columns
            .iter()
            .zip(&columns)
            .map(|(column, (_, width))| (column.title.clone(), *width))
            .collect();
        let size = self.size * frame.scale;
        let mut titles = shape_all(Vec::new(), wanted, face, size, fonts);
        let color = frame.theme.color(self.header_color);
        for ((title, column), (x, w)) in titles.iter_mut().zip(&self.columns).zip(&columns) {
            let cell = Px {
                x: *x,
                y: rect.y,
                w: *w,
                h: row,
            };
            draw(
                fonts,
                title,
                cell,
                rect,
                column.align,
                &color.into(),
                pixmap,
            );
        }
        let line = frame.scale.round().max(1.0);
        let under = (rect.y + row - line).round();
        if under + line <= rect.y + rect.h
            && let Some(rule) = Rect::from_xywh(rect.x, under, rect.w, line)
        {
            let paint = solid(frame.theme.color(Token::PanelLine));
            pixmap.fill_rect(rule, &paint, Transform::identity(), None);
        }
    }

    /// The first rows that fit under the header.
    #[allow(
        clippy::too_many_arguments,
        reason = "what a draw needs, as the other elements' painters take it"
    )]
    pub(super) fn paint_rows(
        &self,
        table: &Table,
        face: &Face,
        kept: &mut Vec<Shaped>,
        rect: Px,
        fonts: &mut Fonts,
        frame: &Frame<'_>,
        pixmap: &mut Pixmap,
    ) {
        let row = self.row_px(frame.scale);
        let top = rect.y + if self.header { row } else { 0.0 };
        let fit = ((rect.y + rect.h - top) / row).floor().max(0.0) as usize;
        let shown = table.rows.len().min(fit).min(Table::MAX_ROWS);
        let columns = self.columns_px(rect, frame.scale);
        let places: Vec<Option<usize>> = self
            .columns
            .iter()
            .map(|column| table.column(&column.key))
            .collect();
        let mut wanted = Vec::with_capacity(shown * self.columns.len());
        for cells in &table.rows[..shown] {
            for ((column, place), (_, width)) in self.columns.iter().zip(&places).zip(&columns) {
                let mut text = String::new();
                // A column the value does not have is an empty cell.
                if let Some(cell) = place.and_then(|at| cells.get(at)) {
                    let own = |key: &str| key.is_empty().then(|| cell.clone());
                    column.format.write(&mut text, Some(""), &own, frame.locale);
                }
                wanted.push((text, *width));
            }
        }
        let size = self.size * frame.scale;
        *kept = shape_all(std::mem::take(kept), wanted, face, size, fonts);
        let mut cells = kept.iter_mut();
        for n in 0..shown {
            for (column, (x, w)) in self.columns.iter().zip(&columns) {
                let Some(shaped) = cells.next() else {
                    return;
                };
                let cell = Px {
                    x: *x,
                    y: top + n as f32 * row,
                    w: *w,
                    h: row,
                };
                let color = frame.theme.color(column.color.unwrap_or(self.color));
                draw(
                    fonts,
                    shaped,
                    cell,
                    rect,
                    column.align,
                    &color.into(),
                    pixmap,
                );
            }
        }
    }
}

/// Where the word of a line's level is, and the token it is drawn in. With
/// the row's own level known, another level's word in the line is prose.
fn level_word(line: &str, level: Option<&Value>) -> Option<(Range<usize>, Token)> {
    let known = match level {
        Some(Value::Text(level)) => Level::parse(level),
        _ => None,
    };
    let (at, level) = loglevel::find(line, known)?;
    let token = match level {
        Level::Trace | Level::Debug => Token::TextDim,
        Level::Info => Token::Info,
        Level::Warn => Token::Warn,
        Level::Error | Level::Fatal => Token::Crit,
    };
    Some((at, token))
}

/// The token a cell names, as a skin writes it.
fn named_token(cell: Option<&Value>) -> Option<Token> {
    let Some(Value::Text(name)) = cell else {
        return None;
    };
    Some(match &**name {
        "accent" => Token::Accent,
        "accent_alt" => Token::AccentAlt,
        "text" => Token::Text,
        "text_dim" => Token::TextDim,
        "warn" => Token::Warn,
        "crit" => Token::Crit,
        _ => return None,
    })
}

/// How a console is being looked at: the pointer over it and the wheel.
#[derive(Default)]
pub(super) struct Look {
    /// The pointer is over the widget: the lines stand still.
    over: bool,
    /// How many of the newest lines are scrolled past.
    back: usize,
    /// The lines it stands still at.
    held: Option<Arc<Table>>,
    /// A line was copied; said until the next click, turn of the wheel or
    /// leave.
    copied: bool,
    /// Less than a line of the wheel, kept for its next turn.
    rest: f32,
    /// Where it last drew what, for a click to find it.
    top: f32,
    step: f32,
    fit: usize,
    /// The first row drawn and how many.
    drawn: (usize, usize),
    label: Option<Px>,
    label_text: Vec<Shaped>,
    /// How wide the panel is at each line, in one that is no rectangle.
    pub room: Option<Arc<Rows>>,
}

/// The lines a console shows, where in them it is, and what its label says.
#[derive(Clone, PartialEq)]
pub(super) struct Lines {
    pub table: Arc<Table>,
    back: usize,
    new: usize,
    copied: bool,
}

/// What a click on a console did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Clicked {
    /// The label: it shows the newest lines again.
    Jumped,
    /// A line, whole, for the clipboard.
    Copy(String),
    /// A headline of a `ticker`: the link it has.
    Open(String),
}

/// How many rows `now` has after the last one of `held`.
fn newer(held: &Table, now: &Table) -> usize {
    match held.rows.last() {
        Some(last) => now.rows.iter().rev().take_while(|row| *row != last).count(),
        None => 0,
    }
}

impl Look {
    /// What to show of `latest`: it, or the lines held still.
    pub fn follow(&mut self, latest: Option<Arc<Table>>) -> Option<Lines> {
        let still = (self.over || self.back > 0) && latest.is_some();
        if !still {
            (self.held, self.back) = (None, 0);
        } else if self.held.as_ref().is_none_or(|held| held.rows.is_empty()) {
            self.held.clone_from(&latest);
        }
        let new = match (&self.held, &latest) {
            (Some(held), Some(latest)) if !Arc::ptr_eq(held, latest) => newer(held, latest),
            _ => 0,
        };
        Some(Lines {
            table: self.held.clone().or(latest)?,
            back: self.back,
            new,
            copied: self.copied,
        })
    }

    pub fn point(&mut self, over: bool) {
        self.over = over;
        self.copied = false;
        self.rest = 0.0;
    }

    /// The wheel turned `lines` towards the older ones.
    pub fn wheel(&mut self, lines: f32, shown: usize) {
        self.copied = false;
        self.rest += lines;
        let whole = self.rest.trunc();
        self.rest -= whole;
        let most = shown.saturating_sub(self.fit) as i64;
        if whole < 0.0 && self.back == 0 {
            // Past the newest there was: the newest there is.
            self.held = None;
        }
        self.back = (self.back as i64 + whole as i64).clamp(0, most) as usize;
    }

    fn newest(&mut self) {
        (self.held, self.back, self.copied) = (None, 0, false);
    }
}

impl Console {
    fn step_px(&self, scale: f32) -> f32 {
        (self.line_height.unwrap_or(self.size * 1.4) * scale).max(1.0)
    }

    /// One row as it is written, its parts and all.
    fn written(&self, table: &Table, cells: &[Value], locale: &Locale) -> String {
        let cell = |key: &str| table.column(key).and_then(|at| cells.get(at).cloned());
        let mut text = String::new();
        for part in &self.prefix {
            let before = text.len();
            part.write(&mut text, None, &cell, locale);
            if text[before..].trim().is_empty() {
                text.truncate(before);
            } else {
                text.push(' ');
            }
        }
        self.format.write(&mut text, None, &cell, locale);
        text
    }

    /// A click at `y` (and `x`) of the widget.
    pub(super) fn click(
        &self,
        look: &mut Look,
        lines: &Lines,
        (x, y): (f32, f32),
        locale: &Locale,
    ) -> Option<Clicked> {
        look.copied = false;
        if look.label.is_some_and(|label| label.holds(x, y)) {
            look.newest();
            return Some(Clicked::Jumped);
        }
        let line = ((y - look.top) / look.step).floor();
        let (first, count) = look.drawn;
        if line < 0.0 || line >= count as f32 {
            return None;
        }
        let line = line as usize;
        let row = first
            + if self.newest_first {
                count - 1 - line
            } else {
                line
            };
        let cells = lines.table.rows.get(row)?;
        look.copied = true;
        Some(Clicked::Copy(self.written(&lines.table, cells, locale)))
    }

    /// The rows that fit: the newest on the bottom line, or on the top one
    /// with `newest_first`, less the ones scrolled past.
    #[allow(
        clippy::too_many_arguments,
        reason = "what a draw needs, as the other elements' painters take it"
    )]
    pub(super) fn paint(
        &self,
        lines: &Lines,
        look: &mut Look,
        face: &Face,
        kept: &mut Vec<Shaped>,
        rect: Px,
        fonts: &mut Fonts,
        frame: &Frame<'_>,
        pixmap: &mut Pixmap,
    ) {
        let table = &*lines.table;
        let step = self.step_px(frame.scale);
        let fit = (rect.h / step).floor().max(0.0) as usize;
        let oldest = table.rows.len().saturating_sub(Table::MAX_ROWS);
        let end = table
            .rows
            .len()
            .saturating_sub(lines.back)
            .max((oldest + fit).min(table.rows.len()));
        let start = end.saturating_sub(fit).max(oldest);
        let mut rows: Vec<&Vec<Value>> = table.rows[start..end].iter().collect();
        if self.newest_first {
            rows.reverse();
        }
        let column = |key: &Option<Key>| key.as_ref().and_then(|key| table.column(key));
        let (level, tint, bar) = (
            table.column(&self.level),
            column(&self.tint),
            column(&self.bar),
        );
        // Room for the bar, whether or not this row has one.
        let inset = if bar.is_some() {
            BAR_ROOM * frame.scale
        } else {
            0.0
        };
        let top = if self.newest_first {
            rect.y
        } else {
            rect.y + rect.h - rows.len() as f32 * step
        };
        // Where the line `n` begins and how wide it is, its bar among it.
        let room = look.room.clone();
        let place = |n: usize| match &room {
            Some(rows) => {
                let (left, right) = rows.line(top + n as f32 * step, step, rect);
                (left, right - left)
            }
            None => (rect.x, rect.w),
        };
        let wanted = rows
            .iter()
            .enumerate()
            .map(|(n, cells)| {
                let wide = (place(n).1 - inset).max(0.0);
                (self.written(table, cells, frame.locale), wide)
            })
            .collect();
        let size = self.size * frame.scale;
        *kept = shape_all(std::mem::take(kept), wanted, face, size, fonts);
        for (n, (shaped, cells)) in kept.iter_mut().zip(&rows).enumerate() {
            let (left, wide) = place(n);
            let line = Px {
                x: left + inset,
                y: top + n as f32 * step,
                w: (wide - inset).max(0.0),
                h: step,
            };
            let cell = |at: Option<usize>| at.and_then(|at| cells.get(at));
            let tint = named_token(cell(tint));
            let word = if tint.is_none() {
                level_word(&shaped.text, cell(level))
            } else {
                None
            };
            let color = frame.theme.color(tint.unwrap_or(self.color));
            let ink = Ink {
                color,
                parts: word
                    .map(|(at, token)| (at, frame.theme.color(token)))
                    .into_iter()
                    .collect(),
            };
            draw(fonts, shaped, line, rect, Align::Start, &ink, pixmap);
            if let Some(token) = named_token(cell(bar))
                && let Some(bar) = Rect::from_xywh(
                    left.round(),
                    line.y.round() + 1.0,
                    (BAR_WIDTH * frame.scale).round().max(1.0),
                    (step - 2.0).max(1.0),
                )
            {
                let paint = solid(frame.theme.color(token));
                pixmap.fill_rect(bar, &paint, Transform::identity(), None);
            }
        }
        (look.top, look.step, look.fit) = (top, step, fit);
        look.drawn = (start, rows.len());
        self.paint_label(lines, look, face, rect, fonts, frame, pixmap);
    }

    /// "12 new" or "Copied", at the edge the newest lines come in at.
    #[allow(
        clippy::too_many_arguments,
        reason = "what a draw needs, as the other elements' painters take it"
    )]
    fn paint_label(
        &self,
        lines: &Lines,
        look: &mut Look,
        face: &Face,
        rect: Px,
        fonts: &mut Fonts,
        frame: &Frame<'_>,
        pixmap: &mut Pixmap,
    ) {
        look.label = None;
        let text = match (lines.copied, lines.new, lines.back) {
            (true, ..) => "Copied".to_owned(),
            (_, 0, 0) => return,
            (_, 0, _) => "Latest".to_owned(),
            (_, new, _) => format!("{new} new"),
        };
        let size = self.size * frame.scale;
        let old = std::mem::take(&mut look.label_text);
        look.label_text = shape_all(old, vec![(text, rect.w)], face, size, fonts);
        let Some(shaped) = look.label_text.first_mut() else {
            return;
        };
        let pad = 6.0 * frame.scale;
        let (w, h) = (shaped.drawn.0 + 2.0 * pad, self.step_px(frame.scale));
        let end = match &look.room {
            Some(rows) if self.newest_first => rows.line(rect.y, h, rect).1,
            Some(rows) => rows.line(rect.y + rect.h - h, h, rect).1,
            None => rect.x + rect.w,
        };
        let label = Px {
            x: end - w,
            y: if self.newest_first {
                rect.y
            } else {
                rect.y + rect.h - h
            },
            w,
            h,
        };
        if w > rect.w || h > rect.h {
            return;
        }
        if let Some(plate) = rounded_rect(label.x, label.y, w, h, 4.0 * frame.scale) {
            let paint = solid(frame.theme.color(Token::Accent));
            pixmap.fill_path(
                &plate,
                &paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
        let color = frame.theme.color(Token::Bg);
        draw(
            fonts,
            shaped,
            label,
            rect,
            Align::Center,
            &color.into(),
            pixmap,
        );
        look.label = Some(label);
    }
}
