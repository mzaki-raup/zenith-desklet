//! A `ticker` element (docs/specs/elements.md §4.29): the headlines of a
//! table, on one line that moves or as a list. The line is drawn once,
//! onto a strip, and each frame only puts a part of the strip on screen.

use std::sync::Arc;

use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, PremultipliedColorU8, Transform};
use zenith_core::value::{Key, Table, Value};

use super::{Frame, Px, cut_to_fit};
use crate::text::{Face, Fonts, Line};
use crate::theme::Token;
use zenith_core::fonts::Role;

/// The widest strip that is made; the headlines after it are left out.
const MAX_STRIP: f32 = 12_000.0;
/// How far from either end a moving line fades, in DIPs.
const FADE: f32 = 24.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Ticker {
    /// A table with a `title`, a `source` and a `link` column.
    pub bind: Option<Key>,
    /// A list, a headline a row; else one line that moves.
    pub list: bool,
    /// How fast the line moves, in DIPs a second.
    pub speed: f32,
    pub role: Role,
    /// The text's size, in DIPs.
    pub size: f32,
    /// A list's row, in DIPs; 1.7 of the size when `None`.
    pub row_height: Option<f32>,
    pub color: Token,
    /// The colour of where a headline is from, and of the mark between two.
    pub source_color: Token,
    /// Whether each headline says where it is from.
    pub sources: bool,
}

impl Default for Ticker {
    fn default() -> Self {
        Self {
            bind: None,
            list: false,
            speed: 40.0,
            role: Role::WidgetText,
            size: 12.0,
            row_height: None,
            color: Token::Text,
            source_color: Token::AccentAlt,
            sources: true,
        }
    }
}

/// What a strip or a list was made for: anything else and it is made again.
#[derive(Clone, Copy, PartialEq)]
struct Look {
    size: f32,
    room: (u32, u32),
    ink: [u8; 4],
    dim: [u8; 4],
}

/// Where each headline is, along the strip or down the list, and which
/// row of the table it is.
type Stops = Vec<(f32, f32, usize)>;

/// A list's row: the headline, and where it is from with its width.
struct Row {
    title: Line,
    from: Option<(Line, f32)>,
}

/// What a `ticker` keeps between draws.
#[derive(Default)]
pub(super) struct State {
    of: Option<Arc<Table>>,
    look: Option<Look>,
    /// The whole line, for one that moves.
    strip: Option<Pixmap>,
    rows: Vec<Row>,
    stops: Stops,
    /// How far along the strip the room's left edge is.
    off: f32,
    /// The line is longer than its room: it moves.
    pub moves: bool,
}

fn bytes(color: Color) -> [u8; 4] {
    let c = color.to_color_u8();
    [c.red(), c.green(), c.blue(), c.alpha()]
}

fn cell<'a>(table: &Table, row: &'a [Value], name: &str) -> &'a str {
    match table.column(name).and_then(|at| row.get(at)) {
        Some(Value::Text(text)) => text,
        _ => "",
    }
}

impl Ticker {
    fn row_px(&self, scale: f32) -> f32 {
        (self.row_height.unwrap_or(self.size * 1.7) * scale).max(1.0)
    }

    /// The line with every headline, and where each is on it.
    fn strip(
        &self,
        table: &Table,
        face: &Face,
        fonts: &mut Fonts,
        (ink, dim): (Color, Color),
        (size, height): (f32, u32),
    ) -> Option<(Pixmap, Stops)> {
        let gap = size * 1.8;
        let mut parts: Vec<(Line, f32, f32, Color)> = Vec::with_capacity(table.rows.len() * 2);
        let mut marks = Vec::with_capacity(table.rows.len());
        let mut stops = Vec::with_capacity(table.rows.len());
        let mut x = gap / 2.0;
        for (n, row) in table.rows.iter().enumerate() {
            let (title, source) = (cell(table, row, "title"), cell(table, row, "source"));
            if title.is_empty() {
                continue;
            }
            let from = x;
            if self.sources && !source.is_empty() {
                let mut line = fonts.line(face, source, size * 0.85, false);
                let (w, h) = fonts.measure(&mut line);
                parts.push((line, x, h, dim));
                x += w + size * 0.6;
            }
            let mut line = fonts.line(face, title, size, false);
            let (w, h) = fonts.measure(&mut line);
            parts.push((line, x, h, ink));
            x += w;
            stops.push((from, x, n));
            marks.push(x + gap / 2.0);
            x += gap;
            if x > MAX_STRIP {
                break;
            }
        }
        if stops.is_empty() {
            return None;
        }
        let mut strip = Pixmap::new((x.ceil() as u32).max(1), height.max(1))?;
        for (mut line, at, h, color) in parts {
            let y = (height as f32 - h) / 2.0;
            fonts.draw(
                &mut line,
                &mut strip,
                at.round() as i32,
                y.round() as i32,
                color,
            );
        }
        // Between two headlines, a small diamond.
        let mut paint = Paint::default();
        paint.set_color(dim);
        paint.anti_alias = true;
        let (middle, r) = (height as f32 / 2.0, size * 0.22);
        for at in marks {
            let mut path = PathBuilder::new();
            path.move_to(at - r, middle);
            path.line_to(at, middle - r);
            path.line_to(at + r, middle);
            path.line_to(at, middle + r);
            path.close();
            if let Some(path) = path.finish() {
                strip.fill_path(
                    &path,
                    &paint,
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );
            }
        }
        Some((strip, stops))
    }

    /// A list's rows, as many as there is room for, each cut to fit.
    fn list(
        &self,
        table: &Table,
        face: &Face,
        fonts: &mut Fonts,
        size: f32,
        (rect, row): (Px, f32),
        state: &mut State,
    ) {
        let shown = ((rect.h / row).floor() as usize).max(1);
        state.rows.clear();
        state.stops.clear();
        for (n, cells) in table.rows.iter().enumerate() {
            if state.rows.len() >= shown {
                break;
            }
            let (title, source) = (cell(table, cells, "title"), cell(table, cells, "source"));
            if title.is_empty() {
                continue;
            }
            let from = (self.sources && !source.is_empty()).then(|| {
                let mut line = fonts.line(face, source, size * 0.85, false);
                let mut w = fonts.measure(&mut line).0;
                let most = rect.w * 0.35;
                if w > most {
                    w = cut_to_fit(fonts, &mut line, source, most);
                }
                (line, w)
            });
            let taken = from.as_ref().map_or(0.0, |(_, w)| w + size);
            let room = (rect.w - taken).max(0.0);
            let mut line = fonts.line(face, title, size, false);
            if fonts.measure(&mut line).0 > room + 0.5 {
                cut_to_fit(fonts, &mut line, title, room);
            }
            let top = state.rows.len() as f32 * row;
            state.stops.push((top, top + row, n));
            state.rows.push(Row { title: line, from });
        }
    }

    /// Draws the headlines of `value` in `rect`.
    pub(super) fn paint(
        &self,
        value: Option<&Value>,
        rect: Px,
        frame: &Frame<'_>,
        (fonts, face): (&mut Fonts, &Face),
        state: &mut State,
        pixmap: &mut Pixmap,
    ) {
        let Some(Value::Table(table)) = value else {
            *state = State::default();
            return;
        };
        let (ink, dim) = (
            frame.theme.color(self.color),
            frame.theme.color(self.source_color),
        );
        let size = self.size * frame.scale;
        let room = (
            rect.w.round().max(1.0) as u32,
            rect.h.round().max(1.0) as u32,
        );
        let look = Look {
            size,
            room,
            ink: bytes(ink),
            dim: bytes(dim),
        };
        let same = state.look == Some(look)
            && state
                .of
                .as_ref()
                .is_some_and(|of| Arc::ptr_eq(of, table) || of == table);
        if !same {
            state.of = Some(Arc::clone(table));
            state.look = Some(look);
            state.strip = None;
            state.rows.clear();
            state.stops.clear();
            if self.list {
                let row = self.row_px(frame.scale);
                self.list(table, face, fonts, size, (rect, row), state);
            } else if let Some((strip, stops)) =
                self.strip(table, face, fonts, (ink, dim), (size, room.1))
            {
                state.moves = strip.width() as f32 > rect.w;
                state.strip = Some(strip);
                state.stops = stops;
            }
        }
        if self.list {
            state.moves = false;
            let row = self.row_px(frame.scale);
            for (n, row_of) in state.rows.iter_mut().enumerate() {
                let top = rect.y + n as f32 * row;
                let y = |h: f32| (top + (row - h) / 2.0).round() as i32;
                let h = fonts.measure(&mut row_of.title).1;
                fonts.draw(&mut row_of.title, pixmap, rect.x.round() as i32, y(h), ink);
                if let Some((source, source_w)) = &mut row_of.from {
                    let h = fonts.measure(source).1;
                    let x = rect.x + rect.w - *source_w;
                    fonts.draw(source, pixmap, x.round() as i32, y(h), dim);
                }
            }
            return;
        }
        let Some(strip) = &state.strip else {
            return;
        };
        let total = f64::from(strip.width());
        let speed = f64::from(self.speed * frame.scale);
        let moving = state.moves && frame.scrolling;
        state.off = if moving {
            (frame.now.as_secs_f64() * speed % total) as f32
        } else {
            0.0
        };
        let fade = if state.moves { FADE * frame.scale } else { 0.0 };
        put(strip, pixmap, rect, state.off as usize, state.moves, fade);
    }

    /// The table's row whose headline is at `at`, which is in `rect`.
    pub(super) fn hit(&self, state: &State, rect: Px, at: (f32, f32)) -> Option<usize> {
        let along = if self.list {
            at.1 - rect.y
        } else {
            let total = state.strip.as_ref()?.width() as f32;
            let along = at.0 - rect.x + state.off;
            if state.moves { along % total } else { along }
        };
        let on = |(from, to, _): &&(f32, f32, usize)| (*from..*to).contains(&along);
        state.stops.iter().find(on).map(|stop| stop.2)
    }
}

/// Puts the part of `strip` that begins `off` along it over `rect` of
/// `pixmap`, going round to its start when `round`, and fainter within
/// `fade` of either end.
fn put(strip: &Pixmap, pixmap: &mut Pixmap, rect: Px, off: usize, round: bool, fade: f32) {
    let (wide, high) = (pixmap.width() as i32, pixmap.height() as i32);
    let (left, top) = (rect.x.round() as i32, rect.y.round() as i32);
    let (w, h) = (
        rect.w.round() as i32,
        (rect.h.round() as i32).min(strip.height() as i32),
    );
    let (strip_w, from) = (strip.width() as usize, strip.pixels());
    let to = pixmap.pixels_mut();
    for y in 0..h {
        let py = top + y;
        if py < 0 || py >= high {
            continue;
        }
        for x in 0..w {
            let px = left + x;
            if px < 0 || px >= wide {
                continue;
            }
            let mut sx = x as usize + off;
            if sx >= strip_w {
                if !round {
                    break;
                }
                sx %= strip_w;
            }
            let src = from[y as usize * strip_w + sx];
            if src.alpha() == 0 {
                continue;
            }
            let edge = x.min(w - 1 - x) as f32;
            let part = if fade > 0.0 {
                (edge / fade).min(1.0)
            } else {
                1.0
            };
            let lit = |c: u8| (f32::from(c) * part) as u32;
            let (r, g, b, a) = (
                lit(src.red()),
                lit(src.green()),
                lit(src.blue()),
                lit(src.alpha()),
            );
            let at = (py * wide + px) as usize;
            let dst = to[at];
            let under = |c: u8| u32::from(c) * (255 - a) / 255;
            let mixed = PremultipliedColorU8::from_rgba(
                (r + under(dst.red())).min(255) as u8,
                (g + under(dst.green())).min(255) as u8,
                (b + under(dst.blue())).min(255) as u8,
                (a + under(dst.alpha())).min(255) as u8,
            );
            to[at] = mixed.unwrap_or(dst);
        }
    }
}
