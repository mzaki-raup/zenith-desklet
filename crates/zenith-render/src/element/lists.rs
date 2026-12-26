//! The elements that show rows of a `Table` value: `table` and `console`
//! (docs/specs/elements.md §4.14, §4.15).

use tiny_skia::{Pixmap, Rect, Transform};
use zenith_core::fonts::Role;
use zenith_core::format::{Format, FormatError};
use zenith_core::value::{Key, Table, Value};

use super::{Align, Frame, Length, Px, cut_to_fit, solid};
use crate::text::{Face, Fonts, Line};
use crate::theme::Token;

/// DIPs between two columns of a table.
const COLUMN_GAP: f32 = 8.0;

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

/// Lines of text from a `Table` value, newest at the bottom, coloured by
/// level.
#[derive(Clone, Debug, PartialEq)]
pub struct Console {
    pub bind: Option<Key>,
    /// The line: its keys are the value's columns.
    pub format: Format,
    /// The column that holds a row's level.
    pub level: Key,
    pub role: Role,
    /// Text size in DIPs.
    pub size: f32,
    /// DIPs from one line to the next; `None` is 1.4 × `size`.
    pub line_height: Option<f32>,
    /// A line with no level, or `info`.
    pub color: Token,
}

impl Console {
    /// A console in the mono role at 12 DIPs whose line is `format`.
    pub fn new(format: &str) -> Result<Self, FormatError> {
        Ok(Self {
            bind: None,
            format: Format::parse(format)?,
            level: Key::from("level"),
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
    color: tiny_skia::Color,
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
        color,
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
            draw(fonts, title, cell, rect, column.align, color, pixmap);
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
                draw(fonts, shaped, cell, rect, column.align, color, pixmap);
            }
        }
    }
}

/// The token a row of this level is drawn in; `normal` for none or `info`.
fn level_token(level: Option<&Value>, normal: Token) -> Token {
    let Some(Value::Text(level)) = level else {
        return normal;
    };
    let is = |names: &[&str]| names.iter().any(|name| level.eq_ignore_ascii_case(name));
    if is(&["error", "err", "critical", "crit", "fatal"]) {
        Token::Crit
    } else if is(&["warn", "warning"]) {
        Token::Warn
    } else if is(&["debug", "trace", "verbose"]) {
        Token::TextDim
    } else {
        normal
    }
}

impl Console {
    /// The last rows that fit, the newest on the bottom line.
    #[allow(
        clippy::too_many_arguments,
        reason = "what a draw needs, as the other elements' painters take it"
    )]
    pub(super) fn paint(
        &self,
        table: &Table,
        face: &Face,
        kept: &mut Vec<Shaped>,
        rect: Px,
        fonts: &mut Fonts,
        frame: &Frame<'_>,
        pixmap: &mut Pixmap,
    ) {
        let step = (self.line_height.unwrap_or(self.size * 1.4) * frame.scale).max(1.0);
        let fit = (rect.h / step).floor().max(0.0) as usize;
        let rows = &table.rows[table.rows.len().saturating_sub(Table::MAX_ROWS)..];
        let rows = &rows[rows.len().saturating_sub(fit)..];
        let level = table.column(&self.level);
        let wanted = rows
            .iter()
            .map(|cells| {
                let mut text = String::new();
                let cell = |key: &str| table.column(key).and_then(|at| cells.get(at).cloned());
                self.format.write(&mut text, None, &cell, frame.locale);
                (text, rect.w)
            })
            .collect();
        let size = self.size * frame.scale;
        *kept = shape_all(std::mem::take(kept), wanted, face, size, fonts);
        let top = rect.y + rect.h - rows.len() as f32 * step;
        for (n, (shaped, cells)) in kept.iter_mut().zip(rows).enumerate() {
            let line = Px {
                x: rect.x,
                y: top + n as f32 * step,
                w: rect.w,
                h: step,
            };
            let token = level_token(level.and_then(|at| cells.get(at)), self.color);
            let color = frame.theme.color(token);
            draw(fonts, shaped, line, rect, Align::Start, color, pixmap);
        }
    }
}
