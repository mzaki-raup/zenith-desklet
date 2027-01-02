//! Content inside a panel of any shape (docs/specs/panel-shapes.md §4): how
//! wide the panel is at each height, and where the rows of a widget go so
//! that each has the width it needs. Worked out when the shape, the size or
//! what the rows need changes, never per frame.

use std::sync::{Arc, Mutex, PoisonError};

use tiny_skia::{FillRule, Mask, Paint, Path, PathBuilder, Pixmap, Shader, Stroke, Transform};
use zenith_core::shape::{Flip, Raised, Shape};

use super::{
    Align, Brackets, ChartStyle, Element, Frame, Group, Kind, Layout, Mark, MarkLine, Node, Px,
    layout, natural, solid,
};
use crate::theme::Token;

/// DIPs a meter or a graph wants across, and lines of text.
const METER: f32 = 48.0;
const LINES: f32 = 110.0;
/// DIPs a text wants at most.
const WORDS: f32 = 150.0;
/// The least a child that shares the height is given, in DIPs.
const LEAST: f32 = 16.0;
/// DIPs between the parts of a row that is set close.
const CLOSE: f32 = 8.0;
/// The least part of a page's widest line its narrowest has.
const EVEN: f32 = 0.6;
/// DIPs above a title in a notched panel's raised part, under it, beside it
/// and between it and its icon.
const ABOVE: f32 = 8.0;
const UNDER: f32 = 2.0;
const BESIDE: f32 = 12.0;
const APART: f32 = 8.0;
/// The most of a panel's width its raised part takes, and of its height.
const MOST: (f32, f32) = (0.9, 0.4);
/// The most a raised part with nothing in it stands out, in DIPs.
const STEP: f32 = 8.0;
/// How finely places are tried.
const TRIES: usize = 40;

/// How far left and right there is room, for every row of pixels.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Rows {
    /// The row of the picture the first of them is.
    top: i32,
    rows: Vec<(f32, f32)>,
}

impl Rows {
    /// The room every row from `from` to `to` has; nothing outside.
    pub fn band(&self, from: f32, to: f32) -> (f32, f32) {
        let first = from.floor() as i32 - self.top;
        let last = (to.ceil() as i32 - self.top).max(first + 1);
        if first < 0 || last as usize > self.rows.len() {
            return (0.0, 0.0);
        }
        let rows = &self.rows[first as usize..last as usize];
        let (left, right) = rows.iter().fold((f32::MIN, f32::MAX), |(l, r), row| {
            (l.max(row.0), r.min(row.1))
        });
        if right > left {
            (left, right)
        } else {
            let middle = (left + right) / 2.0;
            (middle, middle)
        }
    }

    /// The room of a line at `y` of `rect`, which may reach out of it.
    pub fn line(&self, y: f32, high: f32, rect: Px) -> (f32, f32) {
        let end = rect.y + rect.h;
        let from = y.clamp(rect.y, (end - 1.0).max(rect.y));
        self.band(from, (y + high).clamp(from + 1.0, end.max(from + 1.0)))
    }

    /// The least room of any row.
    pub fn narrowest(&self) -> f32 {
        let widths = self.rows.iter().map(|(l, r)| r - l);
        widths.fold(f32::MAX, f32::min).max(0.0)
    }

    /// The same rows in at most `count` steps, each as narrow as its
    /// narrowest, and how high a step is.
    fn coarse(&self, count: usize) -> (Self, f32) {
        let step = self.rows.len().div_ceil(count).max(1);
        let rows = self.rows.chunks(step).map(|rows| {
            rows.iter().fold((f32::MIN, f32::MAX), |(l, r), row| {
                (l.max(row.0), r.min(row.1))
            })
        });
        let rows = Self {
            top: 0,
            rows: rows.collect(),
        };
        (rows, step as f32)
    }

    fn part(&self, from: f32, to: f32) -> Self {
        let first = (from.floor() as i32 - self.top).clamp(0, self.rows.len() as i32);
        let last = (to.ceil() as i32 - self.top).clamp(first, self.rows.len() as i32);
        Self {
            top: self.top + first,
            rows: self.rows[first as usize..last as usize].to_vec(),
        }
    }
}

/// A panel's outline at one size.
pub(super) struct Outline {
    shape: Shape,
    flip: Flip,
    radius: f32,
    /// The raised part, when it holds the widget's title.
    raised: Option<Raised>,
    path: Path,
    mask: Mask,
    rows: Rows,
    /// The room inside it for each padding asked for.
    insides: Mutex<Vec<(f32, Arc<Rows>)>>,
}

fn path_of(points: &[(f32, f32)], (dx, dy): (f32, f32)) -> Option<Path> {
    let mut path = PathBuilder::new();
    let mut points = points.iter().map(|(x, y)| (x + dx, y + dy));
    let (x, y) = points.next()?;
    path.move_to(x, y);
    for (x, y) in points {
        path.line_to(x, y);
    }
    path.close();
    path.finish()
}

impl Outline {
    /// `shape` filling `w` by `h` pixels, its corners rounded by `radius`
    /// pixels, its raised part as large as `raised` says.
    pub fn new(
        (shape, flip): (Shape, Flip),
        (w, h): (u32, u32),
        radius: f32,
        raised: Option<Raised>,
    ) -> Option<Self> {
        let mut points = shape.outline_with((w as f32, h as f32), radius, raised);
        flip.turn(&mut points, w as f32, h as f32);
        let path = path_of(&points, (0.0, 0.0))?;
        let mut mask = Mask::new(w, h)?;
        mask.fill_path(&path, FillRule::Winding, true, Transform::identity());
        let rows = (0..h).map(|y| {
            // Where the outline crosses the middle of the row.
            let y = y as f32 + 0.5;
            let mut across = (f32::MAX, f32::MIN);
            for (n, a) in points.iter().enumerate() {
                let b = points[(n + 1) % points.len()];
                if (a.1 <= y) != (b.1 <= y) {
                    let x = a.0 + (b.0 - a.0) * (y - a.1) / (b.1 - a.1);
                    across = (across.0.min(x), across.1.max(x));
                }
            }
            if across.0 <= across.1 {
                across
            } else {
                (0.0, 0.0)
            }
        });
        let rows = Rows {
            top: 0,
            rows: rows.collect(),
        };
        Some(Self {
            shape,
            flip,
            radius,
            raised,
            path,
            mask,
            rows,
            insides: Mutex::default(),
        })
    }

    pub fn is(
        &self,
        shape: (Shape, Flip),
        size: (u32, u32),
        radius: f32,
        raised: Option<Raised>,
    ) -> bool {
        (self.shape, self.flip) == shape
            && self.radius == radius
            && self.raised == raised
            && (self.mask.width(), self.mask.height()) == size
    }

    /// The raised part, when it holds the widget's title.
    pub fn raised(&self) -> Option<Raised> {
        self.raised
    }

    /// Whether all of `rect` is inside, to a pixel.
    pub fn holds(&self, rect: Px) -> bool {
        let (left, right) = self.rows.band(rect.y + 1.0, rect.y + rect.h - 1.0);
        left <= rect.x + 1.0 && right >= rect.x + rect.w - 1.0
    }

    /// The room that stays `pad` pixels away from the outline.
    fn inside(&self, pad: f32) -> Arc<Rows> {
        let mut known = self.insides.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, rows)) = known.iter().find(|(of, _)| *of == pad) {
            return Arc::clone(rows);
        }
        let rows = Arc::new(self.shrunk(pad));
        known.push((pad, Arc::clone(&rows)));
        rows
    }

    fn shrunk(&self, pad: f32) -> Rows {
        let reach = pad.ceil() as i32;
        let count = self.rows.rows.len() as i32;
        // The raised part is the title's.
        let from = self.raised.map_or(0.0, |(_, high)| high + pad);
        let rows = (0..count).map(|y| {
            if (y as f32) < from && self.raised.is_some() {
                return (0.0, 0.0);
            }
            let mut room = (f32::MIN, f32::MAX);
            for away in -reach..=reach {
                let near = (pad * pad - (away * away) as f32).max(0.0).sqrt();
                let at = y + away;
                if at < 0 || at >= count {
                    if (away.abs() as f32) < pad {
                        return (0.0, 0.0);
                    }
                    continue;
                }
                let (l, r) = self.rows.rows[at as usize];
                room = (room.0.max(l + near), room.1.min(r - near));
            }
            if room.0 < room.1 { room } else { (0.0, 0.0) }
        });
        Rows {
            top: 0,
            rows: rows.collect(),
        }
    }

    /// Where an edge filler may be drawn (docs/specs/edge-fillers.md §2): a
    /// byte for every pixel of the picture, 255 where it is `margin` pixels
    /// inside the outline, in none of `taken`, and not between two of them
    /// in its row or in its column.
    pub fn free(&self, margin: f32, taken: &[Px]) -> Vec<u8> {
        let (wide, high) = (self.mask.width() as i32, self.mask.height() as i32);
        let none = (i32::MAX, i32::MIN);
        let (mut across, mut down) = (vec![none; high as usize], vec![none; wide as usize]);
        for rect in taken {
            let (left, right) = (rect.x.floor() as i32, (rect.x + rect.w).ceil() as i32);
            let (top, bottom) = (rect.y.floor() as i32, (rect.y + rect.h).ceil() as i32);
            for held in &mut across[top.clamp(0, high) as usize..bottom.clamp(0, high) as usize] {
                *held = (held.0.min(left), held.1.max(right));
            }
            for held in &mut down[left.clamp(0, wide) as usize..right.clamp(0, wide) as usize] {
                *held = (held.0.min(top), held.1.max(bottom));
            }
        }
        let room = self.inside(margin);
        let mut free = vec![0; (wide * high) as usize];
        for (y, (left, right)) in (0..high).zip(&room.rows) {
            let held = across[y as usize];
            for x in (left.ceil() as i32).max(0)..(right.floor() as i32).min(wide) {
                let under = down[x as usize];
                if !(held.0 <= x && x < held.1 || under.0 <= y && y < under.1) {
                    free[(y * wide + x) as usize] = 255;
                }
            }
        }
        free
    }

    /// Fills the panel with `paint` and draws its frame line, `line` pixels
    /// thick, along the inside of its edge.
    pub fn paint(
        &self,
        fill: tiny_skia::Color,
        picture: Option<Shader<'_>>,
        (color, line): (tiny_skia::Color, f32),
        pixmap: &mut Pixmap,
    ) {
        let mut paint = solid(fill);
        if let Some(picture) = picture {
            paint.shader = picture;
        }
        let still = Transform::identity();
        pixmap.fill_path(&self.path, &paint, FillRule::Winding, still, None);
        self.line(color, line, pixmap);
    }

    /// A line `line` pixels thick along the inside of the edge.
    pub fn line(&self, color: tiny_skia::Color, line: f32, pixmap: &mut Pixmap) {
        if line <= 0.0 {
            return;
        }
        // Twice as thick, and only its inner half drawn.
        let stroke = Stroke {
            width: 2.0 * line,
            ..Stroke::default()
        };
        pixmap.stroke_path(
            &self.path,
            &solid(color),
            &stroke,
            Transform::identity(),
            Some(&self.mask),
        );
    }

    /// Takes away what of `pixmap` is outside the outline: `under` shows
    /// there instead, or nothing.
    pub fn clip(&self, pixmap: &mut Pixmap, under: Option<&Pixmap>, rows: (usize, usize)) {
        let wide = self.mask.width() as usize;
        let mask = self.mask.data();
        let data = pixmap.data_mut();
        for y in rows.0..rows.1.min(self.mask.height() as usize) {
            for x in 0..wide {
                let covered = mask[y * wide + x];
                let at = (y * wide + x) * 4;
                match under {
                    Some(under) if covered < 255 => {
                        data[at..at + 4].copy_from_slice(&under.data()[at..at + 4]);
                    }
                    None if covered == 0 => data[at..at + 4].fill(0),
                    _ => {}
                }
            }
        }
    }

    /// The marks of `brackets`, bent along the outline: at its corners, or
    /// where a box's corners would be.
    pub fn brackets(
        &self,
        brackets: &Brackets,
        grown: f32,
        frame: &Frame<'_>,
        pixmap: &mut Pixmap,
    ) {
        // A reflection lies a step in from the panel's edge, so that the
        // face looks raised from it.
        let inset = match brackets.shine {
            Some(_) => super::shapes::SHINE_GAP * frame.scale,
            None => brackets.inset * frame.scale,
        };
        let (w, h) = (self.mask.width() as f32, self.mask.height() as f32);
        if w.min(h) <= 2.0 * inset {
            return;
        }
        let (mut points, mut marks) = self.shape.within((w, h), inset, self.radius, self.raised);
        self.flip.turn(&mut points, w, h);
        self.flip.turn(&mut marks, w, h);
        let area = Px {
            x: 0.0,
            y: 0.0,
            w,
            h,
        };
        corners(
            brackets,
            grown,
            (&points, &marks),
            (area, self.radius),
            frame,
            pixmap,
        );
    }
}

/// The line along `points` through the one nearest `mark`, `arm` each way.
fn bent(points: &[(f32, f32)], mark: (f32, f32), arm: f32) -> Vec<(f32, f32)> {
    let far = |p: &(f32, f32)| (p.0 - mark.0).hypot(p.1 - mark.1);
    let nearest = (0..points.len()).min_by(|a, b| far(&points[*a]).total_cmp(&far(&points[*b])));
    let Some(middle) = nearest else {
        return Vec::new();
    };
    let mut line = walk(points, middle, arm, false);
    line.reverse();
    line.extend(walk(points, middle, arm, true).into_iter().skip(1));
    line
}

fn joined(line: &[(f32, f32)], closed: bool) -> Option<Path> {
    let mut path = PathBuilder::new();
    for (n, &(x, y)) in line.iter().enumerate() {
        if n == 0 {
            path.move_to(x, y);
        } else {
            path.line_to(x, y);
        }
    }
    if closed {
        path.close();
    }
    path.finish()
}

/// A mark `r` about `c`: a round, or corners at `turns` of a full turn,
/// every other one `inner` of the way out, the first straight up.
fn figure(mark: Mark, c: (f32, f32), r: f32) -> Option<Path> {
    let (count, inner) = match mark {
        Mark::Circle => return PathBuilder::from_circle(c.0, c.1, r),
        Mark::Cross => {
            let mut path = PathBuilder::new();
            path.move_to(c.0 - r, c.1);
            path.line_to(c.0 + r, c.1);
            path.move_to(c.0, c.1 - r);
            path.line_to(c.0, c.1 + r);
            return path.finish();
        }
        Mark::Square => {
            let side = r * 0.85;
            let square = tiny_skia::Rect::from_xywh(c.0 - side, c.1 - side, 2.0 * side, 2.0 * side);
            return square.map(PathBuilder::from_rect);
        }
        Mark::Diamond => (4, 1.0),
        Mark::Pentagon => (5, 1.0),
        Mark::Hexagon => (6, 1.0),
        Mark::Star => (10, 0.42),
        Mark::None | Mark::Bracket | Mark::Triangle => return None,
    };
    let corner = |n: usize| {
        let turned = (n as f32 / count as f32 - 0.25) * std::f32::consts::TAU;
        let out = if n % 2 == 1 { r * inner } else { r };
        (c.0 + out * turned.cos(), c.1 + out * turned.sin())
    };
    joined(&(0..count).map(corner).collect::<Vec<_>>(), true)
}

/// Places along an outline, or its corners.
pub(super) type Points<'a> = &'a [(f32, f32)];

/// What `brackets` asks for at the corners `marks` of the outline
/// `points`, in `area` whose corners are rounded by `radius` pixels: its
/// marks `grown` of their size, or its reflection.
pub(super) fn corners(
    brackets: &Brackets,
    grown: f32,
    (points, marks): (Points<'_>, Points<'_>),
    (area, radius): (Px, f32),
    frame: &Frame<'_>,
    pixmap: &mut Pixmap,
) {
    let thick = (brackets.thickness * frame.scale).max(1.0);
    let centre = (area.x + area.w / 2.0, area.y + area.h / 2.0);
    // A step from `from` towards the middle of the widget.
    let inwards = |from: (f32, f32), step: f32| {
        let far = (centre.0 - from.0).hypot(centre.1 - from.1).max(1.0);
        (
            from.0 + (centre.0 - from.0) / far * step,
            from.1 + (centre.1 - from.1) / far * step,
        )
    };
    if let Some(corner) = brackets.shine {
        let (right, foot) = corner.sides();
        let corner_at = |right: bool, foot: bool| {
            (
                area.x + if right { area.w } else { 0.0 },
                area.y + if foot { area.h } else { 0.0 },
            )
        };
        // As long as the corner is round, and a little more; never round
        // more than the corner it lies on.
        let most = area.w.min(area.h) * 0.9;
        let arm = (radius * 2.2 + 30.0 * frame.scale).min(most) * grown;
        // Light falls on this corner of a raised face and leaves the one
        // across in shade: a bright line with a soft light on it here, a
        // dark one there, each a step in from the edge.
        let light = frame.theme.color(Token::Text);
        let lit = bent(points, corner_at(right, foot), arm);
        fading(&lit, (light, 0.2), thick * 3.0, pixmap);
        fading(&lit, (light, 0.85), thick, pixmap);
        let bg = frame.theme.color(Token::Bg);
        let dark =
            tiny_skia::Color::from_rgba(bg.red() * 0.25, bg.green() * 0.25, bg.blue() * 0.25, 1.0);
        if let Some(dark) = dark {
            let shaded = bent(points, corner_at(!right, !foot), arm);
            fading(&shaded, (dark, 0.3), thick * 3.0, pixmap);
            fading(&shaded, (dark, 0.9), thick, pixmap);
        }
        return;
    }
    let size = brackets.length * frame.scale * grown;
    if brackets.mark == Mark::None || size < thick {
        return;
    }
    let color = frame.theme.color(brackets.color);
    let faint = |share: f32| {
        let mut color = color;
        color.set_alpha(color.alpha() * share);
        solid(color)
    };
    let stroke = |width: f32| Stroke {
        width,
        line_join: tiny_skia::LineJoin::Round,
        ..Stroke::default()
    };
    for &mark in marks {
        // The mark `scale` of its size, `step` nearer the middle.
        let shape = |scale: f32, step: f32| -> Option<Path> {
            match brackets.mark {
                Mark::Bracket | Mark::Triangle => {
                    let line: Vec<(f32, f32)> = bent(points, mark, size * scale)
                        .into_iter()
                        .map(|point| inwards(point, step))
                        .collect();
                    joined(&line, brackets.mark == Mark::Triangle)
                }
                // A smaller cross inside a cross is the cross itself: its
                // second is a round at its heart.
                Mark::Cross if scale < 1.0 => {
                    let r = size / 2.0;
                    figure(Mark::Circle, inwards(mark, r * 1.3), r * scale)
                }
                other => {
                    let r = size / 2.0;
                    figure(other, inwards(mark, r * 1.3), r * scale)
                }
            }
        };
        let Some(path) = shape(1.0, 0.0) else {
            continue;
        };
        let closed = !matches!(brackets.mark, Mark::Bracket | Mark::Cross);
        let draw = |pixmap: &mut Pixmap, path: &Path, paint: &Paint<'_>, width: f32| {
            pixmap.stroke_path(path, paint, &stroke(width), Transform::identity(), None);
        };
        match brackets.line {
            MarkLine::Normal => draw(pixmap, &path, &faint(1.0), thick),
            MarkLine::Bold => draw(pixmap, &path, &faint(1.0), thick * 2.0),
            MarkLine::Double => {
                draw(pixmap, &path, &faint(1.0), thick);
                if let Some(inner) = shape(0.5, thick * 3.0) {
                    draw(pixmap, &inner, &faint(1.0), thick);
                }
            }
            MarkLine::Glow => {
                draw(pixmap, &path, &faint(0.14), thick * 5.0);
                draw(pixmap, &path, &faint(0.3), thick * 3.0);
                draw(pixmap, &path, &faint(1.0), thick);
            }
            MarkLine::Filled if closed => {
                let fill = faint(0.35);
                pixmap.fill_path(&path, &fill, FillRule::Winding, Transform::identity(), None);
                draw(pixmap, &path, &faint(1.0), thick);
            }
            MarkLine::Filled => draw(pixmap, &path, &faint(1.0), thick * 2.0),
        }
    }
}

/// `line` in `color`, brightest (`peak` of it) in its middle and gone at
/// both its ends.
fn fading(
    line: &[(f32, f32)],
    (color, peak): (tiny_skia::Color, f32),
    width: f32,
    pixmap: &mut Pixmap,
) {
    let long: f32 = line
        .windows(2)
        .map(|pair| (pair[1].0 - pair[0].0).hypot(pair[1].1 - pair[0].1))
        .sum();
    if long <= 0.0 {
        return;
    }
    let stroke = Stroke {
        width,
        line_cap: tiny_skia::LineCap::Round,
        ..Stroke::default()
    };
    let mut gone = 0.0;
    for pair in line.windows(2) {
        let step = (pair[1].0 - pair[0].0).hypot(pair[1].1 - pair[0].1);
        // In pieces no longer than two pixels, each its own brightness.
        let pieces = (step / 2.0).ceil().max(1.0) as usize;
        for n in 0..pieces {
            let on = |part: f32| {
                let t = part / pieces as f32;
                (
                    pair[0].0 + (pair[1].0 - pair[0].0) * t,
                    pair[0].1 + (pair[1].1 - pair[0].1) * t,
                )
            };
            let middle = (gone + step * (n as f32 + 0.5) / pieces as f32) / long;
            let near = 1.0 - (2.0 * middle - 1.0).abs();
            let mut lit = color;
            lit.set_alpha(color.alpha() * peak * near * near);
            if let Some(path) = joined(&[on(n as f32), on(n as f32 + 1.0)], false) {
                pixmap.stroke_path(&path, &solid(lit), &stroke, Transform::identity(), None);
            }
        }
        gone += step;
    }
}

/// The points from `from` along `points`, for `far`.
fn walk(points: &[(f32, f32)], from: usize, far: f32, forwards: bool) -> Vec<(f32, f32)> {
    let count = points.len();
    let (mut at, mut left) = (from, far);
    let mut out = vec![points[from]];
    for _ in 0..count {
        let to = if forwards {
            (at + 1) % count
        } else {
            (at + count - 1) % count
        };
        let (a, b) = (points[at], points[to]);
        let step = (b.0 - a.0).hypot(b.1 - a.1);
        if step >= left {
            let t = if step > 0.0 { left / step } else { 0.0 };
            out.push((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t));
            break;
        }
        out.push(b);
        left -= step;
        at = to;
    }
    out
}

/// How a row's parts stand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Set {
    /// As the widget's file has them.
    Written,
    /// Each as wide as it needs, and what is left over among them.
    Close,
    /// Under each other.
    Stacked,
}

/// What a child that fills its place fills it with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fills {
    /// A rectangle.
    Block,
    /// A circle: its corners may be outside.
    Round,
    /// Lines, each as wide as there is room at its height.
    Lines,
}

/// One child of a column, as far as placing it goes.
struct Row {
    /// Its height; `None` shares what is left, and is at least `least`.
    high: Option<f32>,
    least: f32,
    need: f32,
    fills: Fills,
    /// Its columns: grids with as many stand under each other.
    columns: Option<u32>,
}

/// Where the children of a column were put, and for what.
pub(super) struct Lain {
    room: Arc<Rows>,
    of: Vec<f32>,
    rects: Vec<Px>,
    sets: Vec<Set>,
    /// The rows each that holds lines follows.
    lines: Vec<Option<Arc<Rows>>>,
}

fn is_round(element: &Element) -> bool {
    match &element.kind {
        Kind::Arc(_) | Kind::Dial(_) | Kind::Wireframe(_) => true,
        Kind::Chart(chart) => chart.style != ChartStyle::Bar,
        Kind::Group(group) => {
            group.layout == Layout::Absolute && group.children.iter().any(is_round)
        }
        _ => false,
    }
}

fn fills(element: &Element) -> Fills {
    match &element.kind {
        Kind::Console(_) | Kind::Code(_) | Kind::Terminal(_) => Fills::Lines,
        _ if is_round(element) => Fills::Round,
        _ => Fills::Block,
    }
}

/// The part of its parent's width `child` takes, or its own pixels.
fn share_of(child: &Element, scale: f32) -> (Option<f32>, Option<f32>) {
    match child.area.w {
        Some(super::Length::Percent(p)) => (Some((p / 100.0).max(0.01)), None),
        Some(super::Length::Dip(w)) => (None, Some(w * scale)),
        None => (None, None),
    }
}

/// The width `element` needs, in pixels, when it is `high` high.
fn need(element: &Element, node: &Node, high: Option<f32>, scale: f32) -> f32 {
    let group = match &element.kind {
        // Round, with words in its middle.
        Kind::Group(group) if is_round(element) => {
            let inside = group.children.iter().zip(&node.children);
            let words = inside.filter(|(child, _)| matches!(child.kind, Kind::Text(_)));
            let widest = words.map(|(child, node)| need(child, node, None, scale));
            let round = high.map_or(METER * scale, |h| h * 0.9);
            return (widest.fold(0.0, f32::max) * 1.25).max(round);
        }
        _ if is_round(element) => return high.map_or(METER * scale, |h| h * 0.9),
        Kind::Group(group) => group,
        Kind::Text(text) => {
            // Words of any length are cut, and don't push the rest about.
            let most = WORDS.max(text.size * 9.0) * scale;
            return node.text.as_ref().map_or(0.0, |t| t.widest.min(most));
        }
        Kind::Console(_) | Kind::Code(_) | Kind::Terminal(_) | Kind::Table(_) => {
            return LINES * scale;
        }
        Kind::Icon(_) | Kind::Image(_) => {
            return share_of(element, scale).1.unwrap_or(LEAST * scale);
        }
        Kind::Anim(_) | Kind::Brackets(_) | Kind::Card(_) | Kind::Dock(_) => return 0.0,
        _ => return METER * scale,
    };
    let (gap, pad) = (group.gap * scale, 2.0 * group.padding * scale);
    let children = || group.children.iter().zip(&node.children);
    let own = |(child, node): (&Element, &Node)| {
        let high = high.filter(|_| group.layout != Layout::Column);
        need(
            child,
            node,
            child
                .area
                .h
                .map(|h| h.px(high.unwrap_or(0.0), scale))
                .filter(|h| *h > 0.0)
                .or(high),
            scale,
        )
    };
    pad + match group.layout {
        Layout::Row => written_need(group, node, scale, &own),
        // Words in the middle with an icon beside them have as much room on
        // the other side.
        Layout::Absolute if children().any(|(child, _)| matches!(child.kind, Kind::Icon(_))) => {
            let of = |icon: bool| {
                children()
                    .filter(|(child, _)| matches!(child.kind, Kind::Icon(_)) == icon)
                    .map(own)
                    .fold(0.0, f32::max)
            };
            of(false) + 2.0 * (of(true) + 4.0 * scale)
        }
        Layout::Column | Layout::Absolute => children()
            .map(|child| match share_of(child.0, scale) {
                (Some(part), _) => own(child) / part,
                (_, Some(px)) => px,
                _ => own(child),
            })
            .fold(0.0, f32::max),
        Layout::Grid { columns } => {
            let most = children().map(own).fold(0.0, f32::max);
            most * columns as f32 + gap * columns.saturating_sub(1) as f32
        }
    }
}

/// The width at which a row, as its file has it, gives every part enough.
fn written_need(
    group: &Group,
    node: &Node,
    scale: f32,
    own: &dyn Fn((&Element, &Node)) -> f32,
) -> f32 {
    let count = group.children.len();
    let gaps = group.gap * scale * count.saturating_sub(1) as f32;
    let (mut least, mut fixed, mut parts, mut sharing, mut most) = (0.0_f32, gaps, 0.0, 0, 0.0_f32);
    for child in group.children.iter().zip(&node.children) {
        let mut wants = own(child);
        if count > 1 && matches!(child.0.kind, Kind::Text(_)) {
            // Two texts never touch.
            wants += CLOSE * scale / 2.0;
        }
        match share_of(child.0, scale) {
            (Some(part), _) => {
                least = least.max(wants / part);
                parts += part;
            }
            (_, Some(px)) => fixed += px,
            // A text with no width of its own takes what it needs.
            _ if natural(child.1).is_some() => fixed += wants,
            _ => {
                sharing += 1;
                most = most.max(wants);
            }
        }
    }
    let rest = fixed + most * sharing as f32;
    least.max(rest / (1.0 - parts).max(0.05))
}

/// The widths the parts of a row need, one by one.
fn part_needs(group: &Group, node: &Node, high: f32, scale: f32) -> Vec<f32> {
    group
        .children
        .iter()
        .zip(&node.children)
        .map(|(child, node)| {
            share_of(child, scale)
                .1
                .unwrap_or_else(|| need(child, node, Some(high), scale))
        })
        .collect()
}

fn as_row(element: &Element) -> Option<&Group> {
    match &element.kind {
        Kind::Group(group) if group.layout == Layout::Row => Some(group),
        _ => None,
    }
}

/// The height `element` needs for the words in it.
fn least(element: &Element, node: &Node, scale: f32) -> f32 {
    if let Some(super::Length::Dip(h)) = element.area.h {
        return h * scale;
    }
    let group = match &element.kind {
        Kind::Group(group) => group,
        Kind::Text(_) => return natural(node).map_or(0.0, |n| n.1),
        _ => return 0.0,
    };
    let gap = group.gap * scale;
    let all = group.children.iter().zip(&node.children);
    let each = all.map(|(child, node)| least(child, node, scale));
    2.0 * group.padding * scale
        + match group.layout {
            Layout::Column => {
                each.sum::<f32>() + gap * group.children.len().saturating_sub(1) as f32
            }
            Layout::Row | Layout::Absolute => each.fold(0.0, f32::max),
            Layout::Grid { columns } => {
                let rows = group.children.len().div_ceil(columns.max(1) as usize) as f32;
                each.fold(0.0, f32::max) * rows + gap * (rows - 1.0).max(0.0)
            }
        }
}

/// What placing `element` in a column takes, with a row set as `set`.
fn measure(element: &Element, node: &Node, set: Set, tall: f32, scale: f32) -> Row {
    let mut high = element
        .area
        .h
        .map(|h| h.px(tall, scale))
        .or(natural(node).map(|n| n.1));
    let mut wants = need(element, node, high, scale);
    if let (Some(group), Some(line)) = (as_row(element), high) {
        let parts = part_needs(group, node, line, scale);
        let between = parts.len().saturating_sub(1) as f32;
        match set {
            Set::Written => {}
            Set::Close => wants = parts.iter().sum::<f32>() + between * CLOSE * scale,
            Set::Stacked => {
                wants = parts.iter().copied().fold(0.0, f32::max);
                high = Some(line * parts.len() as f32 + between * 2.0 * scale);
            }
        }
    }
    let columns = match &element.kind {
        Kind::Group(group) => match group.layout {
            Layout::Grid { columns } => Some(columns),
            _ => None,
        },
        _ => None,
    };
    Row {
        high,
        least: least(element, node, scale).max(LEAST * scale),
        // In steps, so that a value one digit longer rarely moves anything.
        need: (wants / (6.0 * scale)).ceil() * 6.0 * scale,
        fills: fills(element),
        columns,
    }
}

/// How well a place does: what is missing first, then how good it is.
#[derive(Clone, Copy, PartialEq)]
struct Score {
    missing: f32,
    good: f32,
}

impl Score {
    fn beats(self, other: Self) -> bool {
        let slack = 0.5;
        self.missing < other.missing - slack
            || (self.missing < other.missing + slack && self.good > other.good)
    }
}

/// Judges `rows` from `top` down, those without a height `share` high.
fn judge(
    rows: &[Row],
    gap: f32,
    (top, share): (f32, f32),
    (room, step): (&Rows, f32),
    middle: (f32, f32, f32),
) -> Score {
    let widest = middle.1;
    let across = |from: f32, to: f32| {
        let (l, r) = room.band(from / step, to / step);
        r - l
    };
    let mut score = Score {
        missing: 0.0,
        good: 0.0,
    };
    // How far the rows are beside the middle, all together.
    let mut aside = 0.0;
    let (mut y, mut shares) = (top, false);
    for row in rows {
        let high = row.high.unwrap_or(share);
        let wide = across(y, y + high);
        let centre = y + high / 2.0;
        let (left, right) = room.band(y / step, (y + high) / step);
        aside += ((left + right) / 2.0 - middle.2).abs();
        let (mut wide, mut good) = (wide, wide * high);
        match row.fills {
            Fills::Block => {}
            Fills::Round => {
                let chord = |part: f32, of: f32| {
                    let far = high * part / 2.0;
                    across(centre - far - 1.0, centre + far + 1.0) / of
                };
                wide = chord(0.02, 1.0)
                    .min(chord(0.5, 0.866))
                    .min(chord(0.9, 0.436))
                    .min(high.max(wide));
                good = wide.min(high).powi(2);
            }
            Fills::Lines => {
                let most = across(centre - 1.0, centre + 1.0);
                good = (wide + 2.0 * most) / 3.0 * high;
                score.missing += (most * EVEN - wide).max(0.0);
            }
        }
        // Words of any length are cut; the rest must have its room.
        let wants = row.need.min(widest);
        score.missing += (wants - wide).max(0.0);
        if row.high.is_none() {
            shares = true;
            score.good += good;
        }
        y += high + gap;
    }
    if shares {
        score.good /= 1.0 + aside / widest.max(1.0);
    } else {
        score.good = -((top + (y - gap)) / 2.0 - middle.0).abs() - aside;
    }
    score
}

/// How good a place is, where it starts and how high each child that shares
/// is.
type Placed = (Score, f32, f32);

/// The best top and share for `rows` in `room`.
fn best(rows: &[Row], gap: f32, room: &Rows) -> Placed {
    let filled = |row: &(f32, f32)| row.1 > row.0;
    let first = room.rows.iter().position(filled).unwrap_or(0) as f32;
    let last = room.rows.iter().rposition(filled).map_or(0, |n| n + 1) as f32;
    let widest = room.rows.iter().map(|(l, r)| r - l).fold(0.0, f32::max);
    // Halfway through the area, not the height: lower in a triangle.
    let area: f32 = room.rows.iter().map(|(l, r)| r - l).sum();
    let moment: f32 = (room.rows.iter().enumerate())
        .map(|(y, (l, r))| (r - l) * y as f32)
        .sum();
    let across: f32 = room.rows.iter().map(|(l, r)| (r * r - l * l) / 2.0).sum();
    let middle = (moment / area.max(1.0), widest, across / area.max(1.0));
    let (coarse, step) = room.coarse(160);
    let gaps = gap * rows.len().saturating_sub(1) as f32;
    let fixed: f32 = rows.iter().filter_map(|row| row.high).sum::<f32>() + gaps;
    let sharing = rows.iter().filter(|row| row.high.is_none()).count();
    let tall = last - first;
    // They share alike, so each gets what the one that needs most needs.
    let sharers = rows.iter().filter(|row| row.high.is_none());
    let least = fixed + sharing as f32 * sharers.map(|row| row.least).fold(0.0, f32::max);
    let none = Score {
        missing: f32::MAX,
        good: 0.0,
    };
    let mut found = (none, first, 0.0);
    if tall < least {
        // Nothing fits: from the top, as a rectangle does.
        let share = ((tall - fixed) / sharing.max(1) as f32).max(0.0);
        return (
            Score {
                missing: 1.0e6 + least - tall,
                good: 0.0,
            },
            first,
            share,
        );
    }
    let mut take = |top: f32, share: f32| {
        let score = judge(rows, gap, (top, share), (&coarse, step), middle);
        if score.beats(found.0) {
            found = (score, top, share);
        }
    };
    let steps = |span: f32| (0..=TRIES).map(move |n| span * n as f32 / TRIES as f32);
    if sharing == 0 {
        for down in steps(tall - fixed) {
            take(first + down, 0.0);
        }
    } else {
        for down in steps(tall - least) {
            for up in steps(tall - least) {
                let high = tall - down - up;
                if high >= least {
                    take(first + down, (high - fixed) / sharing as f32);
                }
            }
        }
    }
    found
}

/// The largest circle in `room` whose middle is between `from` and `to`, as
/// the square round it.
fn round_in(room: &Rows, from: f32, to: f32) -> Px {
    let fits = |cy: f32, r: f32| {
        if cy - r < from || cy + r > to {
            return None;
        }
        let (mut left, mut right) = (f32::MIN, f32::MAX);
        let mut y = cy - r;
        while y < cy + r {
            let near = (r * r - (y + 0.5 - cy).powi(2)).max(0.0).sqrt();
            let row = room.band(y, y + 1.0);
            (left, right) = (left.max(row.0 + near), right.min(row.1 - near));
            y += 1.0;
        }
        (left <= right + 0.5).then_some((left + right) / 2.0)
    };
    let mut found = Px {
        x: 0.0,
        y: (from + to) / 2.0,
        w: 0.0,
        h: 0.0,
    };
    for n in 0..=12 {
        let cy = from + (to - from) * (0.2 + 0.05 * n as f32);
        let (mut small, mut large) = (found.w / 2.0, (cy - from).min(to - cy));
        while large - small > 0.5 {
            let r = (small + large) / 2.0;
            match fits(cy, r) {
                Some(cx) => {
                    small = r;
                    found = Px {
                        x: cx - r,
                        y: cy - r,
                        w: 2.0 * r,
                        h: 2.0 * r,
                    };
                }
                None => large = r,
            }
        }
    }
    found
}

/// Gives `node` the rows its lines follow, or none.
fn follow(node: &mut Node, room: &Option<Arc<Rows>>) {
    if let Some(state) = &mut node.code {
        state.room.clone_from(room);
    }
    if let Some(state) = &mut node.terminal {
        state.room.clone_from(room);
    }
    node.look.room.clone_from(room);
}

/// Lays `root` out inside `outline`.
pub(super) fn lay(root: &Element, node: &mut Node, all: Px, outline: &Outline, scale: f32) {
    lay_in(root, node, all, outline, scale);
    if outline.raised.is_some() {
        raise(root, node, outline, scale);
    }
}

/// Whether a panel's raised part is at its top right: there a widget's icon
/// is at the right end.
fn is_raised_right((shape, flip): (Shape, Flip)) -> bool {
    shape == Shape::Notched && flip.across && !flip.down
}

/// What of `root` is its title, and where.
fn title_of<'a>(root: &'a Element, node: &'a Node) -> Option<(&'a Element, &'a Node)> {
    if root.title {
        return Some((root, node));
    }
    let Kind::Group(group) = &root.kind else {
        return None;
    };
    let mut inside = group.children.iter().zip(&node.children);
    inside.find_map(|(child, node)| title_of(child, node))
}

/// The box around the title of `root`, its icon and all, as long as what
/// it says: `None` for a widget that shows no title.
pub(super) fn title_box(root: &Element, node: &Node) -> Option<Px> {
    let (title, node) = title_of(root, node)?;
    let mut parts = Vec::new();
    leaves(title, node, &mut parts);
    let shown = parts.iter().map(|(_, node)| node.rect);
    let mut shown = shown.filter(|rect| rect.w > 0.0 && rect.h > 0.0);
    let first = shown.next()?;
    let ends = (first.x, first.y, first.x + first.w, first.y + first.h);
    let (left, top, right, bottom) = shown.fold(ends, |(l, t, r, b), rect| {
        (
            l.min(rect.x),
            t.min(rect.y),
            r.max(rect.x + rect.w),
            b.max(rect.y + rect.h),
        )
    });
    Some(Px {
        x: left,
        y: top,
        w: right - left,
        h: bottom - top,
    })
}

/// The texts and icons in `element`.
pub(super) fn leaves<'a>(
    element: &'a Element,
    node: &'a Node,
    out: &mut Vec<(&'a Element, &'a Node)>,
) {
    match &element.kind {
        Kind::Group(group) => {
            for (child, node) in group.children.iter().zip(&node.children) {
                leaves(child, node, out);
            }
        }
        Kind::Text(_) | Kind::Icon(_) => out.push((element, node)),
        _ => {}
    }
}

/// The height of a title.
fn title_height(title: &Element, node: &Node, scale: f32) -> f32 {
    least(title, node, scale).max(LEAST * scale)
}

/// How wide a text or an icon of a title wants to be.
fn title_width(element: &Element, node: &Node, scale: f32) -> f32 {
    match natural(node) {
        Some((wide, _)) if wide > 0.0 => wide.ceil() + 1.0,
        Some(_) => 0.0,
        None => share_of(element, scale).1.unwrap_or(LEAST * scale),
    }
}

/// How large the raised part of a panel `w` by `h` is that holds the title
/// of `root`: never narrower than an empty one, wider for a long title, and
/// at most [`MOST`]; without a title it is a [`STEP`]. `None` for any other
/// panel.
pub(super) fn raised_for(
    shape: (Shape, Flip),
    root: &Element,
    node: &Node,
    (w, h): (f32, f32),
    (radius, scale): (f32, f32),
) -> Option<Raised> {
    if shape.0 != Shape::Notched || shape.1.down {
        return None;
    }
    let (narrowest, lowest) = Shape::raised(w, h);
    // With nothing in it, it is a step, and the rest takes its place.
    let empty = Some((narrowest, lowest.min(STEP * scale)));
    let Some((title, node)) = title_of(root, node) else {
        return empty;
    };
    let mut parts = Vec::new();
    leaves(title, node, &mut parts);
    let wide = parts.iter().map(|(e, n)| title_width(e, n, scale));
    let wide: Vec<f32> = wide.filter(|w| *w > 0.0).collect();
    if wide.is_empty() {
        return empty;
    }
    let high = title_height(title, node, scale) + (ABOVE + UNDER) * scale;
    let high = high.max(lowest).min(h * MOST.1);
    let apart = APART * scale * (wide.len() - 1) as f32;
    // The slope gives it as much on the left as it has above.
    let round = radius.min(high) * 0.3;
    let wide = wide.iter().sum::<f32>() + apart + BESIDE * scale + round;
    let most = (w * MOST.0 - high).max(narrowest);
    Some((wide.clamp(narrowest, most), high))
}

/// Puts the title into the raised part: its icon at the panel's edge, its
/// words beside that, cut if they are too long.
fn raise(element: &Element, node: &mut Node, outline: &Outline, scale: f32) {
    if !element.title {
        if let Kind::Group(group) = &element.kind {
            for (child, node) in group.children.iter().zip(&mut node.children) {
                raise(child, node, outline, scale);
            }
        }
        return;
    }
    let (y, h) = (ABOVE * scale, title_height(element, node, scale));
    let (left, right) = outline.rows.band(y, y + h);
    // Less beside the slope than at the panel's edge.
    let to_right = is_raised_right((outline.shape, outline.flip));
    let (edge, slope) = (BESIDE * scale, BESIDE * scale / 2.0);
    let (left, right) = if to_right {
        (left + slope, right - edge)
    } else {
        (left + edge, right - slope)
    };
    let mut all = Px {
        x: left,
        y,
        w: (right - left).max(0.0),
        h,
    };
    let whole = all;
    for icons in [true, false] {
        raise_parts(element, node, (icons, to_right), whole, &mut all, scale);
    }
}

/// Places the icons or the texts of a title from the right or the left end
/// of `rest`, which keeps what is left.
fn raise_parts(
    element: &Element,
    node: &mut Node,
    (icons, to_right): (bool, bool),
    whole: Px,
    rest: &mut Px,
    scale: f32,
) {
    if let Kind::Group(group) = &element.kind {
        node.rect = whole;
        for (child, node) in group.children.iter().zip(&mut node.children) {
            raise_parts(child, node, (icons, to_right), whole, rest, scale);
        }
        return;
    }
    if matches!(element.kind, Kind::Card(_)) {
        // A title's card stays behind: there is none in the raised part.
        node.rect = Px {
            w: 0.0,
            h: 0.0,
            ..whole
        };
        return;
    }
    if matches!(element.kind, Kind::Icon(_)) != icons {
        return;
    }
    let w = title_width(element, node, scale).min(rest.w);
    let x = if to_right {
        rest.x + rest.w - w
    } else {
        rest.x
    };
    layout(element, node, Px { x, w, ..*rest }, scale);
    if w > 0.0 {
        let gone = (w + APART * scale).min(rest.w);
        rest.w -= gone;
        if !to_right {
            rest.x += gone;
        }
    }
}

fn lay_in(root: &Element, node: &mut Node, all: Px, outline: &Outline, scale: f32) {
    node.rect = all;
    match &root.kind {
        Kind::Group(group) if is_frame(group) => {
            let mut taken = Taken::default();
            for (child, node) in group.children.iter().zip(&mut node.children) {
                match &child.kind {
                    _ if is_mark(child) => {}
                    Kind::Group(_) => {
                        lay_in(child, node, all, outline, scale);
                        words(child, node, &mut taken);
                    }
                    _ => layout(child, node, all, scale),
                }
            }
            // The marks go where the rest leaves room.
            for (child, node) in group.children.iter().zip(&mut node.children) {
                let Kind::Group(inside) = &child.kind else {
                    continue;
                };
                if !is_mark(child) && inside.layout != Layout::Absolute {
                    continue;
                }
                let mut held = all;
                for (icon, node) in inside.children.iter().zip(&mut node.children) {
                    let Kind::Icon(_) = icon.kind else { continue };
                    if is_mark(child) || !outline.holds(node.rect) {
                        let side = share_of(icon, scale).1.unwrap_or(LEAST * scale);
                        let rect = corner(&outline.inside(10.0 * scale), side, &taken);
                        layout(icon, node, rect, scale);
                        held = rect;
                    }
                }
                if is_mark(child) {
                    let pad = inside.padding * scale;
                    let (x, y) = ((held.x - pad).max(0.0), (held.y - pad).max(0.0));
                    node.rect = Px {
                        x,
                        y,
                        w: (held.x + held.w + pad).min(all.w) - x,
                        h: (held.y + held.h + pad).min(all.h) - y,
                    };
                }
            }
        }
        Kind::Group(group) => {
            let pad = group.padding * scale;
            let room = outline.inside(pad);
            let mut lain = node.lain.take();
            if group.layout == Layout::Column {
                let gap = group.gap * scale;
                column(
                    &group.children,
                    &mut node.children,
                    &mut lain,
                    (gap, outline.raised.is_some()),
                    &room,
                    scale,
                );
            } else {
                // One block: everything in it stands as its file has it.
                let (one, its) = (std::slice::from_ref(root), std::slice::from_mut(node));
                column(one, its, &mut lain, (0.0, false), &room, scale);
                let rect = node.rect;
                let rect = Px {
                    x: rect.x - pad,
                    y: rect.y - pad,
                    w: rect.w + 2.0 * pad,
                    h: rect.h + 2.0 * pad,
                };
                layout(root, node, rect, scale);
            }
            node.lain = lain;
        }
        _ => layout(root, node, all, scale),
    }
}

/// A group of nothing but icons: a widget's mark in a corner.
fn is_mark(element: &Element) -> bool {
    match &element.kind {
        Kind::Group(group) => {
            let icon = |child: &Element| matches!(child.kind, Kind::Icon(_));
            !group.children.is_empty() && group.children.iter().all(icon)
        }
        _ => false,
    }
}

/// What a mark must not cover.
#[derive(Default)]
struct Taken {
    boxes: Vec<Px>,
    /// Round things, and whether each is a ring with room inside.
    rounds: Vec<(Px, bool)>,
}

/// Where the words, meters and pictures under `element` are drawn.
fn words(element: &Element, node: &Node, taken: &mut Taken) {
    let mut rect = node.rect;
    match &element.kind {
        Kind::Group(group) => {
            for (child, node) in group.children.iter().zip(&node.children) {
                words(child, node, taken);
            }
            return;
        }
        Kind::Icon(_) => return,
        Kind::Text(text) => {
            let wide = natural(node).map_or(0.0, |n| n.0).min(rect.w);
            rect.x += match text.align {
                Align::Start => 0.0,
                Align::Center => (rect.w - wide) / 2.0,
                Align::End => rect.w - wide,
            };
            rect.w = wide;
        }
        _ if is_round(element) => {
            let ring = matches!(element.kind, Kind::Arc(_));
            taken.rounds.push((rect, ring));
            return;
        }
        _ => {}
    }
    taken.boxes.push(rect);
}

/// The highest place for a mark `side` pixels wide and high that covers
/// nothing of `taken`, at the left or else the right; then the top inside a
/// ring; and nothing where there is none.
fn corner(room: &Rows, side: f32, taken: &Taken) -> Px {
    let clear = |x: f32, y: f32| {
        taken.boxes.iter().all(|t| {
            x + side + 2.0 <= t.x || t.x + t.w + 2.0 <= x || y + side <= t.y || t.y + t.h <= y
        })
    };
    let free = |x: f32, y: f32| {
        let apart = taken.rounds.iter().all(|(t, _)| {
            let (cx, cy) = (t.x + t.w / 2.0, t.y + t.h / 2.0);
            let (dx, dy) = (cx.clamp(x, x + side) - cx, cy.clamp(y, y + side) - cy);
            dx.hypot(dy) >= t.w.min(t.h) / 2.0
        });
        apart && clear(x, y)
    };
    for y in 0..room.rows.len() {
        let y = y as f32;
        let (left, right) = room.band(y, y + side);
        let ends = [left, right - side];
        if right - left >= side
            && let Some(x) = ends.into_iter().find(|x| free(*x, y))
        {
            return Px {
                x,
                y,
                w: side,
                h: side,
            };
        }
    }
    for (t, _) in taken.rounds.iter().filter(|(_, ring)| *ring) {
        let x = t.x + (t.w - side) / 2.0;
        let mut y = t.y + t.h * 0.15;
        while y + side < t.y + t.h / 2.0 {
            if clear(x, y) {
                return Px {
                    x,
                    y,
                    w: side,
                    h: side,
                };
            }
            y += 1.0;
        }
    }
    Px {
        x: 0.0,
        y: 0.0,
        w: 0.0,
        h: 0.0,
    }
}

/// A group that holds the panel's frame, or another group whole.
fn is_frame(group: &Group) -> bool {
    group.layout == Layout::Absolute
        && group.padding <= 0.0
        && group
            .children
            .iter()
            .any(|child| matches!(child.kind, Kind::Brackets(_) | Kind::Group(_)))
}

/// Places `children` under each other in `room`, and what is inside them.
/// `lain` keeps where they went for the next time. The title is left out
/// when it is `raised`.
fn column(
    children: &[Element],
    nodes: &mut [Node],
    lain: &mut Option<Lain>,
    (gap, raised): (f32, bool),
    room: &Arc<Rows>,
    scale: f32,
) {
    let tall = room.rows.iter().filter(|(l, r)| r > l).count() as f32;
    let measured = |sets: &[Set], nodes: &[Node]| -> Vec<Row> {
        let all = children.iter().zip(nodes).zip(sets);
        all.map(|((child, node), set)| {
            if raised && child.title {
                // Takes no height, nor the gap beside it.
                return Row {
                    high: Some(-gap),
                    least: 0.0,
                    need: 0.0,
                    fills: Fills::Block,
                    columns: None,
                };
            }
            measure(child, node, *set, tall, scale)
        })
        .collect()
    };
    let mut sets = vec![Set::Written; children.len()];
    let mut rows = measured(&sets, nodes);
    // What the places depend on, beside the room.
    let of: Vec<f32> = std::iter::once(scale)
        .chain(
            rows.iter()
                .flat_map(|row| [row.high.unwrap_or(-1.0), row.need]),
        )
        .collect();
    let known = lain
        .take()
        .filter(|l| Arc::ptr_eq(&l.room, room) && l.of == of);
    let lain = lain.insert(match known {
        Some(known) => known,
        None => {
            let mut found = best(&rows, gap, room);
            // Rows with too little room are set close, then stacked.
            while found.0.missing > 0.5 {
                let mut better: Option<(Vec<Set>, Placed)> = None;
                let now = measured(&sets, nodes);
                let has = rects(&now, gap, (found.1, found.2), room);
                for n in 0..sets.len() {
                    // Only a row that lacks room itself.
                    let enough = has[n].w >= now[n].need;
                    if enough || as_row(&children[n]).is_none() || rows[n].high.is_none() {
                        continue;
                    }
                    for set in [Set::Close, Set::Stacked] {
                        if set == sets[n] {
                            continue;
                        }
                        let mut other = sets.clone();
                        other[n] = set;
                        let placed = best(&measured(&other, nodes), gap, room);
                        let least = better.as_ref().map_or(&found, |(_, b)| b).0.missing;
                        if placed.0.missing < least - 0.5 {
                            better = Some((other, placed));
                        }
                    }
                }
                let Some((other, placed)) = better else { break };
                (sets, found) = (other, placed);
            }
            rows = measured(&sets, nodes);
            let rects = rects(&rows, gap, (found.1, found.2), room);
            let lines = rows.iter().zip(&rects).map(|(row, rect)| {
                (row.fills == Fills::Lines).then(|| Arc::new(room.part(rect.y, rect.y + rect.h)))
            });
            Lain {
                lines: lines.collect(),
                room: Arc::clone(room),
                of,
                rects,
                sets,
            }
        }
    });
    for (n, (child, node)) in children.iter().zip(nodes).enumerate() {
        if raised && child.title {
            continue;
        }
        let rect = lain.rects[n];
        match (as_row(child), lain.sets[n]) {
            (Some(row), Set::Close) => close(row, node, rect, scale),
            (Some(row), Set::Stacked) => stack(row, node, rect, room, scale),
            _ => {
                let rect = match child.area.w {
                    Some(w) => {
                        let wide = w.px(rect.w, scale).min(rect.w);
                        Px {
                            x: rect.x + (rect.w - wide) / 2.0,
                            w: wide,
                            ..rect
                        }
                    }
                    None => rect,
                };
                layout(child, node, rect, scale);
                follow(node, &lain.lines[n]);
            }
        }
    }
}

/// The rectangle of each of `rows` from `top` down.
fn rects(rows: &[Row], gap: f32, (top, share): (f32, f32), room: &Rows) -> Vec<Px> {
    let mut y = top;
    let mut rects = Vec::with_capacity(rows.len());
    for row in rows {
        let high = row.high.unwrap_or(share);
        let (l, r) = match row.fills {
            // As wide as its widest line.
            Fills::Lines => {
                let part = room.part(y, y + high).rows;
                part.iter().fold((f32::MAX, f32::MIN), |(l, r), row| {
                    (l.min(row.0), r.max(row.1))
                })
            }
            _ => room.band(y, y + high),
        };
        rects.push(match (row.fills, row.high) {
            (Fills::Round, None) => round_in(room, y, y + high),
            _ => Px {
                x: l,
                y,
                w: (r - l).max(0.0),
                h: high,
            },
        });
        y += high + gap;
    }
    // Grids with as many columns: their columns stand under each other.
    for n in 0..rows.len() {
        let Some(columns) = rows[n].columns else {
            continue;
        };
        let like = |m: &usize| rows[*m].columns == Some(columns);
        let (l, r) = (0..rows.len())
            .filter(like)
            .map(|m| (rects[m].x, rects[m].x + rects[m].w))
            .fold((f32::MIN, f32::MAX), |(l, r), (x, end)| {
                (l.max(x), r.min(end))
            });
        for m in (0..rows.len()).filter(like) {
            (rects[m].x, rects[m].w) = (l, (r - l).max(0.0));
        }
    }
    rects
}

/// A row whose parts are each as wide as they need.
fn close(group: &Group, node: &mut Node, rect: Px, scale: f32) {
    node.rect = rect;
    let parts = part_needs(group, node, rect.h, scale);
    let gaps = CLOSE * scale * parts.len().saturating_sub(1) as f32;
    let wanted: f32 = parts.iter().sum();
    let over = rect.w - gaps - wanted;
    let squeeze = ((rect.w - gaps) / wanted.max(1.0)).clamp(0.0, 1.0);
    let more = over.max(0.0) / parts.len().max(1) as f32;
    let mut x = rect.x;
    for ((child, node), part) in group.children.iter().zip(&mut node.children).zip(parts) {
        let w = part * squeeze + more;
        layout(child, node, Px { x, w, ..rect }, scale);
        x += w + CLOSE * scale;
    }
}

/// A row whose parts are under each other, each in the middle of the room
/// at its height.
fn stack(group: &Group, node: &mut Node, rect: Px, room: &Rows, scale: f32) {
    node.rect = rect;
    let count = group.children.len().max(1) as f32;
    let between = 2.0 * scale;
    let h = (rect.h - between * (count - 1.0)) / count;
    let parts = part_needs(group, node, h, scale);
    let (mut left, mut right) = (rect.x, rect.x + rect.w);
    let mut y = rect.y;
    for ((child, node), part) in group.children.iter().zip(&mut node.children).zip(parts) {
        let (l, r) = room.band(y, y + h);
        let w = part.min(r - l);
        let x = l + (r - l - w) / 2.0;
        layout(child, node, Px { x, y, w, h }, scale);
        (left, right) = (left.min(x), right.max(x + w));
        y += h + between;
    }
    // It is as wide as the widest of them.
    (node.rect.x, node.rect.w) = (left, right - left);
}
