//! Elements: what a widget is made of (docs/specs/elements.md). A
//! definition says what to draw; a [`Scene`] lays a tree of them out and
//! draws it from the theme and the values of the keys it binds, and from
//! nothing else.

use std::sync::Arc;

use tiny_skia::{
    FillRule, FilterQuality, LineCap, LineJoin, Paint, PathBuilder, Pattern, Pixmap, PixmapRef,
    Rect, SpreadMode, Stroke, Transform,
};
use zenith_core::fonts::{FontId, Role, UserFonts};
use zenith_core::format::{Format, FormatError, Locale};
use zenith_core::value::{ImageRef, Key, Value};

use crate::clock::rounded_rect;
use crate::text::{Face, Fonts, Line};
use crate::theme::{Theme, Thresholds, Token};

/// A distance: device-independent pixels, or a part of the parent's width
/// (for x and w) or height (for y and h).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Length {
    Dip(f32),
    Percent(f32),
}

impl Default for Length {
    fn default() -> Self {
        Self::Dip(0.0)
    }
}

impl Length {
    fn px(self, extent: f32, scale: f32) -> f32 {
        match self {
            Self::Dip(dip) => dip * scale,
            Self::Percent(percent) => extent * percent / 100.0,
        }
    }
}

/// Where an element is in its parent. Without a width or height it takes
/// what its parent's layout gives it; a text takes its text's size.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Area {
    pub x: Length,
    pub y: Length,
    pub w: Option<Length>,
    pub h: Option<Length>,
}

impl Area {
    pub fn new(x: Length, y: Length, w: Length, h: Length) -> Self {
        Self {
            x,
            y,
            w: Some(w),
            h: Some(h),
        }
    }

    /// A size with no position, for a child of a row, column or grid.
    pub fn size(w: Option<Length>, h: Option<Length>) -> Self {
        Self {
            w,
            h,
            ..Self::default()
        }
    }
}

/// One element and where it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Element {
    pub area: Area,
    pub kind: Kind,
}

impl Element {
    /// `kind`, filling what its parent gives it.
    pub fn new(kind: Kind) -> Self {
        Self {
            area: Area::default(),
            kind,
        }
    }

    pub fn at(mut self, area: Area) -> Self {
        self.area = area;
        self
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Text(Text),
    Bar(Bar),
    Arc(ArcMeter),
    Graph(Graph),
    Histogram(Histogram),
    Image(Image),
    Group(Group),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Start,
    Center,
    End,
}

/// A formatted string.
#[derive(Clone, Debug, PartialEq)]
pub struct Text {
    /// The key a `{}` field and the thresholds read.
    pub bind: Option<Key>,
    pub format: Format,
    pub role: Role,
    /// A font overriding the role's.
    pub font: Option<FontId>,
    /// Text size in DIPs.
    pub size: f32,
    pub align: Align,
    pub color: Token,
    pub thresholds: Thresholds,
}

impl Text {
    /// A text in the widget-text role at 14 DIPs, in the `text` colour.
    pub fn new(format: &str) -> Result<Self, FormatError> {
        Ok(Self {
            bind: None,
            format: Format::parse(format)?,
            role: Role::WidgetText,
            font: None,
            size: 14.0,
            align: Align::Start,
            color: Token::Text,
            thresholds: Thresholds::default(),
        })
    }
}

/// The way a bar's fill grows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Direction {
    #[default]
    Right,
    Left,
    Up,
    Down,
}

/// A track with a filled part.
#[derive(Clone, Debug, PartialEq)]
pub struct Bar {
    pub bind: Option<Key>,
    /// The number that is an empty bar, and the one that is a full bar. A
    /// percent ignores both.
    pub min: f64,
    pub max: f64,
    pub direction: Direction,
    /// Corner radius in DIPs; `None` is a pill.
    pub radius: Option<f32>,
    pub color: Token,
    pub thresholds: Thresholds,
}

impl Default for Bar {
    fn default() -> Self {
        Self {
            bind: None,
            min: 0.0,
            max: 1.0,
            direction: Direction::Right,
            radius: None,
            color: Token::Accent,
            thresholds: Thresholds::default(),
        }
    }
}

/// A ring meter, centred in its area and as large as fits.
#[derive(Clone, Debug, PartialEq)]
pub struct ArcMeter {
    pub bind: Option<Key>,
    pub min: f64,
    pub max: f64,
    /// Degrees, 0 at three o'clock, clockwise.
    pub start_angle: f32,
    pub sweep: f32,
    /// Ring thickness in DIPs.
    pub thickness: f32,
    /// 0 is a solid ring; otherwise this many segments, lit whole.
    pub segments: u32,
    pub color: Token,
    pub thresholds: Thresholds,
}

impl Default for ArcMeter {
    fn default() -> Self {
        Self {
            bind: None,
            min: 0.0,
            max: 1.0,
            start_angle: 135.0,
            sweep: 270.0,
            thickness: 8.0,
            segments: 0,
            color: Token::Accent,
            thresholds: Thresholds::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GraphStyle {
    #[default]
    Line,
    Area,
}

/// A history as a line, oldest at the left.
#[derive(Clone, Debug, PartialEq)]
pub struct Graph {
    pub bind: Option<Key>,
    pub style: GraphStyle,
    /// The range; `None` is 0 for `min`, and for `max` the largest value
    /// shown (1 when every value is within 0–1).
    pub min: Option<f32>,
    pub max: Option<f32>,
    /// Line width in DIPs.
    pub stroke: f32,
    pub color: Token,
}

impl Default for Graph {
    fn default() -> Self {
        Self {
            bind: None,
            style: GraphStyle::Line,
            min: None,
            max: None,
            stroke: 1.5,
            color: Token::AccentAlt,
        }
    }
}

/// A history as bars, newest at the right.
#[derive(Clone, Debug, PartialEq)]
pub struct Histogram {
    pub bind: Option<Key>,
    pub min: Option<f32>,
    pub max: Option<f32>,
    /// DIPs between bars.
    pub gap: f32,
    pub color: Token,
}

impl Default for Histogram {
    fn default() -> Self {
        Self {
            bind: None,
            min: None,
            max: None,
            gap: 1.0,
            color: Token::AccentAlt,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fit {
    /// All of the picture, as large as fits.
    #[default]
    Contain,
    /// The whole area covered; what doesn't fit is cut off.
    Cover,
    Stretch,
}

/// The picture a key holds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Image {
    pub bind: Option<Key>,
    pub fit: Fit,
    /// Draw the picture's shape in this colour, for an icon.
    pub tint: Option<Token>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Layout {
    /// Each child by its own area.
    #[default]
    Absolute,
    Row,
    Column,
    /// Equal cells, this many to a row.
    Grid {
        columns: u32,
    },
}

/// Lays its children out inside itself.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Group {
    pub layout: Layout,
    /// DIPs kept free inside the group's edge.
    pub padding: f32,
    /// DIPs between children of a row, column or grid.
    pub gap: f32,
    pub children: Vec<Element>,
}

/// What a draw needs besides the scene: the theme, how Windows writes
/// times and dates, the values, and the scale (DPI / 96).
pub struct Frame<'a> {
    pub theme: &'a Theme,
    pub locale: &'a Locale,
    pub values: &'a dyn Fn(&str) -> Option<Value>,
    pub scale: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Px {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

/// What a scene keeps for one element between draws.
#[derive(Default)]
struct Node {
    rect: Px,
    text: Option<TextState>,
    tinted: Option<Tinted>,
    children: Vec<Node>,
}

struct TextState {
    face: Face,
    line: Option<Line>,
    /// The scale `line` was made at.
    scale: f32,
    /// The whole text, and its size.
    full: String,
    natural: (f32, f32),
    /// Every field had a value.
    complete: bool,
    /// The width the line was cut to fit, when it didn't.
    fitted: Option<f32>,
    drawn_width: f32,
    scratch: String,
}

/// A picture redrawn in one colour, kept until either changes.
struct Tinted {
    of: Arc<ImageRef>,
    color: [u8; 4],
    pixmap: Pixmap,
}

/// A tree of elements, ready to draw. It keeps the shaped texts, so a
/// text is shaped again only when its string changes.
pub struct Scene {
    root: Element,
    node: Node,
}

impl Scene {
    /// Loads the fonts the texts in `root` use (DESIGN §13.2: the
    /// element's own font, then the user's for the role).
    pub fn new(root: Element, fonts: &mut Fonts, user_fonts: &UserFonts) -> Self {
        let node = build(&root, fonts, user_fonts);
        Self { root, node }
    }

    /// Every key the scene shows, each once: what its widget subscribes to.
    pub fn keys(&self) -> Vec<Key> {
        let mut keys = Vec::new();
        collect_keys(&self.root, &mut keys);
        keys.sort();
        keys.dedup();
        keys
    }

    /// Draws the tree over what `pixmap` holds, the root filling it.
    pub fn draw(&mut self, fonts: &mut Fonts, frame: &Frame<'_>, pixmap: &mut Pixmap) {
        prepare(&self.root, &mut self.node, fonts, frame);
        let all = Px {
            x: 0.0,
            y: 0.0,
            w: pixmap.width() as f32,
            h: pixmap.height() as f32,
        };
        let rect = place(&self.root, &self.node, all, frame.scale);
        layout(&self.root, &mut self.node, rect, frame.scale);
        paint(&self.root, &mut self.node, fonts, frame, pixmap);
    }
}

fn build(element: &Element, fonts: &mut Fonts, user_fonts: &UserFonts) -> Node {
    let mut node = Node::default();
    match &element.kind {
        Kind::Text(text) => {
            let id = user_fonts.resolve(text.role, text.font.as_ref(), None, None);
            node.text = Some(TextState {
                face: fonts.face(&id, text.role),
                line: None,
                scale: 0.0,
                full: String::new(),
                natural: (0.0, 0.0),
                complete: false,
                fitted: None,
                drawn_width: 0.0,
                scratch: String::new(),
            });
        }
        Kind::Group(group) => {
            node.children = group
                .children
                .iter()
                .map(|child| build(child, fonts, user_fonts))
                .collect();
        }
        _ => {}
    }
    node
}

fn collect_keys(element: &Element, keys: &mut Vec<Key>) {
    let bind = match &element.kind {
        Kind::Text(text) => {
            keys.extend(text.format.keys().cloned());
            &text.bind
        }
        Kind::Bar(bar) => &bar.bind,
        Kind::Arc(arc) => &arc.bind,
        Kind::Graph(graph) => &graph.bind,
        Kind::Histogram(histogram) => &histogram.bind,
        Kind::Image(image) => &image.bind,
        Kind::Group(group) => {
            for child in &group.children {
                collect_keys(child, keys);
            }
            &None
        }
    };
    keys.extend(bind.iter().cloned());
}

/// Writes each text's string and, if it changed, shapes and measures it.
fn prepare(element: &Element, node: &mut Node, fonts: &mut Fonts, frame: &Frame<'_>) {
    match &element.kind {
        Kind::Text(text) => {
            let Some(state) = node.text.as_mut() else {
                return;
            };
            state.scratch.clear();
            state.complete = text.format.write(
                &mut state.scratch,
                text.bind.as_deref(),
                frame.values,
                frame.locale,
            );
            let line = match &mut state.line {
                Some(line) if state.scale == frame.scale => {
                    if state.scratch == state.full {
                        // If it was cut to fit, `paint` decides that again.
                        return;
                    }
                    fonts.set(line, &state.scratch);
                    state.fitted = None;
                    line
                }
                slot => {
                    state.scale = frame.scale;
                    state.fitted = None;
                    slot.insert(fonts.line(
                        &state.face,
                        &state.scratch,
                        text.size * frame.scale,
                        text.format.has_fields(),
                    ))
                }
            };
            state.natural = fonts.measure(line);
            state.drawn_width = state.natural.0;
            std::mem::swap(&mut state.full, &mut state.scratch);
        }
        Kind::Group(group) => {
            for (child, node) in group.children.iter().zip(&mut node.children) {
                prepare(child, node, fonts, frame);
            }
        }
        _ => {}
    }
}

/// The size a text takes when its area gives none.
fn natural(node: &Node) -> Option<(f32, f32)> {
    node.text.as_ref().map(|text| text.natural)
}

/// An element's rectangle by its own area, inside `parent`.
fn place(element: &Element, node: &Node, parent: Px, scale: f32) -> Px {
    let area = &element.area;
    let (x, y) = (area.x.px(parent.w, scale), area.y.px(parent.h, scale));
    let own = natural(node);
    Px {
        x: parent.x + x,
        y: parent.y + y,
        w: area
            .w
            .map(|w| w.px(parent.w, scale))
            .or(own.map(|n| n.0))
            .unwrap_or(parent.w - x),
        h: area
            .h
            .map(|h| h.px(parent.h, scale))
            .or(own.map(|n| n.1))
            .unwrap_or(parent.h - y),
    }
}

fn layout(element: &Element, node: &mut Node, rect: Px, scale: f32) {
    node.rect = rect;
    let Kind::Group(group) = &element.kind else {
        return;
    };
    let pad = group.padding * scale;
    let inner = Px {
        x: rect.x + pad,
        y: rect.y + pad,
        w: (rect.w - 2.0 * pad).max(0.0),
        h: (rect.h - 2.0 * pad).max(0.0),
    };
    let gap = group.gap * scale;
    let count = group.children.len();
    match group.layout {
        Layout::Absolute => {
            for (child, node) in group.children.iter().zip(&mut node.children) {
                let rect = place(child, node, inner, scale);
                layout(child, node, rect, scale);
            }
        }
        Layout::Row | Layout::Column => {
            let row = group.layout == Layout::Row;
            let (along, across) = if row {
                (inner.w, inner.h)
            } else {
                (inner.h, inner.w)
            };
            // A child's size along the line, if it has one of its own.
            let own = |child: &Element, node: &Node| {
                let (length, natural) = if row {
                    (child.area.w, natural(node).map(|n| n.0))
                } else {
                    (child.area.h, natural(node).map(|n| n.1))
                };
                length.map(|l| l.px(along, scale)).or(natural)
            };
            let sized: Vec<Option<f32>> = group
                .children
                .iter()
                .zip(&node.children)
                .map(|(child, node)| own(child, node))
                .collect();
            let taken: f32 = sized.iter().flatten().sum();
            let sharing = sized.iter().filter(|s| s.is_none()).count();
            let gaps = gap * count.saturating_sub(1) as f32;
            let share = ((along - taken - gaps) / sharing.max(1) as f32).max(0.0);
            let mut at = 0.0;
            for ((child, node), sized) in group.children.iter().zip(&mut node.children).zip(sized) {
                let length = sized.unwrap_or(share);
                let breadth = if row { child.area.h } else { child.area.w }
                    .map_or(across, |l| l.px(across, scale));
                let off = (across - breadth) / 2.0;
                let rect = if row {
                    Px {
                        x: inner.x + at,
                        y: inner.y + off,
                        w: length,
                        h: breadth,
                    }
                } else {
                    Px {
                        x: inner.x + off,
                        y: inner.y + at,
                        w: breadth,
                        h: length,
                    }
                };
                layout(child, node, rect, scale);
                at += length + gap;
            }
        }
        Layout::Grid { columns } => {
            let columns = columns.max(1) as usize;
            let rows = count.div_ceil(columns).max(1);
            let w = ((inner.w - gap * (columns - 1) as f32) / columns as f32).max(0.0);
            let h = ((inner.h - gap * (rows - 1) as f32) / rows as f32).max(0.0);
            for (i, (child, node)) in group.children.iter().zip(&mut node.children).enumerate() {
                let rect = Px {
                    x: inner.x + (i % columns) as f32 * (w + gap),
                    y: inner.y + (i / columns) as f32 * (h + gap),
                    w,
                    h,
                };
                layout(child, node, rect, scale);
            }
        }
    }
}

fn paint(
    element: &Element,
    node: &mut Node,
    fonts: &mut Fonts,
    frame: &Frame<'_>,
    pixmap: &mut Pixmap,
) {
    let rect = node.rect;
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    let value = |bind: &Option<Key>| bind.as_deref().and_then(frame.values);
    match &element.kind {
        Kind::Text(text) => {
            if let Some(state) = node.text.as_mut() {
                paint_text(text, state, rect, fonts, frame, pixmap);
            }
        }
        Kind::Bar(bar) => paint_bar(bar, value(&bar.bind), rect, frame, pixmap),
        Kind::Arc(arc) => paint_arc(arc, value(&arc.bind), rect, frame, pixmap),
        Kind::Graph(graph) => paint_graph(graph, value(&graph.bind), rect, frame, pixmap),
        Kind::Histogram(histogram) => {
            paint_histogram(histogram, value(&histogram.bind), rect, frame, pixmap);
        }
        Kind::Image(image) => {
            if let Some(Value::Image(picture)) = value(&image.bind) {
                paint_image(image, &picture, &mut node.tinted, rect, frame, pixmap);
            }
        }
        Kind::Group(group) => {
            for (child, node) in group.children.iter().zip(&mut node.children) {
                paint(child, node, fonts, frame, pixmap);
            }
        }
    }
}

/// The number thresholds compare: a percent's 0–1, or a number as it is.
fn level(value: &Option<Value>) -> Option<f32> {
    match value {
        Some(Value::Percent(p)) if p.is_finite() => Some(*p),
        Some(Value::Number(n)) if n.is_finite() => Some(*n as f32),
        _ => None,
    }
}

/// How full a meter is, 0–1: a percent as it is, a number between `min`
/// and `max`. `None` when there is nothing to show.
fn fraction(value: &Option<Value>, min: f64, max: f64) -> Option<f32> {
    let part = match value {
        Some(Value::Percent(p)) if p.is_finite() => f64::from(*p),
        Some(Value::Number(n)) if n.is_finite() && max > min => (n - min) / (max - min),
        _ => return None,
    };
    Some(part.clamp(0.0, 1.0) as f32)
}

fn solid(color: tiny_skia::Color) -> Paint<'static> {
    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    paint.set_color(color);
    paint
}

fn paint_text(
    text: &Text,
    state: &mut TextState,
    rect: Px,
    fonts: &mut Fonts,
    frame: &Frame<'_>,
    pixmap: &mut Pixmap,
) {
    let Some(line) = state.line.as_mut() else {
        return;
    };
    if state.natural.0 > rect.w + 0.5 {
        if state.fitted != Some(rect.w) {
            state.drawn_width = cut_to_fit(fonts, line, &state.full, rect.w);
            state.fitted = Some(rect.w);
        }
    } else if state.fitted.take().is_some() {
        fonts.set(line, &state.full);
        state.drawn_width = state.natural.0;
    }
    let x = rect.x
        + match text.align {
            Align::Start => 0.0,
            Align::Center => (rect.w - state.drawn_width) / 2.0,
            Align::End => rect.w - state.drawn_width,
        };
    let y = rect.y + (rect.h - state.natural.1) / 2.0;
    let token = if state.complete {
        let own = text.bind.as_deref().and_then(frame.values);
        level(&own).map_or(text.color, |v| text.thresholds.token(v, text.color))
    } else {
        Token::TextDim
    };
    let clip = (
        rect.x.floor() as i32,
        rect.y.floor() as i32,
        (rect.x + rect.w).ceil() as i32,
        (rect.y + rect.h).ceil() as i32,
    );
    fonts.draw_within(
        line,
        pixmap,
        x.round() as i32,
        y.round() as i32,
        frame.theme.color(token),
        clip,
    );
}

/// Leaves in `line` the longest start of `full` that fits `width` with an
/// ellipsis after it, and returns its width.
fn cut_to_fit(fonts: &mut Fonts, line: &mut Line, full: &str, width: f32) -> f32 {
    let ends: Vec<usize> = full.char_indices().map(|(i, _)| i).collect();
    let mut cut = String::with_capacity(full.len() + 3);
    let mut try_len = |fonts: &mut Fonts, line: &mut Line, chars: usize| {
        cut.clear();
        cut.push_str(full[..ends.get(chars).copied().unwrap_or(full.len())].trim_end());
        cut.push('\u{2026}');
        fonts.set(line, &cut);
        fonts.measure(line).0
    };
    // The most characters that fit, by halving.
    let (mut fits, mut too_many) = (0, ends.len());
    while fits + 1 < too_many {
        let middle = (fits + too_many) / 2;
        if try_len(fonts, line, middle) <= width {
            fits = middle;
        } else {
            too_many = middle;
        }
    }
    try_len(fonts, line, fits)
}

fn paint_bar(bar: &Bar, value: Option<Value>, rect: Px, frame: &Frame<'_>, pixmap: &mut Pixmap) {
    let radius = bar
        .radius
        .map_or(f32::MAX, |r| r * frame.scale)
        .min(rect.w / 2.0)
        .min(rect.h / 2.0);
    if let Some(track) = rounded_rect(rect.x, rect.y, rect.w, rect.h, radius) {
        pixmap.fill_path(
            &track,
            &solid(frame.theme.color(Token::PanelLine)),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    let Some(part) = fraction(&value, bar.min, bar.max) else {
        return;
    };
    let fill = match bar.direction {
        Direction::Right => Px {
            w: rect.w * part,
            ..rect
        },
        Direction::Left => Px {
            x: rect.x + rect.w * (1.0 - part),
            w: rect.w * part,
            ..rect
        },
        Direction::Down => Px {
            h: rect.h * part,
            ..rect
        },
        Direction::Up => Px {
            y: rect.y + rect.h * (1.0 - part),
            h: rect.h * part,
            ..rect
        },
    };
    if fill.w < 0.5 || fill.h < 0.5 {
        return;
    }
    let token = level(&value).map_or(bar.color, |v| bar.thresholds.token(v, bar.color));
    if let Some(path) = rounded_rect(fill.x, fill.y, fill.w, fill.h, radius) {
        pixmap.fill_path(
            &path,
            &solid(frame.theme.color(token)),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}

/// Adds the arc from `from` to `to` (degrees, clockwise from three
/// o'clock) of the circle at (`cx`, `cy`) as its own piece of the path.
fn push_arc(path: &mut PathBuilder, cx: f32, cy: f32, r: f32, from: f32, to: f32) {
    // A cubic follows a circle closely over a quarter turn or less.
    let pieces = ((to - from).abs() / 90.0).ceil().max(1.0) as usize;
    let step = (to - from).to_radians() / pieces as f32;
    let handle = 4.0 / 3.0 * (step / 4.0).tan() * r;
    let mut angle = from.to_radians();
    path.move_to(cx + r * angle.cos(), cy + r * angle.sin());
    for _ in 0..pieces {
        let next = angle + step;
        let (s0, c0) = angle.sin_cos();
        let (s1, c1) = next.sin_cos();
        path.cubic_to(
            cx + r * c0 - handle * s0,
            cy + r * s0 + handle * c0,
            cx + r * c1 + handle * s1,
            cy + r * s1 - handle * c1,
            cx + r * c1,
            cy + r * s1,
        );
        angle = next;
    }
}

fn paint_arc(
    arc: &ArcMeter,
    value: Option<Value>,
    rect: Px,
    frame: &Frame<'_>,
    pixmap: &mut Pixmap,
) {
    let thickness = (arc.thickness * frame.scale).min(rect.w.min(rect.h) / 2.0);
    let r = rect.w.min(rect.h) / 2.0 - thickness / 2.0;
    if r <= 0.0 || thickness <= 0.0 {
        return;
    }
    let (cx, cy) = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
    let sweep = arc.sweep.clamp(-360.0, 360.0);
    let part = fraction(&value, arc.min, arc.max);
    let (mut lit, mut unlit) = (PathBuilder::new(), PathBuilder::new());
    if arc.segments == 0 {
        push_arc(
            &mut unlit,
            cx,
            cy,
            r,
            arc.start_angle,
            arc.start_angle + sweep,
        );
        if let Some(part) = part.filter(|p| *p > 0.0) {
            push_arc(
                &mut lit,
                cx,
                cy,
                r,
                arc.start_angle,
                arc.start_angle + sweep * part,
            );
        }
    } else {
        let step = sweep / arc.segments as f32;
        let on = part.map_or(0, |p| (p * arc.segments as f32).round() as u32);
        for i in 0..arc.segments {
            // A quarter of each step is the gap, half of it at either end.
            let from = arc.start_angle + step * (i as f32 + 0.125);
            let path = if i < on { &mut lit } else { &mut unlit };
            push_arc(path, cx, cy, r, from, from + step * 0.75);
        }
    }
    let stroke = Stroke {
        width: thickness,
        line_cap: LineCap::Butt,
        ..Stroke::default()
    };
    let token = level(&value).map_or(arc.color, |v| arc.thresholds.token(v, arc.color));
    for (path, token) in [(unlit, Token::PanelLine), (lit, token)] {
        if let Some(path) = path.finish() {
            pixmap.stroke_path(
                &path,
                &solid(frame.theme.color(token)),
                &stroke,
                Transform::identity(),
                None,
            );
        }
    }
}

/// The samples as parts of the range, 0–1; empty when there is no series.
fn normalized<'a>(
    value: &'a Option<Value>,
    min: Option<f32>,
    max: Option<f32>,
) -> impl Iterator<Item = f32> + Clone + 'a {
    let samples: &[f32] = match value {
        Some(Value::Series(series)) => series,
        _ => &[],
    };
    let largest = samples
        .iter()
        .copied()
        .filter(|v| v.is_finite())
        .fold(0.0, f32::max);
    let min = min.unwrap_or(0.0);
    let max = max.unwrap_or(if largest <= 1.0 { 1.0 } else { largest });
    let range = if max > min { max - min } else { 1.0 };
    samples.iter().map(move |v| {
        if v.is_finite() {
            ((v - min) / range).clamp(0.0, 1.0)
        } else {
            0.0
        }
    })
}

fn paint_graph(
    graph: &Graph,
    value: Option<Value>,
    rect: Px,
    frame: &Frame<'_>,
    pixmap: &mut Pixmap,
) {
    let stroke_width = graph.stroke * frame.scale;
    // Round joins: a mitred peak would reach outside the area.
    let stroke = Stroke {
        width: stroke_width,
        line_join: LineJoin::Round,
        ..Stroke::default()
    };
    // The line's own width stays inside the area.
    let inset = stroke_width / 2.0;
    let (left, right) = (rect.x + inset, rect.x + rect.w - inset);
    let (top, bottom) = (rect.y + inset, rect.y + rect.h - inset);
    let samples = normalized(&value, graph.min, graph.max);
    let count = samples.clone().count();
    if count < 2 || right <= left || bottom <= top {
        // Nothing to draw a line through: where it would stand.
        let mut base = PathBuilder::new();
        base.move_to(rect.x, bottom);
        base.line_to(rect.x + rect.w, bottom);
        if let Some(base) = base.finish() {
            pixmap.stroke_path(
                &base,
                &solid(frame.theme.color(Token::PanelLine)),
                &stroke,
                Transform::identity(),
                None,
            );
        }
        return;
    }
    let step = (right - left) / (count - 1) as f32;
    let mut line = PathBuilder::new();
    for (i, part) in samples.enumerate() {
        let (x, y) = (left + step * i as f32, bottom - (bottom - top) * part);
        if i == 0 {
            line.move_to(x, y);
        } else {
            line.line_to(x, y);
        }
    }
    let color = frame.theme.color(graph.color);
    if graph.style == GraphStyle::Area {
        let mut area = line.clone();
        area.line_to(right, rect.y + rect.h);
        area.line_to(left, rect.y + rect.h);
        area.close();
        let mut faint = color;
        faint.set_alpha(color.alpha() * 0.25);
        if let Some(area) = area.finish() {
            pixmap.fill_path(
                &area,
                &solid(faint),
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }
    if let Some(line) = line.finish() {
        pixmap.stroke_path(&line, &solid(color), &stroke, Transform::identity(), None);
    }
}

fn paint_histogram(
    histogram: &Histogram,
    value: Option<Value>,
    rect: Px,
    frame: &Frame<'_>,
    pixmap: &mut Pixmap,
) {
    let samples = normalized(&value, histogram.min, histogram.max);
    let count = samples.clone().count();
    if count == 0 {
        let line = frame.scale.max(1.0);
        if let Some(base) = Rect::from_xywh(rect.x, rect.y + rect.h - line, rect.w, line) {
            pixmap.fill_rect(
                base,
                &solid(frame.theme.color(Token::PanelLine)),
                Transform::identity(),
                None,
            );
        }
        return;
    }
    let gap = histogram.gap * frame.scale;
    // No bar is thinner than one DIP: with too many samples for that, the
    // newest are shown.
    let thinnest = frame.scale.max(1.0);
    let fitting = (((rect.w + gap) / (thinnest + gap)).floor() as usize).max(1);
    let shown = count.min(fitting);
    let step = (rect.w + gap) / shown as f32;
    // On whole pixels, so every bar has sharp sides.
    let width = (step - gap).round().max(1.0);
    let mut bars = PathBuilder::new();
    for (i, part) in samples.skip(count - shown).enumerate() {
        let height = rect.h * part;
        // The newest bar ends at the right edge.
        let x = (rect.x + rect.w - (shown - i) as f32 * step + gap).round();
        if let Some(bar) = Rect::from_xywh(x, rect.y + rect.h - height, width, height) {
            bars.push_rect(bar);
        }
    }
    if let Some(bars) = bars.finish() {
        pixmap.fill_path(
            &bars,
            &solid(frame.theme.color(histogram.color)),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}

fn paint_image(
    image: &Image,
    picture: &Arc<ImageRef>,
    tinted: &mut Option<Tinted>,
    rect: Px,
    frame: &Frame<'_>,
    pixmap: &mut Pixmap,
) {
    let (iw, ih) = (picture.width() as f32, picture.height() as f32);
    let (sx, sy) = (rect.w / iw, rect.h / ih);
    let (sx, sy) = match image.fit {
        Fit::Contain => (sx.min(sy), sx.min(sy)),
        Fit::Cover => (sx.max(sy), sx.max(sy)),
        Fit::Stretch => (sx, sy),
    };
    let (w, h) = (iw * sx, ih * sy);
    let (x, y) = (rect.x + (rect.w - w) / 2.0, rect.y + (rect.h - h) / 2.0);
    let source = match image.tint {
        Some(token) => {
            let color = frame.theme.color(token).to_color_u8();
            let color = [color.red(), color.green(), color.blue(), color.alpha()];
            let fresh = tinted
                .as_ref()
                .is_some_and(|t| Arc::ptr_eq(&t.of, picture) && t.color == color);
            if !fresh {
                *tinted = tint(picture, color);
            }
            match tinted {
                Some(tinted) => tinted.pixmap.as_ref(),
                None => return,
            }
        }
        None => match PixmapRef::from_bytes(picture.rgba(), picture.width(), picture.height()) {
            Some(source) => source,
            None => return,
        },
    };
    // Only the part inside the element's area is drawn.
    let Some(shown) = Rect::from_ltrb(
        x.max(rect.x),
        y.max(rect.y),
        (x + w).min(rect.x + rect.w),
        (y + h).min(rect.y + rect.h),
    ) else {
        return;
    };
    let paint = Paint {
        shader: Pattern::new(
            source,
            SpreadMode::Pad,
            FilterQuality::Bilinear,
            1.0,
            Transform::from_row(sx, 0.0, 0.0, sy, x, y),
        ),
        anti_alias: true,
        ..Paint::default()
    };
    pixmap.fill_rect(shown, &paint, Transform::identity(), None);
}

/// `picture`'s shape in one colour: each pixel is the colour at the
/// picture's alpha.
fn tint(picture: &Arc<ImageRef>, color: [u8; 4]) -> Option<Tinted> {
    let mut pixmap = Pixmap::new(picture.width(), picture.height())?;
    let (to, _) = pixmap.data_mut().as_chunks_mut::<4>();
    let (from, _) = picture.rgba().as_chunks::<4>();
    for (to, from) in to.iter_mut().zip(from) {
        let alpha = u32::from(from[3]) * u32::from(color[3]) / 255;
        for channel in 0..3 {
            to[channel] = (u32::from(color[channel]) * alpha / 255) as u8;
        }
        to[3] = alpha as u8;
    }
    Some(Tinted {
        of: Arc::clone(picture),
        color,
        pixmap,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tiny_skia::Color;

    const W: u32 = 120;
    const H: u32 = 60;

    fn key(name: &str) -> Option<Key> {
        Some(Key::from(name))
    }

    /// Draws `root` at scale 1 on a clear 120×60 pixmap with `values`.
    fn draw(root: Element, values: &[(&str, Value)]) -> Pixmap {
        let mut fonts = Fonts::bundled();
        let mut scene = Scene::new(root, &mut fonts, &UserFonts::default());
        draw_scene(&mut scene, &mut fonts, values)
    }

    fn draw_scene(scene: &mut Scene, fonts: &mut Fonts, values: &[(&str, Value)]) -> Pixmap {
        let theme = Theme::nova();
        let locale = Locale::fallback();
        let lookup = |key: &str| {
            values
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| v.clone())
        };
        let mut pixmap = Pixmap::new(W, H).unwrap();
        scene.draw(
            fonts,
            &Frame {
                theme: &theme,
                locale: &locale,
                values: &lookup,
                scale: 1.0,
            },
            &mut pixmap,
        );
        pixmap
    }

    /// How many pixels are (nearly) the colour of `token`.
    fn count(pixmap: &Pixmap, token: Token) -> usize {
        let c = Theme::nova().color(token).to_color_u8();
        pixmap
            .pixels()
            .iter()
            .filter(|p| {
                p.alpha() > 250
                    && p.red().abs_diff(c.red()) < 4
                    && p.green().abs_diff(c.green()) < 4
                    && p.blue().abs_diff(c.blue()) < 4
            })
            .count()
    }

    /// The box of every pixel that isn't clear: left, top, right, bottom.
    fn bounds(pixmap: &Pixmap) -> Option<(u32, u32, u32, u32)> {
        let mut found: Option<(u32, u32, u32, u32)> = None;
        for (i, p) in pixmap.pixels().iter().enumerate() {
            if p.alpha() > 0 {
                let (x, y) = (i as u32 % pixmap.width(), i as u32 / pixmap.width());
                let b = found.get_or_insert((x, y, x + 1, y + 1));
                *b = (b.0.min(x), b.1.min(y), b.2.max(x + 1), b.3.max(y + 1));
            }
        }
        found
    }

    fn dip(x: f32, y: f32, w: f32, h: f32) -> Area {
        Area::new(
            Length::Dip(x),
            Length::Dip(y),
            Length::Dip(w),
            Length::Dip(h),
        )
    }

    fn bar(direction: Direction) -> Element {
        Element::new(Kind::Bar(Bar {
            bind: key("v"),
            direction,
            radius: Some(0.0),
            ..Bar::default()
        }))
        .at(dip(10.0, 20.0, 100.0, 10.0))
    }

    #[test]
    fn a_bar_fills_its_value_s_part_of_the_track() {
        let quarter = draw(bar(Direction::Right), &[("v", Value::Percent(0.25))]);
        assert_eq!(count(&quarter, Token::Accent), 25 * 10);
        assert_eq!(count(&quarter, Token::PanelLine), 75 * 10);
        assert_eq!(bounds(&quarter), Some((10, 20, 110, 30)));
        // Past the ends it is empty or full, never outside the track.
        let over = draw(bar(Direction::Right), &[("v", Value::Number(7.0))]);
        assert_eq!(count(&over, Token::Accent), 100 * 10);
        assert_eq!(bounds(&over), Some((10, 20, 110, 30)));
        let under = draw(bar(Direction::Right), &[("v", Value::Number(-3.0))]);
        assert_eq!(count(&under, Token::Accent), 0);
    }

    #[test]
    fn a_bar_grows_the_way_its_direction_says() {
        let accent_box = |direction| {
            let pixmap = draw(bar(direction), &[("v", Value::Percent(0.5))]);
            let c = Theme::nova().color(Token::Accent).to_color_u8();
            let xs: Vec<u32> = pixmap
                .pixels()
                .iter()
                .enumerate()
                .filter(|(_, p)| p.red() == c.red() && p.green() == c.green() && p.alpha() == 255)
                .map(|(i, _)| i as u32 % W)
                .collect();
            (*xs.iter().min().unwrap(), *xs.iter().max().unwrap())
        };
        assert_eq!(accent_box(Direction::Right), (10, 59));
        assert_eq!(accent_box(Direction::Left), (60, 109));
        // Up and down fill across the whole width.
        assert_eq!(accent_box(Direction::Up), (10, 109));
    }

    #[test]
    fn a_number_fills_between_its_min_and_max() {
        let root = Element::new(Kind::Bar(Bar {
            bind: key("v"),
            min: 20.0,
            max: 120.0,
            radius: Some(0.0),
            ..Bar::default()
        }))
        .at(dip(10.0, 20.0, 100.0, 10.0));
        let pixmap = draw(root, &[("v", Value::Number(50.0))]);
        assert_eq!(count(&pixmap, Token::Accent), 30 * 10);
    }

    #[test]
    fn a_meter_with_no_value_is_its_track_alone() {
        for value in [
            None,
            Some(Value::Unavailable(Arc::from("no sensor"))),
            Some(Value::Text(Arc::from("not a number"))),
        ] {
            let values: Vec<(&str, Value)> = value.into_iter().map(|v| ("v", v)).collect();
            let pixmap = draw(bar(Direction::Right), &values);
            assert_eq!(count(&pixmap, Token::Accent), 0);
            assert_eq!(count(&pixmap, Token::PanelLine), 100 * 10);
            let ring = Element::new(Kind::Arc(ArcMeter {
                bind: key("v"),
                ..ArcMeter::default()
            }));
            let pixmap = draw(ring, &values);
            assert_eq!(count(&pixmap, Token::Accent), 0);
            assert!(count(&pixmap, Token::PanelLine) > 300);
        }
    }

    #[test]
    fn thresholds_change_the_colour_of_a_meter_and_a_text() {
        let thresholds = Thresholds {
            warn_at: Some(0.75),
            crit_at: Some(0.9),
        };
        for (value, token) in [
            (0.5, Token::Accent),
            (0.8, Token::Warn),
            (0.95, Token::Crit),
        ] {
            let root = Element::new(Kind::Bar(Bar {
                bind: key("v"),
                thresholds,
                ..Bar::default()
            }));
            let pixmap = draw(root, &[("v", Value::Percent(value))]);
            assert!(count(&pixmap, token) > 500, "{token:?}");
            for other in [Token::Accent, Token::Warn, Token::Crit] {
                assert!(other == token || count(&pixmap, other) == 0, "{other:?}");
            }
            let mut text = Text::new("{:.0}%").unwrap();
            text.bind = key("v");
            text.color = Token::Accent;
            text.thresholds = thresholds;
            text.size = 30.0;
            let pixmap = draw(
                Element::new(Kind::Text(text)),
                &[("v", Value::Percent(value))],
            );
            assert!(count(&pixmap, token) > 50, "{token:?}");
        }
    }

    #[test]
    fn a_ring_lights_its_value_s_part_and_whole_segments() {
        let ring = |segments, value| {
            let root = Element::new(Kind::Arc(ArcMeter {
                bind: key("v"),
                segments,
                start_angle: 0.0,
                sweep: 360.0,
                ..ArcMeter::default()
            }));
            let pixmap = draw(root, &[("v", Value::Percent(value))]);
            (
                count(&pixmap, Token::Accent),
                count(&pixmap, Token::PanelLine),
            )
        };
        let (lit, unlit) = ring(0, 0.25);
        // A quarter of the ring, give or take the antialiased ends.
        let part = lit as f32 / (lit + unlit) as f32;
        assert!((part - 0.25).abs() < 0.03, "{part}");
        assert_eq!(ring(0, 0.0).0, 0);
        assert_eq!(ring(0, 1.0).1, 0);
        // Ten segments: 0.26 and 0.34 both light three.
        let three = ring(10, 0.26);
        assert_eq!(ring(10, 0.34), three);
        assert!(ring(10, 0.36).0 > three.0);
        // The gaps: a segmented ring inks less than a solid one.
        assert!(three.0 + three.1 < lit + unlit);
    }

    #[test]
    fn a_ring_stays_inside_its_area() {
        let root = Element::new(Kind::Group(Group {
            children: vec![
                Element::new(Kind::Arc(ArcMeter {
                    bind: key("v"),
                    ..ArcMeter::default()
                }))
                .at(dip(30.0, 5.0, 60.0, 50.0)),
            ],
            ..Group::default()
        }));
        let pixmap = draw(root, &[("v", Value::Percent(1.0))]);
        let (l, t, r, b) = bounds(&pixmap).unwrap();
        // 50 across, centred in 60 by 50.
        assert!(l >= 35 && r <= 85 && t >= 5 && b <= 55, "{l} {t} {r} {b}");
        assert!(r - l >= 48);
    }

    fn series(values: &[f32]) -> Value {
        Value::Series(Arc::from(values))
    }

    #[test]
    fn a_graph_draws_its_history_from_left_to_right_inside_its_area() {
        let graph = |style| {
            Element::new(Kind::Graph(Graph {
                bind: key("h"),
                style,
                ..Graph::default()
            }))
            .at(dip(10.0, 10.0, 100.0, 40.0))
        };
        // Low at the left, high at the right.
        let rising = draw(
            graph(GraphStyle::Line),
            &[("h", series(&[0.0, 0.0, 1.0, 1.0]))],
        );
        let (l, t, r, b) = bounds(&rising).unwrap();
        assert!(l >= 10 && t >= 10 && r <= 110 && b <= 50, "{l} {t} {r} {b}");
        let inked = |pixmap: &Pixmap, x: u32, y: u32| pixmap.pixel(x, y).unwrap().alpha() > 100;
        assert!(inked(&rising, 20, 49) && !inked(&rising, 20, 11));
        assert!(inked(&rising, 100, 10) && !inked(&rising, 100, 48));
        // An area also fills under the line, more faintly.
        let area = draw(
            graph(GraphStyle::Area),
            &[("h", series(&[0.0, 0.0, 1.0, 1.0]))],
        );
        let filled = area.pixel(100, 40).unwrap().alpha();
        assert!(filled > 20 && filled < 120, "{filled}");
        assert_eq!(rising.pixel(100, 40).unwrap().alpha(), 0);
    }

    #[test]
    fn a_graph_with_no_history_is_a_base_line() {
        let graph = Element::new(Kind::Graph(Graph {
            bind: key("h"),
            ..Graph::default()
        }))
        .at(dip(10.0, 10.0, 100.0, 40.0));
        for values in [vec![], vec![("h", series(&[0.4]))]] {
            let pixmap = draw(graph.clone(), &values);
            assert_eq!(count(&pixmap, Token::AccentAlt), 0);
            let (_, t, _, b) = bounds(&pixmap).unwrap();
            assert!(t >= 47 && b <= 50, "{t} {b}");
        }
    }

    #[test]
    fn a_series_within_one_is_drawn_against_one_and_a_larger_one_against_its_peak() {
        let histogram = Element::new(Kind::Histogram(Histogram {
            bind: key("h"),
            gap: 0.0,
            ..Histogram::default()
        }))
        .at(dip(10.0, 10.0, 100.0, 40.0));
        // Two bars of 50 by 40 at most.
        let half = draw(histogram.clone(), &[("h", series(&[0.5, 0.25]))]);
        assert_eq!(count(&half, Token::AccentAlt), 50 * 20 + 50 * 10);
        let peak = draw(histogram, &[("h", series(&[200.0, 100.0]))]);
        assert_eq!(count(&peak, Token::AccentAlt), 50 * 40 + 50 * 20);
    }

    #[test]
    fn a_histogram_with_more_samples_than_fit_shows_the_newest() {
        let histogram = Element::new(Kind::Histogram(Histogram {
            bind: key("h"),
            gap: 1.0,
            ..Histogram::default()
        }))
        .at(dip(10.0, 10.0, 100.0, 40.0));
        // 300 samples, the last 20 full and the rest empty: 50 bars of one
        // pixel fit, so 20 full bars are seen at the right.
        let mut samples = vec![0.0; 280];
        samples.extend([1.0; 20]);
        let pixmap = draw(histogram, &[("h", series(&samples))]);
        assert_eq!(count(&pixmap, Token::AccentAlt), 20 * 40);
        let (l, _, r, _) = bounds(&pixmap).unwrap();
        assert_eq!((l, r), (71, 110));
    }

    fn picture(width: u32, height: u32, rgba: [u8; 4]) -> Value {
        let pixels: Vec<u8> = rgba.repeat((width * height) as usize);
        Value::Image(Arc::new(
            ImageRef::new(width, height, Arc::from(pixels)).unwrap(),
        ))
    }

    fn image(fit: Fit, tint: Option<Token>) -> Element {
        Element::new(Kind::Image(Image {
            bind: key("i"),
            fit,
            tint,
        }))
        .at(dip(10.0, 10.0, 100.0, 40.0))
    }

    #[test]
    fn an_image_is_fitted_into_its_area() {
        // A square picture in a 100 by 40 area.
        let red = picture(8, 8, [255, 0, 0, 255]);
        let boxed = |fit| bounds(&draw(image(fit, None), &[("i", red.clone())]));
        assert_eq!(boxed(Fit::Contain), Some((40, 10, 80, 50)));
        assert_eq!(boxed(Fit::Cover), Some((10, 10, 110, 50)));
        assert_eq!(boxed(Fit::Stretch), Some((10, 10, 110, 50)));
        let pixmap = draw(image(Fit::Contain, None), &[("i", red)]);
        let p = pixmap.pixel(60, 30).unwrap();
        assert_eq!((p.red(), p.green(), p.blue(), p.alpha()), (255, 0, 0, 255));
        // No picture, nothing drawn.
        assert_eq!(bounds(&draw(image(Fit::Contain, None), &[])), None);
    }

    #[test]
    fn a_tinted_image_keeps_its_shape_and_takes_the_token_s_colour() {
        let red = picture(8, 8, [255, 0, 0, 255]);
        let pixmap = draw(image(Fit::Contain, Some(Token::Accent)), &[("i", red)]);
        assert_eq!(count(&pixmap, Token::Accent), 40 * 40);
        // A half-clear picture stays half clear.
        let faint = picture(8, 8, [128, 0, 0, 128]);
        let pixmap = draw(image(Fit::Contain, Some(Token::Accent)), &[("i", faint)]);
        let alpha = pixmap.pixel(60, 30).unwrap().alpha();
        assert!((126..=130).contains(&alpha), "{alpha}");
    }

    fn label(format: &str, size: f32) -> Text {
        let mut text = Text::new(format).unwrap();
        text.size = size;
        text.role = Role::WidgetMono;
        text
    }

    #[test]
    fn a_text_is_placed_by_its_alignment() {
        let at = |align| {
            let mut text = label("abc", 16.0);
            text.align = align;
            let root = Element::new(Kind::Text(text)).at(dip(10.0, 10.0, 100.0, 40.0));
            bounds(&draw(root, &[])).unwrap()
        };
        let (start, center, end) = (at(Align::Start), at(Align::Center), at(Align::End));
        assert!(start.0 >= 10 && start.0 < 14, "{start:?}");
        assert!(end.2 <= 110 && end.2 > 106, "{end:?}");
        let middle = (center.0 + center.2) / 2;
        assert!((58..=62).contains(&middle), "{center:?}");
        // Centred from top to bottom whatever the alignment.
        let middle = (start.1 + start.3) / 2;
        assert!((26..=34).contains(&middle), "{start:?}");
    }

    #[test]
    fn a_text_too_long_for_its_width_is_cut_with_an_ellipsis_inside_it() {
        let mut fonts = Fonts::bundled();
        let mut text = label("{}", 16.0);
        text.bind = key("t");
        let long = Element::new(Kind::Text(text)).at(dip(10.0, 10.0, 60.0, 40.0));
        let mut scene = Scene::new(long, &mut fonts, &UserFonts::default());
        let text = |s: &str| [("t", Value::Text(Arc::from(s)))];
        let pixmap = draw_scene(&mut scene, &mut fonts, &text("a very long file name.txt"));
        let (l, _, r, _) = bounds(&pixmap).unwrap();
        assert!(l >= 10 && r <= 70, "{l} {r}");
        // Most of the width is used: it was cut, not dropped.
        assert!(r >= 55, "{r}");
        let state = scene.node.text.as_ref().unwrap();
        assert!(state.fitted.is_some());
        // A text that fits again is whole again.
        let pixmap = draw_scene(&mut scene, &mut fonts, &text("ok"));
        assert!(scene.node.text.as_ref().unwrap().fitted.is_none());
        assert!(bounds(&pixmap).unwrap().2 < 40);
    }

    #[test]
    fn a_text_with_no_value_shows_dashes_in_the_dim_colour() {
        let mut text = label("{:.0}%", 30.0);
        text.bind = key("v");
        text.color = Token::Accent;
        let root = Element::new(Kind::Text(text));
        let missing = draw(root.clone(), &[]);
        assert!(count(&missing, Token::TextDim) > 30);
        assert_eq!(count(&missing, Token::Accent), 0);
        let unavailable = draw(root.clone(), &[("v", Value::Unavailable(Arc::from("off")))]);
        assert_eq!(unavailable.data(), missing.data());
        let there = draw(root, &[("v", Value::Percent(0.5))]);
        assert_eq!(count(&there, Token::TextDim), 0);
    }

    #[test]
    fn a_text_is_shaped_again_only_when_its_string_changes() {
        let mut fonts = Fonts::bundled();
        let mut text = label("{:.0}%", 16.0);
        text.bind = key("v");
        let mut scene = Scene::new(
            Element::new(Kind::Text(text)),
            &mut fonts,
            &UserFonts::default(),
        );
        let first = draw_scene(&mut scene, &mut fonts, &[("v", Value::Percent(0.501))]);
        let shaped = fonts.shapes();
        // 50.1 % and 50.4 % are both "50%".
        let same = draw_scene(&mut scene, &mut fonts, &[("v", Value::Percent(0.504))]);
        assert_eq!(fonts.shapes(), shaped);
        assert_eq!(same.data(), first.data());
        draw_scene(&mut scene, &mut fonts, &[("v", Value::Percent(0.6))]);
        assert_eq!(fonts.shapes(), shaped + 1);
    }

    fn block(token: Token, area: Area) -> Element {
        // A full bar is a block of its colour.
        Element::new(Kind::Bar(Bar {
            bind: key("one"),
            radius: Some(0.0),
            color: token,
            ..Bar::default()
        }))
        .at(area)
    }

    fn token_box(pixmap: &Pixmap, token: Token) -> (u32, u32, u32, u32) {
        let c = Theme::nova().color(token).to_color_u8();
        let mut b = (u32::MAX, u32::MAX, 0, 0);
        for (i, p) in pixmap.pixels().iter().enumerate() {
            if p.alpha() == 255 && p.red() == c.red() && p.green() == c.green() {
                let (x, y) = (i as u32 % W, i as u32 / W);
                b = (b.0.min(x), b.1.min(y), b.2.max(x + 1), b.3.max(y + 1));
            }
        }
        b
    }

    const ONE: [(&str, Value); 1] = [("one", Value::Percent(1.0))];

    #[test]
    fn an_absolute_group_places_children_by_dips_and_percent() {
        let root = Element::new(Kind::Group(Group {
            padding: 10.0,
            children: vec![
                block(Token::Accent, dip(0.0, 0.0, 20.0, 10.0)),
                block(
                    Token::Warn,
                    Area::new(
                        Length::Percent(50.0),
                        Length::Percent(50.0),
                        Length::Percent(50.0),
                        Length::Percent(50.0),
                    ),
                ),
            ],
            ..Group::default()
        }));
        let pixmap = draw(root, &ONE);
        // Inside the padding: 100 by 40 at (10, 10).
        assert_eq!(token_box(&pixmap, Token::Accent), (10, 10, 30, 20));
        assert_eq!(token_box(&pixmap, Token::Warn), (60, 30, 110, 50));
    }

    #[test]
    fn a_row_gives_sized_children_their_size_and_shares_the_rest() {
        let root = Element::new(Kind::Group(Group {
            layout: Layout::Row,
            gap: 10.0,
            children: vec![
                block(Token::Accent, Area::size(Some(Length::Dip(20.0)), None)),
                block(Token::Warn, Area::default()),
                block(Token::Crit, Area::size(None, Some(Length::Dip(20.0)))),
            ],
            ..Group::default()
        }));
        let pixmap = draw(root, &ONE);
        // 120 wide: 20, then two sharing 120 - 20 - 2 gaps = 80.
        assert_eq!(token_box(&pixmap, Token::Accent), (0, 0, 20, 60));
        assert_eq!(token_box(&pixmap, Token::Warn), (30, 0, 70, 60));
        // A height of its own is centred across the row.
        assert_eq!(token_box(&pixmap, Token::Crit), (80, 20, 120, 40));
    }

    #[test]
    fn a_column_stacks_downwards_and_a_text_takes_its_own_height() {
        let root = Element::new(Kind::Group(Group {
            layout: Layout::Column,
            children: vec![
                Element::new(Kind::Text(label("Label", 12.0))),
                block(Token::Accent, Area::default()),
            ],
            ..Group::default()
        }));
        let pixmap = draw(root, &ONE);
        let (l, t, r, b) = token_box(&pixmap, Token::Accent);
        // 12 DIP text is 15 high (line height 1.25), the bar has the rest.
        assert_eq!((l, t, r, b), (0, 15, 120, 60));
    }

    #[test]
    fn a_grid_makes_equal_cells() {
        let cell = |token| block(token, Area::default());
        let root = Element::new(Kind::Group(Group {
            layout: Layout::Grid { columns: 2 },
            gap: 20.0,
            children: vec![cell(Token::Accent), cell(Token::Warn), cell(Token::Crit)],
            ..Group::default()
        }));
        let pixmap = draw(root, &ONE);
        // Two columns of 50 and two rows of 20.
        assert_eq!(token_box(&pixmap, Token::Accent), (0, 0, 50, 20));
        assert_eq!(token_box(&pixmap, Token::Warn), (70, 0, 120, 20));
        assert_eq!(token_box(&pixmap, Token::Crit), (0, 40, 50, 60));
    }

    #[test]
    fn a_group_with_no_room_draws_nothing_and_does_not_panic() {
        let root = Element::new(Kind::Group(Group {
            layout: Layout::Row,
            padding: 500.0,
            gap: 50.0,
            children: vec![
                block(Token::Accent, Area::default()),
                Element::new(Kind::Arc(ArcMeter::default())),
                Element::new(Kind::Graph(Graph::default())),
                Element::new(Kind::Histogram(Histogram::default())),
                Element::new(Kind::Text(label("x", 12.0))),
                Element::new(Kind::Group(Group {
                    layout: Layout::Grid { columns: 0 },
                    ..Group::default()
                })),
            ],
        }));
        assert_eq!(bounds(&draw(root, &ONE)), None);
    }

    #[test]
    fn the_keys_of_a_scene_are_each_listed_once() {
        let mut text = label("{} of {mem.total:bytes}", 12.0);
        text.bind = key("mem.used");
        let root = Element::new(Kind::Group(Group {
            children: vec![
                Element::new(Kind::Text(text)),
                Element::new(Kind::Bar(Bar {
                    bind: key("mem.used"),
                    ..Bar::default()
                })),
                Element::new(Kind::Graph(Graph {
                    bind: key("cpu.history"),
                    ..Graph::default()
                })),
            ],
            ..Group::default()
        }));
        let mut fonts = Fonts::bundled();
        let scene = Scene::new(root, &mut fonts, &UserFonts::default());
        let keys: Vec<String> = scene.keys().iter().map(|k| k.to_string()).collect();
        assert_eq!(keys, ["cpu.history", "mem.total", "mem.used"]);
    }

    #[test]
    fn drawing_goes_over_what_is_there() {
        let mut fonts = Fonts::bundled();
        let mut scene = Scene::new(bar(Direction::Right), &mut fonts, &UserFonts::default());
        let theme = Theme::nova();
        let locale = Locale::fallback();
        let mut pixmap = Pixmap::new(W, H).unwrap();
        pixmap.fill(Color::WHITE);
        scene.draw(
            &mut fonts,
            &Frame {
                theme: &theme,
                locale: &locale,
                values: &|_| None,
                scale: 2.0,
            },
            &mut pixmap,
        );
        // At scale 2 the bar is at (20, 40), 200 by 20, cut by the pixmap.
        assert_eq!(pixmap.pixel(5, 5).unwrap().red(), 255);
        assert_eq!(count(&pixmap, Token::PanelLine), 100 * 20);
    }
}
