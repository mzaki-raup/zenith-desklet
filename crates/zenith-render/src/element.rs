//! Elements: what a widget is made of (docs/specs/elements.md). A
//! definition says what to draw; a [`Scene`] lays a tree of them out and
//! draws it from the theme and the values of the keys it binds, and from
//! nothing else.

use std::sync::Arc;
use std::time::Duration;

use tiny_skia::{
    FillRule, FilterQuality, LineCap, LineJoin, Paint, PathBuilder, Pattern, Pixmap, PixmapRef,
    Rect, SpreadMode, Stroke, Transform,
};
use zenith_core::config::Rgb;
use zenith_core::filler::Filler;
use zenith_core::fonts::{FontId, InstanceFonts, Role, UserFonts};
use zenith_core::format::{Format, FormatError, Locale};
use zenith_core::shape::{Flip, Raised, Shape as PanelShape};
use zenith_core::value::{ImageRef, Key, Table, Value};

use crate::hiding::Hides;
use crate::text::{Face, Fonts, Line, over};
use crate::theme::{Theme, Thresholds, Token, own_colour};

mod code;
mod dock;
mod dock_live;
mod filler;
mod folder;
mod gauge;
mod icon;
mod icon_art;
mod larger;
mod lcd;
mod lists;
mod room;
mod scenery;
mod shapes;
mod sky;
mod spread;
mod terminal;
mod ticker;
mod wireframe;

pub use code::{Code, Cursor, Motion, Playing};
pub use dock::{
    CarriedOff, Click as DockClick, Dock, DockRow, Edge, Hover as DockHover, Mark as DockMark,
    Tint as DockTint, dock_rows,
};
pub use dock_live::LetGo;
pub use folder::{FolderEntry, FolderHit, FolderView};
pub use gauge::Gauge;
pub use icon::{Glyph, Icon};
pub use larger::{LARGEST, Larger};
pub use lists::{Clicked, Column, Console, DataTable};
pub use scenery::{Scenery, Vista};
pub use shapes::{Anim, Brackets, Card, Chart, ChartStyle, Compass, Effect, Mark, MarkLine, Slice};
pub use sky::SkyLook;
pub use spread::{FolderCards, Opening, Spread};
pub use terminal::{Palette, Terminal};
pub use ticker::Ticker;
pub use wireframe::{Map, Pin, Shape, Tint, Wireframe, dusk, sun};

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
    /// Whether it is the widget's title, icon and all: a notched panel holds
    /// that in its raised part (docs/specs/panel-shapes.md §4).
    pub title: bool,
    pub kind: Kind,
}

impl Element {
    /// `kind`, filling what its parent gives it.
    pub fn new(kind: Kind) -> Self {
        Self {
            area: Area::default(),
            title: false,
            kind,
        }
    }

    pub fn at(mut self, area: Area) -> Self {
        self.area = area;
        self
    }

    pub fn titled(mut self, title: bool) -> Self {
        self.title = title;
        self
    }

    /// Every key this element and those inside it show, each once.
    pub fn keys(&self) -> Vec<Key> {
        let mut keys = Vec::new();
        collect_keys(self, &mut keys);
        keys.sort();
        keys.dedup();
        keys
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Text(Text),
    Bar(Bar),
    Arc(ArcMeter),
    Dial(Dial),
    Graph(Graph),
    Histogram(Histogram),
    Image(Image),
    Table(DataTable),
    Console(Console),
    Chart(Chart),
    Anim(Anim),
    Brackets(Brackets),
    Card(Card),
    Wireframe(Wireframe),
    /// A wireframe scene that moves (docs/specs/animation.md).
    Scenery(Scenery),
    Ticker(Ticker),
    Map(Map),
    Icon(Icon),
    Code(Code),
    Terminal(Terminal),
    Dock(Dock),
    Group(Group),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Start,
    Center,
    End,
}

/// A soft halo around an element (DESIGN §13.3). It is blurred once and
/// kept: around a label as it is, around a meter under its lit part only.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glow {
    /// How far it reaches, in DIPs.
    pub radius: f32,
    /// 0 is none, 1 the strongest.
    pub strength: f32,
}

/// How a move is spread over its time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ease {
    Linear,
    /// Fast at first, slowing into the new value.
    #[default]
    OutCubic,
}

impl Ease {
    pub fn at(self, t: f32) -> f32 {
        match self {
            Self::Linear => t,
            Self::OutCubic => 1.0 - (1.0 - t).powi(3),
        }
    }
}

/// A meter moves to a new value over `ms` instead of jumping to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Animate {
    pub ease: Ease,
    pub ms: u32,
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
    /// Only a text without fields glows: it never changes.
    pub glow: Option<Glow>,
    /// Drawn as the digits of a liquid-crystal display, at its size.
    pub lcd: bool,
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
            glow: None,
            lcd: false,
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
    pub glow: Option<Glow>,
    pub animate: Option<Animate>,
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
            glow: None,
            animate: None,
        }
    }
}

/// An analog clock face, centred in its area and as large as fits: twelve
/// hour marks, and the hands of the time it is bound to.
#[derive(Clone, Debug, PartialEq)]
pub struct Dial {
    pub bind: Option<Key>,
    /// Whether it has a second hand.
    pub seconds: bool,
    /// The hour and minute hands.
    pub hands: Token,
    /// The second hand and the pin at the centre.
    pub second: Token,
    /// The hour marks.
    pub ticks: Token,
    /// Whether it has its hour marks.
    pub marks: bool,
    /// Whether the hours are numbered, 1 to 12, inside the marks.
    pub numbers: bool,
    /// The hour numbers.
    pub numerals: Token,
}

impl Default for Dial {
    fn default() -> Self {
        Self {
            bind: None,
            seconds: true,
            hands: Token::Text,
            second: Token::AccentAlt,
            ticks: Token::TextDim,
            marks: true,
            numbers: false,
            numerals: Token::Text,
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
    /// The user's own colour, in place of `color`'s.
    pub own: Option<Rgb>,
    pub thresholds: Thresholds,
    pub glow: Option<Glow>,
    pub animate: Option<Animate>,
    /// A ring, or another way to show the value (§4.4).
    pub style: Gauge,
    /// The percent marks of a needle and a bullet.
    pub marks: bool,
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
            own: None,
            thresholds: Thresholds::default(),
            glow: None,
            animate: None,
            style: Gauge::Ring,
            marks: true,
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
    /// What is under everything; clear for nothing.
    pub background: tiny_skia::Color,
    /// The background's corner radius in DIPs. Above 0 it is a rounded
    /// panel with a frame line in `panel_line` (DESIGN §13.3); 0 fills the
    /// whole picture.
    pub radius: f32,
    /// The time since any fixed moment: what a moving meter goes by.
    pub now: Duration,
    /// Off, and a meter jumps to its value (the user's setting, or
    /// Windows' "Show animations").
    pub animations: bool,
    /// What the panel is made of in place of `background`: a picture at the
    /// widget's size ([`crate::backdrop`]), drawn in the panel's shape with
    /// its frame line, and stretched while a new one for a new size is
    /// being made. A different picture draws the static layer again.
    pub picture: Option<&'a Arc<ImageRef>>,
    /// A soft dark edge around everything drawn, for a widget with no
    /// panel (docs/specs/elements.md §4.20).
    pub halo: bool,
    /// Off, and no `anim` plays (the user's Scanline and Effects switch).
    pub effects: bool,
    /// Off, and a `wireframe` stands still where it is (the user's
    /// Spinning Shapes switch).
    pub turning: bool,
    /// Off, and a `code` shows a page at a time (the user's Scrolling Code
    /// switch).
    pub scrolling: bool,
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
    /// The font a dial's hour numbers are drawn in, if it has them.
    numerals: Option<Face>,
    children: Vec<Node>,
    /// Where and how it was last painted: what a change is told by.
    painted: Option<(Px, Shown)>,
    /// Where its part of the static layer was drawn.
    static_rect: Option<Px>,
    /// The part of its range a meter shows now, and the move it is making.
    part: Option<f32>,
    tween: Option<Tween>,
    glow: Option<GlowMask>,
    /// The font a table's or a console's text is drawn in.
    face: Option<Face>,
    /// The cells or lines it last drew, shaped.
    rows: Vec<lists::Shaped>,
    /// How a console is being looked at.
    look: lists::Look,
    /// The value an `anim` last saw (`None` before its first draw), and
    /// when the effect it is playing began.
    seen: Option<Option<Value>>,
    play: Option<Duration>,
    /// How far a wireframe has turned since it was made, in turns, and
    /// when it was last drawn turning.
    turned: f64,
    turned_at: Option<Duration>,
    /// How far a `code` has got.
    code: Option<Box<code::State>>,
    /// How far a `terminal` has got.
    terminal: Option<Box<terminal::State>>,
    /// The line or the list a `ticker` made.
    ticker: Option<Box<ticker::State>>,
    /// How a `dock` is being pointed at and moves, and its icons in another
    /// colouring.
    dock: dock_live::State,
    pictures: dock::Pictures,
    /// Where its children are in a panel that is no rectangle.
    lain: Option<room::Lain>,
}

impl Px {
    fn holds(&self, x: f32, y: f32) -> bool {
        (self.x..self.x + self.w).contains(&x) && (self.y..self.y + self.h).contains(&y)
    }
}

/// Where a dock's bar is now.
fn dock_panel(dock: &Dock, node: &Node, items: Option<&Table>, scale: f32) -> Px {
    let laid = dock.lay_out(&node.dock.kinds(dock, items), node.rect, scale);
    node.dock.poses(dock, &laid).0
}

/// Every console under `element`, with what the scene keeps for it.
fn each_console(element: &Element, node: &mut Node, f: &mut dyn FnMut(&Console, &mut Node)) {
    match &element.kind {
        Kind::Group(group) => {
            for (child, node) in group.children.iter().zip(&mut node.children) {
                each_console(child, node, f);
            }
        }
        Kind::Console(console) => f(console, node),
        _ => {}
    }
}

/// Every `code` under `element`, with what the scene keeps for it.
fn each_dock(element: &Element, node: &mut Node, f: &mut dyn FnMut(&Dock, &mut Node)) {
    match &element.kind {
        Kind::Dock(dock) => f(dock, node),
        Kind::Group(group) => {
            for (child, node) in group.children.iter().zip(&mut node.children) {
                each_dock(child, node, f);
            }
        }
        _ => {}
    }
}

fn each_code(element: &Element, node: &mut Node, f: &mut dyn FnMut(&Code, &mut Node)) {
    match &element.kind {
        Kind::Group(group) => {
            for (child, node) in group.children.iter().zip(&mut node.children) {
                each_code(child, node, f);
            }
        }
        Kind::Code(code) => f(code, node),
        _ => {}
    }
}

fn each_ticker(element: &Element, node: &mut Node, f: &mut dyn FnMut(&Ticker, &mut Node)) {
    match &element.kind {
        Kind::Group(group) => {
            for (child, node) in group.children.iter().zip(&mut node.children) {
                each_ticker(child, node, f);
            }
        }
        Kind::Ticker(ticker) => f(ticker, node),
        _ => {}
    }
}

fn each_terminal(element: &Element, node: &mut Node, f: &mut dyn FnMut(&Terminal, &mut Node)) {
    match &element.kind {
        Kind::Group(group) => {
            for (child, node) in group.children.iter().zip(&mut node.children) {
                each_terminal(child, node, f);
            }
        }
        Kind::Terminal(terminal) => f(terminal, node),
        _ => {}
    }
}

/// How an element that shows a value looks. Two that are equal paint the
/// same pixels in the same rectangle.
#[derive(Clone, PartialEq)]
enum Shown {
    Meter {
        part: Option<f32>,
        token: Token,
    },
    Text {
        changes: u32,
        token: Token,
    },
    Value(Option<Value>),
    Lines(Option<lists::Lines>),
    /// A chart's shares, in thousandths.
    Shares(Option<Vec<u16>>),
    /// How far through its effect an `anim` is, in ten-thousandths.
    Anim(Option<u16>),
    /// A map's minute, the place of its dot and how far its signal is.
    Map(Option<i64>, Option<(f32, f32)>, Option<u8>),
    /// How far round a wireframe is, in 65,536ths of a turn, and how far
    /// its dot's signal is while it moves.
    Turn(u16, Option<u8>, Option<(f32, f32)>),
    /// How often a `code` or a `terminal` has looked different.
    Code(u32),
    /// The glyph an icon that moves follows, and the moment it is drawn
    /// at, in fifteenths of a second.
    Sky(Option<Value>, u32),
    /// A dock's items, and how often what is seen of them changed.
    Dock(Option<Arc<zenith_core::value::Table>>, u64),
}

/// A meter on its way from one part of its range to another.
struct Tween {
    from: f32,
    to: f32,
    start: Duration,
}

/// The blurred shape of a whole meter, as coverage, placed in the scene.
struct GlowMask {
    x: i32,
    y: i32,
    w: u32,
    alpha: Vec<u8>,
}

struct TextState {
    face: Face,
    line: Option<Line>,
    /// The scale `line` was made at.
    scale: f32,
    /// The whole text, its size, and the widest it was at this scale: what
    /// it is given in a panel that is no rectangle, so that a value one
    /// digit shorter moves nothing.
    full: String,
    natural: (f32, f32),
    widest: f32,
    /// Every field had a value.
    complete: bool,
    /// The width the line was cut to fit, when it didn't.
    fitted: Option<f32>,
    drawn_width: f32,
    scratch: String,
    /// Raised each time the string is shaped again.
    changes: u32,
}

/// A picture redrawn in one colour, kept until either changes.
struct Tinted {
    of: Arc<ImageRef>,
    color: [u8; 4],
    pixmap: Pixmap,
}

/// A rectangle of whole pixels inside the scene.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Bounds {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

impl Bounds {
    /// `rect` and `pad` pixels around it, as far as the scene reaches.
    fn of(rect: Px, pad: i32, width: u32, height: u32) -> Self {
        Self {
            left: (rect.x.floor() as i32 - pad).max(0),
            top: (rect.y.floor() as i32 - pad).max(0),
            right: ((rect.x + rect.w).ceil() as i32 + pad).min(width as i32),
            bottom: ((rect.y + rect.h).ceil() as i32 + pad).min(height as i32),
        }
    }

    fn is_empty(self) -> bool {
        self.right <= self.left || self.bottom <= self.top
    }

    fn touches(self, other: Self) -> bool {
        !self.is_empty()
            && !other.is_empty()
            && self.left < other.right
            && other.left < self.right
            && self.top < other.bottom
            && other.top < self.bottom
    }

    fn join(self, other: Self) -> Self {
        Self {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }
}

/// An element that shows a value: where it paints, and whether it must.
struct Leaf {
    bounds: Bounds,
    dirty: bool,
}

/// The two pictures a scene keeps (DESIGN §13.4).
struct Layers {
    /// The background and everything that never changes with a value:
    /// labels, tracks and their glow.
    statics: Pixmap,
    /// `statics` with the values drawn over it: what is shown.
    frame: Pixmap,
    scale: f32,
    theme: Theme,
    background: tiny_skia::ColorU8,
    radius: f32,
    /// The picture the panel was drawn from, held so a new one is never
    /// taken for it.
    picture: Option<Arc<ImageRef>>,
    /// `frame` with its halo under it, when one is asked for: what is
    /// shown then.
    haloed: Option<Pixmap>,
    /// Whether the static layer was drawn while the widget was appearing:
    /// its brackets were left to the growing ones.
    appearing: bool,
    /// What an edge filler was kept out of (docs/specs/edge-fillers.md §2).
    taken: Vec<Px>,
}

/// What [`Scene::render`] made.
pub struct Drawn<'a> {
    pub pixmap: &'a Pixmap,
    /// The rectangle (x, y, width, height) holding every pixel that was
    /// drawn again; `None` when the picture is as it was.
    pub changed: Option<(u32, u32, u32, u32)>,
    /// A meter is still moving: draw again at the next frame.
    pub animating: bool,
    /// A wireframe is turning, which half the frames are enough for
    /// (docs/specs/elements.md §4.22).
    pub turning: bool,
    /// A `code` moves, at this many frames a second.
    pub rate: Option<u32>,
    /// Nothing moves until then, and something is to be drawn again.
    pub wake: Option<Duration>,
    /// How its `code` is doing, once there is something to show.
    pub playing: Option<Playing>,
    /// The raised part of a notched panel, when it holds the title: what
    /// [`outline`] needs to follow this picture.
    pub raised: Option<Raised>,
}

/// A tree of elements, ready to draw. It keeps the shaped texts, the
/// static layer and the picture it last drew, so a draw shapes and paints
/// only what changed.
pub struct Scene {
    root: Element,
    node: Node,
    layers: Option<Layers>,
    static_builds: u32,
    leaves: Vec<Leaf>,
    /// How long the widget plays in for when it first draws, and when
    /// that was (docs/specs/elements.md §4.19).
    appear: Option<Duration>,
    began: Option<Duration>,
    /// Its panel (docs/specs/panel-shapes.md), and its outline at the size
    /// it was last drawn: none for a rounded rectangle.
    shape: (PanelShape, Flip),
    corners: f32,
    outline: Option<room::Outline>,
    /// What is drawn in the room its shape leaves at its edge.
    filler: Filler,
}

/// How far in a widget that is appearing is (0–1), eased; `None` once it
/// is in.
type Boot = Option<f32>;

impl Scene {
    /// Loads the fonts the texts in `root` use (DESIGN §13.2: the
    /// element's own font, then the user's for the role).
    pub fn new(root: Element, fonts: &mut Fonts, user_fonts: &UserFonts) -> Self {
        Self::with_fonts(root, fonts, user_fonts, &InstanceFonts::default())
    }

    /// [`Self::new`] for a widget instance with fonts of its own (`own`):
    /// they come after an element's font and before the user's.
    pub fn with_fonts(
        root: Element,
        fonts: &mut Fonts,
        user_fonts: &UserFonts,
        own: &InstanceFonts,
    ) -> Self {
        let node = build(&root, fonts, user_fonts, own);
        Self {
            root,
            node,
            layers: None,
            static_builds: 0,
            leaves: Vec::new(),
            appear: None,
            began: None,
            shape: (PanelShape::Rounded, Flip::default()),
            corners: 0.0,
            outline: None,
            filler: Filler::None,
        }
    }

    /// Draws its panel as `shape`, that way round, its corners rounded by
    /// `radius` DIPs,
    /// and lays what it shows out inside that. A [`Frame`]'s own radius
    /// then only says that there is a panel.
    pub fn shaped(mut self, shape: (PanelShape, Flip), radius: f32) -> Self {
        (self.shape, self.corners) = (shape, radius);
        self
    }

    /// Draws `filler` in the room its shape leaves at its edge
    /// (docs/specs/edge-fillers.md): nothing in a rounded rectangle.
    pub fn filled(mut self, filler: Filler) -> Self {
        self.filler = filler;
        self
    }

    /// The card a title stands on when a filler is drawn at the edge
    /// (docs/specs/edge-fillers.md §2.1), as it was last laid out at `scale`:
    /// x, y, width and height in pixels, as long as what the title says.
    /// `None` without a filler, without a title, and for a title in a
    /// notched panel's raised part, which is its box already.
    pub fn title_card(&self, scale: f32) -> Option<(f32, f32, f32, f32)> {
        let outline = self.outline.as_ref()?;
        if self.filler == Filler::None || outline.raised().is_some() {
            return None;
        }
        let title = room::title_box(&self.root, &self.node)?;
        let (across, down) = filler::TITLE_PAD;
        let (across, down) = (across * scale, down * scale);
        Some((
            title.x - across,
            title.y - down,
            title.w + 2.0 * across,
            title.h + 2.0 * down,
        ))
    }

    /// What an edge filler stays out of: the place of everything shown but
    /// the marks and effects laid over it, each with [`filler::GAP`] around.
    fn taken(&self, scale: f32) -> Vec<Px> {
        fn each(element: &Element, node: &Node, gap: f32, taken: &mut Vec<Px>) {
            match &element.kind {
                Kind::Group(group) => {
                    for (child, node) in group.children.iter().zip(&node.children) {
                        each(child, node, gap, taken);
                    }
                }
                Kind::Brackets(_) | Kind::Anim(_) => {}
                _ => {
                    let rect = node.rect;
                    if rect.w > 0.0 && rect.h > 0.0 {
                        taken.push(Px {
                            x: rect.x - gap,
                            y: rect.y - gap,
                            w: rect.w + 2.0 * gap,
                            h: rect.h + 2.0 * gap,
                        });
                    }
                }
            }
        }
        let mut taken = Vec::new();
        if self.filler != Filler::None && self.outline.is_some() {
            each(&self.root, &self.node, filler::GAP * scale, &mut taken);
        }
        taken
    }

    /// Makes the outline for this size, if it has one and it is another.
    fn outline_for(&mut self, width: u32, height: u32, scale: f32) -> bool {
        if self.shape.0 == PanelShape::Rounded {
            return false;
        }
        let radius = self.corners * scale;
        let size = (width as f32, height as f32);
        let raised = room::raised_for(self.shape, &self.root, &self.node, size, (radius, scale));
        let known = self.outline.as_ref();
        if known.is_some_and(|o| o.is(self.shape, (width, height), radius, raised)) {
            return false;
        }
        self.outline = room::Outline::new(self.shape, (width, height), radius, raised);
        true
    }

    /// Plays the widget in over `length` from its first draw: for a
    /// widget's own window, never for a picture of one, and only asked for
    /// when the user's switches allow it.
    pub fn appear(&mut self, length: Duration) {
        self.appear = Some(length);
    }

    /// Goes on turning from where `old`, the scene this one replaces, had
    /// turned to: another speed or shape does not start again.
    pub fn turn_on_from(&mut self, old: &Self) {
        fn furthest(node: &Node) -> f64 {
            node.children
                .iter()
                .map(furthest)
                .fold(node.turned, f64::max)
        }
        fn put(node: &mut Node, turned: f64) {
            node.turned = turned;
            for child in &mut node.children {
                put(child, turned);
            }
        }
        put(&mut self.node, furthest(&old.node));
        fn code(node: &Node) -> Option<&code::State> {
            let own = node.code.as_deref();
            own.or_else(|| node.children.iter().find_map(code))
        }
        if let Some(old) = code(&old.node) {
            each_code(&self.root, &mut self.node, &mut |_, node| {
                if let Some(state) = &mut node.code {
                    state.go_on_from(old);
                }
            });
        }
        fn terminal(node: &Node) -> Option<&terminal::State> {
            let own = node.terminal.as_deref();
            own.or_else(|| node.children.iter().find_map(terminal))
        }
        if let Some(old) = terminal(&old.node) {
            each_terminal(&self.root, &mut self.node, &mut |_, node| {
                if let Some(state) = &mut node.terminal {
                    state.go_on_from(old);
                }
            });
        }
    }

    /// Every `terminal` shows what is left of its command at once, and goes
    /// to the next.
    pub fn skip(&mut self) {
        each_terminal(&self.root, &mut self.node, &mut |_, node| {
            if let Some(state) = &mut node.terminal {
                state.skip();
            }
        });
    }

    /// Every `terminal` is empty, for the round it is given next.
    pub fn wipe(&mut self) {
        each_terminal(&self.root, &mut self.node, &mut |_, node| {
            if let Some(state) = &mut node.terminal {
                state.wipe();
            }
        });
    }

    /// Every `code` and `terminal` pauses, or goes on; whether they are
    /// paused now.
    pub fn toggle_pause(&mut self) -> bool {
        let mut paused = false;
        each_code(&self.root, &mut self.node, &mut |_, node| {
            paused |= node.code.as_mut().is_some_and(|state| state.toggle());
        });
        each_terminal(&self.root, &mut self.node, &mut |_, node| {
            paused |= node.terminal.as_mut().is_some_and(|state| state.toggle());
        });
        paused
    }

    /// Every `code` and `terminal` shows `text` for a moment.
    pub fn say(&mut self, text: &str) {
        each_code(&self.root, &mut self.node, &mut |_, node| {
            if let Some(state) = &mut node.code {
                state.say(text);
            }
        });
        each_terminal(&self.root, &mut self.node, &mut |_, node| {
            if let Some(state) = &mut node.terminal {
                state.say(text);
            }
        });
    }

    /// The pointer came over the widget, or left it: every console stands
    /// still while it is there.
    pub fn point(&mut self, over: bool) {
        each_console(&self.root, &mut self.node, &mut |_, node| {
            node.look.point(over);
        });
        each_code(&self.root, &mut self.node, &mut |_, node| {
            if let Some(state) = &mut node.code {
                state.point(over);
            }
        });
        each_terminal(&self.root, &mut self.node, &mut |_, node| {
            if let Some(state) = &mut node.terminal {
                state.point(over);
            }
        });
    }

    /// The wheel turned at `at` (in pixels of the picture), `lines` towards
    /// the older ones when the newest are at the bottom: whether a console
    /// was there to take it.
    pub fn wheel(&mut self, at: (f32, f32), lines: f32) -> bool {
        let mut taken = false;
        each_console(&self.root, &mut self.node, &mut |console, node| {
            if node.rect.holds(at.0, at.1) {
                taken = true;
                let shown = match &node.painted {
                    Some((_, Shown::Lines(Some(lines)))) => lines.table.rows.len(),
                    _ => 0,
                };
                let older = if console.newest_first { -lines } else { lines };
                node.look.wheel(older, shown);
            }
        });
        each_code(&self.root, &mut self.node, &mut |code, node| {
            let here = node.rect.holds(at.0, at.1);
            if let Some(state) = node.code.as_mut().filter(|_| here) {
                taken |= state.turn(code, lines);
            }
        });
        each_terminal(&self.root, &mut self.node, &mut |terminal, node| {
            let here = node.rect.holds(at.0, at.1);
            if let Some(state) = node.terminal.as_mut().filter(|_| here) {
                taken |= terminal.turn(state, lines);
            }
        });
        taken
    }

    /// A click at `at`, in pixels of the picture.
    pub fn click(&mut self, at: (f32, f32), locale: &Locale) -> Option<Clicked> {
        let mut clicked = None;
        each_console(&self.root, &mut self.node, &mut |console, node| {
            if node.rect.holds(at.0, at.1)
                && let Some((_, Shown::Lines(Some(lines)))) = &node.painted
            {
                clicked = console.click(&mut node.look, lines, at, locale);
            }
        });
        clicked.or_else(|| self.link_at(at).map(Clicked::Open))
    }

    /// The link of the headline a `ticker` shows at `at`, if it has one.
    fn link_at(&mut self, at: (f32, f32)) -> Option<String> {
        let mut link = None;
        each_ticker(&self.root, &mut self.node, &mut |ticker, node| {
            if !node.rect.holds(at.0, at.1) {
                return;
            }
            let (Some(state), Some((_, Shown::Sky(Some(Value::Table(table)), _)))) =
                (&node.ticker, &node.painted)
            else {
                return;
            };
            let row = ticker.hit(state, node.rect, at);
            let cells = row.and_then(|row| table.rows.get(row));
            let at = table.column("link");
            if let Some(Value::Text(text)) = at.and_then(|at| cells?.get(at))
                && !text.is_empty()
            {
                link = Some(text.to_string());
            }
        });
        link
    }

    /// Calls `f` for every dock that has been drawn, with its items, its
    /// rectangle and the scale.
    fn each_shown_dock(
        &mut self,
        f: &mut dyn FnMut(&Dock, &mut dock_live::State, &Table, Px, f32),
    ) {
        let scale = self.layers.as_ref().map_or(1.0, |l| l.scale);
        each_dock(&self.root, &mut self.node, &mut |dock, node| {
            if let Some((rect, Shown::Dock(Some(items), _))) = &node.painted {
                f(dock, &mut node.dock, items, *rect, scale);
            }
        });
    }

    /// The pointer is at `at` in the picture, or gone from it: whether a
    /// dock is to be drawn for that.
    pub fn hover(&mut self, at: Option<(f32, f32)>) -> bool {
        let mut changed = self.on_offer(at);
        self.each_shown_dock(&mut |dock, state, items, rect, scale| {
            let kinds = state.kinds(dock, Some(items));
            let laid = dock.lay_out(&kinds, rect, scale);
            let over = at.and_then(|at| {
                // An icon that came out of the bar is still that icon.
                let on = dock.hit(&kinds, &laid, at);
                on.or_else(|| {
                    let (_, poses) = state.poses(dock, &laid);
                    let now = state.over?;
                    poses.get(now)?.at.holds(at.0, at.1).then_some(now)
                })
            });
            let on = at.filter(|at| over.is_some() || laid.panel.holds(at.0, at.1));
            changed |= state.point(dock, on.map(|at| dock.along(at)), over);
        });
        changed
    }

    /// Shows `offer` over every dock's bar as a label that can be clicked,
    /// or none.
    pub fn offer(&mut self, offer: Option<&str>) {
        each_dock(&self.root, &mut self.node, &mut |_, node| {
            node.dock.set_offer(offer);
        });
    }

    /// The pointer is at `at`, or gone: whether the offer is to be drawn in
    /// another way.
    fn on_offer(&mut self, at: Option<(f32, f32)>) -> bool {
        let mut changed = false;
        each_dock(&self.root, &mut self.node, &mut |_, node| {
            let there = node.pictures.offer.zip(at);
            changed |= node
                .dock
                .light_offer(there.is_some_and(|(there, at)| there.holds(at.0, at.1)));
        });
        changed
    }

    /// The pointer is on the offer.
    pub fn offered(&mut self) -> bool {
        let mut lit = false;
        each_dock(&self.root, &mut self.node, &mut |_, node| {
            lit |= node.dock.offer().is_some_and(|(_, lit)| lit);
        });
        lit
    }

    /// Whether an icon is being carried away from its bar.
    pub fn off(&mut self) -> bool {
        let mut off = false;
        each_dock(&self.root, &mut self.node, &mut |_, node| {
            off |= node.dock.off();
        });
        off
    }

    /// The pictures of that icon, once it has been drawn, and only once.
    pub fn carried_off(&mut self) -> Option<CarriedOff> {
        let mut carried = None;
        each_dock(&self.root, &mut self.node, &mut |_, node| {
            carried = node.pictures.off.as_mut().and_then(Option::take);
        });
        carried
    }

    /// How its dock hides, if it has one, and at which edge.
    pub fn hides(&mut self) -> Option<(Hides, Edge)> {
        let mut hides = None;
        each_dock(&self.root, &mut self.node, &mut |dock, _| {
            hides = Some((dock.hides, dock.edge));
        });
        hides
    }

    /// Where along its dock's edge each item begins.
    pub fn dock_pieces(&mut self) -> Vec<f32> {
        let mut found = Vec::new();
        self.each_shown_dock(&mut |dock, state, items, rect, scale| {
            let laid = dock.lay_out(&state.kinds(dock, Some(items)), rect, scale);
            let begins = laid.cells.iter().map(|cell| dock.ends(cell).0);
            found = begins.collect();
        });
        found
    }

    /// An icon of its dock is being carried.
    pub fn carrying(&mut self) -> bool {
        let mut carrying = false;
        each_dock(&self.root, &mut self.node, &mut |_, node| {
            carrying |= node.dock.carrying().is_some();
        });
        carrying
    }

    /// The place among a dock's items for something dropped at `at`.
    pub fn drop_place(&mut self, at: (f32, f32)) -> usize {
        let mut place = 0;
        self.each_shown_dock(&mut |dock, state, items, rect, scale| {
            let laid = dock.lay_out(&state.kinds(dock, Some(items)), rect, scale);
            place = dock.drop_place(&laid, at);
        });
        place
    }

    /// The item of a dock the pointer is on, by its place on the bar.
    pub fn hovered(&mut self) -> Option<usize> {
        let mut over = None;
        each_dock(&self.root, &mut self.node, &mut |_, node| {
            over = node.dock.over
        });
        over
    }

    /// Where a menu of the item under the pointer goes: a point just past
    /// the bar at rest, in line with the item, and the edge the dock is on.
    pub fn beside_item(&mut self) -> Option<((f32, f32), Edge)> {
        let mut found = None;
        self.each_shown_dock(&mut |dock, state, items, rect, scale| {
            let laid = dock.lay_out(&state.kinds(dock, Some(items)), rect, scale);
            if let Some(cell) = state.over.and_then(|n| laid.cells.get(n)) {
                found = Some((dock.past(&laid.panel, cell, scale), dock.edge));
            }
        });
        found
    }

    /// Whether the dock lists the windows of an app with several as a menu.
    pub fn lists_windows(&mut self) -> bool {
        let mut lists = true;
        self.each_shown_dock(&mut |dock, _, _, _, _| lists = dock.windows_view.is_none());
        lists
    }

    /// Where the icon under the pointer is on the widget, and its dock's edge.
    pub fn item_place(&mut self) -> Option<(crate::window_effect::Area, Edge)> {
        let mut found = None;
        self.each_shown_dock(&mut |dock, state, items, rect, scale| {
            let laid = dock.lay_out(&state.kinds(dock, Some(items)), rect, scale);
            if let Some(cell) = state.over.and_then(|n| laid.cells.get(n)) {
                let (x, y, w, h) = (cell.x, cell.y, cell.w, cell.h);
                found = Some((crate::window_effect::Area { x, y, w, h }, dock.edge));
            }
        });
        found
    }

    /// The item at the place `n` of a dock was clicked: its click effect.
    pub fn pressed(&mut self, n: usize) {
        self.each_shown_dock(&mut |_, state, _, _, _| state.press(n));
    }

    /// How long a press at `at` is held for something there to be taken up.
    pub fn holds(&mut self, at: (f32, f32)) -> Option<Duration> {
        let mut hold = None;
        self.each_shown_dock(&mut |dock, state, items, rect, scale| {
            let kinds = state.kinds(dock, Some(items));
            let on = dock.hit(&kinds, &dock.lay_out(&kinds, rect, scale), at);
            hold = dock.hold.filter(|_| on.is_some());
        });
        hold
    }

    /// Takes up the icon at `at`; whether there is one.
    pub fn take(&mut self, at: (f32, f32)) -> bool {
        let mut taken = false;
        self.each_shown_dock(&mut |dock, state, items, rect, scale| {
            let kinds = state.kinds(dock, Some(items));
            let laid = dock.lay_out(&kinds, rect, scale);
            if let Some(n) = dock.hit(&kinds, &laid, at) {
                state.take(dock, &laid, n, dock.along(at));
                taken = true;
            }
        });
        taken
    }

    /// Carries what was taken up to `at`; whether to draw for it now.
    pub fn carry(&mut self, at: (f32, f32)) -> bool {
        let mut draw = false;
        self.each_shown_dock(&mut |dock, state, items, rect, scale| {
            draw |= state.carry(dock, items, rect, scale, at);
        });
        draw
    }

    /// There is a dock whose icons can be taken up.
    pub fn holdable(&mut self) -> bool {
        let mut can = false;
        each_dock(&self.root, &mut self.node, &mut |dock, _| {
            can |= dock.hold.is_some();
        });
        can
    }

    /// Lets it go where it is, or without `done` where it was: what became
    /// of it.
    pub fn let_go(&mut self, done: bool) -> Option<LetGo> {
        let mut went = None;
        self.each_shown_dock(&mut |dock, state, items, rect, scale| {
            went = state.drop(dock, items, rect, scale, done);
        });
        went
    }

    /// Goes on with every dock; whether one is moving.
    fn move_docks(&mut self, frame: &Frame<'_>) -> bool {
        let mut moving = false;
        each_dock(&self.root, &mut self.node, &mut |dock, node| {
            let items = match dock.bind.as_deref().and_then(frame.values) {
                Some(Value::Table(table)) => Some(table),
                _ => None,
            };
            moving |= node
                .dock
                .advance(dock, items.as_ref(), frame.now, frame.animations);
        });
        moving
    }

    /// How far in the widget is at this draw.
    fn boot(&mut self, frame: &Frame<'_>) -> Boot {
        let length = self.appear?;
        let began = *self.began.get_or_insert(frame.now);
        let t = frame.now.saturating_sub(began).as_secs_f32() / length.as_secs_f32().max(0.001);
        if t >= 1.0 {
            self.appear = None;
            return None;
        }
        Some(Ease::OutCubic.at(t))
    }

    /// A dock's bar is not where its panel was drawn.
    fn bar_moved(&mut self, frame: &Frame<'_>) -> bool {
        let mut moved = false;
        each_dock(&self.root, &mut self.node, &mut |dock, node| {
            let items = dock.bind.as_deref().and_then(frame.values);
            let items = match &items {
                Some(Value::Table(table)) => Some(&**table),
                _ => None,
            };
            moved |= node.static_rect != Some(dock_panel(dock, node, items, frame.scale));
        });
        moved
    }

    /// The picture the last [`Self::render`] made.
    pub fn picture(&self) -> Option<&Pixmap> {
        let layers = self.layers.as_ref()?;
        Some(layers.haloed.as_ref().unwrap_or(&layers.frame))
    }

    /// Every key the scene shows, each once: what its widget subscribes to.
    pub fn keys(&self) -> Vec<Key> {
        self.root.keys()
    }

    /// How many times the static layer has been drawn. A value changing
    /// must not raise it.
    pub fn static_builds(&self) -> u32 {
        self.static_builds
    }

    /// Draws the tree, the root filling `width` by `height` pixels, and
    /// returns the picture. The static layer is drawn again only when the
    /// size, the scale, the theme or the background changed, or a layout
    /// moved a part of it; otherwise only the elements whose look changed
    /// are painted, each over its own piece of the static layer. `None`
    /// when there is no memory for a picture that size.
    pub fn render(
        &mut self,
        fonts: &mut Fonts,
        frame: &Frame<'_>,
        width: u32,
        height: u32,
    ) -> Option<Drawn<'_>> {
        // While it appears, every number and percent is that far on its
        // way from nothing.
        let boot = self.boot(frame);
        let counting = |key: &str| match ((frame.values)(key), boot) {
            (Some(Value::Number(n)), Some(k)) => Some(Value::Number(n * f64::from(k))),
            (Some(Value::Percent(p)), Some(k)) => Some(Value::Percent(p * k)),
            (value, _) => value,
        };
        let counted = Frame {
            theme: frame.theme,
            locale: frame.locale,
            values: &counting,
            scale: frame.scale,
            background: frame.background,
            radius: frame.radius,
            now: frame.now,
            animations: frame.animations,
            picture: frame.picture,
            halo: frame.halo,
            effects: frame.effects,
            turning: frame.turning,
            scrolling: frame.scrolling,
        };
        let frame = &counted;
        prepare(&self.root, &mut self.node, fonts, frame);
        let all = Px {
            x: 0.0,
            y: 0.0,
            w: width as f32,
            h: height as f32,
        };
        let another = self.outline_for(width, height, frame.scale);
        match &self.outline {
            Some(outline) => room::lay(&self.root, &mut self.node, all, outline, frame.scale),
            None => {
                let rect = place(&self.root, &self.node, all, frame.scale);
                layout(&self.root, &mut self.node, rect, frame.scale);
            }
        }
        let docks_move = self.move_docks(frame);
        let taken = self.taken(frame.scale);
        let background = frame.background.to_color_u8();
        let fits = |l: &Layers| l.frame.width() == width && l.frame.height() == height;
        let fresh = self.layers.as_ref().is_some_and(|l| {
            fits(l)
                && l.scale == frame.scale
                && l.theme == *frame.theme
                && l.background == background
                && l.radius == frame.radius
                && l.appearing == boot.is_some()
                && l.taken == taken
                && match (&l.picture, frame.picture) {
                    (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                    (a, b) => a.is_none() && b.is_none(),
                }
        }) && !another
            && !static_moved(&self.root, &self.node)
            && !self.bar_moved(frame);
        if !fresh {
            let (mut statics, shown, haloed) = match self.layers.take().filter(fits) {
                Some(layers) => (layers.statics, layers.frame, layers.haloed),
                None => (
                    Pixmap::new(width, height)?,
                    Pixmap::new(width, height)?,
                    None,
                ),
            };
            let mut bar = None;
            each_dock(&self.root, &mut self.node, &mut |dock, node| {
                let items = dock.bind.as_deref().and_then(frame.values);
                let items = match &items {
                    Some(Value::Table(table)) => Some(&**table),
                    _ => None,
                };
                bar = Some(dock_panel(dock, node, items, frame.scale));
                node.static_rect = bar;
            });
            match bar {
                None => paint_background(&mut statics, frame, self.outline.as_ref()),
                // The panel is the bar alone.
                Some(bar) => {
                    statics.fill(tiny_skia::Color::TRANSPARENT);
                    let mut panel = Pixmap::new((bar.w as u32).max(1), (bar.h as u32).max(1))?;
                    paint_background(&mut panel, frame, None);
                    statics.draw_pixmap(
                        bar.x as i32,
                        bar.y as i32,
                        panel.as_ref(),
                        &tiny_skia::PixmapPaint::default(),
                        Transform::identity(),
                        None,
                    );
                }
            }
            let outline = self.outline.as_ref();
            // Behind everything, and only where nothing is shown.
            if let Some(outline) = outline
                .filter(|_| self.filler != Filler::None && bar.is_none() && frame.radius > 0.0)
            {
                let free = outline.free(filler::MARGIN * frame.scale, &taken);
                let ink = (frame.theme.color(Token::Accent), frame.scale);
                filler::paint(self.filler, free, ink, &mut statics);
                // The title on a card of its own, as long as what it says;
                // one in a notched panel's raised part has that for a box.
                if let Some((x, y, w, h)) = self.title_card(frame.scale) {
                    let card = Card {
                        radius: filler::TITLE_RADIUS,
                        shine: None,
                    };
                    card.paint(Px { x, y, w, h }, frame, &mut statics);
                }
            }
            let (root, node) = (&self.root, &mut self.node);
            paint_static(root, node, fonts, frame, boot, outline, &mut statics);
            if let Some(outline) = outline {
                outline.clip(&mut statics, None, (0, height as usize));
            }
            self.static_builds += 1;
            tracing::debug!(
                target: "render",
                "static layer drawn, {width}x{height} at scale {}", frame.scale
            );
            self.layers = Some(Layers {
                statics,
                frame: shown,
                scale: frame.scale,
                theme: *frame.theme,
                background,
                radius: frame.radius,
                picture: frame.picture.cloned(),
                haloed,
                appearing: boot.is_some(),
                taken,
            });
        }
        self.leaves.clear();
        let mut moving = Moving::default();
        let mut going = code::Going::default();
        let mut playing = None;
        each_code(&self.root, &mut self.node, &mut |code, node| {
            if let (Some(state), Some(face)) = (&mut node.code, &node.face) {
                let one = code.advance(state, face, node.rect, fonts, frame);
                playing = playing.or(state.playing());
                going.rate = going.rate.max(one.rate);
                going.wake = match (going.wake, one.wake) {
                    (Some(a), Some(b)) => Some(a.min(b)),
                    (a, b) => a.or(b),
                };
            }
        });
        each_terminal(&self.root, &mut self.node, &mut |terminal, node| {
            if let (Some(state), Some(face)) = (&mut node.terminal, &node.face) {
                let one = terminal.advance(state, face, node.rect, frame);
                playing = playing.or(state.playing());
                if let Some(wake) = one.wake {
                    going.wake_in(wake);
                }
            }
        });
        update(
            &self.root,
            &mut self.node,
            frame,
            boot,
            (width, height),
            &mut self.leaves,
            &mut moving,
        );
        moving.animating |= boot.is_some() || docks_move;
        let layers = self.layers.as_mut()?;
        let changed = if fresh {
            spread(&mut self.leaves);
            let mut changed: Option<Bounds> = None;
            for leaf in self.leaves.iter().filter(|leaf| leaf.dirty) {
                restore(&layers.statics, &mut layers.frame, leaf.bounds);
                if !leaf.bounds.is_empty() {
                    changed = Some(changed.map_or(leaf.bounds, |c| c.join(leaf.bounds)));
                }
            }
            changed
        } else {
            layers
                .frame
                .data_mut()
                .copy_from_slice(layers.statics.data());
            for leaf in &mut self.leaves {
                leaf.dirty = true;
            }
            Some(Bounds::of(all, 0, width, height))
        };
        if changed.is_some() {
            paint_dynamic(
                &self.root,
                &mut self.node,
                fonts,
                frame,
                self.outline.as_ref(),
                &mut layers.frame,
                &self.leaves,
                &mut 0,
            );
        }
        if let (Some(outline), Some(c)) = (&self.outline, changed) {
            let rows = (c.top as usize, c.bottom as usize);
            outline.clip(&mut layers.frame, Some(&layers.statics), rows);
        }
        // The halo is made again where the picture was, and as far around
        // as it reaches; all of it when there was none.
        let mut changed = changed;
        if !frame.halo {
            layers.haloed = None;
        } else {
            let whole = Bounds::of(all, 0, width, height);
            let again = match &layers.haloed {
                Some(_) => changed,
                None => Some(whole),
            };
            if layers.haloed.is_none() {
                layers.haloed = Some(Pixmap::new(width, height)?);
            }
            if let (Some(haloed), Some(again)) = (&mut layers.haloed, again) {
                let reach = (HALO_REACH * frame.scale).ceil().max(1.0) as i32;
                let dark = frame.theme.color(Token::Bg).to_color_u8();
                changed = Some(halo(&layers.frame, haloed, again, reach, dark));
            }
        }
        Some(Drawn {
            pixmap: layers.haloed.as_ref().unwrap_or(&layers.frame),
            changed: changed.map(|c| {
                (
                    c.left as u32,
                    c.top as u32,
                    (c.right - c.left) as u32,
                    (c.bottom - c.top) as u32,
                )
            }),
            animating: moving.animating,
            turning: moving.turning,
            raised: self.outline.as_ref().and_then(room::Outline::raised),
            rate: going.rate,
            wake: going.wake,
            playing,
        })
    }
}

fn build(
    element: &Element,
    fonts: &mut Fonts,
    user_fonts: &UserFonts,
    own: &InstanceFonts,
) -> Node {
    let mut node = Node::default();
    match &element.kind {
        Kind::Text(text) => {
            let id =
                user_fonts.resolve(text.role, text.font.as_ref(), own.for_role(text.role), None);
            node.text = Some(TextState {
                face: fonts.face(&id, text.role),
                line: None,
                scale: 0.0,
                full: String::new(),
                natural: (0.0, 0.0),
                widest: 0.0,
                complete: false,
                fitted: None,
                drawn_width: 0.0,
                scratch: String::new(),
                changes: 0,
            });
        }
        Kind::Group(group) => {
            node.children = group
                .children
                .iter()
                .map(|child| build(child, fonts, user_fonts, own))
                .collect();
        }
        Kind::Dial(dial) if dial.numbers => {
            let role = Role::WidgetText;
            let id = user_fonts.resolve(role, None, own.for_role(role), None);
            node.numerals = Some(fonts.face(&id, role));
        }
        Kind::Table(DataTable { role, .. })
        | Kind::Console(Console { role, .. })
        | Kind::Ticker(Ticker { role, .. }) => {
            let id = user_fonts.resolve(*role, None, own.for_role(*role), None);
            node.face = Some(fonts.face(&id, *role));
        }
        Kind::Code(code) => {
            let id = user_fonts.resolve(code.role, None, own.for_role(code.role), None);
            node.face = Some(fonts.face(&id, code.role));
            node.code = Some(Box::default());
        }
        Kind::Terminal(terminal) => {
            let id = user_fonts.resolve(terminal.role, None, own.for_role(terminal.role), None);
            node.face = Some(fonts.face(&id, terminal.role));
            node.terminal = Some(Box::default());
        }
        Kind::Dock(_) => {
            let role = Role::DockLabels;
            let id = user_fonts.resolve(role, None, own.for_role(role), None);
            node.face = Some(fonts.face(&id, role));
        }
        _ => {}
    }
    node
}

/// The background: the whole picture filled, or a rounded panel with its
/// frame line.
fn paint_background(statics: &mut Pixmap, frame: &Frame<'_>, outline: Option<&room::Outline>) {
    let (w, h) = (statics.width() as f32, statics.height() as f32);
    // The picture, stretched to the panel, as a paint.
    let shader = frame.picture.and_then(|p| {
        let source = tiny_skia::PixmapRef::from_bytes(p.rgba(), p.width(), p.height())?;
        Some(tiny_skia::Pattern::new(
            source,
            tiny_skia::SpreadMode::Pad,
            tiny_skia::FilterQuality::Bilinear,
            1.0,
            Transform::from_scale(w / p.width() as f32, h / p.height() as f32),
        ))
    });
    if let Some(outline) = outline {
        statics.fill(tiny_skia::Color::TRANSPARENT);
        if frame.radius > 0.0 {
            let line = match frame.theme.outline {
                Some((color, width)) => (color, (width * frame.scale).min(w.min(h) / 2.0)),
                None => (frame.theme.color(Token::PanelLine), frame.scale.max(1.0)),
            };
            outline.paint(frame.background, shader, line, statics);
        }
        return;
    }
    if frame.radius <= 0.0 {
        match shader {
            Some(shader) => {
                statics.fill(tiny_skia::Color::TRANSPARENT);
                let paint = Paint {
                    shader,
                    ..Paint::default()
                };
                if let Some(all) = tiny_skia::Rect::from_xywh(0.0, 0.0, w, h) {
                    statics.fill_rect(all, &paint, Transform::identity(), None);
                }
            }
            None => statics.fill(frame.background),
        }
        return;
    }
    statics.fill(tiny_skia::Color::TRANSPARENT);
    if let Some((color, width)) = frame.theme.outline {
        paint_outlined(statics, frame, shader, color, width * frame.scale);
        return;
    }
    let line = frame.scale.max(1.0);
    let inset = line / 2.0;
    let Some(path) = rounded_rect(
        inset,
        inset,
        w - 2.0 * inset,
        h - 2.0 * inset,
        frame.radius * frame.scale,
    ) else {
        return;
    };
    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    match shader {
        Some(shader) => paint.shader = shader,
        None => paint.set_color(frame.background),
    }
    statics.fill_path(
        &path,
        &paint,
        FillRule::Winding,
        Transform::identity(),
        None,
    );
    paint.set_color(frame.theme.color(Token::PanelLine));
    let stroke = Stroke {
        width: line,
        ..Stroke::default()
    };
    statics.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
}

/// The panel with a widget's own frame line, `line` pixels thick, in
/// `color`. The panel is filled to its edge and the line drawn
/// over it wholly inside, so a line that is partly clear shows the panel
/// through it evenly; no line at all for 0.
fn paint_outlined(
    statics: &mut Pixmap,
    frame: &Frame<'_>,
    shader: Option<tiny_skia::Shader<'_>>,
    color: tiny_skia::Color,
    line: f32,
) {
    let (w, h) = (statics.width() as f32, statics.height() as f32);
    let radius = frame.radius * frame.scale;
    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    match shader {
        Some(shader) => paint.shader = shader,
        None => paint.set_color(frame.background),
    }
    if let Some(panel) = rounded_rect(0.0, 0.0, w, h, radius) {
        statics.fill_path(
            &panel,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
    // Never thicker than half the panel: the line would cross itself.
    let line = line.min(w / 2.0).min(h / 2.0);
    if line <= 0.0 {
        return;
    }
    let inset = line / 2.0;
    let Some(path) = rounded_rect(inset, inset, w - line, h - line, (radius - inset).max(0.0))
    else {
        return;
    };
    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    paint.set_color(color);
    let stroke = Stroke {
        width: line,
        ..Stroke::default()
    };
    statics.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
}

pub(crate) fn rounded_rect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let r = r.min(w / 2.0).min(h / 2.0);
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.quad_to(x + w, y, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.quad_to(x + w, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.quad_to(x, y + h, x, y + h - r);
    pb.line_to(x, y + r);
    pb.quad_to(x, y, x + r, y);
    pb.close();
    pb.finish()
}

fn collect_keys(element: &Element, keys: &mut Vec<Key>) {
    let bind = match &element.kind {
        Kind::Text(text) => {
            keys.extend(text.format.keys().cloned());
            &text.bind
        }
        Kind::Bar(bar) => &bar.bind,
        Kind::Arc(arc) => &arc.bind,
        Kind::Dial(dial) => &dial.bind,
        Kind::Graph(graph) => &graph.bind,
        Kind::Histogram(histogram) => &histogram.bind,
        Kind::Image(image) => &image.bind,
        Kind::Table(table) => &table.bind,
        Kind::Ticker(ticker) => &ticker.bind,
        Kind::Console(console) => &console.bind,
        Kind::Anim(anim) => &anim.bind,
        Kind::Code(code) => &code.bind,
        Kind::Terminal(terminal) => &terminal.bind,
        Kind::Dock(dock) => &dock.bind,
        Kind::Icon(icon) => &icon.bind,
        Kind::Map(map) => {
            keys.extend(map.place.iter().cloned());
            &map.bind
        }
        Kind::Wireframe(wireframe) => &wireframe.bind,
        Kind::Brackets(_) | Kind::Card(_) | Kind::Scenery(_) => &None,
        Kind::Chart(chart) => {
            keys.extend(chart.slices.iter().map(|slice| slice.bind.clone()));
            &None
        }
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
                    state.widest = 0.0;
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
            state.widest = state.widest.max(state.natural.0);
            state.drawn_width = state.natural.0;
            state.changes = state.changes.wrapping_add(1);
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

/// A text that shows no value and takes its colour from none: drawn
/// once, into the static layer.
fn is_label(element: &Element) -> bool {
    matches!(&element.kind, Kind::Text(text) if !text.format.has_fields() && text.bind.is_none())
}

/// A part of the static layer is not where it was drawn.
fn static_moved(element: &Element, node: &Node) -> bool {
    match &element.kind {
        Kind::Group(group) => group
            .children
            .iter()
            .zip(&node.children)
            .any(|(child, node)| static_moved(child, node)),
        Kind::Bar(_)
        | Kind::Arc(_)
        | Kind::Dial(_)
        | Kind::Table(_)
        | Kind::Chart(_)
        | Kind::Map(_)
        | Kind::Card(_) => node.static_rect != Some(node.rect),
        _ => is_label(element) && node.static_rect != Some(node.rect),
    }
}

/// Draws what never changes with a value: labels, the tracks of meters,
/// and the glow of both (a meter's is kept for its lit part to show).
fn paint_static(
    element: &Element,
    node: &mut Node,
    fonts: &mut Fonts,
    frame: &Frame<'_>,
    boot: Boot,
    outline: Option<&room::Outline>,
    pixmap: &mut Pixmap,
) {
    let rect = node.rect;
    let room = rect.w > 0.0 && rect.h > 0.0;
    // A glow is made from a shape's coverage alone, so the shape is drawn
    // whole: in the element's own colour, opaque.
    let whole = |token: Token| {
        let mut ink = frame.theme.color(token);
        ink.set_alpha(1.0);
        ink
    };
    match &element.kind {
        Kind::Group(group) => {
            for (child, node) in group.children.iter().zip(&mut node.children) {
                paint_static(child, node, fonts, frame, boot, outline, pixmap);
            }
        }
        Kind::Text(text) if is_label(element) => {
            node.static_rect = Some(rect);
            let Some(state) = node.text.as_mut().filter(|_| room) else {
                return;
            };
            let color = frame.theme.color(text_token(text, state, frame));
            let halo = text.glow.and_then(|glow| {
                glow_mask(rect, glow, frame.scale, |shape, at| {
                    paint_text(text, state, at, fonts, whole(text.color), shape);
                })
            });
            if let Some(halo) = halo {
                paint_glow(&halo, pixmap, color, |_, _| true);
            }
            paint_text(text, state, rect, fonts, color, pixmap);
        }
        Kind::Bar(bar) => {
            node.static_rect = Some(rect);
            node.glow = None;
            if !room {
                return;
            }
            let track = frame.theme.color(Token::PanelLine);
            paint_bar_fill(bar, rect, rect, frame.scale, track, pixmap);
            node.glow = bar.glow.and_then(|glow| {
                glow_mask(rect, glow, frame.scale, |shape, at| {
                    paint_bar_fill(bar, at, at, frame.scale, whole(bar.color), shape);
                })
            });
        }
        Kind::Arc(arc) => {
            node.static_rect = Some(rect);
            node.glow = None;
            if !room {
                return;
            }
            if arc.style != Gauge::Ring {
                gauge::track(arc, rect, frame.theme, frame.scale, pixmap);
                return;
            }
            let track = frame.theme.color(Token::PanelLine);
            stroke_arc(arc, None, rect, frame.scale, track, pixmap);
            node.glow = arc.glow.and_then(|glow| {
                glow_mask(rect, glow, frame.scale, |shape, at| {
                    stroke_arc(arc, Some(1.0), at, frame.scale, whole(arc.color), shape);
                })
            });
        }
        Kind::Map(map) => {
            node.static_rect = Some(rect);
            if room {
                map.still(rect, frame, pixmap);
            }
        }
        Kind::Dial(dial) => {
            node.static_rect = Some(rect);
            if room {
                if dial.marks {
                    let color = frame.theme.color(dial.ticks);
                    paint_dial_marks(rect, frame.scale, color, pixmap);
                }
                if let Some(face) = &node.numerals {
                    let color = frame.theme.color(dial.numerals);
                    paint_dial_numbers(rect, frame.scale, face, fonts, color, pixmap);
                }
            }
        }
        Kind::Table(table) => {
            node.static_rect = Some(rect);
            if let Some(face) = node.face.as_ref().filter(|_| room) {
                table.paint_header(face, rect, fonts, frame, pixmap);
            }
        }
        Kind::Card(card) => {
            node.static_rect = Some(rect);
            if room {
                card.paint(rect, frame, pixmap);
            }
        }
        // While the widget appears they are drawn growing, over this layer.
        Kind::Brackets(brackets) => {
            if room && boot.is_none() {
                match outline {
                    Some(outline) => outline.brackets(brackets, 1.0, frame, pixmap),
                    None => brackets.paint(1.0, rect, frame, pixmap),
                }
            }
        }
        Kind::Icon(icon) => {
            node.static_rect = Some(rect);
            // One that follows a value is drawn with the values.
            if room && icon.bind.is_none() {
                icon.paint(icon.glyph, rect, None, frame, pixmap);
            }
        }
        Kind::Chart(chart) => {
            node.static_rect = Some(rect);
            if room {
                let track = frame.theme.color(Token::PanelLine);
                chart.paint_track(rect, frame.scale, track, pixmap);
            }
        }
        _ => {}
    }
}

/// The part of its range a meter shows at this frame: its value's, or
/// somewhere on the way there while it moves. A change that `seen` makes
/// nothing of, as within one segment of a ring, moves nothing.
fn displayed(
    node: &mut Node,
    target: Option<f32>,
    animate: Option<Animate>,
    frame: &Frame<'_>,
    seen: impl Fn(f32) -> f32,
) -> Option<f32> {
    let Some(target) = target else {
        node.tween = None;
        node.part = None;
        return None;
    };
    let animate = animate.filter(|a| frame.animations && a.ms > 0);
    match (animate, node.part) {
        // A first value appears where it is; only a change moves.
        (Some(_), Some(from)) => {
            let heading = node.tween.as_ref().map_or(from, |tween| tween.to);
            if node.tween.is_none() && seen(from) == seen(target) {
                node.part = Some(target);
                return node.part;
            }
            if heading != target {
                node.tween = Some(Tween {
                    from,
                    to: target,
                    start: frame.now,
                });
            }
        }
        _ => node.tween = None,
    }
    let part = match (&node.tween, animate) {
        (Some(tween), Some(animate)) => {
            let t =
                frame.now.saturating_sub(tween.start).as_secs_f32() * 1000.0 / animate.ms as f32;
            if t >= 1.0 {
                node.tween = None;
                target
            } else {
                tween.from + (tween.to - tween.from) * animate.ease.at(t)
            }
        }
        _ => target,
    };
    node.part = Some(part);
    Some(part)
}

/// What is still moving after a draw.
#[derive(Default)]
struct Moving {
    /// A meter, an effect or a widget playing in.
    animating: bool,
    /// A wireframe.
    turning: bool,
}

/// Works out how every element that shows a value looks at this frame,
/// and lists each with whether that differs from what was painted.
fn update(
    element: &Element,
    node: &mut Node,
    frame: &Frame<'_>,
    boot: Boot,
    size: (u32, u32),
    leaves: &mut Vec<Leaf>,
    moving: &mut Moving,
) {
    let value = |bind: &Option<Key>| bind.as_deref().and_then(frame.values);
    let (shown, pad) = match &element.kind {
        Kind::Group(group) => {
            for (child, node) in group.children.iter().zip(&mut node.children) {
                update(child, node, frame, boot, size, leaves, moving);
            }
            return;
        }
        Kind::Text(text) => {
            if is_label(element) {
                return;
            }
            let (changes, token) = node.text.as_ref().map_or((0, text.color), |state| {
                (state.changes, text_token(text, state, frame))
            });
            (Shown::Text { changes, token }, 0)
        }
        Kind::Bar(bar) => {
            let value = value(&bar.bind);
            let part = displayed(
                node,
                fraction(&value, bar.min, bar.max),
                bar.animate,
                frame,
                |p| p,
            );
            let token = level(&value).map_or(bar.color, |v| bar.thresholds.token(v, bar.color));
            (
                Shown::Meter { part, token },
                glow_reach(bar.glow, frame.scale),
            )
        }
        Kind::Arc(arc) => {
            let value = value(&arc.bind);
            let part = displayed(
                node,
                fraction(&value, arc.min, arc.max),
                arc.animate,
                frame,
                |p| lit_part(arc, p),
            )
            .map(|part| lit_part(arc, part));
            let token = level(&value).map_or(arc.color, |v| arc.thresholds.token(v, arc.color));
            (
                Shown::Meter { part, token },
                glow_reach(arc.glow, frame.scale),
            )
        }
        Kind::Dial(dial) => (Shown::Value(value(&dial.bind)), 0),
        Kind::Graph(graph) => (Shown::Value(value(&graph.bind)), 0),
        Kind::Histogram(histogram) => (Shown::Value(value(&histogram.bind)), 0),
        Kind::Image(image) => (Shown::Value(value(&image.bind)), 0),
        Kind::Table(table) => (Shown::Value(value(&table.bind)), 0),
        Kind::Console(console) => {
            let latest = match value(&console.bind) {
                Some(Value::Table(table)) => Some(table),
                _ => None,
            };
            (Shown::Lines(node.look.follow(latest)), 0)
        }
        Kind::Chart(chart) => (Shown::Shares(chart.shares(frame)), 0),
        Kind::Anim(anim) => {
            let value = value(&anim.bind);
            // A first value appears without it; only a change plays.
            // The counting of a widget that is appearing is no change of
            // its value: all that plays then is `appear`.
            let start = match (&node.seen, boot) {
                (None, _) => anim.appear,
                (Some(_), Some(_)) => false,
                (Some(was), None) => was.is_some() && value.is_some() && *was != value,
            };
            node.seen = Some(value.filter(|_| boot.is_none()));
            if !frame.effects {
                node.play = None;
            } else if start {
                node.play = Some(frame.now);
            }
            let through = node.play.map(|began| {
                frame.now.saturating_sub(began).as_secs_f32() * 1000.0 / anim.ms.max(1) as f32
            });
            let through = through.filter(|t| *t < 1.0);
            if through.is_none() {
                node.play = None;
            }
            (Shown::Anim(through.map(|t| (t * 10_000.0) as u16)), 0)
        }
        Kind::Brackets(_) => (Shown::Anim(boot.map(|k| (k * 10_000.0) as u16)), 0),
        // All of it is in the static layer, unless it follows a value.
        Kind::Card(_) => (Shown::Anim(None), 0),
        Kind::Icon(icon) if icon.bind.is_none() => (Shown::Anim(None), 0),
        Kind::Icon(icon) => {
            let value = value(&icon.bind);
            let glyph = match &value {
                Some(Value::Text(name)) => Glyph::named(name),
                _ => None,
            };
            // Half the frames are enough for it, as for a wireframe; its
            // moment is counted within one loop, so it stays exact.
            if frame.turning && glyph.is_some_and(|glyph| icon.moves(glyph)) {
                moving.turning = true;
                let within = frame.now.as_millis() % (sky::LOOP * 1000.0) as u128;
                (Shown::Sky(value, within as u32), 0)
            } else {
                (Shown::Value(value), 0)
            }
        }
        Kind::Code(_) => {
            let changes = node.code.as_ref().map_or(0, |state| state.changes);
            (Shown::Code(changes), 0)
        }
        Kind::Terminal(_) => {
            let changes = node.terminal.as_ref().map_or(0, |state| state.changes);
            (Shown::Code(changes), 0)
        }
        Kind::Dock(dock) => {
            let items = match value(&dock.bind) {
                Some(Value::Table(table)) => Some(table),
                _ => None,
            };
            (Shown::Dock(items, node.dock.changes), 0)
        }
        Kind::Scenery(scenery) => {
            // Its moment is counted within one loop, in thousandths of
            // it, so it stays exact however long the PC is on; still, it
            // is the loop's beginning.
            let part = scenery.loop_ms().filter(|_| frame.turning).map(|ms| {
                moving.turning = true;
                (frame.now.as_millis() % ms) * 100_000 / ms
            });
            (Shown::Sky(None, part.unwrap_or(0) as u32), 0)
        }
        Kind::Ticker(ticker) => {
            // A line longer than its room moves, a sixtieth of a second
            // a step; a list and a line that fits are still.
            let moves = !ticker.list
                && frame.scrolling
                && node.ticker.as_ref().is_none_or(|state| state.moves);
            let step = if moves {
                moving.turning = true;
                (frame.now.as_millis() / 16) as u32
            } else {
                0
            };
            (Shown::Sky(value(&ticker.bind), step), 0)
        }
        Kind::Map(map) => {
            // A minute moves the line of dusk a quarter of a degree.
            let minute = match value(&map.bind) {
                Some(Value::Time(time)) => Some(time.unix_ms.div_euclid(60_000)),
                _ => None,
            };
            let at = match value(&map.place) {
                Some(Value::Series(at)) if at.len() == 2 => Some((at[0], at[1])),
                _ => None,
            };
            let marked = (map.dot && at.is_some()) || !map.pins.is_empty();
            let blinking = frame.turning && marked;
            moving.turning |= blinking;
            let signal = blinking.then(|| map.signal(frame.now));
            (Shown::Map(minute, at, signal), 0)
        }
        Kind::Wireframe(wireframe) => {
            let turning = frame.turning && wireframe.speed > 0.0;
            // Counted from draw to draw, so it goes on from where it
            // stood and another speed does not make it jump.
            if let Some(last) = node.turned_at.filter(|_| turning) {
                let passed = frame.now.saturating_sub(last).as_secs_f64();
                node.turned += passed * f64::from(wireframe.speed) / 60.0;
            }
            node.turned_at = turning.then_some(frame.now);
            moving.turning |= turning;
            let round = f64::from(wireframe.angle) / 360.0 + node.turned;
            let signal = wireframe.signal(frame.now).filter(|_| turning);
            let round = (round.rem_euclid(1.0) * 65_536.0) as u16;
            // The place its dot follows, while one is known.
            let at = match value(&wireframe.bind) {
                Some(Value::Series(at)) if at.len() == 2 => Some((at[0], at[1])),
                _ => None,
            };
            (Shown::Turn(round, signal, at), 0)
        }
    };
    moving.animating |= node.tween.is_some() || node.play.is_some();
    let dirty = !node
        .painted
        .as_ref()
        .is_some_and(|(rect, was)| *rect == node.rect && *was == shown);
    // Where it was painted, if that is not where it is now: what is
    // left there is cleared too.
    let was = node.painted.as_ref().map(|(rect, _)| *rect);
    let was = was.filter(|was| *was != node.rect && was.w > 0.0 && was.h > 0.0);
    if dirty {
        node.painted = Some((node.rect, shown));
    }
    // An effect that is not playing covers nothing: what is under it is
    // not painted again with every value around it.
    let nothing = matches!(node.painted, Some((_, Shown::Anim(None)))) && !dirty;
    let area = match was {
        _ if nothing => Px::default(),
        Some(was) => {
            let (x, y) = (was.x.min(node.rect.x), was.y.min(node.rect.y));
            let right = (was.x + was.w).max(node.rect.x + node.rect.w);
            let bottom = (was.y + was.h).max(node.rect.y + node.rect.h);
            Px {
                x,
                y,
                w: right - x,
                h: bottom - y,
            }
        }
        None => node.rect,
    };
    leaves.push(Leaf {
        bounds: Bounds::of(area, pad, size.0, size.1),
        dirty,
    });
}

/// An element that paints where another is being painted again must be
/// painted again too, and so on until no more are touched.
fn spread(leaves: &mut [Leaf]) {
    if !leaves.iter().any(|leaf| leaf.dirty) {
        return;
    }
    loop {
        let mut more = false;
        for i in 0..leaves.len() {
            let bounds = leaves[i].bounds;
            if !leaves[i].dirty
                && leaves
                    .iter()
                    .any(|other| other.dirty && other.bounds.touches(bounds))
            {
                leaves[i].dirty = true;
                more = true;
            }
        }
        if !more {
            return;
        }
    }
}

/// Puts the static layer back over `bounds` of the shown picture.
fn restore(statics: &Pixmap, shown: &mut Pixmap, bounds: Bounds) {
    if bounds.is_empty() {
        return;
    }
    let stride = statics.width() as usize * 4;
    let (from, to) = (bounds.left as usize * 4, bounds.right as usize * 4);
    for y in bounds.top as usize..bounds.bottom as usize {
        let row = y * stride;
        shown.data_mut()[row + from..row + to]
            .copy_from_slice(&statics.data()[row + from..row + to]);
    }
}

/// DIPs a halo reaches around what it is the edge of.
const HALO_REACH: f32 = 3.0;
/// How dark a halo is where it is darkest (of 255), and how much a pixel's
/// blurred coverage counts for: a thin line still gets a clear edge.
const HALO_ALPHA: u32 = 200;
const HALO_GAIN: u32 = 3;

/// Writes `shown` into `haloed` with a soft edge of `dark` under it
/// (docs/specs/elements.md §4.20), for `again` and `reach` pixels around
/// it; returns the part written.
fn halo(
    shown: &Pixmap,
    haloed: &mut Pixmap,
    again: Bounds,
    reach: i32,
    dark: tiny_skia::ColorU8,
) -> Bounds {
    let (width, height) = (shown.width() as i32, shown.height() as i32);
    let grown = |b: Bounds| Bounds {
        left: (b.left - reach).max(0),
        top: (b.top - reach).max(0),
        right: (b.right + reach).min(width),
        bottom: (b.bottom + reach).min(height),
    };
    // What is written, and the coverage that can reach into it.
    let out = grown(again);
    let read = grown(out);
    if out.is_empty() {
        return out;
    }
    let (w, h) = (
        (read.right - read.left) as usize,
        (read.bottom - read.top) as usize,
    );
    let stride = width as usize * 4;
    let mut coverage = vec![0u8; w * h];
    for y in 0..h {
        let row = (read.top as usize + y) * stride + read.left as usize * 4;
        for x in 0..w {
            coverage[y * w + x] = shown.data()[row + x * 4 + 3];
        }
    }
    let mut other = vec![0u8; w * h];
    let radius = (reach as usize / 2).max(1);
    for _ in 0..2 {
        blur_across(&coverage, &mut other, w, radius);
        blur_down(&other, &mut coverage, w, radius);
    }
    let from = shown.data();
    let to = haloed.data_mut();
    for y in out.top..out.bottom {
        for x in out.left..out.right {
            let at = y as usize * stride + x as usize * 4;
            let edge = coverage[(y - read.top) as usize * w + (x - read.left) as usize];
            let edge = (u32::from(edge) * HALO_GAIN).min(255) * HALO_ALPHA / 255;
            // The picture over the edge, both with their alpha in them.
            let under = edge * (255 - u32::from(from[at + 3])) / 255;
            for (channel, dark) in [dark.red(), dark.green(), dark.blue()]
                .into_iter()
                .enumerate()
            {
                let c = u32::from(from[at + channel]) + u32::from(dark) * under / 255;
                to[at + channel] = c.min(255) as u8;
            }
            to[at + 3] = (u32::from(from[at + 3]) + under).min(255) as u8;
        }
    }
    out
}

/// Paints the listed elements that must be painted, in the tree's order.
/// `next` counts through `leaves` as [`update`] listed them.
#[allow(
    clippy::too_many_arguments,
    reason = "what a draw needs, passed down the tree"
)]
fn paint_dynamic(
    element: &Element,
    node: &mut Node,
    fonts: &mut Fonts,
    frame: &Frame<'_>,
    outline: Option<&room::Outline>,
    pixmap: &mut Pixmap,
    leaves: &[Leaf],
    next: &mut usize,
) {
    if let Kind::Group(group) = &element.kind {
        for (child, node) in group.children.iter().zip(&mut node.children) {
            paint_dynamic(child, node, fonts, frame, outline, pixmap, leaves, next);
        }
        return;
    }
    if is_label(element) {
        return;
    }
    let dirty = leaves.get(*next).is_some_and(|leaf| leaf.dirty);
    *next += 1;
    let rect = node.rect;
    if !dirty || rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    let Some((_, shown)) = node.painted.clone() else {
        return;
    };
    match (&element.kind, shown) {
        (Kind::Text(text), Shown::Text { token, .. }) => {
            if let Some(state) = node.text.as_mut() {
                paint_text(text, state, rect, fonts, frame.theme.color(token), pixmap);
            }
        }
        (
            Kind::Bar(bar),
            Shown::Meter {
                part: Some(part),
                token,
            },
        ) => {
            let fill = bar_fill(bar, part, rect);
            if fill.w < 0.5 || fill.h < 0.5 {
                return;
            }
            let color = frame.theme.color(token);
            if let Some(glow) = &node.glow {
                let lit = move |x: f32, y: f32| match bar.direction {
                    Direction::Right => x < fill.x + fill.w,
                    Direction::Left => x >= fill.x,
                    Direction::Down => y < fill.y + fill.h,
                    Direction::Up => y >= fill.y,
                };
                paint_glow(glow, pixmap, color, lit);
            }
            paint_bar_fill(bar, rect, fill, frame.scale, color, pixmap);
        }
        (
            Kind::Arc(arc),
            Shown::Meter {
                part: Some(part),
                token,
            },
        ) => {
            if arc.style != Gauge::Ring {
                gauge::lit(arc, (part, token), rect, frame.theme, frame.scale, pixmap);
                return;
            }
            if part <= 0.0 {
                return;
            }
            let color = match arc.own {
                Some(own) if token == arc.color => own_colour(own),
                _ => frame.theme.color(token),
            };
            if let Some(glow) = &node.glow {
                let (cx, cy) = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
                let sweep = arc.sweep.clamp(-360.0, 360.0);
                let (turn, whole) = (sweep.signum(), sweep.abs());
                let reach = whole * part;
                let lit = move |x: f32, y: f32| {
                    let angle = (y - cy).atan2(x - cx).to_degrees();
                    let along = ((angle - arc.start_angle) * turn).rem_euclid(360.0);
                    // In the gap between the ends, each half shows the
                    // glow of the end it is nearer to.
                    let past_start = along - whole > (360.0 - whole) / 2.0;
                    along <= reach || (along > whole && (past_start || part >= 1.0))
                };
                paint_glow(glow, pixmap, color, lit);
            }
            stroke_arc(arc, Some(part), rect, frame.scale, color, pixmap);
        }
        (Kind::Dial(dial), Shown::Value(Some(Value::Time(time)))) => {
            paint_dial_hands(dial, time, rect, frame, pixmap);
        }
        (Kind::Graph(graph), Shown::Value(value)) => {
            paint_graph(graph, value, rect, frame, pixmap);
        }
        (Kind::Histogram(histogram), Shown::Value(value)) => {
            paint_histogram(histogram, value, rect, frame, pixmap);
        }
        (Kind::Icon(icon), Shown::Value(Some(Value::Text(name)))) => {
            if let Some(glyph) = Glyph::named(&name) {
                icon.paint(glyph, rect, None, frame, pixmap);
            }
        }
        (Kind::Icon(icon), Shown::Sky(Some(Value::Text(name)), tick)) => {
            if let Some(glyph) = Glyph::named(&name) {
                icon.paint(glyph, rect, Some(tick as f32 / 1000.0), frame, pixmap);
            }
        }
        (Kind::Image(image), Shown::Value(Some(Value::Image(picture)))) => {
            paint_image(image, &picture, &mut node.tinted, rect, frame, pixmap);
        }
        (Kind::Table(table), Shown::Value(Some(Value::Table(rows)))) => {
            if let Some(face) = &node.face {
                table.paint_rows(&rows, face, &mut node.rows, rect, fonts, frame, pixmap);
            }
        }
        (Kind::Console(console), Shown::Lines(Some(lines))) => {
            if let Some(face) = &node.face {
                let (look, rows) = (&mut node.look, &mut node.rows);
                console.paint(&lines, look, face, rows, rect, fonts, frame, pixmap);
            }
        }
        (Kind::Chart(chart), Shown::Shares(Some(shares))) => {
            chart.paint_slices(&shares, rect, frame, pixmap);
        }
        (Kind::Brackets(brackets), Shown::Anim(Some(grown))) => {
            let grown = f32::from(grown) / 10_000.0;
            match outline {
                Some(outline) => outline.brackets(brackets, grown, frame, pixmap),
                None => brackets.paint(grown, rect, frame, pixmap),
            }
        }
        (Kind::Scenery(scenery), Shown::Sky(_, part)) => {
            scenery.paint(part as f32 / 100_000.0, rect, frame, pixmap);
        }
        (Kind::Ticker(ticker), Shown::Sky(value, _)) => {
            if let Some(face) = node.face.clone() {
                let state = node.ticker.get_or_insert_with(Box::default);
                ticker.paint(value.as_ref(), rect, frame, (fonts, &face), state, pixmap);
            }
        }
        (Kind::Map(map), Shown::Map(minute, at, signal)) => {
            map.paint(minute, at, signal, rect, frame, pixmap);
        }
        (Kind::Wireframe(wireframe), Shown::Turn(round, signal, at)) => {
            wireframe.paint(f32::from(round) / 65_536.0, signal, at, rect, frame, pixmap);
        }
        (Kind::Code(code), Shown::Code(_)) => {
            if let Some(state) = &mut node.code {
                code.paint(state, rect, fonts, frame, pixmap);
            }
        }
        (Kind::Terminal(terminal), Shown::Code(_)) => {
            if let Some(state) = &mut node.terminal {
                terminal.paint(state, rect, fonts, frame, pixmap);
            }
        }
        (Kind::Dock(dock), Shown::Dock(Some(items), _)) => {
            if let Some(face) = &node.face {
                let (state, pictures) = (&node.dock, &mut node.pictures);
                dock.paint(&items, state, pictures, rect, face, fonts, frame, pixmap);
            }
        }
        (Kind::Anim(anim), Shown::Anim(Some(through))) => {
            anim.paint(f32::from(through) / 10_000.0, rect, frame, pixmap);
        }
        _ => {}
    }
}

/// One of the three blurs a glow is made of, in pixels; `None` for a
/// glow that would not be seen.
fn glow_step(glow: Glow, scale: f32) -> Option<usize> {
    (glow.radius > 0.0 && glow.strength > 0.0)
        .then(|| ((glow.radius * scale / 3.0).round() as usize).max(1))
}

/// How far a glow reaches past its element, in pixels.
fn glow_reach(glow: Option<Glow>, scale: f32) -> i32 {
    glow.and_then(|glow| glow_step(glow, scale))
        .map_or(0, |step| 3 * step as i32)
}

/// A blur spreads a thin line's coverage thin; this brings it back to
/// something seen at strength 1.
const GLOW_GAIN: f32 = 2.5;
/// No glow is made for an element larger than this a side.
const GLOW_MAX_SIDE: i32 = 4096;

/// The blurred coverage of what `shape` draws at the rectangle it is
/// given, which is `rect` moved into a picture with room for the blur.
fn glow_mask(
    rect: Px,
    glow: Glow,
    scale: f32,
    shape: impl FnOnce(&mut Pixmap, Px),
) -> Option<GlowMask> {
    let step = glow_step(glow, scale)?;
    let reach = 3 * step as i32;
    let (x, y) = (rect.x.floor() as i32 - reach, rect.y.floor() as i32 - reach);
    let w = (rect.x + rect.w).ceil() as i32 + reach - x;
    let h = (rect.y + rect.h).ceil() as i32 + reach - y;
    if w > GLOW_MAX_SIDE || h > GLOW_MAX_SIDE {
        return None;
    }
    let mut picture = Pixmap::new(w as u32, h as u32)?;
    shape(
        &mut picture,
        Px {
            x: rect.x - x as f32,
            y: rect.y - y as f32,
            ..rect
        },
    );
    let w = w as usize;
    let mut alpha: Vec<u8> = picture.pixels().iter().map(|p| p.alpha()).collect();
    let mut other = vec![0; alpha.len()];
    for _ in 0..3 {
        blur_across(&alpha, &mut other, w, step);
        blur_down(&other, &mut alpha, w, step);
    }
    let gain = glow.strength.min(1.0) * GLOW_GAIN;
    for a in &mut alpha {
        *a = (f32::from(*a) * gain).min(255.0) as u8;
    }
    Some(GlowMask {
        x,
        y,
        w: w as u32,
        alpha,
    })
}

/// Averages each sample of every row, `w` long, with its `radius`
/// neighbours on both sides.
fn blur_across(from: &[u8], to: &mut [u8], w: usize, radius: usize) {
    let window = (2 * radius + 1) as u32;
    for (from, to) in from.chunks_exact(w).zip(to.chunks_exact_mut(w)) {
        let mut sum: u32 = from.iter().take(radius + 1).map(|&v| u32::from(v)).sum();
        for (i, to) in to.iter_mut().enumerate() {
            *to = (sum / window) as u8;
            if let Some(&next) = from.get(i + radius + 1) {
                sum += u32::from(next);
            }
            if i >= radius {
                sum -= u32::from(from[i - radius]);
            }
        }
    }
}

/// The same down every column, a row at a time: a column at a time would
/// fetch another line of memory for every sample.
fn blur_down(from: &[u8], to: &mut [u8], w: usize, radius: usize) {
    let window = (2 * radius + 1) as u32;
    let row = |y: usize| from.get(y * w..(y + 1) * w);
    let mut sums = vec![0u32; w];
    for y in 0..=radius {
        for (sum, &v) in sums.iter_mut().zip(row(y).unwrap_or_default()) {
            *sum += u32::from(v);
        }
    }
    for (y, to) in to.chunks_exact_mut(w).enumerate() {
        for (to, &sum) in to.iter_mut().zip(&sums) {
            *to = (sum / window) as u8;
        }
        for (sum, &v) in sums.iter_mut().zip(row(y + radius + 1).unwrap_or_default()) {
            *sum += u32::from(v);
        }
        if y >= radius {
            for (sum, &v) in sums.iter_mut().zip(row(y - radius).unwrap_or_default()) {
                *sum -= u32::from(v);
            }
        }
    }
}

/// Draws `color` through `mask` wherever `lit` says the pixel's middle
/// belongs to the part that glows.
fn paint_glow(
    mask: &GlowMask,
    pixmap: &mut Pixmap,
    color: tiny_skia::Color,
    lit: impl Fn(f32, f32) -> bool,
) {
    let c = color.to_color_u8();
    let (width, height) = (pixmap.width() as i32, pixmap.height() as i32);
    let pixels = pixmap.pixels_mut();
    for (row, line) in mask.alpha.chunks_exact(mask.w as usize).enumerate() {
        let py = mask.y + row as i32;
        if py < 0 || py >= height {
            continue;
        }
        for (column, &coverage) in line.iter().enumerate() {
            let px = mask.x + column as i32;
            if coverage == 0 || px < 0 || px >= width || !lit(px as f32 + 0.5, py as f32 + 0.5) {
                continue;
            }
            let alpha = u32::from(coverage) * u32::from(c.alpha()) / 255;
            let i = (py * width + px) as usize;
            pixels[i] = over(pixels[i], c.red(), c.green(), c.blue(), alpha);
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

pub(crate) fn solid(color: tiny_skia::Color) -> Paint<'static> {
    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    paint.set_color(color);
    paint
}

/// The colour a text is drawn in: its own, a threshold's, or the dim one
/// when a value is missing.
fn text_token(text: &Text, state: &TextState, frame: &Frame<'_>) -> Token {
    if state.complete {
        let own = text.bind.as_deref().and_then(frame.values);
        level(&own).map_or(text.color, |v| text.thresholds.token(v, text.color))
    } else {
        Token::TextDim
    }
}

fn paint_text(
    text: &Text,
    state: &mut TextState,
    rect: Px,
    fonts: &mut Fonts,
    color: tiny_skia::Color,
    pixmap: &mut Pixmap,
) {
    if text.lcd {
        let size = text.size * state.scale;
        state.drawn_width = lcd::paint(&state.full, size, text.align, rect, color, pixmap);
        return;
    }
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
        &color.into(),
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
    // The most characters that fit: first about where the line as it is
    // set passes the width, then by halving what is left.
    let over = line.stops().into_iter().find(|(_, end)| *end > width);
    let near = over.map_or(ends.len(), |(at, _)| ends.partition_point(|&end| end < at));
    let (mut fits, mut too_many) = (0, ends.len());
    let mut tries = [near, near.saturating_sub(1), near.saturating_sub(2)].into_iter();
    while fits + 1 < too_many {
        let near = tries.find(|&n| fits < n && n < too_many);
        let middle = near.unwrap_or((fits + too_many) / 2);
        if try_len(fonts, line, middle) <= width {
            fits = middle;
        } else {
            too_many = middle;
        }
    }
    try_len(fonts, line, fits)
}

/// The filled part of a bar whose whole is `rect`.
fn bar_fill(bar: &Bar, part: f32, rect: Px) -> Px {
    match bar.direction {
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
    }
}

/// Fills `fill`, a part of the bar at `whole` (or all of it), with the
/// bar's corners.
fn paint_bar_fill(
    bar: &Bar,
    whole: Px,
    fill: Px,
    scale: f32,
    color: tiny_skia::Color,
    pixmap: &mut Pixmap,
) {
    let radius = bar
        .radius
        .map_or(f32::MAX, |r| r * scale)
        .min(whole.w / 2.0)
        .min(whole.h / 2.0);
    if let Some(path) = rounded_rect(fill.x, fill.y, fill.w, fill.h, radius) {
        pixmap.fill_path(
            &path,
            &solid(color),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}

/// Adds the arc from `from` to `to` (degrees, clockwise from three
/// o'clock) of the circle at (`cx`, `cy`) as its own piece of the path.
fn push_arc(path: &mut PathBuilder, cx: f32, cy: f32, r: f32, from: f32, to: f32) {
    arc_on(path, (cx, cy), r, (from, to), false);
}

/// The same arc; `joined`, it carries on from where the path is, with a
/// line to where the arc begins.
fn arc_on(
    path: &mut PathBuilder,
    (cx, cy): (f32, f32),
    r: f32,
    (from, to): (f32, f32),
    joined: bool,
) {
    // A cubic follows a circle closely over a quarter turn or less.
    let pieces = ((to - from).abs() / 90.0).ceil().max(1.0) as usize;
    let step = (to - from).to_radians() / pieces as f32;
    let handle = 4.0 / 3.0 * (step / 4.0).tan() * r;
    let mut angle = from.to_radians();
    let start = (cx + r * angle.cos(), cy + r * angle.sin());
    if joined {
        path.line_to(start.0, start.1);
    } else {
        path.move_to(start.0, start.1);
    }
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

/// The part of a ring that is lit for `part` of its range: with
/// segments, whole ones.
fn lit_part(arc: &ArcMeter, part: f32) -> f32 {
    if arc.segments == 0 {
        part
    } else {
        (part * arc.segments as f32).round() / arc.segments as f32
    }
}

/// Strokes a ring in `rect`: all of it for `None` (the track), or what
/// is lit at `part` of its range.
/// A line from `from` to `to` of a dial's radius, `turn` of a circle
/// clockwise from twelve o'clock, about (`cx`, `cy`), with round ends.
fn dial_line(
    (cx, cy, r): (f32, f32, f32),
    turn: f32,
    (from, to): (f32, f32),
    width: f32,
    color: tiny_skia::Color,
    pixmap: &mut Pixmap,
) {
    let (sin, cos) = (turn * std::f32::consts::TAU).sin_cos();
    let mut path = PathBuilder::new();
    path.move_to(cx + r * from * sin, cy - r * from * cos);
    path.line_to(cx + r * to * sin, cy - r * to * cos);
    let stroke = Stroke {
        width,
        line_cap: LineCap::Round,
        ..Stroke::default()
    };
    if let Some(path) = path.finish() {
        pixmap.stroke_path(&path, &solid(color), &stroke, Transform::identity(), None);
    }
}

/// The centre and radius of a dial in `rect`.
fn dial_circle(rect: Px, scale: f32) -> Option<(f32, f32, f32)> {
    // Room for a round end at the rim.
    let r = rect.w.min(rect.h) / 2.0 - scale;
    (r > 0.0).then_some((rect.x + rect.w / 2.0, rect.y + rect.h / 2.0, r))
}

/// A dial's twelve hour marks, the quarters longer and thicker.
fn paint_dial_marks(rect: Px, scale: f32, color: tiny_skia::Color, pixmap: &mut Pixmap) {
    let Some(circle) = dial_circle(rect, scale) else {
        return;
    };
    for hour in 0..12u8 {
        let (from, width) = if hour % 3 == 0 {
            (0.84, 2.5)
        } else {
            (0.9, 1.5)
        };
        let turn = f32::from(hour) / 12.0;
        dial_line(circle, turn, (from, 1.0), width * scale, color, pixmap);
    }
}

/// How far from a dial's centre its hour numbers are, of its radius, and
/// how tall they are, of its radius.
const DIAL_NUMBERS_AT: f32 = 0.68;
const DIAL_NUMBERS_SIZE: f32 = 0.2;

/// A dial's hours, 1 to 12, inside its marks. Drawn with the static
/// layer, so the twelve lines are made on a new size, theme or scale only.
fn paint_dial_numbers(
    rect: Px,
    scale: f32,
    face: &Face,
    fonts: &mut Fonts,
    color: tiny_skia::Color,
    pixmap: &mut Pixmap,
) {
    let Some((cx, cy, r)) = dial_circle(rect, scale) else {
        return;
    };
    let size = r * DIAL_NUMBERS_SIZE;
    // Under five pixels a number is a smudge: the marks alone say more.
    if size < 5.0 {
        return;
    }
    let clip = (
        rect.x.floor() as i32,
        rect.y.floor() as i32,
        (rect.x + rect.w).ceil() as i32,
        (rect.y + rect.h).ceil() as i32,
    );
    let mut number = String::with_capacity(2);
    for hour in 1..=12u8 {
        number.clear();
        // Infallible for a `String`.
        let _ = std::fmt::Write::write_fmt(&mut number, format_args!("{hour}"));
        let mut line = fonts.line(face, &number, size, false);
        let (w, h) = fonts.measure(&mut line);
        let (sin, cos) = (f32::from(hour) / 12.0 * std::f32::consts::TAU).sin_cos();
        let x = cx + r * DIAL_NUMBERS_AT * sin - w / 2.0;
        let y = cy - r * DIAL_NUMBERS_AT * cos - h / 2.0;
        fonts.draw_within(
            &mut line,
            pixmap,
            x.round() as i32,
            y.round() as i32,
            &color.into(),
            clip,
        );
    }
}

/// A dial's hands at `time`: the hour hand moving with the minutes, the
/// minute hand on its minute, the second hand on its second, and the pin.
fn paint_dial_hands(
    dial: &Dial,
    time: zenith_core::value::Time,
    rect: Px,
    frame: &Frame<'_>,
    pixmap: &mut Pixmap,
) {
    let Some(circle) = dial_circle(rect, frame.scale) else {
        return;
    };
    let t = time.local();
    let (hour, minute, second) = (t.hour as f32, t.minute as f32, t.second as f32);
    let hands = frame.theme.color(dial.hands);
    let scale = frame.scale;
    let hour_turn = (hour % 12.0 + minute / 60.0) / 12.0;
    dial_line(circle, hour_turn, (0.0, 0.5), 3.5 * scale, hands, pixmap);
    dial_line(
        circle,
        minute / 60.0,
        (0.0, 0.74),
        2.5 * scale,
        hands,
        pixmap,
    );
    let pin = frame.theme.color(dial.second);
    if dial.seconds {
        dial_line(
            circle,
            second / 60.0,
            (-0.12, 0.82),
            1.5 * scale,
            pin,
            pixmap,
        );
    }
    if let Some(path) = PathBuilder::from_circle(circle.0, circle.1, 3.0 * scale) {
        pixmap.fill_path(
            &path,
            &solid(pin),
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}

fn stroke_arc(
    arc: &ArcMeter,
    part: Option<f32>,
    rect: Px,
    scale: f32,
    color: tiny_skia::Color,
    pixmap: &mut Pixmap,
) {
    let thickness = (arc.thickness * scale).min(rect.w.min(rect.h) / 2.0);
    let r = rect.w.min(rect.h) / 2.0 - thickness / 2.0;
    if r <= 0.0 || thickness <= 0.0 {
        return;
    }
    let (cx, cy) = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
    let sweep = arc.sweep.clamp(-360.0, 360.0);
    let part = part.unwrap_or(1.0);
    let mut path = PathBuilder::new();
    if arc.segments == 0 {
        if part > 0.0 {
            push_arc(
                &mut path,
                cx,
                cy,
                r,
                arc.start_angle,
                arc.start_angle + sweep * part,
            );
        }
    } else {
        let step = sweep / arc.segments as f32;
        let on = (part * arc.segments as f32).round() as u32;
        for i in 0..on.min(arc.segments) {
            // A quarter of each step is the gap, half of it at either end.
            let from = arc.start_angle + step * (i as f32 + 0.125);
            push_arc(&mut path, cx, cy, r, from, from + step * 0.75);
        }
    }
    let stroke = Stroke {
        width: thickness,
        line_cap: LineCap::Butt,
        ..Stroke::default()
    };
    if let Some(path) = path.finish() {
        pixmap.stroke_path(&path, &solid(color), &stroke, Transform::identity(), None);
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

/// Draws the eight grips a selected widget is resized by (FEAT-0114) on
/// `rgba` (premultiplied, `size` pixels): a square of `color` with a rim of
/// `edge` at each corner and at the middle of each edge.
pub fn grips(
    rgba: &mut [u8],
    size: (u32, u32),
    (color, edge): (tiny_skia::Color, tiny_skia::Color),
    scale: f32,
) {
    let Some(mut pixmap) = tiny_skia::PixmapMut::from_bytes(rgba, size.0, size.1) else {
        return;
    };
    let (w, h) = (size.0 as f32, size.1 as f32);
    let side = (9.0 * scale).round().min(w / 3.0).min(h / 3.0);
    let rim = scale.round().max(1.0);
    for (fx, fy) in [
        (0.0, 0.0),
        (0.5, 0.0),
        (1.0, 0.0),
        (0.0, 0.5),
        (1.0, 0.5),
        (0.0, 1.0),
        (0.5, 1.0),
        (1.0, 1.0),
    ] {
        let (x, y) = (((w - side) * fx).round(), ((h - side) * fy).round());
        let transform = Transform::identity();
        if let Some(outer) = tiny_skia::Rect::from_xywh(x, y, side, side) {
            pixmap.fill_rect(outer, &solid(edge), transform, None);
        }
        let inner =
            tiny_skia::Rect::from_xywh(x + rim, y + rim, side - 2.0 * rim, side - 2.0 * rim);
        if let Some(inner) = inner {
            pixmap.fill_rect(inner, &solid(color), transform, None);
        }
    }
}

/// Draws a frame line of `color` just inside the edge of `rgba` (premultiplied,
/// `width` × `height`), following corners of `radius` DIPs: the accent frame
/// a widget flashes when Settings identifies it.
pub fn outline(
    rgba: &mut [u8],
    width: u32,
    height: u32,
    color: tiny_skia::Color,
    scale: f32,
    (shape, radius, raised): ((PanelShape, Flip), f32, Option<Raised>),
) {
    if shape.0 != PanelShape::Rounded {
        let size = (width, height);
        let Some(outline) = room::Outline::new(shape, size, radius * scale, raised) else {
            return;
        };
        let Some(mut drawn) = Pixmap::new(width, height) else {
            return;
        };
        outline.line(color, (3.0 * scale).max(2.0), &mut drawn);
        if let Some(mut pixmap) = tiny_skia::PixmapMut::from_bytes(rgba, width, height) {
            let paint = tiny_skia::PixmapPaint::default();
            pixmap.draw_pixmap(0, 0, drawn.as_ref(), &paint, Transform::identity(), None);
        }
        return;
    }
    let Some(mut pixmap) = tiny_skia::PixmapMut::from_bytes(rgba, width, height) else {
        return;
    };
    let line = (3.0 * scale).max(2.0);
    let inset = line / 2.0;
    let Some(path) = rounded_rect(
        inset,
        inset,
        width as f32 - line,
        height as f32 - line,
        (radius * scale - inset).max(0.0),
    ) else {
        return;
    };
    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    paint.set_color(color);
    let stroke = Stroke {
        width: line,
        ..Stroke::default()
    };
    pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
}

impl Scene {
    /// What the last [`Scene::render`] laid out badly, one line each: a
    /// child of a row, column or grid outside its group or over the one
    /// before it, an element outside an absolute group, a text cut off at
    /// the top or bottom, a label (a text that shows no value) cut short,
    /// and a value's text shortened with an ellipsis, which the caller may
    /// allow for user data of any length (ui.md, Text). For the tests that
    /// choose each widget's minimum size.
    pub fn layout_problems(&self, scale: f32) -> Vec<String> {
        let mut problems = Vec::new();
        let shape = self.outline.as_ref();
        check_layout(&self.root, &self.node, scale, shape, "root", &mut problems);
        if let Some(outline) = &self.outline {
            check_shape(&self.root, &self.node, outline, "root", &mut problems);
        }
        problems
    }
}

/// What of `element` is drawn past the panel's edge.
fn check_shape(
    element: &Element,
    node: &Node,
    outline: &room::Outline,
    path: &str,
    problems: &mut Vec<String>,
) {
    let mut rect = node.rect;
    match &element.kind {
        Kind::Group(group) => {
            for (n, (child, node)) in group.children.iter().zip(&node.children).enumerate() {
                check_shape(child, node, outline, &format!("{path}/{n}"), problems);
            }
            return;
        }
        // Only the words count, not the room round them.
        Kind::Text(text) => {
            let Some(state) = &node.text else { return };
            let left = rect.w - state.drawn_width;
            rect.x += match text.align {
                Align::Start => 0.0,
                Align::Center => left / 2.0,
                Align::End => left,
            };
            rect.w = state.drawn_width;
        }
        Kind::Bar(_) | Kind::Graph(_) | Kind::Histogram(_) | Kind::Icon(_) => {}
        // Round, bent along the edge, or cut line by line.
        _ => return,
    }
    if rect.w > 0.0 && rect.h > 0.0 && !outline.holds(rect) {
        problems.push(format!("{path}: {rect:?} is past the panel's edge"));
    }
}

fn check_layout(
    element: &Element,
    node: &Node,
    scale: f32,
    shape: Option<&room::Outline>,
    path: &str,
    problems: &mut Vec<String>,
) {
    // Rounding to whole pixels moves an edge by up to one.
    const SLACK: f32 = 1.0;
    let r = node.rect;
    if let (Kind::Text(text), Some(state)) = (&element.kind, &node.text) {
        if state.natural.1 > r.h + SLACK {
            problems.push(format!(
                "{path}: a text {:.0} px high in {:.0} px",
                state.natural.1, r.h
            ));
        }
        if !text.format.has_fields() && state.natural.0 > r.w + SLACK {
            problems.push(format!(
                "{path}: the label \"{}\" is {:.0} px wide in {:.0} px",
                state.full, state.natural.0, r.w
            ));
        } else if state.fitted.is_some() {
            problems.push(format!("{path}: the value \"{}\" is cut short", state.full));
        }
    }
    let Kind::Group(group) = &element.kind else {
        return;
    };
    let pad = group.padding * scale;
    let inner = Px {
        x: r.x + pad,
        y: r.y + pad,
        w: r.w - 2.0 * pad,
        h: r.h - 2.0 * pad,
    };
    let mut before: Option<Px> = None;
    for (n, (child, node)) in group.children.iter().zip(&node.children).enumerate() {
        let c = node.rect;
        let at = format!("{path}/{n}");
        if child.title
            && let Some((_, high)) = shape.and_then(room::Outline::raised)
        {
            // In the raised part, not in its group: above all the rest.
            if c.y + c.h > high + SLACK {
                problems.push(format!("{at}: the title is under the raised part"));
            }
            let mut parts = Vec::new();
            room::leaves(child, node, &mut parts);
            for (part, node) in parts {
                check_layout(part, node, scale, shape, &at, problems);
            }
            continue;
        }
        let outside = c.x < inner.x - SLACK
            || c.y < inner.y - SLACK
            || c.x + c.w > inner.x + inner.w + SLACK
            || c.y + c.h > inner.y + inner.h + SLACK;
        // In a shape, a widget's mark goes where there is room for it.
        let mark = shape.is_some() && matches!(child.kind, Kind::Icon(_));
        if outside && !mark {
            problems.push(format!("{at}: {c:?} is outside its group's {inner:?}"));
        }
        if group.layout != Layout::Absolute
            && let Some(b) = before
        {
            let apart = match group.layout {
                // In a panel of another shape, a row may be stacked.
                Layout::Row => b.x + b.w <= c.x + SLACK || b.y + b.h <= c.y + SLACK,
                Layout::Column => b.y + b.h <= c.y + SLACK,
                _ => {
                    b.x + b.w <= c.x + SLACK || c.x + c.w <= b.x + SLACK || b.y + b.h <= c.y + SLACK
                }
            };
            if !apart {
                problems.push(format!("{at}: {c:?} overlaps {b:?}"));
            }
        }
        before = Some(c);
        check_layout(child, node, scale, shape, &at, problems);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FrameClock;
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
        show(scene, fonts, values, 0, true).0
    }

    /// The rectangle a draw painted again: x, y, width, height.
    type Changed = (u32, u32, u32, u32);

    /// Draws at `ms` on a clear background: the picture, the rectangle
    /// that was drawn again, and whether a meter is still moving.
    fn show(
        scene: &mut Scene,
        fonts: &mut Fonts,
        values: &[(&str, Value)],
        ms: u64,
        animations: bool,
    ) -> (Pixmap, Option<Changed>, bool) {
        show_with(scene, fonts, values, ms, animations, false)
    }

    /// [`show`], with a halo or without.
    fn show_with(
        scene: &mut Scene,
        fonts: &mut Fonts,
        values: &[(&str, Value)],
        ms: u64,
        animations: bool,
        halo: bool,
    ) -> (Pixmap, Option<Changed>, bool) {
        let theme = Theme::nova();
        let locale = Locale::fallback();
        let lookup = |key: &str| {
            values
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| v.clone())
        };
        let drawn = scene
            .render(
                fonts,
                &Frame {
                    theme: &theme,
                    locale: &locale,
                    values: &lookup,
                    scale: 1.0,
                    background: Color::TRANSPARENT,
                    radius: 0.0,
                    now: Duration::from_millis(ms),
                    animations,
                    picture: None,
                    halo,
                    effects: animations,
                    turning: animations,
                    scrolling: animations,
                },
                W,
                H,
            )
            .unwrap();
        (drawn.pixmap.clone(), drawn.changed, drawn.animating)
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

    /// How much of `token`'s colour is drawn in the box from (`x0`, `y0`)
    /// to (`x1`, `y1`): pixels at least half covered by it.
    fn ink(pixmap: &Pixmap, token: Token, (x0, y0, x1, y1): (u32, u32, u32, u32)) -> usize {
        let c = Theme::nova().color(token).to_color_u8();
        let mut n = 0;
        for y in y0..y1 {
            for x in x0..x1 {
                let p = pixmap.pixel(x, y).unwrap().demultiply();
                if p.alpha() > 127
                    && p.red().abs_diff(c.red()) < 6
                    && p.green().abs_diff(c.green()) < 6
                    && p.blue().abs_diff(c.blue()) < 6
                {
                    n += 1;
                }
            }
        }
        n
    }

    fn dial(seconds: bool) -> Element {
        Element::new(Kind::Dial(Dial {
            bind: key("t"),
            seconds,
            ..Dial::default()
        }))
    }

    fn time_of(hour: i64, minute: i64, second: i64) -> Value {
        Value::Time(zenith_core::value::Time {
            unix_ms: (hour * 3600 + minute * 60 + second) * 1000,
            offset_minutes: 0,
        })
    }

    #[test]
    fn a_widgets_own_font_draws_its_role_and_no_other() {
        use zenith_core::fonts::Bundled;
        let mono = || {
            let mut text = Text::new("Hello 123").unwrap();
            text.role = Role::WidgetMono;
            Element::new(Kind::Text(text))
        };
        let draw_with = |own: &InstanceFonts| {
            let mut fonts = Fonts::bundled();
            let mut scene = Scene::with_fonts(mono(), &mut fonts, &UserFonts::default(), own);
            draw_scene(&mut scene, &mut fonts, &[])
        };
        let plain = draw(mono(), &[]);
        assert_eq!(draw_with(&InstanceFonts::default()).data(), plain.data());
        // Its own mono font is another face: another picture.
        let mut own = InstanceFonts::default();
        own.set(Role::WidgetMono, FontId::Bundled(Bundled::Orbitron));
        assert_ne!(draw_with(&own).data(), plain.data());
        // Its own display font is not what a mono text is drawn in.
        let mut other = InstanceFonts::default();
        other.set(Role::WidgetDisplay, FontId::Bundled(Bundled::FiraCodeNf));
        assert_eq!(draw_with(&other).data(), plain.data());
    }

    #[test]
    fn a_dial_points_its_hands_at_the_time() {
        // The dial is centred at (60, 30) with a radius of 29. At 3:00:30
        // the hour hand points right, the minute hand up, the second down.
        let pixmap = draw(dial(true), &[("t", time_of(3, 0, 30))]);
        assert!(ink(&pixmap, Token::Text, (64, 29, 73, 31)) >= 14, "hour");
        assert!(ink(&pixmap, Token::Text, (59, 10, 61, 26)) >= 24, "minute");
        assert!(
            ink(&pixmap, Token::AccentAlt, (59, 34, 61, 52)) >= 18,
            "second"
        );
        // Nothing of a hand where none points: left of the pin.
        assert_eq!(ink(&pixmap, Token::Text, (36, 20, 54, 40)), 0);
        assert_eq!(ink(&pixmap, Token::AccentAlt, (36, 20, 54, 40)), 0);
        // The hour hand has moved half way to four by 3:30, and at 15:30
        // it is where it is at 3:30.
        let half = draw(dial(true), &[("t", time_of(3, 30, 0))]);
        assert_eq!(ink(&half, Token::Text, (70, 29, 73, 30)), 0);
        assert!(ink(&half, Token::Text, (66, 30, 74, 36)) >= 10);
        let afternoon = draw(dial(true), &[("t", time_of(15, 30, 0))]);
        assert_eq!(half.data(), afternoon.data());
    }

    #[test]
    fn a_dial_without_seconds_has_no_second_hand_and_one_with_no_time_no_hands() {
        let pixmap = draw(dial(false), &[("t", time_of(3, 0, 30))]);
        assert_eq!(ink(&pixmap, Token::AccentAlt, (59, 36, 61, 52)), 0);
        assert!(ink(&pixmap, Token::Text, (59, 10, 61, 26)) >= 24);
        // The hour marks are there with or without a time: twelve o'clock's.
        for values in [
            vec![],
            vec![("t", Value::Unavailable(Arc::from("no clock")))],
        ] {
            let bare = draw(dial(true), &values);
            assert!(ink(&bare, Token::TextDim, (59, 1, 61, 6)) >= 6);
            assert_eq!(ink(&bare, Token::Text, (0, 0, W, H)), 0);
            assert_eq!(ink(&bare, Token::AccentAlt, (0, 0, W, H)), 0);
        }
    }

    #[test]
    fn a_dial_numbers_its_hours_only_when_asked_and_with_the_static_layer() {
        let numbered = || {
            Element::new(Kind::Dial(Dial {
                bind: key("t"),
                numbers: true,
                ..Dial::default()
            }))
        };
        // With no time there are no hands: what is in the main text colour
        // is the numbers, twelve's under its mark and none at the centre.
        let bare = draw(numbered(), &[]);
        assert!(ink(&bare, Token::Text, (0, 0, W, H)) >= 12);
        assert!(ink(&bare, Token::Text, (52, 4, 68, 18)) >= 1, "twelve");
        assert_eq!(ink(&bare, Token::Text, (54, 24, 66, 36)), 0);
        // The marks are still there, and a dial not asked has no numbers.
        assert!(ink(&bare, Token::TextDim, (59, 1, 61, 6)) >= 6);
        // Without its marks the numbers are all there is.
        let unmarked = draw(
            Element::new(Kind::Dial(Dial {
                bind: key("t"),
                numbers: true,
                marks: false,
                ..Dial::default()
            })),
            &[],
        );
        assert_eq!(ink(&unmarked, Token::TextDim, (0, 0, W, H)), 0);
        assert!(ink(&unmarked, Token::Text, (0, 0, W, H)) >= 12);
        assert_eq!(ink(&draw(dial(true), &[]), Token::Text, (0, 0, W, H)), 0);
        // They belong to the static layer: a new second leaves it alone.
        let mut fonts = Fonts::bundled();
        let mut scene = Scene::new(numbered(), &mut fonts, &UserFonts::default());
        show(&mut scene, &mut fonts, &[("t", time_of(3, 0, 30))], 0, true);
        let built = scene.static_builds();
        show(&mut scene, &mut fonts, &[("t", time_of(3, 0, 31))], 0, true);
        assert_eq!(scene.static_builds(), built);
    }

    #[test]
    fn a_new_second_draws_the_dial_again_and_the_same_one_draws_nothing() {
        let mut fonts = Fonts::bundled();
        let mut scene = Scene::new(dial(true), &mut fonts, &UserFonts::default());
        let (_, first, _) = show(&mut scene, &mut fonts, &[("t", time_of(3, 0, 30))], 0, true);
        assert!(first.is_some());
        let (_, same, _) = show(&mut scene, &mut fonts, &[("t", time_of(3, 0, 30))], 0, true);
        assert_eq!(same, None);
        let (next, changed, moving) =
            show(&mut scene, &mut fonts, &[("t", time_of(3, 0, 45))], 0, true);
        assert!(changed.is_some());
        assert!(!moving, "a dial runs no frame clock");
        // The second hand is now at nine o'clock, and no longer at six.
        assert!(ink(&next, Token::AccentAlt, (38, 29, 56, 31)) >= 18);
        assert_eq!(ink(&next, Token::AccentAlt, (59, 38, 61, 52)), 0);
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
    fn the_background_is_under_everything() {
        let mut fonts = Fonts::bundled();
        let mut scene = Scene::new(bar(Direction::Right), &mut fonts, &UserFonts::default());
        let theme = Theme::nova();
        let locale = Locale::fallback();
        let drawn = scene
            .render(
                &mut fonts,
                &Frame {
                    theme: &theme,
                    locale: &locale,
                    values: &|_| None,
                    scale: 2.0,
                    background: Color::WHITE,
                    radius: 0.0,
                    now: Duration::ZERO,
                    animations: true,
                    picture: None,
                    halo: false,
                    effects: true,
                    turning: true,
                    scrolling: true,
                },
                W,
                H,
            )
            .unwrap();
        // At scale 2 the bar is at (20, 40), 200 by 20, cut by the pixmap.
        assert_eq!(drawn.pixmap.pixel(5, 5).unwrap().red(), 255);
        assert_eq!(count(drawn.pixmap, Token::PanelLine), 100 * 20);
    }

    /// The middle of the top edge, `first` pixels in and six pixels in, of
    /// a white rounded panel drawn in `theme`.
    fn top_edge(theme: &Theme, first: u32) -> ([u8; 3], [u8; 3]) {
        let mut fonts = Fonts::bundled();
        let mut scene = Scene::new(bar(Direction::Right), &mut fonts, &UserFonts::default());
        let locale = Locale::fallback();
        let drawn = scene
            .render(
                &mut fonts,
                &Frame {
                    theme,
                    locale: &locale,
                    values: &|_| None,
                    scale: 1.0,
                    background: Color::WHITE,
                    radius: 12.0,
                    now: Duration::ZERO,
                    animations: true,
                    picture: None,
                    halo: false,
                    effects: true,
                    turning: true,
                    scrolling: true,
                },
                W,
                H,
            )
            .unwrap();
        let at = |y| {
            let p = drawn.pixmap.pixel(W / 2, y).unwrap();
            [p.red(), p.green(), p.blue()]
        };
        (at(first), at(6))
    }

    #[test]
    fn a_widgets_own_outline_is_drawn_in_its_colour_width_and_opacity() {
        // Four DIPs of red: the edge is red and the panel inside is not.
        let thick = Theme::nova().with_outline(255, 0, 0, 1.0, 4.0);
        // The outline is not the `panel_line` token: a meter's track,
        // drawn with that, keeps the theme's colour.
        assert_eq!(thick.panel_line, Theme::nova().panel_line);
        assert_eq!(top_edge(&thick, 1), ([255, 0, 0], [255, 255, 255]));
        // Half shown, the white panel comes through it evenly.
        let ([r, g, b], inside) = top_edge(&Theme::nova().with_outline(255, 0, 0, 0.5, 4.0), 1);
        assert_eq!((r, inside), (255, [255, 255, 255]));
        assert!((126..=129).contains(&g) && g == b, "{g} {b}");
        // No width and no opacity are both no line at all.
        for none in [
            Theme::nova().with_outline(255, 0, 0, 1.0, 0.0),
            Theme::nova().with_outline(255, 0, 0, 0.0, 4.0),
        ] {
            assert_eq!(top_edge(&none, 0), ([255, 255, 255], [255, 255, 255]));
        }
        // Without one the theme's hairline is all there is: the one pixel
        // at the edge, and the panel from the next.
        let hairline = Theme::nova().panel_line.to_color_u8();
        let line = [hairline.red(), hairline.green(), hairline.blue()];
        assert_eq!(top_edge(&Theme::nova(), 0), (line, [255, 255, 255]));
        assert_eq!(top_edge(&Theme::nova(), 1).0, [255, 255, 255]);
    }

    /// A label and two bars, bound to `a` and `b`.
    fn two_bars() -> Element {
        let bar = |bind: &str, y: f32| {
            Element::new(Kind::Bar(Bar {
                bind: key(bind),
                radius: Some(0.0),
                ..Bar::default()
            }))
            .at(dip(10.0, y, 100.0, 10.0))
        };
        Element::new(Kind::Group(Group {
            children: vec![
                Element::new(Kind::Text(label("CPU", 10.0))).at(dip(0.0, 0.0, 40.0, 14.0)),
                bar("a", 20.0),
                bar("b", 40.0),
            ],
            ..Group::default()
        }))
    }

    fn percents(a: f32, b: f32) -> [(&'static str, Value); 2] {
        [("a", Value::Percent(a)), ("b", Value::Percent(b))]
    }

    #[test]
    fn a_value_change_does_not_draw_the_static_layer_again() {
        let mut fonts = Fonts::bundled();
        let mut scene = Scene::new(two_bars(), &mut fonts, &UserFonts::default());
        show(&mut scene, &mut fonts, &percents(0.2, 0.2), 0, true);
        assert_eq!(scene.static_builds(), 1);
        show(&mut scene, &mut fonts, &percents(0.8, 0.2), 0, true);
        show(&mut scene, &mut fonts, &percents(0.8, 0.9), 0, true);
        show(&mut scene, &mut fonts, &[], 0, true);
        assert_eq!(scene.static_builds(), 1);

        // The scale, the theme, the background and the size each do.
        let locale = Locale::fallback();
        let nova = Theme::nova();
        let red = Theme::nova().with_accent(255, 0, 0);
        let mut builds = 1;
        for (theme, scale, background, width) in [
            (&nova, 2.0, Color::TRANSPARENT, W),
            (&red, 2.0, Color::TRANSPARENT, W),
            (&red, 2.0, Color::WHITE, W),
            (&red, 2.0, Color::WHITE, W + 10),
        ] {
            for _ in 0..2 {
                scene.render(
                    &mut fonts,
                    &Frame {
                        theme,
                        locale: &locale,
                        values: &|_| Some(Value::Percent(0.5)),
                        scale,
                        background,
                        radius: 0.0,
                        now: Duration::ZERO,
                        animations: true,
                        picture: None,
                        halo: false,
                        effects: true,
                        turning: true,
                        scrolling: true,
                    },
                    width,
                    H,
                );
            }
            builds += 1;
            assert_eq!(scene.static_builds(), builds);
        }
    }

    /// An acrylic, Mica or picture panel is part of the static layer: a
    /// value change draws only the value, the same picture draws nothing
    /// again, and a new picture (a widget moved) draws the layer once.
    #[test]
    fn a_picture_panel_is_drawn_once_and_again_only_for_a_new_picture() {
        let mut fonts = Fonts::bundled();
        let mut scene = Scene::new(two_bars(), &mut fonts, &UserFonts::default());
        let locale = Locale::fallback();
        let theme = Theme::nova();
        let picture = |r: u8| {
            let px: Vec<u8> = (0..4).flat_map(|_| [r, 0, 0, 255]).collect();
            Arc::new(ImageRef::new(2, 2, Arc::from(px)).unwrap())
        };
        let (first, second) = (picture(200), picture(90));
        let mut draw = |scene: &mut Scene, picture: &Arc<ImageRef>, value: f32| {
            let drawn = scene
                .render(
                    &mut fonts,
                    &Frame {
                        theme: &theme,
                        locale: &locale,
                        values: &|_| Some(Value::Percent(value)),
                        scale: 1.0,
                        background: Color::WHITE,
                        radius: 0.0,
                        now: Duration::ZERO,
                        animations: false,
                        picture: Some(picture),
                        halo: false,
                        effects: true,
                        turning: true,
                        scrolling: true,
                    },
                    W,
                    H,
                )
                .unwrap();
            // The panel's corner shows the picture, not the background.
            let corner = drawn.pixmap.pixel(W - 1, H - 1).unwrap();
            (corner.red(), corner.blue())
        };
        assert_eq!(draw(&mut scene, &first, 0.2), (200, 0));
        draw(&mut scene, &first, 0.7);
        draw(&mut scene, &first, 0.9);
        assert_eq!(scene.static_builds(), 1);
        assert_eq!(draw(&mut scene, &second, 0.9), (90, 0));
        draw(&mut scene, &second, 0.3);
        assert_eq!(scene.static_builds(), 2);
    }

    #[test]
    fn a_dock_that_lies_still_draws_an_items_new_icon() {
        let mut fonts = Fonts::bundled();
        let dock = Dock {
            bind: key("dock.items"),
            ..Dock::default()
        };
        let root = Element::new(Kind::Dock(dock));
        let mut scene = Scene::new(root, &mut fonts, &UserFonts::default());
        let items = |color: [u8; 4]| {
            let icon = ImageRef::new(32, 32, Arc::from(color.repeat(32 * 32))).unwrap();
            let row = DockRow {
                label: "Web".into(),
                icon: Some(Value::Image(Arc::new(icon))),
                ..DockRow::default()
            };
            let table = dock_rows([row]);
            [("dock.items", table)]
        };
        let (red, blue) = (items([200, 0, 0, 255]), items([0, 0, 200, 255]));
        for ms in 0..5 {
            show(&mut scene, &mut fonts, &red, ms * 500, true);
        }
        let (_, changed, _) = show(&mut scene, &mut fonts, &red, 2500, true);
        assert_eq!(changed, None);
        let (_, changed, _) = show(&mut scene, &mut fonts, &blue, 3000, true);
        assert!(changed.is_some());
        let drawn = scene.picture().unwrap().pixels();
        let has = |r, b| drawn.iter().any(|p| (p.red(), p.blue()) == (r, b));
        assert!(has(0, 200) && !has(200, 0));
    }

    #[test]
    fn only_what_changed_is_drawn_again() {
        let mut fonts = Fonts::bundled();
        let mut scene = Scene::new(two_bars(), &mut fonts, &UserFonts::default());
        let (_, changed, _) = show(&mut scene, &mut fonts, &percents(0.2, 0.2), 0, true);
        assert_eq!(changed, Some((0, 0, W, H)));
        let (_, changed, _) = show(&mut scene, &mut fonts, &percents(0.2, 0.2), 0, true);
        assert_eq!(changed, None);
        let (_, changed, _) = show(&mut scene, &mut fonts, &percents(0.8, 0.2), 0, true);
        assert_eq!(changed, Some((10, 20, 100, 10)));
        let (_, changed, _) = show(&mut scene, &mut fonts, &percents(0.8, 0.3), 0, true);
        assert_eq!(changed, Some((10, 40, 100, 10)));
    }

    const GLOW: Option<Glow> = Some(Glow {
        radius: 6.0,
        strength: 1.0,
    });

    /// A glowing ring with its number over it, a glowing bar and a
    /// glowing label: elements that paint over each other.
    fn overlapping() -> Element {
        let mut number = label("{:.0}%", 12.0);
        number.bind = key("a");
        number.align = Align::Center;
        let mut name = label("CPU", 10.0);
        name.glow = GLOW;
        Element::new(Kind::Group(Group {
            children: vec![
                Element::new(Kind::Arc(ArcMeter {
                    bind: key("a"),
                    glow: GLOW,
                    ..ArcMeter::default()
                }))
                .at(dip(2.0, 2.0, 56.0, 56.0)),
                Element::new(Kind::Text(number)).at(dip(10.0, 20.0, 40.0, 20.0)),
                Element::new(Kind::Bar(Bar {
                    bind: key("b"),
                    glow: GLOW,
                    ..Bar::default()
                }))
                .at(dip(64.0, 12.0, 50.0, 8.0)),
                Element::new(Kind::Text(name)).at(dip(64.0, 30.0, 50.0, 14.0)),
            ],
            ..Group::default()
        }))
    }

    #[test]
    fn a_picture_drawn_in_steps_is_the_one_drawn_at_once() {
        let mut fonts = Fonts::bundled();
        let mut stepped = Scene::new(overlapping(), &mut fonts, &UserFonts::default());
        show(&mut stepped, &mut fonts, &percents(0.2, 0.9), 0, true);
        show(&mut stepped, &mut fonts, &percents(0.7, 0.9), 0, true);
        show(&mut stepped, &mut fonts, &[], 0, true);
        let (stepped, ..) = show(&mut stepped, &mut fonts, &percents(0.7, 0.1), 0, true);
        let mut once = Scene::new(overlapping(), &mut fonts, &UserFonts::default());
        let (once, ..) = show(&mut once, &mut fonts, &percents(0.7, 0.1), 0, true);
        assert!(stepped.data() == once.data());
    }

    fn moving_bar(ease: Ease) -> Element {
        Element::new(Kind::Bar(Bar {
            bind: key("a"),
            radius: Some(0.0),
            animate: Some(Animate { ease, ms: 400 }),
            ..Bar::default()
        }))
        .at(dip(10.0, 20.0, 100.0, 10.0))
    }

    #[test]
    fn a_meter_that_animates_moves_to_a_new_value_over_its_time() {
        let mut fonts = Fonts::bundled();
        let mut scene = Scene::new(moving_bar(Ease::Linear), &mut fonts, &UserFonts::default());
        let at = |scene: &mut Scene, fonts: &mut Fonts, value: f32, ms: u64| {
            let (pixmap, changed, animating) =
                show(scene, fonts, &[("a", Value::Percent(value))], ms, true);
            (count(&pixmap, Token::Accent), changed, animating)
        };
        // The first value is there at once.
        assert_eq!(
            at(&mut scene, &mut fonts, 0.2, 0),
            (200, Some((0, 0, W, H)), false)
        );
        // A new one starts from where the bar is.
        assert_eq!(at(&mut scene, &mut fonts, 1.0, 1000), (200, None, true));
        let (filled, _, animating) = at(&mut scene, &mut fonts, 1.0, 1200);
        assert_eq!((filled, animating), (600, true));
        // It arrives, and nothing asks for another frame.
        let (filled, _, animating) = at(&mut scene, &mut fonts, 1.0, 1400);
        assert_eq!((filled, animating), (1000, false));
        assert_eq!(at(&mut scene, &mut fonts, 1.0, 1500), (1000, None, false));
        // A value that changes on the way is headed for from there.
        at(&mut scene, &mut fonts, 0.0, 2000);
        at(&mut scene, &mut fonts, 0.0, 2200);
        let (filled, _, animating) = at(&mut scene, &mut fonts, 0.5, 2200);
        assert_eq!((filled, animating), (500, true));
        let (filled, _, animating) = at(&mut scene, &mut fonts, 0.5, 2600);
        assert_eq!((filled, animating), (500, false));
        // No value is no bar, at once.
        let (pixmap, _, animating) = show(&mut scene, &mut fonts, &[], 2700, true);
        assert_eq!((count(&pixmap, Token::Accent), animating), (0, false));
    }

    #[test]
    fn out_cubic_is_ahead_of_linear_on_the_way() {
        let mut fonts = Fonts::bundled();
        let mut scene = Scene::new(
            moving_bar(Ease::OutCubic),
            &mut fonts,
            &UserFonts::default(),
        );
        show(
            &mut scene,
            &mut fonts,
            &[("a", Value::Percent(0.0))],
            0,
            true,
        );
        show(
            &mut scene,
            &mut fonts,
            &[("a", Value::Percent(1.0))],
            0,
            true,
        );
        let (pixmap, ..) = show(
            &mut scene,
            &mut fonts,
            &[("a", Value::Percent(1.0))],
            200,
            true,
        );
        // 1 - (1 - 0.5)^3 = 0.875 of the way at half the time.
        let filled = count(&pixmap, Token::Accent);
        assert!((870..=880).contains(&filled), "{filled}");
    }

    #[test]
    fn with_animations_off_a_meter_jumps() {
        let mut fonts = Fonts::bundled();
        let mut scene = Scene::new(moving_bar(Ease::Linear), &mut fonts, &UserFonts::default());
        show(
            &mut scene,
            &mut fonts,
            &[("a", Value::Percent(0.0))],
            0,
            false,
        );
        let (pixmap, _, animating) = show(
            &mut scene,
            &mut fonts,
            &[("a", Value::Percent(1.0))],
            10,
            false,
        );
        assert_eq!((count(&pixmap, Token::Accent), animating), (1000, false));
        // Switched off on the way, it is at its value at the next draw.
        show(
            &mut scene,
            &mut fonts,
            &[("a", Value::Percent(0.0))],
            1000,
            true,
        );
        let (pixmap, _, animating) = show(
            &mut scene,
            &mut fonts,
            &[("a", Value::Percent(0.0))],
            1010,
            false,
        );
        assert_eq!((count(&pixmap, Token::Accent), animating), (0, false));
    }

    fn glowing_bar(glow: Option<Glow>) -> Element {
        Element::new(Kind::Bar(Bar {
            bind: key("a"),
            radius: Some(0.0),
            glow,
            ..Bar::default()
        }))
        .at(dip(20.0, 25.0, 80.0, 10.0))
    }

    #[test]
    fn a_meter_s_glow_is_around_its_lit_part_only() {
        let half = [("a", Value::Percent(0.5))];
        let alpha = |pixmap: &Pixmap, x, y| pixmap.pixel(x, y).unwrap().alpha();
        let glowing = draw(glowing_bar(GLOW), &half);
        // Three pixels above the bar: over the lit half, past its end,
        // and over the unlit half.
        assert!(alpha(&glowing, 40, 21) > 0);
        assert_eq!(alpha(&glowing, 61, 21), 0);
        assert_eq!(alpha(&glowing, 80, 21), 0);
        // Before the bar's start too, where the lit part's own end is.
        assert!(alpha(&glowing, 17, 30) > 0);
        // It reaches its radius and no further.
        assert_eq!(alpha(&glowing, 40, 18), 0);
        // The glow is the value's colour, and under the bar, not over it.
        let lit = glowing.pixel(40, 30).unwrap();
        let accent = Theme::nova().color(Token::Accent).to_color_u8();
        assert_eq!(
            (lit.red(), lit.green(), lit.blue()),
            (accent.red(), accent.green(), accent.blue())
        );
        // No glow asked for, none drawn; no value, nothing lit to glow.
        assert_eq!(alpha(&draw(glowing_bar(None), &half), 40, 21), 0);
        assert_eq!(alpha(&draw(glowing_bar(GLOW), &[]), 40, 21), 0);
    }

    #[test]
    fn a_ring_s_glow_follows_its_lit_part_round() {
        let ring = || {
            Element::new(Kind::Arc(ArcMeter {
                bind: key("a"),
                start_angle: -90.0,
                sweep: 360.0,
                thickness: 4.0,
                glow: GLOW,
                ..ArcMeter::default()
            }))
            .at(dip(30.0, 0.0, 60.0, 60.0))
        };
        // A quarter lit, from twelve o'clock to three: the ring's middle
        // line is 28 from (60, 30); 33 from it is one pixel outside.
        let pixmap = draw(ring(), &[("a", Value::Percent(0.25))]);
        let alpha = |x, y| pixmap.pixel(x, y).unwrap().alpha();
        assert!(alpha(60 + 23, 30 - 23) > 0, "outside the lit quarter");
        assert_eq!(alpha(60 + 23, 30 + 23), 0, "outside the next quarter");
        assert_eq!(alpha(60 - 23, 30 - 23), 0, "outside the last quarter");
    }

    #[test]
    fn a_label_s_glow_is_drawn_once_with_the_static_layer() {
        let scene = |glow| {
            let mut name = label("CPU", 16.0);
            name.glow = glow;
            Element::new(Kind::Group(Group {
                children: vec![
                    Element::new(Kind::Text(name)).at(dip(20.0, 10.0, 60.0, 20.0)),
                    glowing_bar(None).at(dip(20.0, 45.0, 80.0, 10.0)),
                ],
                ..Group::default()
            }))
        };
        let inked = |pixmap: &Pixmap| pixmap.pixels().iter().filter(|p| p.alpha() > 0).count();
        let mut fonts = Fonts::bundled();
        let mut glowing = Scene::new(scene(GLOW), &mut fonts, &UserFonts::default());
        let (with, ..) = show(
            &mut glowing,
            &mut fonts,
            &[("a", Value::Percent(0.1))],
            0,
            true,
        );
        let without = draw(scene(None), &[("a", Value::Percent(0.1))]);
        assert!(inked(&with) > inked(&without) + 100);
        show(
            &mut glowing,
            &mut fonts,
            &[("a", Value::Percent(0.9))],
            0,
            true,
        );
        assert_eq!(glowing.static_builds(), 1);
    }

    #[test]
    fn a_layout_that_moves_a_label_draws_the_static_layer_again() {
        let mut number = label("{}", 12.0);
        number.bind = key("a");
        let row = Element::new(Kind::Group(Group {
            layout: Layout::Row,
            children: vec![
                Element::new(Kind::Text(number)),
                Element::new(Kind::Text(label("MB", 12.0))),
            ],
            ..Group::default()
        }));
        let mut fonts = Fonts::bundled();
        let mut scene = Scene::new(row, &mut fonts, &UserFonts::default());
        let number = |n: f64| [("a", Value::Number(n))];
        let (short, ..) = show(&mut scene, &mut fonts, &number(1.0), 0, true);
        show(&mut scene, &mut fonts, &number(2.0), 0, true);
        assert_eq!(scene.static_builds(), 1);
        // A wider number pushes the label along.
        let (long, ..) = show(&mut scene, &mut fonts, &number(1000.0), 0, true);
        assert_eq!(scene.static_builds(), 2);
        let right = |pixmap: &Pixmap| bounds(pixmap).unwrap().2;
        assert!(right(&long) > right(&short));
    }

    /// A text in a row is as wide as its words: a shorter word leaves
    /// nothing of the longer one it follows (BUG-0019).
    #[test]
    fn a_shorter_word_leaves_nothing_of_the_longer_one_before_it() {
        let row = || {
            let mut word = label("{}", 14.0);
            word.bind = key("a");
            Element::new(Kind::Group(Group {
                layout: Layout::Row,
                children: vec![Element::new(Kind::Text(word))],
                ..Group::default()
            }))
        };
        let word = |word: &str| [("a", Value::Text(Arc::from(word)))];
        let mut fonts = Fonts::bundled();
        let mut scene = Scene::new(row(), &mut fonts, &UserFonts::default());
        show(&mut scene, &mut fonts, &word("Maghrib"), 0, true);
        let (after, ..) = show(&mut scene, &mut fonts, &word("Isha"), 0, true);
        let mut fresh = Scene::new(row(), &mut fonts, &UserFonts::default());
        let (alone, ..) = show(&mut fresh, &mut fonts, &word("Isha"), 0, true);
        assert_eq!(bounds(&after), bounds(&alone));
        assert_eq!(after.data(), alone.data());
    }

    /// Words that are always the same but take their colour from a value
    /// are drawn again when it changes (BUG-0019).
    #[test]
    fn a_label_coloured_by_a_value_follows_it() {
        let named = || {
            let mut name = label("Maghrib", 14.0);
            name.bind = key("a");
            name.thresholds.warn_at = Some(0.5);
            Element::new(Kind::Text(name)).at(dip(4.0, 4.0, 120.0, 24.0))
        };
        let up = |n: f64| [("a", Value::Number(n))];
        let mut fonts = Fonts::bundled();
        let mut scene = Scene::new(named(), &mut fonts, &UserFonts::default());
        let (lit, ..) = show(&mut scene, &mut fonts, &up(1.0), 0, true);
        let (after, ..) = show(&mut scene, &mut fonts, &up(0.0), 0, true);
        let mut fresh = Scene::new(named(), &mut fonts, &UserFonts::default());
        let (plain, ..) = show(&mut fresh, &mut fonts, &up(0.0), 0, true);
        assert_ne!(lit.data(), plain.data());
        assert_eq!(after.data(), plain.data());
        assert_eq!(scene.static_builds(), 1);
    }

    /// A table of headlines: a title and a link each, all from "Src".
    fn news(of: &[(&str, &str)]) -> Value {
        let text = |text: &str| Value::Text(Arc::from(text));
        Value::Table(Arc::new(Table {
            columns: ["title", "source", "link"].map(Key::from).to_vec(),
            rows: of
                .iter()
                .map(|(title, link)| vec![text(title), text("Src"), text(link)])
                .collect(),
        }))
    }

    /// Draws a scene of one ticker at `ms`: the picture, whether anything
    /// was drawn again, and whether it asks for the next frame.
    fn tick(
        scene: &mut Scene,
        fonts: &mut Fonts,
        value: &Value,
        ms: u64,
        scrolling: bool,
    ) -> (Pixmap, bool, bool) {
        let theme = Theme::nova();
        let locale = Locale::fallback();
        let lookup = |key: &str| (key == "a").then(|| value.clone());
        let frame = Frame {
            theme: &theme,
            locale: &locale,
            values: &lookup,
            scale: 1.0,
            background: Color::TRANSPARENT,
            radius: 0.0,
            now: Duration::from_millis(ms),
            animations: true,
            picture: None,
            halo: false,
            effects: true,
            turning: true,
            scrolling,
        };
        let drawn = scene.render(fonts, &frame, W, H).unwrap();
        assert!(!drawn.animating, "a ticker never asks for the full rate");
        (drawn.pixmap.clone(), drawn.changed.is_some(), drawn.turning)
    }

    fn ticker(list: bool) -> Element {
        Element::new(Kind::Ticker(Ticker {
            bind: key("a"),
            list,
            sources: false,
            row_height: Some(20.0),
            ..Ticker::default()
        }))
        .at(dip(0.0, 0.0, W as f32, H as f32))
    }

    /// A line that fits its room is still; a longer one moves, and stands
    /// at its start when scrolling is switched off (FEAT-0107).
    #[test]
    fn a_ticker_moves_only_while_its_line_is_longer_than_its_room() {
        let mut fonts = Fonts::bundled();
        let short = news(&[("Hi", "https://a.example/1")]);
        let mut scene = Scene::new(ticker(false), &mut fonts, &UserFonts::default());
        let (first, ..) = tick(&mut scene, &mut fonts, &short, 0, true);
        assert!(bounds(&first).is_some());
        tick(&mut scene, &mut fonts, &short, 500, true);
        let (later, changed, moving) = tick(&mut scene, &mut fonts, &short, 3000, true);
        assert!(!changed && !moving, "a line that fits is still");
        assert_eq!(later.data(), first.data());

        let long = news(&[
            ("The first of several long headlines", "https://a.example/1"),
            ("And a second one after it", "https://a.example/2"),
        ]);
        let mut scene = Scene::new(ticker(false), &mut fonts, &UserFonts::default());
        let (start, ..) = tick(&mut scene, &mut fonts, &long, 0, true);
        let (moved, changed, moving) = tick(&mut scene, &mut fonts, &long, 1000, true);
        assert!(changed && moving);
        assert_ne!(moved.data(), start.data());
        // The headlines are shaped once, not each frame.
        let shaped = fonts.shapes();
        tick(&mut scene, &mut fonts, &long, 2000, true);
        assert_eq!(fonts.shapes(), shaped);

        // Switched off: at its start, whatever the time, and still.
        let mut scene = Scene::new(ticker(false), &mut fonts, &UserFonts::default());
        tick(&mut scene, &mut fonts, &long, 700, false);
        let (still, changed, moving) = tick(&mut scene, &mut fonts, &long, 5000, false);
        assert!(!changed && !moving);
        assert_eq!(still.data(), start.data());
        // No value: nothing, and still.
        let none = Value::Unavailable(Arc::from("unavailable"));
        let mut scene = Scene::new(ticker(false), &mut fonts, &UserFonts::default());
        tick(&mut scene, &mut fonts, &none, 0, true);
        let (empty, _, moving) = tick(&mut scene, &mut fonts, &none, 900, true);
        assert!(bounds(&empty).is_none() && !moving);
    }

    /// A click on a headline gives its link, on the line and in the list,
    /// and a list's long headline is cut to its room (FEAT-0107).
    #[test]
    fn a_click_on_a_headline_gives_its_link() {
        let mut fonts = Fonts::bundled();
        let locale = Locale::fallback();
        let items = news(&[
            (
                "The first of several long headlines here",
                "https://a.example/1",
            ),
            ("One with no link", ""),
            ("A third", "https://a.example/3"),
        ]);
        let mut scene = Scene::new(ticker(false), &mut fonts, &UserFonts::default());
        assert_eq!(scene.click((30.0, 30.0), &locale), None);
        tick(&mut scene, &mut fonts, &items, 0, true);
        let open = |link: &str| Some(Clicked::Open(link.to_owned()));
        assert_eq!(
            scene.click((30.0, 30.0), &locale),
            open("https://a.example/1")
        );

        let mut scene = Scene::new(ticker(true), &mut fonts, &UserFonts::default());
        let (list, _, moving) = tick(&mut scene, &mut fonts, &items, 0, true);
        assert!(!moving, "a list is still");
        assert_eq!(
            scene.click((30.0, 10.0), &locale),
            open("https://a.example/1")
        );
        assert_eq!(scene.click((30.0, 30.0), &locale), None);
        assert_eq!(
            scene.click((30.0, 50.0), &locale),
            open("https://a.example/3")
        );
        // Cut with its room: nothing is drawn up to the very edge.
        let (_, _, right, bottom) = bounds(&list).unwrap();
        assert!(right < W && bottom <= H, "{right} {bottom}");
        let (_, changed, _) = tick(&mut scene, &mut fonts, &items, 4000, true);
        assert!(!changed);
    }

    /// The whole canvas, for `ink`.
    const ALL: (u32, u32, u32, u32) = (0, 0, W, H);

    /// A table value of `name` and `level` columns, a row for each pair.
    fn rows(of: &[(&str, &str)]) -> Value {
        let text = |text: &str| Value::Text(Arc::from(text));
        Value::Table(Arc::new(zenith_core::value::Table {
            columns: vec![Key::from("name"), Key::from("level")],
            rows: of.iter().map(|(a, b)| vec![text(a), text(b)]).collect(),
        }))
    }

    /// A table of 10-DIP text in 12-DIP rows over the whole canvas: a
    /// header and four rows fit.
    fn table() -> Element {
        let column = |key: &str, color| Column {
            key: Key::from(key),
            title: key.to_uppercase(),
            width: None,
            align: Align::Start,
            format: Format::parse("{}").unwrap(),
            color,
        };
        Element::new(Kind::Table(DataTable {
            bind: key("t"),
            columns: vec![column("name", None), column("level", Some(Token::Accent))],
            role: Role::WidgetMono,
            size: 10.0,
            row_height: Some(12.0),
            ..DataTable::default()
        }))
    }

    #[test]
    fn a_table_shows_its_header_and_the_first_rows_that_fit() {
        let four = [("A", "x"); 4];
        let mut ten = four.to_vec();
        ten.extend([("W", "w"); 6]);
        let shown = draw(table(), &[("t", rows(&ten))]);
        // Only the first four are there, and nothing of the others.
        assert!(shown == draw(table(), &[("t", rows(&four))]));
        // The titles in the dim colour over a hairline, and under them the
        // cells: the second column in its own colour.
        assert!(ink(&shown, Token::TextDim, (0, 0, W, 11)) > 0);
        assert_eq!(ink(&shown, Token::PanelLine, (0, 11, W, 12)), W as usize);
        assert!(ink(&shown, Token::Text, (0, 12, 60, H)) > 0);
        assert!(ink(&shown, Token::Accent, (60, 12, W, H)) > 0);
        assert_eq!(ink(&shown, Token::Accent, (0, 12, 56, H)), 0);
        // With no value the header is all there is, and a column the
        // value does not have is empty cells.
        let alone = draw(table(), &[]);
        assert!(ink(&alone, Token::TextDim, (0, 0, W, 11)) > 0);
        assert_eq!(
            ink(&alone, Token::Text, ALL) + ink(&alone, Token::Accent, ALL),
            0
        );
        let other = Value::Table(Arc::new(zenith_core::value::Table {
            columns: vec![Key::from("else")],
            rows: vec![vec![Value::Number(1.0)]; 3],
        }));
        assert!(draw(table(), &[("t", other)]) == alone);
    }

    #[test]
    fn new_rows_draw_a_table_again_and_not_its_header() {
        let mut fonts = Fonts::bundled();
        let mut scene = Scene::new(table(), &mut fonts, &UserFonts::default());
        let values = |of: &[(&str, &str)]| [("t", rows(of))];
        show(&mut scene, &mut fonts, &values(&[("A", "x")]), 0, true);
        // The same rows again are nothing to draw.
        let (_, changed, moving) = show(&mut scene, &mut fonts, &values(&[("A", "x")]), 0, true);
        assert_eq!((changed, moving), (None, false));
        let (stepped, changed, _) = show(
            &mut scene,
            &mut fonts,
            &values(&[("B", "y"), ("C", "z")]),
            0,
            true,
        );
        assert!(changed.is_some());
        assert_eq!(scene.static_builds(), 1);
        // And what is there is what a first draw of those rows gives:
        // nothing of the old ones is left under them.
        assert!(stepped == draw(table(), &values(&[("B", "y"), ("C", "z")])));
    }

    /// A console of 10-DIP text in 14-DIP lines over the whole canvas:
    /// four lines fit.
    fn console() -> Element {
        let mut console = Console::new("{name}").unwrap();
        console.bind = key("t");
        console.size = 10.0;
        console.line_height = Some(14.0);
        Element::new(Kind::Console(console))
    }

    #[test]
    fn a_console_shows_the_newest_lines_at_the_bottom() {
        let newest = [("one", ""), ("two", ""), ("three", ""), ("four", "")];
        let mut all = vec![("old", ""); 6];
        all.extend(newest);
        let shown = draw(console(), &[("t", rows(&all))]);
        assert!(shown == draw(console(), &[("t", rows(&newest))]));
        // Fewer lines than fit still end at the bottom: 32 and 46.
        let two = draw(console(), &[("t", rows(&newest[..2]))]);
        assert_eq!(
            ink(&two, Token::Text, ALL),
            ink(&two, Token::Text, (0, 32, W, 60))
        );
    }

    #[test]
    fn only_the_word_of_a_line_s_level_is_in_its_colour() {
        let lines = [
            ("INFO aaa", "info"),
            ("a WRN aa", "warn"),
            ("lvl=err a", "error"),
            ("aaa [DBG]", "debug"),
        ];
        let shown = draw(console(), &[("t", rows(&lines))]);
        let tokens = [Token::Info, Token::Warn, Token::Crit, Token::TextDim];
        for (n, token) in tokens.into_iter().enumerate() {
            let line = (0, 4 + 14 * n as u32, W, 18 + 14 * n as u32);
            assert!(ink(&shown, token, line) > 0, "line {n}: its word");
            assert!(ink(&shown, Token::Text, line) > 0, "line {n}: the rest");
            for other in [Token::Info, Token::Warn, Token::Crit] {
                if other != token {
                    assert_eq!(ink(&shown, other, line), 0, "line {n}: {other:?}");
                }
            }
        }
        // The row's level decides: another's word in it is prose, and a row
        // without one is read from its text.
        let prose = draw(console(), &[("t", rows(&[("an error", "info")]))]);
        assert_eq!(ink(&prose, Token::Crit, ALL), 0);
        let own = draw(console(), &[("t", rows(&[("an error", "")]))]);
        assert!(ink(&own, Token::Crit, ALL) > 0 && ink(&own, Token::Text, ALL) > 0);
        // A level with no word in the line colours nothing.
        let bare = draw(console(), &[("t", rows(&[("aaa", "error")]))]);
        assert_eq!(ink(&bare, Token::Crit, ALL), 0);
    }

    /// Three four-line pages of rows named by their number, `from` first.
    fn numbered(from: u32, to: u32) -> Value {
        let names: Vec<String> = (from..to).map(|n| n.to_string()).collect();
        let all: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), "info")).collect();
        rows(&all)
    }

    #[test]
    fn a_console_stands_still_under_the_pointer_and_the_wheel_moves_through_it() {
        let mut fonts = Fonts::bundled();
        let mut scene = Scene::new(console(), &mut fonts, &UserFonts::default());
        let locale = Locale::fallback();
        let mut at = |scene: &mut Scene, value: &Value| {
            show(scene, &mut fonts, &[("t", value.clone())], 0, true).0
        };
        let copy = |line: &str| Some(Clicked::Copy(line.to_owned()));
        // Lines at 4, 18, 32 and 46: the newest is on the last.
        let (first, last) = ((2.0, 5.0), (2.0, 50.0));
        let start = at(&mut scene, &numbered(0, 12));
        assert_eq!(scene.click(last, &locale), copy("11"));
        scene.point(true);
        let still = at(&mut scene, &numbered(0, 12));
        assert!(still == start, "the copied note is gone and nothing moved");
        // Two more: kept, counted, and not shown.
        at(&mut scene, &numbered(0, 14));
        assert_eq!(scene.click(first, &locale), copy("8"));
        // Three lines a notch is the window's to say; it stops at the oldest.
        assert!(scene.wheel(first, 3.0));
        at(&mut scene, &numbered(0, 14));
        assert_eq!(scene.click(first, &locale), copy("5"));
        scene.wheel(first, 0.5);
        scene.wheel(first, 0.5);
        at(&mut scene, &numbered(0, 14));
        assert_eq!(scene.click(first, &locale), copy("4"));
        scene.wheel(first, 100.0);
        at(&mut scene, &numbered(0, 14));
        assert_eq!(scene.click(first, &locale), copy("0"));
        // Scrolled back, leaving does not let it run.
        scene.point(false);
        at(&mut scene, &numbered(0, 14));
        assert_eq!(scene.click(first, &locale), copy("0"));
        // The label at the bottom right jumps to the newest there is.
        scene.point(false);
        at(&mut scene, &numbered(0, 14));
        assert_eq!(
            scene.click((W as f32 - 2.0, 50.0), &locale),
            Some(Clicked::Jumped)
        );
        at(&mut scene, &numbered(0, 14));
        assert_eq!(scene.click(first, &locale), copy("10"));
        // At the newest, leaving lets it run again.
        scene.point(false);
        let run = at(&mut scene, &numbered(0, 16));
        assert!(run == draw(console(), &[("t", numbered(0, 16))]));
        // And a turn anywhere else is not the console's.
        assert!(!scene.wheel((2.0, 1000.0), 3.0));
    }

    #[test]
    fn a_console_can_be_newest_first_tinted_barred_and_prefixed() {
        let mut element = console();
        let Kind::Console(own) = &mut element.kind else {
            unreachable!()
        };
        own.newest_first = true;
        own.tint = key("color");
        own.bar = key("tag");
        own.prefix = vec![
            Format::parse("{level}").unwrap(),
            Format::parse("{color}").unwrap(),
        ];
        let text = |t: &str| Value::Text(Arc::from(t));
        let value = Value::Table(Arc::new(zenith_core::value::Table {
            columns: ["name", "level", "color", "tag"].map(Key::from).to_vec(),
            rows: vec![
                vec![text("old"), text("error"), text("warn"), text("accent")],
                vec![text("new"), text("info"), text(""), text("")],
            ],
        }));
        let shown = draw(element.clone(), &[("t", value.clone())]);
        // The newest on the top line, the tinted one under it.
        assert!(ink(&shown, Token::Text, (0, 0, W, 14)) > 0);
        assert!(ink(&shown, Token::Warn, (0, 14, W, 28)) > 0);
        assert_eq!(ink(&shown, Token::Crit, ALL), 0);
        assert!(ink(&shown, Token::Accent, (0, 15, 2, 27)) > 0);
        assert_eq!(ink(&shown, Token::Accent, (0, 0, W, 14)), 0);
        // A prefix that comes out blank takes no room.
        let mut fonts = Fonts::bundled();
        let mut scene = Scene::new(element, &mut fonts, &UserFonts::default());
        show(&mut scene, &mut fonts, &[("t", value)], 0, true);
        let copied = |line: &str| Some(Clicked::Copy(line.to_owned()));
        let locale = Locale::fallback();
        assert_eq!(scene.click((9.0, 5.0), &locale), copied("info new"));
        assert_eq!(scene.click((9.0, 20.0), &locale), copied("error warn old"));
    }

    #[test]
    fn a_line_shown_before_is_not_shaped_again() {
        let mut fonts = Fonts::bundled();
        let face = fonts.face(&FontId::Default, Role::WidgetMono);
        let wanted = |texts: &[&str]| texts.iter().map(|t| ((*t).to_owned(), 100.0)).collect();
        let first = lists::shape_all(
            Vec::new(),
            wanted(&["a", "b", "c"]),
            &face,
            10.0,
            &mut fonts,
        );
        let before = fonts.shapes();
        // One line scrolled away and one new: only the new one is shaped.
        let next = lists::shape_all(first, wanted(&["b", "c", "d"]), &face, 10.0, &mut fonts);
        assert_eq!(fonts.shapes() - before, 1);
        // Another size is each of them shaped anew (and its digits, for
        // their width).
        let before = fonts.shapes();
        lists::shape_all(next, wanted(&["b", "c", "d"]), &face, 15.0, &mut fonts);
        assert_eq!(fonts.shapes() - before, 6);
    }

    fn chart(style: ChartStyle) -> Element {
        let slice = |bind: &str, color| Slice {
            bind: Key::from(bind),
            color,
        };
        Element::new(Kind::Chart(Chart {
            slices: vec![slice("a", Token::Accent), slice("b", Token::Warn)],
            style,
            radius: Some(0.0),
            ..Chart::default()
        }))
    }

    fn amounts(a: f64, b: f64) -> [(&'static str, Value); 2] {
        [("a", Value::Number(a)), ("b", Value::Number(b))]
    }

    #[test]
    fn a_chart_gives_each_slice_its_share_of_the_whole() {
        // A bar is the plainest: a quarter and three quarters of 120.
        let bar = draw(chart(ChartStyle::Bar), &amounts(1.0, 3.0));
        assert_eq!(ink(&bar, Token::Accent, (0, 0, W, H)), 30 * H as usize);
        assert_eq!(ink(&bar, Token::Accent, (0, 0, 30, H)), 30 * H as usize);
        assert_eq!(ink(&bar, Token::Warn, (30, 0, W, H)), 90 * H as usize);
        // A pie and a donut share the circle the same way.
        for style in [ChartStyle::Pie, ChartStyle::Donut] {
            let round = draw(chart(style), &amounts(1.0, 3.0));
            let (a, b) = (
                ink(&round, Token::Accent, ALL),
                ink(&round, Token::Warn, ALL),
            );
            let part = a as f32 / (a + b) as f32;
            assert!((part - 0.25).abs() < 0.02, "{style:?}: {part}");
            // The first starts at twelve o'clock and goes clockwise: the
            // top right quarter is its own.
            assert_eq!(ink(&round, Token::Accent, (60, 0, W, 30)), a, "{style:?}");
            assert_eq!(ink(&round, Token::PanelLine, ALL), 0, "{style:?}");
        }
        // What is missing, negative or not a number counts as nothing,
        // and with nothing at all the track is all there is.
        let odd = [("a", Value::Number(f64::NAN)), ("b", Value::Number(2.0))];
        let whole = draw(chart(ChartStyle::Bar), &odd);
        assert_eq!(ink(&whole, Token::Warn, ALL), (W * H) as usize);
        for nothing in [amounts(0.0, -4.0).to_vec(), Vec::new()] {
            let empty = draw(chart(ChartStyle::Donut), &nothing);
            assert!(ink(&empty, Token::PanelLine, ALL) > 0);
            assert_eq!(
                ink(&empty, Token::Accent, ALL) + ink(&empty, Token::Warn, ALL),
                0
            );
        }
    }

    #[test]
    fn a_chart_is_drawn_again_only_when_a_share_moves_over_its_track() {
        let mut fonts = Fonts::bundled();
        let mut scene = Scene::new(chart(ChartStyle::Donut), &mut fonts, &UserFonts::default());
        show(&mut scene, &mut fonts, &amounts(1.0, 3.0), 0, true);
        // Twice the amounts are the same shares.
        let (_, changed, moving) = show(&mut scene, &mut fonts, &amounts(2.0, 6.0), 0, true);
        assert_eq!((changed, moving), (None, false));
        let (_, changed, _) = show(&mut scene, &mut fonts, &amounts(1.0, 3.0001), 0, true);
        assert_eq!(changed, None);
        let (stepped, changed, _) = show(&mut scene, &mut fonts, &amounts(3.0, 1.0), 0, true);
        assert!(changed.is_some());
        assert_eq!(scene.static_builds(), 1);
        assert!(stepped == draw(chart(ChartStyle::Donut), &amounts(3.0, 1.0)));
    }

    fn anim(effect: Effect, appear: bool) -> Element {
        Element::new(Kind::Anim(Anim {
            bind: key("a"),
            appear,
            ms: 400,
            ..Anim::new(effect)
        }))
    }

    #[test]
    fn a_wireframe_turns_from_where_it_stood_and_rests_when_told() {
        let mut fonts = Fonts::bundled();
        let made = |speed: f32| {
            let mut wireframe = Wireframe::new(Shape::Cube);
            wireframe.speed = speed;
            Element::new(Kind::Wireframe(wireframe))
        };
        let draw = |scene: &mut Scene, fonts: &mut Fonts, ms: u64, turning: bool| {
            let theme = Theme::nova();
            let locale = Locale::fallback();
            let drawn = scene
                .render(
                    fonts,
                    &Frame {
                        theme: &theme,
                        locale: &locale,
                        values: &|_| None,
                        scale: 1.0,
                        background: Color::TRANSPARENT,
                        radius: 0.0,
                        now: Duration::from_millis(ms),
                        animations: true,
                        picture: None,
                        halo: false,
                        effects: true,
                        turning,
                        scrolling: true,
                    },
                    W,
                    H,
                )
                .unwrap();
            assert!(
                !drawn.animating,
                "a shape alone never asks for the full rate"
            );
            (drawn.pixmap.clone(), drawn.changed.is_some(), drawn.turning)
        };
        // Six turns a minute: a turn in ten seconds.
        let mut scene = Scene::new(made(6.0), &mut fonts, &UserFonts::default());
        let (first, _, turning) = draw(&mut scene, &mut fonts, 0, true);
        assert!(turning);
        let (second, changed, _) = draw(&mut scene, &mut fonts, 1000, true);
        assert!(changed && first.data() != second.data());
        // Told to rest it stays as it is and is not drawn again.
        draw(&mut scene, &mut fonts, 1000, false);
        let (rested, changed, turning) = draw(&mut scene, &mut fonts, 60_000, false);
        assert_eq!((changed, turning), (false, false));
        assert_eq!(rested.data(), second.data());
        // On again it goes on from there: the minute it rested is not made
        // up. A cube looks the same each quarter turn, 2.5 s.
        let (on, _, _) = draw(&mut scene, &mut fonts, 60_000, true);
        assert_eq!(on.data(), second.data());
        // Another speed takes over at the same angle.
        let mut faster = Scene::new(made(12.0), &mut fonts, &UserFonts::default());
        faster.turn_on_from(&scene);
        let (same, _, _) = draw(&mut faster, &mut fonts, 60_000, true);
        assert_eq!(same.data(), second.data());
        // One that does not turn asks for nothing.
        let mut still = Scene::new(made(0.0), &mut fonts, &UserFonts::default());
        assert!(!draw(&mut still, &mut fonts, 0, true).2);
    }

    #[test]
    fn a_planets_dot_signals_while_it_turns_and_is_hidden_on_the_far_side() {
        let mut fonts = Fonts::bundled();
        let mut look = |speed: f32, angle: f32, ms: &[u64]| {
            let mut wireframe = Wireframe::new(Shape::Earth);
            wireframe.speed = speed;
            wireframe.angle = angle;
            wireframe.dot = true;
            let root = Element::new(Kind::Wireframe(wireframe));
            let mut scene = Scene::new(root, &mut fonts, &UserFonts::default());
            let frames: Vec<(usize, bool)> = ms
                .iter()
                .map(|&ms| {
                    let (pixmap, changed, _) = show(&mut scene, &mut fonts, &[], ms, true);
                    // The secondary colour is the one with red in it.
                    let red = pixmap.pixels().iter().filter(|p| p.red() > 40).count();
                    (red, changed.is_some())
                })
                .collect();
            frames
        };
        // Facing the viewer, and from behind.
        assert!(look(0.0, 0.0, &[0])[0].0 > 10);
        assert_eq!(look(0.0, 180.0, &[0])[0].0, 0);
        // Standing still it is drawn once.
        assert!(!look(0.0, 0.0, &[0, 500])[1].1);
        // Too slow to be seen turning, its signal still moves.
        let moving = look(0.001, 0.0, &[0, 100, 500]);
        assert!(moving[2].1 && moving[1].0 != moving[2].0, "{moving:?}");
    }

    #[test]
    fn a_maps_coast_is_drawn_once_and_its_dot_blinks_at_the_place() {
        use zenith_core::value::Time;
        let mut fonts = Fonts::bundled();
        let map = Map {
            bind: Some(Key::from("now")),
            place: Some(Key::from("at")),
            ..Map::default()
        };
        let mut scene = Scene::new(
            Element::new(Kind::Map(map)),
            &mut fonts,
            &UserFonts::default(),
        );
        let time = |unix_ms: i64| {
            let offset_minutes = 0;
            Value::Time(Time {
                unix_ms,
                offset_minutes,
            })
        };
        let at = Value::Series(Arc::from([0.0_f32, 0.0]));
        // The secondary colour is the one with red in it.
        let red = |pixmap: &Pixmap| pixmap.pixels().iter().filter(|p| p.red() > 40).count();
        // With no place there is the map and no dot.
        let nowhere = [("now", time(60_000_000))];
        let (pixmap, changed, _) = show(&mut scene, &mut fonts, &nowhere, 0, true);
        assert!(changed.is_some() && red(&pixmap) == 0);
        assert!(pixmap.pixels().iter().any(|p| p.alpha() > 200));
        let built = scene.static_builds();
        let placed = [("now", time(60_000_000)), ("at", at.clone())];
        let (pixmap, changed, _) = show(&mut scene, &mut fonts, &placed, 0, true);
        assert!(changed.is_some() && red(&pixmap) > 10);
        // A second on, in the same minute and at the same moment of the
        // signal, nothing is drawn.
        let second = [("now", time(60_001_000)), ("at", at.clone())];
        assert!(show(&mut scene, &mut fonts, &second, 0, true).1.is_none());
        // The signal moves, and so does the line of dusk in a new minute.
        assert!(show(&mut scene, &mut fonts, &second, 500, true).1.is_some());
        let minute = [("now", time(60_060_000)), ("at", at.clone())];
        assert!(show(&mut scene, &mut fonts, &minute, 500, true).1.is_some());
        // With animations off it stands: a later moment draws nothing.
        assert!(
            show(&mut scene, &mut fonts, &minute, 500, false)
                .1
                .is_some()
        );
        assert!(
            show(&mut scene, &mut fonts, &minute, 900, false)
                .1
                .is_none()
        );
        // None of it made the coast be drawn again.
        assert_eq!(scene.static_builds(), built);
    }

    #[test]
    fn every_wireframe_stays_inside_its_element_at_every_angle() {
        for (_, shape) in Shape::ALL {
            for angle in (0..360).step_by(15) {
                let mut wireframe = Wireframe::new(shape);
                wireframe.angle = angle as f32;
                // On a planet only, and in sight at some of the angles.
                wireframe.dot = true;
                let root = Element::new(Kind::Group(Group {
                    children: vec![
                        Element::new(Kind::Wireframe(wireframe)).at(dip(30.0, 10.0, 40.0, 40.0)),
                    ],
                    ..Group::default()
                }));
                let mut fonts = Fonts::bundled();
                let mut scene = Scene::new(root, &mut fonts, &UserFonts::default());
                let (pixmap, _, _) = show(&mut scene, &mut fonts, &[], 0, false);
                for y in 0..H {
                    for x in 0..W {
                        let inside = (30..70).contains(&x) && (10..50).contains(&y);
                        assert!(
                            inside || pixmap.pixel(x, y).unwrap().alpha() == 0,
                            "{shape:?} at {angle} drew at {x},{y}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn an_anim_plays_once_when_its_value_changes_and_then_the_clock_stops() {
        let mut fonts = Fonts::bundled();
        let mut scene = Scene::new(
            anim(Effect::Scanline, false),
            &mut fonts,
            &UserFonts::default(),
        );
        let mut clock = FrameClock::new(60);
        let value = |n: f64| [("a", Value::Number(n))];
        let mut step = |scene: &mut Scene, n: f64, ms: u64, animations: bool| {
            let (pixmap, changed, moving) = show(scene, &mut fonts, &value(n), ms, animations);
            let at = Duration::from_millis(ms);
            let (next, _) = clock.drawn(at, at, moving);
            assert_eq!(next.is_some(), moving);
            (
                ink(&pixmap, Token::Accent, ALL),
                changed.is_some(),
                clock.is_running(),
            )
        };
        // A first value is not a change, and the same value is not one.
        assert_eq!(step(&mut scene, 1.0, 0, true), (0, true, false));
        assert_eq!(step(&mut scene, 1.0, 100, true), (0, false, false));
        // A change starts it; half way the line is there, in the middle.
        assert_eq!(step(&mut scene, 2.0, 1000, true), (0, true, true));
        let (line, drawn, running) = step(&mut scene, 2.0, 1200, true);
        assert!(line > 0 && drawn && running);
        // A change while it plays starts it again from the top.
        assert!(step(&mut scene, 3.0, 1300, true).2);
        assert!(step(&mut scene, 3.0, 1650, true).2);
        // Its time over, it is gone and nothing asks for a frame.
        assert_eq!(step(&mut scene, 3.0, 1700, true), (0, true, false));
        assert_eq!(step(&mut scene, 3.0, 5000, true), (0, false, false));
        // With animations off a change plays nothing.
        assert_eq!(step(&mut scene, 4.0, 6000, false), (0, false, false));
        assert_eq!(step(&mut scene, 4.0, 6100, true), (0, false, false));
    }

    #[test]
    fn an_anim_plays_on_appearing_only_when_asked_and_every_effect_stays_inside() {
        for effect in [
            Effect::Pulse,
            Effect::Sweep,
            Effect::Scanline,
            Effect::Rotate,
        ] {
            let root = Element::new(Kind::Group(Group {
                children: vec![anim(effect, true).at(dip(30.0, 10.0, 60.0, 40.0))],
                ..Group::default()
            }));
            let mut fonts = Fonts::bundled();
            let mut scene = Scene::new(root, &mut fonts, &UserFonts::default());
            let (_, _, moving) = show(&mut scene, &mut fonts, &[], 0, true);
            assert!(moving, "{effect:?}");
            let (half, changed, moving) = show(&mut scene, &mut fonts, &[], 200, true);
            assert!(moving && changed.is_some(), "{effect:?}");
            // Something is drawn, and none of it outside the element.
            let mut drawn = 0;
            for y in 0..H {
                for x in 0..W {
                    if half.pixel(x, y).unwrap().alpha() > 0 {
                        drawn += 1;
                        assert!(
                            (30..90).contains(&x) && (10..50).contains(&y),
                            "{effect:?} drew at {x},{y}"
                        );
                    }
                }
            }
            assert!(drawn > 0, "{effect:?}");
            let (over, _, moving) = show(&mut scene, &mut fonts, &[], 400, true);
            assert!(
                !moving && over.pixels().iter().all(|p| p.alpha() == 0),
                "{effect:?}"
            );
        }
        // Not asked, appearing plays nothing.
        let mut fonts = Fonts::bundled();
        let mut scene = Scene::new(
            anim(Effect::Pulse, false),
            &mut fonts,
            &UserFonts::default(),
        );
        assert!(!show(&mut scene, &mut fonts, &[], 0, true).2);
    }

    /// Brackets over the whole canvas with a bar in the middle of it.
    fn bracketed() -> Element {
        Element::new(Kind::Group(Group {
            children: vec![
                Element::new(Kind::Bar(Bar {
                    bind: key("a"),
                    radius: Some(0.0),
                    ..Bar::default()
                }))
                .at(dip(20.0, 25.0, 80.0, 10.0)),
                Element::new(Kind::Brackets(Brackets {
                    thickness: 2.0,
                    color: Token::Warn,
                    ..Brackets::default()
                })),
            ],
            ..Group::default()
        }))
    }

    #[test]
    fn brackets_mark_the_four_corners_and_are_not_drawn_again_with_a_value() {
        let mut fonts = Fonts::bundled();
        let mut scene = Scene::new(bracketed(), &mut fonts, &UserFonts::default());
        let value = |a: f32| [("a", Value::Percent(a))];
        let (first, _, moving) = show(&mut scene, &mut fonts, &value(0.5), 0, true);
        assert!(!moving);
        // Two arms of 10 by 2 at each corner, sharing a 2 by 2 square,
        // 6 from each edge.
        assert_eq!(count(&first, Token::Warn), 4 * 36);
        for (x, y) in [(6, 6), (104, 6), (6, 52), (104, 52)] {
            assert_eq!(
                ink(&first, Token::Warn, (x, y, x + 10, y + 2)),
                20,
                "{x},{y}"
            );
        }
        assert_eq!(ink(&first, Token::Warn, (6, 6, 8, 16)), 20);
        assert_eq!(ink(&first, Token::Warn, (112, 44, 114, 54)), 20);
        // The bar changing paints the bar's own rectangle and no more.
        let (_, changed, _) = show(&mut scene, &mut fonts, &value(0.7), 0, true);
        assert_eq!(changed, Some((20, 25, 80, 10)));
        assert_eq!(scene.static_builds(), 1);
    }

    /// FEAT-0117: where the picture with these corners is another than
    /// the one with none, a count for each quarter of it: north west,
    /// north east, south west, south east.
    /// A bare panel, and the same with `corners` on it.
    fn corner_pictures(corners: Brackets) -> (Pixmap, Pixmap) {
        let with = |corners: Brackets| {
            let root = Element::new(Kind::Group(Group {
                children: vec![Element::new(Kind::Brackets(corners))],
                ..Group::default()
            }));
            let mut fonts = Fonts::bundled();
            let mut scene = Scene::new(root, &mut fonts, &UserFonts::default());
            show(&mut scene, &mut fonts, &[], 0, true).0
        };
        let bare = with(Brackets {
            mark: Mark::None,
            ..Brackets::default()
        });
        (bare, with(corners))
    }

    fn corners_drawn(corners: Brackets) -> [usize; 4] {
        let (bare, drawn) = corner_pictures(corners);
        let (w, h) = (drawn.width(), drawn.height());
        let mut quarters = [0; 4];
        for y in 0..h {
            for x in 0..w {
                if drawn.pixel(x, y) != bare.pixel(x, y) {
                    let quarter = usize::from(x >= w / 2) + 2 * usize::from(y >= h / 2);
                    quarters[quarter] += 1;
                }
            }
        }
        quarters
    }

    #[test]
    fn every_corner_mark_stands_at_the_four_corners_in_every_outline() {
        for (name, mark) in Mark::NAMES {
            for (line_name, line) in MarkLine::NAMES {
                let quarters = corners_drawn(Brackets {
                    mark,
                    line,
                    ..Brackets::default()
                });
                if mark == Mark::None {
                    assert_eq!(quarters, [0; 4], "{name}");
                    continue;
                }
                assert!(
                    quarters.iter().all(|n| *n > 8),
                    "{name} {line_name}: {quarters:?}"
                );
                // Bold, filled and lit ones have more ink than a plain one.
                let plain = corners_drawn(Brackets {
                    mark,
                    ..Brackets::default()
                });
                if !matches!(line, MarkLine::Normal) {
                    assert!(quarters[0] > plain[0], "{name} {line_name}");
                }
            }
        }
    }

    #[test]
    fn a_reflection_lies_on_its_one_corner_in_place_of_the_marks() {
        for (name, corner) in Compass::NAMES {
            let quarters = corners_drawn(Brackets {
                shine: Some(corner),
                ..Brackets::default()
            });
            let (right, foot) = corner.sides();
            let lit = usize::from(right) + 2 * usize::from(foot);
            // Light on its corner and shade on the one across; on a
            // picture this small their faint ends reach a little past the
            // middle, and nearly all of it is in those two quarters.
            let all: usize = quarters.iter().sum();
            let across = 3 - lit;
            assert!(
                quarters[lit] > 0 && quarters[across] > 0,
                "{name}: {quarters:?}"
            );
            let both = quarters[lit] + quarters[across];
            assert!(both * 10 > all * 9, "{name}: {quarters:?}");
        }
    }

    /// A selected widget's grips: one at each corner and at the middle of
    /// each edge, and nothing on its middle (FEAT-0114).
    #[test]
    fn a_selected_widgets_grips_are_at_its_corners_and_the_middles_of_its_edges() {
        let (w, h) = (120u32, 80u32);
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        let theme = Theme::nova();
        let colors = (theme.color(Token::Accent), theme.color(Token::Bg));
        grips(&mut rgba, (w, h), colors, 1.0);
        let inked = |x: u32, y: u32| rgba[((y * w + x) * 4 + 3) as usize] > 0;
        for (x, y) in [
            (2, 2),
            (60, 2),
            (117, 2),
            (2, 40),
            (117, 40),
            (2, 77),
            (60, 77),
            (117, 77),
        ] {
            assert!(inked(x, y), "no grip at {x}, {y}");
        }
        for (x, y) in [(60, 40), (30, 2), (2, 20), (90, 77), (117, 60)] {
            assert!(!inked(x, y), "something at {x}, {y}");
        }
    }

    /// The face looks raised only with a rim left round it (owner,
    /// 2027-01-01): nothing of a reflection touches the panel's edge.
    #[test]
    fn a_reflection_leaves_a_rim_between_itself_and_the_edge() {
        for (name, corner) in Compass::NAMES {
            let (bare, drawn) = corner_pictures(Brackets {
                shine: Some(corner),
                ..Brackets::default()
            });
            let (w, h) = (drawn.width(), drawn.height());
            let same = |x: u32, y: u32| drawn.pixel(x, y) == bare.pixel(x, y);
            for rim in 0..2 {
                let rows = (0..w).all(|x| same(x, rim) && same(x, h - 1 - rim));
                let columns = (0..h).all(|y| same(rim, y) && same(w - 1 - rim, y));
                assert!(rows && columns, "{name}: something on the edge, {rim} in");
            }
        }
    }

    #[test]
    fn a_widget_that_appears_counts_up_draws_its_brackets_in_and_stops() {
        let mut fonts = Fonts::bundled();
        let mut scene = Scene::new(bracketed(), &mut fonts, &UserFonts::default());
        scene.appear(Duration::from_millis(400));
        let value = [("a", Value::Percent(0.5))];
        let mut at = |scene: &mut Scene, ms: u64, animations: bool| {
            let (pixmap, _, moving) = show(scene, &mut fonts, &value, ms, animations);
            (
                count(&pixmap, Token::Accent),
                count(&pixmap, Token::Warn),
                moving,
            )
        };
        // It starts whenever its first draw is, from nothing.
        assert_eq!(at(&mut scene, 1000, true), (0, 0, true));
        let (bar, marks, moving) = at(&mut scene, 1100, true);
        assert!(
            moving && (1..400).contains(&bar) && (1..144).contains(&marks),
            "{bar} {marks}"
        );
        let (more, grown, _) = at(&mut scene, 1300, true);
        assert!(more > bar && grown > marks);
        // In: half of the bar's 80 by 10, the whole brackets, and no
        // frame asked for. The static layer was drawn once more, to take
        // the brackets.
        assert_eq!(at(&mut scene, 1400, true), (400, 144, false));
        assert_eq!(scene.static_builds(), 2);
        assert_eq!(at(&mut scene, 9000, true), (400, 144, false));
        assert_eq!(scene.static_builds(), 2);

        // A scene nobody asked to play in is complete in its first frame:
        // whether to ask is the host's, from the user's switches.
        let mut still = Scene::new(bracketed(), &mut fonts, &UserFonts::default());
        let (pixmap, _, moving) = show(&mut still, &mut fonts, &value, 0, true);
        assert_eq!(
            (
                count(&pixmap, Token::Accent),
                count(&pixmap, Token::Warn),
                moving
            ),
            (400, 144, false)
        );
    }

    #[test]
    fn an_anim_does_not_take_a_widget_appearing_for_a_change() {
        let mut fonts = Fonts::bundled();
        let mut scene = Scene::new(
            anim(Effect::Scanline, false),
            &mut fonts,
            &UserFonts::default(),
        );
        scene.appear(Duration::from_millis(400));
        let mut moving =
            |n: f64, ms: u64| show(&mut scene, &mut fonts, &[("a", Value::Number(n))], ms, true).2;
        // Moving while it appears, for the counting; then still, with the
        // value as it is.
        assert!(moving(8.0, 0) && moving(8.0, 200));
        assert!(!moving(8.0, 400) && !moving(8.0, 500));
        // A real change plays it, once.
        assert!(moving(9.0, 600) && moving(9.0, 800));
        assert!(!moving(9.0, 1000));
    }

    #[test]
    fn a_clear_background_gets_a_dark_halo_only_where_something_changed() {
        let two = || {
            let bar = |bind: &str, y: f32| {
                Element::new(Kind::Bar(Bar {
                    bind: key(bind),
                    radius: Some(0.0),
                    ..Bar::default()
                }))
                .at(dip(20.0, y, 60.0, 6.0))
            };
            Element::new(Kind::Group(Group {
                children: vec![bar("a", 10.0), bar("b", 40.0)],
                ..Group::default()
            }))
        };
        let mut fonts = Fonts::bundled();
        let mut plain = Scene::new(two(), &mut fonts, &UserFonts::default());
        let (bare, _, _) = show(&mut plain, &mut fonts, &percents(1.0, 1.0), 0, true);
        let mut scene = Scene::new(two(), &mut fonts, &UserFonts::default());
        let (haloed, changed, _) =
            show_with(&mut scene, &mut fonts, &percents(1.0, 1.0), 0, true, true);
        assert_eq!(changed, Some((0, 0, W, H)));
        let dark = Theme::nova().color(Token::Bg).to_color_u8();
        for y in 0..H {
            for x in 0..W {
                let (was, is) = (bare.pixel(x, y).unwrap(), haloed.pixel(x, y).unwrap());
                if was.alpha() == 255 {
                    // What was drawn is as it was.
                    assert_eq!(was, is, "{x},{y}");
                    continue;
                }
                // Around it, the dark colour and nothing else, and none
                // of it beyond its reach.
                if is.alpha() > 0 {
                    let near =
                        (17..83).contains(&x) && ((7..19).contains(&y) || (37..49).contains(&y));
                    assert!(near, "{x},{y}: {is:?}");
                    // (A faint pixel's colour is rounded down with its
                    // alpha, never up past the dark colour.)
                    let c = is.demultiply();
                    assert!(
                        c.red() <= dark.red() + 2
                            && c.green() <= dark.green() + 2
                            && c.blue() <= dark.blue() + 2,
                        "{x},{y}: {c:?}"
                    );
                }
            }
        }
        // Right beside the bar the edge is strong.
        assert!(haloed.pixel(50, 9).unwrap().alpha() > 120);
        // Nothing changing makes nothing; one bar changing makes its own
        // rectangle again, and its reach around it.
        let (_, changed, _) = show_with(&mut scene, &mut fonts, &percents(1.0, 1.0), 0, true, true);
        assert_eq!(changed, None);
        let (stepped, changed, _) =
            show_with(&mut scene, &mut fonts, &percents(1.0, 0.5), 0, true, true);
        assert_eq!(changed, Some((17, 37, 66, 12)));
        // In steps or at once, the picture is the same.
        let mut fresh = Scene::new(two(), &mut fonts, &UserFonts::default());
        let (once, _, _) = show_with(&mut fresh, &mut fonts, &percents(1.0, 0.5), 0, true, true);
        assert!(stepped == once);
        // Not asked for any more, it is gone.
        let (back, _, _) = show(&mut scene, &mut fonts, &percents(1.0, 0.5), 0, true);
        assert!(back.pixel(50, 9).unwrap().alpha() == 0);
    }

    #[test]
    fn a_blur_spreads_a_sample_evenly_and_keeps_its_sum() {
        let mut from = vec![0u8; 9 * 3];
        from[9 + 4] = 252;
        let mut to = vec![0u8; from.len()];
        blur_across(&from, &mut to, 9, 1);
        assert_eq!(&to[9..18], &[0, 0, 0, 84, 84, 84, 0, 0, 0]);
        let mut down = vec![0u8; from.len()];
        blur_down(&to, &mut down, 9, 1);
        assert_eq!(&down[..9], &[0, 0, 0, 28, 28, 28, 0, 0, 0]);
        assert_eq!(down.iter().map(|&v| u32::from(v)).sum::<u32>(), 252);
    }

    /// `n` lines of code, numbered from 1, as rows from `seq` on; the last
    /// is the end marker when asked for.
    fn code_rows(seq: u64, n: u64, ends: bool) -> Value {
        use zenith_core::value::Table;
        let rows = (0..n).map(|i| {
            let end = ends && i + 1 == n;
            vec![
                Value::Number((seq + i) as f64),
                if end {
                    Value::Text("".into())
                } else {
                    Value::Number((i + 1) as f64)
                },
                Value::Text(if end { "-- end --" } else { "let abc" }.into()),
                Value::Text(if end { "" } else { "3k4p" }.into()),
                Value::Text(if end { "end" } else { "" }.into()),
            ]
        });
        Value::Table(Arc::new(Table {
            columns: ["seq", "number", "text", "spans", "kind"]
                .map(Into::into)
                .into(),
            rows: rows.collect(),
        }))
    }

    #[test]
    fn a_console_that_slips_aside_draws_nothing_beside_its_room() {
        use zenith_core::value::Table;
        let text = |text: &str| Value::Text(Arc::from(text));
        let names = [
            "kind", "text", "spans", "color", "seconds", "from", "to", "label",
        ];
        let row = |kind: &str, words: &str, seconds: f64| {
            vec![
                text(kind),
                text(words),
                text(""),
                text(""),
                Value::Number(seconds),
                Value::Number(9.0),
                Value::Number(1.0),
                text(""),
            ]
        };
        // Lines that fill their room to its end, then something that goes
        // on for a minute, so that the screen is not at its end.
        let full = "#".repeat(80);
        let mut rows = vec![row("", &full, 0.0); 3];
        rows.push(row("progress", "Ports", 60.0));
        let rows = Value::Table(Arc::new(Table {
            columns: names.iter().map(|name| Key::from(*name)).collect(),
            rows,
        }));
        for size in [10.0, 11.0, 12.0, 13.0] {
            let root = Element::new(Kind::Group(Group {
                padding: 10.0,
                children: vec![Element::new(Kind::Terminal(Terminal {
                    bind: key("rows"),
                    size,
                    glitch: true,
                    glow: true,
                    ..Terminal::default()
                }))],
                ..Group::default()
            }));
            let mut fonts = Fonts::bundled();
            let mut scene = Scene::new(root, &mut fonts, &UserFonts::default());
            // A slip comes within twenty seconds and lasts three pictures.
            for ms in (0..42_000).step_by(40) {
                let values = [("rows", rows.clone())];
                let (picture, _, _) = show(&mut scene, &mut fonts, &values, ms, true);
                let (lines, _) = picture.pixels().as_chunks::<{ W as usize }>();
                let beside = lines
                    .iter()
                    .flat_map(|line| &line[(W - 10) as usize..])
                    .filter(|pixel| pixel.alpha() > 0)
                    .count();
                assert_eq!(beside, 0, "size {size} at {ms} ms");
            }
        }
    }

    /// A `code` over the whole canvas: 60 lines a minute, 10 characters a
    /// second, so one line is typed in a second.
    fn code_scene(fonts: &mut Fonts, code: Code) -> Scene {
        let root = Element::new(Kind::Code(Code {
            bind: key("a"),
            fade: false,
            ..code
        }));
        Scene::new(root, fonts, &UserFonts::default())
    }

    /// What a draw of a `code` said: its rate, whether it is to be woken,
    /// how it plays, and whether it drew.
    type Played = (Option<u32>, Option<Duration>, Option<Playing>, bool);

    fn play(
        scene: &mut Scene,
        fonts: &mut Fonts,
        rows: &Value,
        ms: u64,
        scrolling: bool,
    ) -> Played {
        let lookup = |_: &str| Some(rows.clone());
        let drawn = scene
            .render(
                fonts,
                &Frame {
                    theme: &Theme::nova(),
                    locale: &Locale::fallback(),
                    values: &lookup,
                    scale: 1.0,
                    background: Color::TRANSPARENT,
                    radius: 0.0,
                    now: Duration::from_millis(ms),
                    animations: true,
                    picture: None,
                    halo: false,
                    effects: true,
                    turning: false,
                    scrolling,
                },
                W,
                H,
            )
            .unwrap();
        (
            drawn.rate,
            drawn.wake,
            drawn.playing,
            drawn.changed.is_some(),
        )
    }

    #[test]
    fn code_glides_at_its_pace_and_pauses_without_a_frame() {
        let mut fonts = Fonts::bundled();
        let smooth = Code {
            motion: Motion::Smooth,
            speed: 60.0,
            ..Code::default()
        };
        let mut scene = code_scene(&mut fonts, smooth);
        let rows = code_rows(0, 100, false);
        for ms in (0..=5000).step_by(100) {
            let (rate, ..) = play(&mut scene, &mut fonts, &rows, ms, true);
            assert_eq!(rate, Some(30));
        }
        // A line a second.
        let (.., playing, _) = play(&mut scene, &mut fonts, &rows, 5100, true);
        assert_eq!(playing.map(|p| p.top), Some(5));

        assert!(scene.toggle_pause());
        play(&mut scene, &mut fonts, &rows, 5200, true);
        let paused = Playing {
            top: 5,
            paused: true,
            ended: false,
        };
        assert_eq!(
            play(&mut scene, &mut fonts, &rows, 9000, true),
            (None, None, Some(paused), false)
        );
        // The wheel moves it then, both ways, and not past the start.
        assert!(scene.wheel((50.0, 30.0), 3.0));
        let (rate, _, playing, drew) = play(&mut scene, &mut fonts, &rows, 9100, true);
        assert_eq!((rate, playing.map(|p| p.top), drew), (None, Some(2), true));
        assert!(scene.wheel((50.0, 30.0), 30.0));
        let (.., playing, _) = play(&mut scene, &mut fonts, &rows, 9200, true);
        assert_eq!(playing.map(|p| p.top), Some(0));
        // Going on, it takes no jump for the time it stood.
        assert!(!scene.toggle_pause());
        let (rate, _, playing, _) = play(&mut scene, &mut fonts, &rows, 60_000, true);
        assert_eq!((rate, playing.map(|p| p.top)), (Some(30), Some(0)));
        assert!(!scene.wheel((50.0, 30.0), 3.0), "it moves by itself");
    }

    #[test]
    fn code_stands_still_under_the_pointer_when_it_is_to() {
        for (hover_pause, still) in [(true, None), (false, Some(30))] {
            let mut fonts = Fonts::bundled();
            let mut scene = code_scene(
                &mut fonts,
                Code {
                    hover_pause,
                    ..Code::default()
                },
            );
            let rows = code_rows(0, 100, false);
            play(&mut scene, &mut fonts, &rows, 0, true);
            scene.point(true);
            assert_eq!(play(&mut scene, &mut fonts, &rows, 50, true).0, still);
            scene.point(false);
            let (rate, ..) = play(&mut scene, &mut fonts, &rows, 100, true);
            assert_eq!(rate, Some(30));
        }
    }

    #[test]
    fn code_is_typed_a_character_at_a_time() {
        for motion in [Motion::Typewriter, Motion::Both] {
            let mut fonts = Fonts::bundled();
            let mut scene = code_scene(
                &mut fonts,
                Code {
                    motion,
                    speed: 600.0,
                    typing: 10.0,
                    numbers: false,
                    ..Code::default()
                },
            );
            let rows = code_rows(0, 100, false);
            let mut wide = Vec::new();
            for ms in (0..=700).step_by(100) {
                play(&mut scene, &mut fonts, &rows, ms, true);
                let all = &scene.layers.as_ref().expect("drawn").frame;
                wide.push(all.pixels().iter().filter(|p| p.alpha() > 0).count());
            }
            assert!(wide[0] < wide[7], "{motion:?}: {wide:?}");
            // The first screen is typed before the page moves at all.
            let (.., playing, _) = play(&mut scene, &mut fonts, &rows, 800, true);
            assert_eq!(playing.map(|p| p.top), Some(0), "{motion:?}");
            for ms in (900..=20_000).step_by(100) {
                play(&mut scene, &mut fonts, &rows, ms, true);
            }
            let (.., playing, _) = play(&mut scene, &mut fonts, &rows, 20_100, true);
            // A line a second, over three on the screen.
            let top = playing.expect("plays").top;
            assert!((14..=19).contains(&top), "{motion:?}: {top}");
        }
    }

    /// BUG-0011: short lines typed faster than the page glides were typed
    /// under its lower edge.
    #[test]
    fn a_line_is_typed_only_where_all_of_it_shows() {
        for motion in [Motion::Typewriter, Motion::Both] {
            let mut fonts = Fonts::bundled();
            let mut scene = code_scene(
                &mut fonts,
                Code {
                    motion,
                    speed: 60.0,
                    typing: 100.0,
                    ..Code::default()
                },
            );
            let rows = code_rows(0, 100, false);
            let mut typed = 0;
            for ms in (0..=20_000).step_by(33) {
                play(&mut scene, &mut fonts, &rows, ms, true);
                let high = scene.node.rect.h;
                let state = scene.node.code.as_ref().expect("a code");
                if let Some(down) = state.typed_down_to() {
                    typed += 1;
                    assert!(down <= high + 1.0, "{motion:?} at {ms}: {down} of {high}");
                }
            }
            assert!(typed > 20, "{motion:?}: {typed}");
        }
    }

    /// How far from the left every pixel is that shows something, with
    /// `text` typed for `ms`.
    fn typed_pixels(code: Code, text: &str, ms: u64) -> Vec<usize> {
        let mut fonts = Fonts::bundled();
        let mut scene = code_scene(
            &mut fonts,
            Code {
                motion: Motion::Typewriter,
                typing: 10.0,
                numbers: false,
                ..code
            },
        );
        let Value::Table(table) = code_rows(0, 1, false) else {
            unreachable!("rows are a table");
        };
        let mut table = (*table).clone();
        table.rows[0][2] = Value::Text(text.into());
        table.rows[0][3] = Value::Text("".into());
        let rows = Value::Table(Arc::new(table));
        for ms in (0..=ms).step_by(100) {
            play(&mut scene, &mut fonts, &rows, ms, true);
        }
        let all = &scene.layers.as_ref().expect("drawn").frame;
        let (wide, pixels) = (all.width() as usize, all.pixels());
        let shown = (0..pixels.len()).filter(|n| pixels[*n].alpha() > 0);
        shown.map(|n| n % wide).collect()
    }

    /// Where the first of them is.
    fn first_pixel(skip_blank: bool, wrap: bool, text: &str, ms: u64) -> usize {
        let code = Code {
            skip_blank,
            wrap,
            ..Code::default()
        };
        let shown = typed_pixels(code, text, ms);
        shown.into_iter().min().expect("something shows")
    }

    #[test]
    fn the_cursor_has_the_form_that_is_set() {
        let pixels = |name: &str| {
            let mut code = Code::default();
            code.follow(&|key| {
                (key == "cursor").then(|| zenith_core::widget::Setting::Text(name.into()))
            });
            // Nothing is typed yet: all there is is the cursor.
            typed_pixels(code, "abc", 0).len()
        };
        let [block, outline, bar, underline, hidden] =
            ["block", "outline", "bar", "underline", "hidden"].map(pixels);
        assert!(
            block > outline && outline > bar && bar > underline,
            "{block} {outline} {bar} {underline}"
        );
        assert!(underline > 0 && hidden == 0);
        assert_eq!(pixels("another"), block);
    }

    #[test]
    fn typing_starts_at_the_first_character_or_the_first_column() {
        let line = "    abc";
        for wrap in [false, true] {
            let column = first_pixel(false, wrap, line, 0);
            let character = first_pixel(true, wrap, line, 0);
            assert!(column <= 2, "{column}");
            // Four characters in, where the cursor waits for the first.
            assert!(character > 15, "{character}");
            // From the first column it gets there after the spaces.
            assert!(first_pixel(false, wrap, line, 200) < character);
        }
        // Nothing but space has no first character.
        assert!(first_pixel(true, false, "    ", 0) <= 2);
    }

    #[test]
    fn code_stops_at_the_end_of_one_round_and_starts_with_new_rows() {
        for motion in [Motion::Smooth, Motion::Both, Motion::Typewriter] {
            let mut fonts = Fonts::bundled();
            let mut scene = code_scene(
                &mut fonts,
                Code {
                    motion,
                    speed: 600.0,
                    typing: 400.0,
                    ..Code::default()
                },
            );
            let rows = code_rows(0, 12, true);
            for ms in (0..=6000).step_by(50) {
                play(&mut scene, &mut fonts, &rows, ms, true);
            }
            let (rate, wake, playing, drew) = play(&mut scene, &mut fonts, &rows, 6100, true);
            assert_eq!((rate, wake, drew), (None, None, false), "{motion:?}");
            assert!(playing.is_some_and(|p| p.ended), "{motion:?}: {playing:?}");
            // Started again: rows it has not seen.
            let again = code_rows(500, 12, true);
            let (rate, _, playing, _) = play(&mut scene, &mut fonts, &again, 7000, true);
            let playing = playing.expect("plays");
            assert_eq!(
                (rate, playing.top, playing.ended),
                (Some(30), 500, false),
                "{motion:?}"
            );
        }
    }

    #[test]
    fn code_turns_a_page_when_nothing_may_scroll() {
        let mut fonts = Fonts::bundled();
        let mut scene = code_scene(&mut fonts, Code::default());
        let rows = code_rows(0, 100, false);
        let (rate, wake, ..) = play(&mut scene, &mut fonts, &rows, 0, false);
        assert_eq!((rate, wake), (None, Some(Duration::from_secs(6))));
        let (.., drew) = play(&mut scene, &mut fonts, &rows, 3000, false);
        assert!(!drew);
        let (rate, wake, playing, drew) = play(&mut scene, &mut fonts, &rows, 6000, false);
        assert!(rate.is_none() && wake.is_some() && drew);
        assert!(playing.is_some_and(|p| p.top == 3), "{playing:?}");
    }

    #[test]
    fn code_goes_on_where_it_was_in_a_scene_made_again() {
        let mut fonts = Fonts::bundled();
        let smooth = Code {
            motion: Motion::Smooth,
            speed: 600.0,
            ..Code::default()
        };
        let mut scene = code_scene(&mut fonts, smooth.clone());
        let rows = code_rows(0, 100, false);
        for ms in (0..=2000).step_by(100) {
            play(&mut scene, &mut fonts, &rows, ms, true);
        }
        scene.toggle_pause();
        let (.., was, _) = play(&mut scene, &mut fonts, &rows, 2100, true);
        assert!(was.is_some_and(|p| p.top > 15), "{was:?}");
        let mut other = code_scene(
            &mut fonts,
            Code {
                size: 14.0,
                ..smooth
            },
        );
        other.turn_on_from(&scene);
        // What was changed is said for a moment, and then is gone.
        other.say("90");
        let (rate, wake, now, _) = play(&mut other, &mut fonts, &rows, 2200, true);
        assert_eq!((rate, now), (None, was));
        assert_eq!(wake, Some(Duration::from_millis(1200)));
        let (_, wake, _, drew) = play(&mut other, &mut fonts, &rows, 3400, true);
        assert_eq!((wake, drew), (None, true));
    }

    #[test]
    fn a_ring_whose_segments_stay_as_they_are_does_not_move() {
        let ring = Kind::Arc(ArcMeter {
            bind: Some("a".into()),
            segments: 10,
            animate: Some(Animate {
                ms: 400,
                ease: Ease::OutCubic,
            }),
            ..ArcMeter::default()
        });
        let ring = Element::new(ring).at(dip(0.0, 0.0, 40.0, 40.0));
        let mut fonts = Fonts::bundled();
        let mut scene = Scene::new(ring, &mut fonts, &UserFonts::default());
        let at = |part: f32| vec![("a", Value::Percent(part))];
        show(&mut scene, &mut fonts, &at(0.31), 0, true);
        let (_, changed, moves) = show(&mut scene, &mut fonts, &at(0.33), 1000, true);
        assert_eq!((changed, moves), (None, false));
        let (_, _, moves) = show(&mut scene, &mut fonts, &at(0.52), 2000, true);
        assert!(moves);
    }
}
