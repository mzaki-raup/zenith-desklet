//! The `dock` element: a bar of icons on a screen edge (docs/specs/dock.md).
//! The bar is a panel of its own inside a larger, clear picture, which has
//! room beside the bar for a label.

use std::sync::Arc;
use std::time::Duration;

use tiny_skia::{
    Color, FillRule, FilterQuality, GradientStop, LineCap, LineJoin, LinearGradient, Paint,
    PathBuilder, Pattern, Pixmap, PixmapRef, Point, SpreadMode, Stroke, Transform,
};
use zenith_core::config::Rgb;
use zenith_core::value::{ImageRef, Key, Table, Value};
use zenith_core::widget::{Setting, Settings};

use super::dock_live::{CARRIED, Pose, State};
use super::spread::Spread;
use super::{Frame, Px, rounded_rect, solid};
use crate::hiding::{AutoHide, HideEffect, Hides};
use crate::icon_look::{Inks, Look};
use crate::text::{Face, Fonts};
use crate::theme::{Theme, Token, own_colour, pigment};
use crate::window_effect::WindowEffect;

/// Around the icons.
const PAD: f32 = 8.0;
/// What a separator takes along the bar.
const SEPARATOR: f32 = 6.0;
/// How thick its line is, and the glow around that, and how strong each is:
/// thicker than an icon's outline.
const BEAM: [(f32, f32); 3] = [(9.0, 0.12), (6.0, 0.22), (3.0, 1.0)];
/// Beside the bar, for the label: over a bar that lies, next to one that
/// stands.
const LABEL_OVER: f32 = 34.0;
const LABEL_BESIDE: f32 = 190.0;
/// The shortest a lying bar's picture is, for a label to fit.
const SHORTEST: f32 = 190.0;
const LABEL_SIZE: f32 = 12.0;
/// How much of an icon shows whose target is not there.
const GONE: f32 = 0.35;
/// Between the bar and a menu of an item.
const MENU_AWAY: f32 = 8.0;
/// The most windows a dot each is drawn for.
const MOST_DOTS: usize = 3;
/// The side of the picture of an icon away from the bar, over the icon's:
/// room for its puff.
const OFF_ROOM: f32 = 1.8;
/// How many pictures its puff has.
const PUFFS: usize = 14;
/// How long a window's way takes at a speed of 100 percent.
const WINDOW_TIME: Duration = Duration::from_millis(450);
/// The columns that say what an item is; the ones after them say what goes on
/// with it.
pub(super) const ITEM_COLUMNS: usize = 4;

/// The screen edge a dock is on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Edge {
    #[default]
    Bottom,
    Top,
    Left,
    Right,
}

impl Edge {
    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "bottom" => Self::Bottom,
            "top" => Self::Top,
            "left" => Self::Left,
            "right" => Self::Right,
            _ => return None,
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Bottom => "bottom",
            Self::Top => "top",
            Self::Left => "left",
            Self::Right => "right",
        }
    }

    /// Whether the bar lies, its icons side by side.
    pub fn lies(self) -> bool {
        matches!(self, Self::Bottom | Self::Top)
    }
}

/// What the icon under the pointer does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Hover {
    None,
    /// It grows with its neighbours, which move aside.
    #[default]
    Magnify,
    Grow,
    Lift,
    Jump,
    Bounce,
    Wiggle,
    Pulse,
    Spin,
    Flip,
    Glow,
}

impl Hover {
    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "none" => Self::None,
            "magnify" => Self::Magnify,
            "grow" => Self::Grow,
            "lift" => Self::Lift,
            "jump" => Self::Jump,
            "bounce" => Self::Bounce,
            "wiggle" => Self::Wiggle,
            "pulse" => Self::Pulse,
            "spin" => Self::Spin,
            "flip" => Self::Flip,
            "glow" => Self::Glow,
            _ => return None,
        })
    }

    /// How long it plays, for one that is over by itself.
    pub(super) fn seconds(self) -> f32 {
        match self {
            Self::None | Self::Magnify | Self::Grow | Self::Lift | Self::Glow => 0.0,
            Self::Jump => 0.45,
            Self::Bounce => 0.9,
            Self::Wiggle | Self::Pulse => 0.6,
            Self::Spin | Self::Flip => 0.7,
        }
    }
}

/// What a clicked icon does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Click {
    None,
    #[default]
    Bounce,
    Press,
    Flash,
}

impl Click {
    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "none" => Self::None,
            "bounce" => Self::Bounce,
            "press" => Self::Press,
            "flash" => Self::Flash,
            _ => return None,
        })
    }

    pub(super) fn seconds(self) -> f32 {
        match self {
            Self::None => 0.0,
            Self::Bounce => 0.9,
            Self::Press => 0.25,
            Self::Flash => 0.45,
        }
    }
}

/// The mark of an item whose app is running.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mark {
    None,
    /// One for each window, up to three.
    #[default]
    Dot,
    Line,
    Glow,
}

impl Mark {
    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "none" => Self::None,
            "dot" => Self::Dot,
            "line" => Self::Line,
            "glow" => Self::Glow,
            _ => return None,
        })
    }
}

/// How a separator is drawn (FEAT-0112).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Divider {
    /// A thick line in its own glow, fading towards its ends.
    #[default]
    Beam,
    /// A thin line, fading towards its ends.
    Line,
    Dots,
    Dashes,
    /// A diamond on a thin line.
    Diamond,
    Chevrons,
    Wave,
    /// A four-pointed star on a thin line.
    Star,
    /// Room, and nothing in it.
    Space,
}

impl Divider {
    pub const NAMES: [(&'static str, Self); 9] = [
        ("beam", Self::Beam),
        ("line", Self::Line),
        ("dots", Self::Dots),
        ("dashes", Self::Dashes),
        ("diamond", Self::Diamond),
        ("chevrons", Self::Chevrons),
        ("wave", Self::Wave),
        ("star", Self::Star),
        ("none", Self::Space),
    ];

    pub fn parse(text: &str) -> Option<Self> {
        let found = Self::NAMES.iter().find(|(name, _)| *name == text);
        found.map(|(_, divider)| *divider)
    }
}

/// How the icons are coloured.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tint {
    #[default]
    Own,
    Grey,
    /// Grey but for the one under the pointer.
    GreyUntilHover,
    Accent,
}

impl Tint {
    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "own" => Self::Own,
            "grey" => Self::Grey,
            "hover" => Self::GreyUntilHover,
            "accent" => Self::Accent,
            _ => return None,
        })
    }
}

/// The one colour of the Monochrome look.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Flat {
    #[default]
    White,
    Black,
    Accent,
    /// The user's; the accent until one is picked.
    Own(Option<Rgb>),
}

/// Icons from a `Table` value with the columns `label`, `kind`
/// (`separator`, or anything else), `icon`, `state` (`gone`, or nothing) and
/// `windows` (how many its app has open).
#[derive(Clone, Debug, PartialEq)]
pub struct Dock {
    pub bind: Option<Key>,
    pub edge: Edge,
    /// An icon's side in DIPs.
    pub icon: f32,
    /// The name of the item under the pointer is shown.
    pub labels: bool,
    /// Between two icons, in DIPs.
    pub gap: f32,
    pub hover: Hover,
    /// How an app's window goes into its icon and comes out.
    pub window_effect: WindowEffect,
    /// How long that takes.
    pub window_time: Duration,
    /// How the windows of an app that has several are shown; `None` is a
    /// menu of their titles.
    pub windows_view: Option<Spread>,
    /// How large an effect that grows makes an icon, over its own size.
    pub hover_size: f32,
    /// How many icons to each side Magnify reaches.
    pub spread: f32,
    /// An effect that is over by itself plays again while the pointer stays.
    pub repeat: bool,
    pub click: Click,
    pub tint: Tint,
    /// The icons come drawn again in this look, not as they are.
    pub look: Option<Look>,
    pub flat: Flat,
    pub mark: Mark,
    /// A plate behind the icon under the pointer.
    pub plate: bool,
    /// The others step back while the pointer is on one.
    pub dim: bool,
    /// How long an icon is held before it can be carried; `None` and it
    /// can't.
    pub hold: Option<std::time::Duration>,
    pub hides: Hides,
    /// Maximised windows stop at it.
    pub reserve: bool,
    /// The apps that are open but not on it follow its items.
    pub running: bool,
    /// The folder of pictures its icons come from; empty is none.
    pub pack: String,
    pub divider: Divider,
    /// A separator's colour: the user's own, or else the token.
    pub divider_color: Token,
    pub divider_own: Option<Rgb>,
}

impl Default for Dock {
    fn default() -> Self {
        Self {
            bind: None,
            edge: Edge::Bottom,
            icon: 48.0,
            labels: true,
            gap: 8.0,
            hover: Hover::default(),
            hover_size: 1.5,
            window_effect: WindowEffect::default(),
            window_time: WINDOW_TIME,
            windows_view: None,
            spread: 3.0,
            repeat: false,
            click: Click::default(),
            tint: Tint::default(),
            look: None,
            flat: Flat::default(),
            mark: Mark::default(),
            plate: true,
            dim: false,
            hold: Some(std::time::Duration::from_millis(500)),
            hides: Hides::default(),
            reserve: false,
            running: false,
            pack: String::new(),
            divider: Divider::default(),
            // Not the accent: that is what the icons' outlines are in.
            divider_color: Token::AccentAlt,
            divider_own: None,
        }
    }
}

/// Where a dock's parts are, in pixels.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Laid {
    pub panel: Px,
    /// One a row, separators too.
    pub cells: Vec<Px>,
    /// An icon's side, and from one to the next.
    pub icon: f32,
    pub pitch: f32,
}

impl Laid {
    /// `at` is on the bar or no further from it than an icon is large.
    pub(super) fn near(&self, at: (f32, f32)) -> bool {
        let p = self.panel;
        let around = Px {
            x: p.x - self.icon,
            y: p.y - self.icon,
            w: p.w + 2.0 * self.icon,
            h: p.h + 2.0 * self.icon,
        };
        around.holds(at.0, at.1)
    }
}

impl Dock {
    pub const ICON: std::ops::RangeInclusive<i64> = 24..=128;

    /// Follows the widget's own settings, each by its name.
    pub fn follow(&mut self, value: &dyn Fn(&str) -> Option<Setting>) {
        if let Some(Setting::Text(edge)) = value("edge") {
            self.edge = Edge::parse(&edge).unwrap_or(self.edge);
        }
        if let Some(Setting::Integer(n)) = value("icon_size") {
            self.icon = n.clamp(*Self::ICON.start(), *Self::ICON.end()) as f32;
        }
        if let Some(Setting::Bool(on)) = value("labels") {
            self.labels = on;
        }
        let text = |name| match value(name) {
            Some(Setting::Text(text)) => Some(text),
            _ => None,
        };
        let number = |name, low: i64, high: i64| match value(name) {
            Some(Setting::Integer(n)) => Some(n.clamp(low, high)),
            _ => None,
        };
        let on = |name| match value(name) {
            Some(Setting::Bool(on)) => Some(on),
            _ => None,
        };
        let word = |name| text(name).unwrap_or_default();
        self.hover = Hover::parse(&word("hover")).unwrap_or(self.hover);
        self.window_effect =
            WindowEffect::parse(&word("window_effect")).unwrap_or(self.window_effect);
        if let Some(n) = number("window_speed", 50, 200) {
            self.window_time = WINDOW_TIME.mul_f32(100.0 / n as f32);
        }
        self.windows_view = Spread::parse(&word("windows_view"));
        self.click = Click::parse(&word("click")).unwrap_or(self.click);
        self.tint = Tint::parse(&word("icon_style")).unwrap_or(self.tint);
        self.look = Look::parse(&word("icon_style"));
        self.flat = match word("mono").as_str() {
            "black" => Flat::Black,
            "accent" => Flat::Accent,
            "own" => Flat::Own(Rgb::parse(&word("mono_color"))),
            _ => Flat::White,
        };
        self.mark = Mark::parse(&word("indicator")).unwrap_or(self.mark);
        if let Some(n) = number("spacing", 0, 32) {
            self.gap = n as f32;
        }
        if let Some(n) = number("hover_size", 110, 200) {
            self.hover_size = n as f32 / 100.0;
        }
        if let Some(n) = number("spread", 1, 5) {
            self.spread = n as f32;
        }
        self.repeat = on("hover_repeat").unwrap_or(self.repeat);
        self.plate = on("plate").unwrap_or(self.plate);
        self.dim = on("dim_others").unwrap_or(self.dim);
        if let Some(n) = number("hold_time", 200, 3000) {
            self.hold = Some(std::time::Duration::from_millis(n as u64));
        }
        if on("rearrange") == Some(false) {
            self.hold = None;
        }
        let hides = &mut self.hides;
        hides.when = AutoHide::parse(&word("auto_hide")).unwrap_or(hides.when);
        hides.effect = HideEffect::parse(&word("hide_effect")).unwrap_or(hides.effect);
        if let Some(n) = number("hide_delay", 0, 3000) {
            hides.delay = Duration::from_millis(n as u64);
        }
        if let Some(n) = number("hide_speed", 50, 200) {
            hides.at_speed(n);
        }
        // One that goes away needs no room.
        self.reserve = on("reserve").unwrap_or(false) && hides.when == AutoHide::Never;
        self.running = on("show_running").unwrap_or(false);
        self.pack = word("icon_pack");
        self.divider = Divider::parse(&word("separator")).unwrap_or(self.divider);
    }

    /// The same from an instance's settings alone.
    pub fn of(settings: &Settings) -> Self {
        let mut dock = Self::default();
        dock.follow(&|name| settings.get(name).cloned());
        dock
    }

    /// What its look is drawn with in `theme`.
    pub fn inks(&self, theme: &Theme) -> Inks {
        let of = |token| {
            let c = theme.color(token).to_color_u8();
            [c.red(), c.green(), c.blue()]
        };
        let accent = of(Token::Accent);
        Inks {
            accent,
            second: of(Token::AccentAlt),
            flat: match self.flat {
                Flat::White => pigment::FLAT_WHITE,
                Flat::Black => pigment::FLAT_BLACK,
                Flat::Own(Some(Rgb(r, g, b))) => [r, g, b],
                Flat::Accent | Flat::Own(None) => accent,
            },
        }
    }

    /// The bar's length and thickness in DIPs.
    fn bar(&self, separators: impl Iterator<Item = bool>) -> (f32, f32) {
        let mut along = 0.0;
        for (n, separator) in separators.enumerate() {
            along += if n > 0 { self.gap } else { 0.0 };
            along += if separator { SEPARATOR } else { self.icon };
        }
        // An empty bar is still something to see and right-click.
        (along.max(self.icon) + 2.0 * PAD, self.icon + 2.0 * PAD)
    }

    /// The size in DIPs of the picture for these items, each a separator or
    /// not.
    pub fn size(&self, separators: impl Iterator<Item = bool>) -> (f32, f32) {
        let (along, across) = self.bar(separators);
        let along = along + 2.0 * self.beyond();
        let across = across + self.rise();
        if self.edge.lies() {
            (along.max(SHORTEST), across + LABEL_OVER)
        } else {
            (across + LABEL_BESIDE, along)
        }
    }

    /// How thick the bar is at rest, in DIPs.
    pub fn thickness(&self) -> f32 {
        self.icon + 2.0 * PAD
    }

    /// How far the bar, or an icon on it, may grow past each end at rest, in
    /// DIPs.
    fn beyond(&self) -> f32 {
        let extra = self.hover_size - 1.0;
        let wave = extra * self.spread * (self.icon + self.gap) / 2.0;
        (match self.hover {
            Hover::Magnify => wave,
            Hover::Grow | Hover::Pulse => (extra * self.icon / 2.0 - PAD).max(0.0),
            Hover::Wiggle | Hover::Spin => (0.21 * self.icon - PAD).max(0.0),
            _ => 0.0,
        })
        .ceil()
    }

    /// How far an icon may come out of the bar, in DIPs.
    fn rise(&self) -> f32 {
        let hover = match self.hover {
            Hover::Magnify | Hover::Grow | Hover::Pulse => self.hover_size - 1.0,
            Hover::Lift => 0.22,
            Hover::Jump | Hover::Bounce => 0.4,
            Hover::Wiggle | Hover::Spin => 0.21,
            _ => 0.0,
        };
        let click = if self.click == Click::Bounce {
            0.35
        } else {
            0.0
        };
        ((hover + click) * self.icon - PAD).max(0.0).ceil()
    }

    /// The side of the largest an icon gets, in DIPs: what its picture is
    /// fetched for.
    pub fn largest(&self) -> f32 {
        match self.hover {
            Hover::Magnify | Hover::Grow | Hover::Pulse => self.icon * self.hover_size,
            _ => self.icon,
        }
    }

    /// The middle of `cell` along the bar.
    pub(super) fn middle(&self, cell: &Px) -> f32 {
        if self.edge.lies() {
            cell.x + cell.w / 2.0
        } else {
            cell.y + cell.h / 2.0
        }
    }

    /// Where `panel` starts and ends along the bar.
    pub(super) fn ends(&self, panel: &Px) -> (f32, f32) {
        if self.edge.lies() {
            (panel.x, panel.x + panel.w)
        } else {
            (panel.y, panel.y + panel.h)
        }
    }

    /// The point in line with `cell` and [`MENU_AWAY`] from `panel`, on the
    /// side away from the screen's edge.
    pub(super) fn past(&self, panel: &Px, cell: &Px, scale: f32) -> (f32, f32) {
        let (middle, away) = (self.middle(cell), MENU_AWAY * scale);
        match self.edge {
            Edge::Bottom => (middle, panel.y - away),
            Edge::Top => (middle, panel.y + panel.h + away),
            Edge::Left => (panel.x + panel.w + away, middle),
            Edge::Right => (panel.x - away, middle),
        }
    }

    /// `at` along the bar.
    pub(super) fn along(&self, at: (f32, f32)) -> f32 {
        if self.edge.lies() { at.0 } else { at.1 }
    }

    /// `cell` with its middle at `middle`, `size` times as large and `away`
    /// from the screen's edge, which it otherwise grows from.
    pub(super) fn grown(&self, cell: &Px, middle: f32, size: f32, away: f32) -> Px {
        let (w, h) = (cell.w * size, cell.h * size);
        let (x, y) = match self.edge {
            Edge::Bottom => (middle - w / 2.0, cell.y + cell.h - h - away),
            Edge::Top => (middle - w / 2.0, cell.y + away),
            Edge::Left => (cell.x + away, middle - h / 2.0),
            Edge::Right => (cell.x + cell.w - w - away, middle - h / 2.0),
        };
        Px { x, y, w, h }
    }

    /// Where the bar is in a picture of `width` by `height` pixels: left,
    /// top, width and height.
    pub fn panel(
        &self,
        separators: impl Iterator<Item = bool>,
        (width, height): (f32, f32),
        scale: f32,
    ) -> (i32, i32, i32, i32) {
        let all = Px {
            x: 0.0,
            y: 0.0,
            w: width,
            h: height,
        };
        let kinds: Vec<bool> = separators.collect();
        let p = self.lay_out(&kinds, all, scale).panel;
        (p.x as i32, p.y as i32, p.w as i32, p.h as i32)
    }

    /// Which rows of `table` are separators.
    pub(super) fn separators(&self, table: Option<&Table>) -> Vec<bool> {
        table.map_or_else(Vec::new, |table| {
            let kind = table.column("kind");
            let of = |row: &Vec<Value>| kind.is_some_and(|k| text(row.get(k)) == "separator");
            table.rows.iter().map(of).collect()
        })
    }

    /// Where the bar and each item, a separator or not, are in `rect` at
    /// rest. A bar too long for it is made smaller as a whole.
    pub(super) fn lay_out(&self, separators: &[bool], rect: Px, scale: f32) -> Laid {
        let (along, across) = self.bar(separators.iter().copied());
        let room = if self.edge.lies() { rect.w } else { rect.h };
        let scale = scale.min(room / (along + 2.0 * self.beyond()));
        let (along, across) = (along * scale, across * scale);
        let (w, h) = if self.edge.lies() {
            (along, across)
        } else {
            (across, along)
        };
        let panel = Px {
            x: match self.edge {
                Edge::Left => rect.x,
                Edge::Right => rect.x + rect.w - w,
                _ => rect.x + (rect.w - w) / 2.0,
            }
            .round(),
            y: match self.edge {
                Edge::Top => rect.y,
                Edge::Bottom => rect.y + rect.h - h,
                _ => rect.y + (rect.h - h) / 2.0,
            }
            .round(),
            w: w.round(),
            h: h.round(),
        };
        let icon = self.icon * scale;
        let mut at = PAD * scale;
        let cells = separators
            .iter()
            .map(|&separator| {
                let long = if separator { SEPARATOR * scale } else { icon };
                let from = at;
                at += long + self.gap * scale;
                if self.edge.lies() {
                    Px {
                        x: panel.x + from,
                        y: panel.y + PAD * scale,
                        w: long,
                        h: icon,
                    }
                } else {
                    Px {
                        x: panel.x + PAD * scale,
                        y: panel.y + from,
                        w: icon,
                        h: long,
                    }
                }
            })
            .collect();
        Laid {
            panel,
            cells,
            icon,
            pitch: icon + self.gap * scale,
        }
    }

    /// The place something dropped at `at` gets: after every item whose
    /// middle is before that.
    pub(super) fn drop_place(&self, laid: &Laid, at: (f32, f32)) -> usize {
        let before = |cell: &&Px| self.middle(cell) < self.along(at);
        laid.cells.iter().filter(before).count()
    }

    /// The place of the item at `at` on the bar at rest, the gap around it
    /// shared with its neighbours, so the pointer going along the bar is
    /// always on one. Magnify keeps the point under the pointer where it is,
    /// so the bar at rest says what is there while it is grown too.
    pub(super) fn hit(&self, kinds: &[bool], laid: &Laid, at: (f32, f32)) -> Option<usize> {
        if !laid.panel.holds(at.0, at.1) {
            return None;
        }
        let away = |cell: &Px| {
            let long = if self.edge.lies() { cell.w } else { cell.h };
            (self.middle(cell) - self.along(at)).abs() - long / 2.0
        };
        let nearest = laid
            .cells
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| away(a).total_cmp(&away(b)))?
            .0;
        (kinds.get(nearest) == Some(&false)).then_some(nearest)
    }

    #[allow(clippy::too_many_arguments, reason = "each is one place or tool")]
    pub(super) fn paint(
        &self,
        table: &Table,
        state: &State,
        pictures: &mut Pictures,
        rect: Px,
        face: &Face,
        fonts: &mut Fonts,
        frame: &Frame<'_>,
        pixmap: &mut Pixmap,
    ) {
        let kinds = state.kinds(self, Some(table));
        let laid = self.lay_out(&kinds, rect, frame.scale);
        let (panel, poses) = state.poses(self, &laid);
        let column = |name: &str| table.column(name);
        let (label, icon, gone) = (column("label"), column("icon"), column("state"));
        let windows = column("windows");
        let row_at = |place: usize| {
            let row = state.order().map_or(place, |order| order[place]);
            (row, table.rows.get(row))
        };
        fn cell(row: &[Value], column: Option<usize>) -> Option<&Value> {
            column.and_then(|c| row.get(c))
        }
        // The one carried is over all the others.
        let carried = state.carrying();
        let places = (0..poses.len()).filter(|n| Some(*n) != carried);
        for place in places.chain(carried) {
            let ((n, Some(row)), Some(pose)) = (row_at(place), poses.get(place)) else {
                continue;
            };
            if kinds[place] {
                self.paint_separator(pose.at, frame, pixmap);
                continue;
            }
            let here = if text(cell(row, gone)) == "gone" {
                GONE
            } else {
                1.0
            };
            self.paint_behind(pose, frame, pixmap);
            if state.away() == Some(place) {
                if state.off() && pictures.off.is_none() {
                    let icon = cell(row, icon);
                    let first = text(cell(row, label)).chars().next();
                    let side = laid.icon * CARRIED;
                    let mut paint = |at: Px, shown: f32, pixmap: &mut Pixmap| {
                        let pose = Pose { at, ..*pose };
                        let shown = here * shown;
                        let to = (face, &mut *fonts, frame);
                        self.paint_icon(n, icon, first, &pose, shown, pictures, to, pixmap);
                    };
                    let off = carried_off(side, frame, &mut paint);
                    pictures.off = Some(off);
                }
                continue;
            }
            if let Some(Value::Number(open)) = cell(row, windows)
                && *open >= 1.0
            {
                self.paint_mark(*open as usize, pose.at, panel, &laid, frame, pixmap);
            }
            let first = text(cell(row, label)).chars().next();
            let (icon, shown) = (cell(row, icon), here * pose.dim);
            let to = (face, &mut *fonts, frame);
            self.paint_icon(n, icon, first, pose, shown, pictures, to, pixmap);
            if pose.flash > 0.0 {
                let mut color = frame.theme.color(Token::Text);
                color.apply_opacity(0.55 * pose.flash);
                fill_plate(pose.at, 0.0, color, pixmap);
            }
        }
        if !state.off() {
            pictures.off = None;
        }
        pictures.offer = state.offer().map(|(offer, lit)| {
            let side = laid.icon;
            let middle = Px {
                x: laid.panel.x + (laid.panel.w - side) / 2.0,
                y: laid.panel.y + (laid.panel.h - side) / 2.0,
                w: side,
                h: side,
            };
            self.paint_label(offer, lit, middle, panel, rect, face, fonts, frame, pixmap)
        });
        let free = self.labels && carried.is_none() && pictures.offer.is_none();
        let named = state.over.filter(|_| free);
        if let Some((row, pose)) = named.and_then(|n| row_at(n).1.zip(poses.get(n))) {
            let name = text(cell(row, label));
            if !name.is_empty() {
                self.paint_label(
                    name, false, pose.at, panel, rect, face, fonts, frame, pixmap,
                );
            }
        }
    }

    /// The picture of row `n`, or `first` where there is none, in `pose`.
    #[allow(clippy::too_many_arguments, reason = "each is one place or tool")]
    fn paint_icon(
        &self,
        n: usize,
        icon: Option<&Value>,
        first: Option<char>,
        pose: &Pose,
        shown: f32,
        pictures: &mut Pictures,
        (face, fonts, frame): (&Face, &mut Fonts, &Frame<'_>),
        pixmap: &mut Pixmap,
    ) {
        let Some(Value::Image(picture)) = icon else {
            paint_letter(first, pose.at, shown, face, fonts, frame, pixmap);
            return;
        };
        let tinted = match self.tint {
            Tint::Own => None,
            Tint::Grey => Some((None, 1.0)),
            Tint::GreyUntilHover => Some((None, 1.0 - pose.lit)),
            Tint::Accent => Some((Some(frame.theme.color(Token::Accent)), 1.0)),
        };
        match tinted {
            Some((color, much)) if much > 0.0 => {
                if much < 1.0 {
                    paint_picture(picture.rgba(), picture, pose, shown, pixmap);
                }
                let grey = pictures.tinted(n, picture, color);
                paint_picture(grey, picture, pose, shown * much, pixmap);
            }
            _ => paint_picture(picture.rgba(), picture, pose, shown, pixmap),
        }
    }

    /// The plate or the glow behind an icon under the pointer.
    fn paint_behind(&self, pose: &Pose, frame: &Frame<'_>, pixmap: &mut Pixmap) {
        if pose.lit <= 0.0 {
            return;
        }
        let accent = frame.theme.color(Token::Accent);
        if self.plate {
            let mut color = accent;
            color.apply_opacity(0.18 * pose.lit);
            fill_plate(pose.at, 3.0 * frame.scale, color, pixmap);
        }
        if self.hover != Hover::Glow {
            return;
        }
        let (x, y) = (pose.at.x + pose.at.w / 2.0, pose.at.y + pose.at.h / 2.0);
        let reach = pose.at.w * 0.8;
        let faded = |much: f32| {
            let mut color = accent;
            color.apply_opacity(much * pose.lit);
            color
        };
        let stops = vec![
            tiny_skia::GradientStop::new(0.0, faded(0.85)),
            tiny_skia::GradientStop::new(0.55, faded(0.4)),
            tiny_skia::GradientStop::new(1.0, faded(0.0)),
        ];
        let middle = tiny_skia::Point::from_xy(x, y);
        let shader = tiny_skia::RadialGradient::new(
            middle,
            0.0,
            middle,
            reach,
            stops,
            SpreadMode::Pad,
            Transform::identity(),
        );
        let all = tiny_skia::Rect::from_xywh(x - reach, y - reach, 2.0 * reach, 2.0 * reach);
        if let (Some(shader), Some(all)) = (shader, all) {
            let paint = Paint {
                shader,
                ..Paint::default()
            };
            pixmap.fill_rect(all, &paint, Transform::identity(), None);
        }
    }

    /// The mark of an app with `open` windows whose icon is at `at`: in the
    /// room between the icons and the screen's edge, where it stays while
    /// the icon moves.
    fn paint_mark(
        &self,
        open: usize,
        at: Px,
        panel: Px,
        laid: &Laid,
        frame: &Frame<'_>,
        pixmap: &mut Pixmap,
    ) {
        // Of a bar made smaller to fit, its mark too.
        let unit = laid.icon / self.icon;
        let middle = self.middle(&at);
        let from_edge = PAD / 2.0 * unit;
        let (x, y) = match self.edge {
            Edge::Bottom => (middle, panel.y + panel.h - from_edge),
            Edge::Top => (middle, panel.y + from_edge),
            Edge::Left => (panel.x + from_edge, middle),
            Edge::Right => (panel.x + panel.w - from_edge, middle),
        };
        let accent = frame.theme.color(Token::Accent);
        let none = Transform::identity();
        let mut pill = |along: f32, long: f32, thick: f32| {
            let (w, h, x, y) = if self.edge.lies() {
                (long, thick, x + along, y)
            } else {
                (thick, long, x, y + along)
            };
            let round = thick / 2.0;
            if let Some(pill) = rounded_rect(x - w / 2.0, y - h / 2.0, w, h, round) {
                pixmap.fill_path(&pill, &solid(accent), FillRule::Winding, none, None);
            }
        };
        match self.mark {
            Mark::None => {}
            Mark::Dot => {
                let dots = open.min(MOST_DOTS);
                for n in 0..dots {
                    let along = (n as f32 - (dots - 1) as f32 / 2.0) * 7.0 * unit;
                    pill(along, 4.0 * unit, 4.0 * unit);
                }
            }
            Mark::Line => pill(0.0, 0.42 * laid.icon, 3.0 * unit),
            Mark::Glow => {
                let reach = 0.5 * laid.icon;
                let faded = |much: f32| {
                    let mut color = accent;
                    color.apply_opacity(much);
                    color
                };
                let stops = vec![
                    tiny_skia::GradientStop::new(0.0, faded(1.0)),
                    tiny_skia::GradientStop::new(0.35, faded(0.45)),
                    tiny_skia::GradientStop::new(1.0, faded(0.0)),
                ];
                // As flat as the room it has.
                let flat = from_edge / reach;
                let (sx, sy) = if self.edge.lies() {
                    (1.0, flat)
                } else {
                    (flat, 1.0)
                };
                let zero = tiny_skia::Point::zero();
                let shader = tiny_skia::RadialGradient::new(
                    zero,
                    0.0,
                    zero,
                    reach,
                    stops,
                    SpreadMode::Pad,
                    Transform::from_scale(sx, sy).post_translate(x, y),
                );
                let (w, h) = (reach * sx, reach * sy);
                let all = tiny_skia::Rect::from_xywh(x - w, y - h, 2.0 * w, 2.0 * h);
                if let (Some(shader), Some(all)) = (shader, all) {
                    let paint = Paint {
                        shader,
                        ..Paint::default()
                    };
                    pixmap.fill_rect(all, &paint, none, None);
                }
            }
        }
    }

    fn paint_separator(&self, at: Px, frame: &Frame<'_>, pixmap: &mut Pixmap) {
        let color = match self.divider_own {
            Some(own) => own_colour(own),
            None => frame.theme.color(self.divider_color),
        };
        match self.divider {
            Divider::Space => {}
            Divider::Beam => self.paint_beam(&BEAM, at, color, frame.scale, pixmap),
            Divider::Line => self.paint_beam(&[(1.5, 0.9)], at, color, frame.scale, pixmap),
            other => self.paint_ornament(other, at, color, frame.scale, pixmap),
        }
    }

    /// A separator made of shapes along its line, `unit` pixels a DIP.
    fn paint_ornament(&self, kind: Divider, at: Px, color: Color, unit: f32, pixmap: &mut Pixmap) {
        let lies = self.edge.lies();
        let (cx, cy) = (at.x + at.w / 2.0, at.y + at.h / 2.0);
        let long = if lies { at.h } else { at.w } * 0.8;
        let half = long / 2.0;
        // Smaller beside small icons, so nothing is larger than its line.
        let unit = unit.min(long / 30.0);
        // `t` along the line from its middle, `s` to its side.
        let pt = |t: f32, s: f32| {
            if lies {
                (cx + s, cy + t)
            } else {
                (cx + t, cy + s)
            }
        };
        let seg = |path: &mut PathBuilder, from: (f32, f32), to: (f32, f32)| {
            path.move_to(from.0, from.1);
            path.line_to(to.0, to.1);
        };
        let shape = |path: &mut PathBuilder, points: &[(f32, f32)]| {
            for (n, &(t, s)) in points.iter().enumerate() {
                let (x, y) = pt(t * unit, s * unit);
                if n == 0 {
                    path.move_to(x, y);
                } else {
                    path.line_to(x, y);
                }
            }
            path.close();
        };
        // What is filled, what is drawn as a line, and a fainter line.
        let (mut filled, mut drawn, mut faint) =
            (PathBuilder::new(), PathBuilder::new(), PathBuilder::new());
        let mut width = 1.6;
        // A thin line to each side of what is in the middle.
        let mut sides = |clear: f32| {
            seg(&mut faint, pt(-half, 0.0), pt(-clear * unit, 0.0));
            seg(&mut faint, pt(clear * unit, 0.0), pt(half, 0.0));
        };
        match kind {
            Divider::Dots => {
                for n in -2..=2_i8 {
                    let (x, y) = pt(f32::from(n) * long / 5.0, 0.0);
                    let r = 1.9 - 0.35 * f32::from(n.abs());
                    filled.push_circle(x, y, r * unit);
                }
            }
            Divider::Dashes => {
                width = 2.2;
                for n in 0..4_u8 {
                    let t = -half + long * (f32::from(n) + 0.2) / 4.0;
                    seg(&mut drawn, pt(t, 0.0), pt(t + long * 0.15, 0.0));
                }
            }
            Divider::Diamond => {
                sides(7.5);
                shape(
                    &mut filled,
                    &[(-5.0, 0.0), (0.0, 3.2), (5.0, 0.0), (0.0, -3.2)],
                );
            }
            Divider::Chevrons => {
                for n in -1..=1_i8 {
                    let t = f32::from(n) * 6.0 * unit;
                    let (from, tip, to) = (
                        pt(t - 2.0 * unit, -3.0 * unit),
                        pt(t + 1.5 * unit, 0.0),
                        pt(t - 2.0 * unit, 3.0 * unit),
                    );
                    drawn.move_to(from.0, from.1);
                    drawn.line_to(tip.0, tip.1);
                    drawn.line_to(to.0, to.1);
                }
            }
            Divider::Wave => {
                let step = long / 6.0;
                let start = pt(-half, 0.0);
                drawn.move_to(start.0, start.1);
                for n in 0..6_u8 {
                    let from = -half + f32::from(n) * step;
                    let side = if n % 2 == 0 { 3.0 } else { -3.0 } * unit;
                    let (bend, to) = (pt(from + step / 2.0, side), pt(from + step, 0.0));
                    drawn.quad_to(bend.0, bend.1, to.0, to.1);
                }
            }
            Divider::Star => {
                sides(9.0);
                let star = [
                    (-7.5, 0.0),
                    (-1.5, 1.5),
                    (0.0, 4.2),
                    (1.5, 1.5),
                    (7.5, 0.0),
                    (1.5, -1.5),
                    (0.0, -4.2),
                    (-1.5, -1.5),
                ];
                shape(&mut filled, &star);
            }
            Divider::Beam | Divider::Line | Divider::Space => {}
        }
        let still = Transform::identity();
        let line = |width: f32| Stroke {
            width: (width * unit).max(1.0),
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        let mut dimmed = color;
        dimmed.set_alpha(color.alpha() * 0.45);
        if let Some(path) = faint.finish() {
            pixmap.stroke_path(&path, &solid(dimmed), &line(1.0), still, None);
        }
        if let Some(path) = drawn.finish() {
            pixmap.stroke_path(&path, &solid(color), &line(width), still, None);
        }
        if let Some(path) = filled.finish() {
            pixmap.fill_path(&path, &solid(color), FillRule::Winding, still, None);
        }
    }

    /// A line of `layers`, each `(how thick, how strong)`, fading towards
    /// its ends.
    fn paint_beam(
        &self,
        layers: &[(f32, f32)],
        at: Px,
        color: Color,
        scale: f32,
        pixmap: &mut Pixmap,
    ) {
        for &(thick, strength) in layers {
            let thick = (thick * scale).round().max(1.0);
            let (w, h) = if self.edge.lies() {
                (thick, at.h * 0.8)
            } else {
                (at.w * 0.8, thick)
            };
            let (x, y) = (at.x + (at.w - w) / 2.0, at.y + (at.h - h) / 2.0);
            let (x, y) = (x.round(), y.round());
            let stop = |place, part: f32| {
                let mut color = color;
                color.set_alpha(color.alpha() * strength * part);
                GradientStop::new(place, color)
            };
            // It fades towards its ends.
            let stops = vec![
                stop(0.0, 0.0),
                stop(0.3, 1.0),
                stop(0.7, 1.0),
                stop(1.0, 0.0),
            ];
            let to = if self.edge.lies() {
                Point::from_xy(x, y + h)
            } else {
                Point::from_xy(x + w, y)
            };
            let (from, still) = (Point::from_xy(x, y), Transform::identity());
            let mut paint = solid(color);
            if let Some(shader) = LinearGradient::new(from, to, stops, SpreadMode::Pad, still) {
                paint.shader = shader;
            }
            if let Some(line) = rounded_rect(x, y, w, h, thick / 2.0) {
                pixmap.fill_path(&line, &paint, FillRule::Winding, still, None);
            }
        }
    }

    /// The name of the item at `at` in a small panel of its own, on the
    /// side of the bar away from the screen's edge; `lit` as something that
    /// can be clicked. Where that is.
    #[allow(clippy::too_many_arguments, reason = "each is one place or tool")]
    fn paint_label(
        &self,
        name: &str,
        lit: bool,
        at: Px,
        panel: Px,
        rect: Px,
        face: &Face,
        fonts: &mut Fonts,
        frame: &Frame<'_>,
        pixmap: &mut Pixmap,
    ) -> Px {
        let scale = frame.scale;
        let (pad, away) = (8.0 * scale, 5.0 * scale);
        let room = if self.edge.lies() {
            rect.w
        } else {
            rect.w - (at.x + at.w - panel.x).max(panel.x + panel.w - at.x) - away
        };
        let mut line = fonts.line(face, name, LABEL_SIZE * scale, false);
        let (mut w, h) = fonts.measure(&mut line);
        if w > room - 2.0 * pad {
            w = super::cut_to_fit(fonts, &mut line, name, room - 2.0 * pad);
        }
        let (bw, bh) = ((w + 2.0 * pad).round(), (h + 0.6 * pad).round());
        let (x, y) = match self.edge {
            Edge::Bottom => (at.x + (at.w - bw) / 2.0, panel.y.min(at.y) - away - bh),
            Edge::Top => (
                at.x + (at.w - bw) / 2.0,
                (panel.y + panel.h).max(at.y + at.h) + away,
            ),
            Edge::Left => (
                (panel.x + panel.w).max(at.x + at.w) + away,
                at.y + (at.h - bh) / 2.0,
            ),
            Edge::Right => (panel.x.min(at.x) - away - bw, at.y + (at.h - bh) / 2.0),
        };
        // An end's label stays in the picture.
        let x = x.min(rect.x + rect.w - bw).max(rect.x).round();
        let y = y.min(rect.y + rect.h - bh).max(rect.y).round();
        let there = Px { x, y, w: bw, h: bh };
        let (line_in, text_in) = if lit {
            (Token::Accent, Token::Accent)
        } else {
            (Token::PanelLine, Token::Text)
        };
        paint_bubble(there, 5.0 * scale, line_in, frame.theme, scale, pixmap);
        let clip = (x as i32, y as i32, (x + bw) as i32, (y + bh) as i32);
        fonts.draw_within(
            &mut line,
            pixmap,
            (x + (bw - w) / 2.0).round() as i32,
            (y + (bh - h) / 2.0).round() as i32,
            &frame.theme.color(text_in).into(),
            clip,
        );
        there
    }
}

/// A small panel over whatever is there, its line in `line`.
pub(super) fn paint_bubble(
    at: Px,
    round: f32,
    line: Token,
    theme: &Theme,
    scale: f32,
    pixmap: &mut Pixmap,
) {
    let edge = scale.max(1.0);
    let half = edge / 2.0;
    let Some(bubble) = rounded_rect(at.x + half, at.y + half, at.w - edge, at.h - edge, round)
    else {
        return;
    };
    let mut fill = theme.color(Token::Bg);
    fill.set_alpha(0.94);
    let none = Transform::identity();
    pixmap.fill_path(&bubble, &solid(fill), FillRule::Winding, none, None);
    let stroke = Stroke {
        width: edge,
        ..Stroke::default()
    };
    pixmap.stroke_path(&bubble, &solid(theme.color(line)), &stroke, none, None);
}

/// An icon away from its bar: premultiplied RGBA pictures, each `side`
/// pixels square with the icon in the middle.
pub struct CarriedOff {
    pub side: u32,
    pub icon: Vec<u8>,
    /// How it goes when it is let go; none with animations off.
    pub puff: Vec<Vec<u8>>,
}

/// The icon that `paint` draws, `icon` pixels large, away from its bar.
fn carried_off(
    icon: f32,
    frame: &Frame<'_>,
    paint: &mut dyn FnMut(Px, f32, &mut Pixmap),
) -> Option<CarriedOff> {
    let side = (icon * OFF_ROOM).ceil();
    let middle = side / 2.0;
    let square = |size: f32| Px {
        x: middle - size / 2.0,
        y: middle - size / 2.0,
        w: size,
        h: size,
    };
    let mut still = Pixmap::new(side as u32, side as u32)?;
    paint(square(icon), 1.0, &mut still);
    let mut puff = Vec::new();
    for n in 1..=if frame.animations { PUFFS } else { 0 } {
        let t = n as f32 / (PUFFS + 1) as f32;
        let mut pixmap = Pixmap::new(side as u32, side as u32)?;
        let left = 1.0 - 2.2 * t;
        if left > 0.0 {
            paint(square(icon * (1.0 - 0.8 * t)), left, &mut pixmap);
        }
        // Small clouds go out from the middle and thin away.
        let mut cloud = frame.theme.color(Token::Text);
        cloud.set_alpha(0.42 * (1.0 - t).powf(1.4));
        let paint = solid(cloud);
        for k in 0..9 {
            let turn = k as f32 * std::f32::consts::TAU / 9.0 + 0.3;
            let reach = icon * (0.12 + (0.5 + 0.12 * (k % 3) as f32) * t.sqrt());
            let size = icon * (0.2 - 0.09 * t + 0.03 * (k % 2) as f32);
            let (x, y) = (middle + reach * turn.cos(), middle + reach * turn.sin());
            if let Some(puff) = tiny_skia::PathBuilder::from_circle(x, y, size) {
                let none = Transform::identity();
                pixmap.fill_path(&puff, &paint, FillRule::Winding, none, None);
            }
        }
        puff.push(pixmap.take());
    }
    Some(CarriedOff {
        side: side as u32,
        icon: still.take(),
        puff,
    })
}

/// What a dock keeps of what it drew.
#[derive(Default)]
pub(super) struct Pictures {
    /// Icons in another colouring, so a moving dock does not make them again
    /// at every frame.
    tinted: Vec<Option<Tinted>>,
    /// The icon being carried away from the bar, until it is asked for.
    pub off: Option<Option<CarriedOff>>,
    /// Where the label that can be clicked is.
    pub offer: Option<Px>,
}

struct Tinted {
    of: Arc<ImageRef>,
    color: Option<tiny_skia::ColorU8>,
    rgba: Vec<u8>,
}

impl Pictures {
    /// The row `n`'s `picture` in grey, or in the light of `color`.
    fn tinted(
        &mut self,
        n: usize,
        picture: &Arc<ImageRef>,
        color: Option<tiny_skia::Color>,
    ) -> &[u8] {
        if self.tinted.len() <= n {
            self.tinted.resize_with(n + 1, || None);
        }
        let wanted = color.map(|c| c.to_color_u8());
        let kept = self.tinted[n]
            .take()
            .filter(|t| Arc::ptr_eq(&t.of, picture) && t.color == wanted);
        let tinted = kept.unwrap_or_else(|| Tinted {
            of: Arc::clone(picture),
            color: wanted,
            rgba: tint(picture.rgba(), wanted),
        });
        &self.tinted[n].insert(tinted).rgba
    }
}

/// Premultiplied pixels in grey, or as light and dark of `color`.
fn tint(rgba: &[u8], color: Option<tiny_skia::ColorU8>) -> Vec<u8> {
    let mut out = rgba.to_vec();
    for pixel in out.as_chunks_mut::<4>().0 {
        let [r, g, b, a] = pixel.map(u32::from);
        let light = (r * 54 + g * 183 + b * 19) / 256;
        match color {
            None => pixel[..3].fill(light as u8),
            Some(color) => {
                // Dark parts keep a third, so the shape stays whole.
                let light = (a + 2 * light) / 3;
                for (to, c) in pixel
                    .iter_mut()
                    .zip([color.red(), color.green(), color.blue()])
                {
                    *to = (light * u32::from(c) / 255) as u8;
                }
            }
        }
    }
    out
}

/// `rgba`, as large as `picture`, in `pose`'s place, turned and flipped
/// about its middle.
fn paint_picture(rgba: &[u8], picture: &ImageRef, pose: &Pose, shown: f32, pixmap: &mut Pixmap) {
    let Some(source) = PixmapRef::from_bytes(rgba, picture.width(), picture.height()) else {
        return;
    };
    let at = pose.at;
    let (iw, ih) = (picture.width() as f32, picture.height() as f32);
    let size = (at.w / iw).min(at.h / ih);
    let still = pose.turn == 0.0 && pose.flip == 1.0;
    let (mx, my) = (at.x + at.w / 2.0, at.y + at.h / 2.0);
    // Edge on, there is nothing to see of it, and nothing to divide by.
    let flip = if pose.flip.abs() < 0.02 {
        return;
    } else {
        pose.flip
    };
    let place = if still {
        Transform::from_translate(mx - iw * size / 2.0, my - ih * size / 2.0)
    } else {
        Transform::from_translate(-iw * size / 2.0, -ih * size / 2.0)
            .post_scale(flip, 1.0)
            .post_concat(Transform::from_rotate(pose.turn.to_degrees()))
            .post_translate(mx, my)
    };
    let paint = Paint {
        shader: Pattern::new(
            source,
            SpreadMode::Pad,
            FilterQuality::Bicubic,
            shown,
            Transform::from_scale(size, size),
        ),
        ..Paint::default()
    };
    if let Some(all) = tiny_skia::Rect::from_xywh(0.0, 0.0, iw * size, ih * size) {
        pixmap.fill_rect(all, &paint, place, None);
    }
}

/// A rounded plate over `at`, `more` past it on each side.
fn fill_plate(at: Px, more: f32, color: tiny_skia::Color, pixmap: &mut Pixmap) {
    let (w, h) = (at.w + 2.0 * more, at.h + 2.0 * more);
    if let Some(plate) = rounded_rect(at.x - more, at.y - more, w, h, w * 0.2) {
        let none = Transform::identity();
        pixmap.fill_path(&plate, &solid(color), FillRule::Winding, none, None);
    }
}

/// The stand-in for an icon there is none of: an outline with the label's
/// first letter.
fn paint_letter(
    first: Option<char>,
    at: Px,
    shown: f32,
    face: &Face,
    fonts: &mut Fonts,
    frame: &Frame<'_>,
    pixmap: &mut Pixmap,
) {
    let mut color = frame.theme.color(Token::Accent);
    color.apply_opacity(shown);
    let line = (1.5 * frame.scale).min(at.w / 8.0);
    let inset = at.w * 0.1;
    if let Some(page) = rounded_rect(
        at.x + inset,
        at.y + inset,
        at.w - 2.0 * inset,
        at.h - 2.0 * inset,
        at.w * 0.18,
    ) {
        let stroke = Stroke {
            width: line,
            ..Stroke::default()
        };
        pixmap.stroke_path(&page, &solid(color), &stroke, Transform::identity(), None);
    }
    let Some(first) = first else {
        return;
    };
    let letter: String = first.to_uppercase().collect();
    let mut text = fonts.line(face, &letter, at.h * 0.42, false);
    let (w, h) = fonts.measure(&mut text);
    let clip = (
        at.x as i32,
        at.y as i32,
        (at.x + at.w).ceil() as i32,
        (at.y + at.h).ceil() as i32,
    );
    fonts.draw_within(
        &mut text,
        pixmap,
        (at.x + (at.w - w) / 2.0).round() as i32,
        (at.y + (at.h - h) / 2.0).round() as i32,
        &color.into(),
        clip,
    );
}

fn text(value: Option<&Value>) -> &str {
    match value {
        Some(Value::Text(text)) => text,
        _ => "",
    }
}

/// One item for [`dock_rows`].
#[derive(Clone, Debug, Default)]
pub struct DockRow {
    pub label: Arc<str>,
    pub separator: bool,
    pub icon: Option<Value>,
    /// What it opens is not there.
    pub gone: bool,
    /// How many windows its app has open.
    pub windows: usize,
}

/// The rows a `dock` shows.
pub fn dock_rows(items: impl IntoIterator<Item = DockRow>) -> Value {
    let word = |word: &str| Value::Text(word.into());
    Value::Table(Arc::new(Table {
        columns: ["label", "kind", "icon", "state", "windows"]
            .map(Key::from)
            .to_vec(),
        rows: items
            .into_iter()
            .take(Table::MAX_ROWS)
            .map(|row| {
                vec![
                    Value::Text(row.label),
                    word(if row.separator { "separator" } else { "item" }),
                    row.icon.unwrap_or_else(|| Value::Unavailable("".into())),
                    word(if row.gone { "gone" } else { "" }),
                    Value::Number(row.windows as f64),
                ]
            })
            .collect(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const EDGES: [Edge; 4] = [Edge::Bottom, Edge::Top, Edge::Left, Edge::Right];

    fn table(separators: &[bool]) -> Arc<Table> {
        let row = |&separator| DockRow {
            label: "App".into(),
            separator,
            ..DockRow::default()
        };
        match dock_rows(separators.iter().map(row)) {
            Value::Table(table) => table,
            _ => unreachable!(),
        }
    }

    fn whole(size: (f32, f32), scale: f32) -> Px {
        Px {
            x: 0.0,
            y: 0.0,
            // A window is whole pixels.
            w: (size.0 * scale).ceil(),
            h: (size.1 * scale).ceil(),
        }
    }

    #[test]
    fn the_bar_is_against_its_edge_with_every_item_inside_it() {
        let kinds = [false, false, true, false];
        let table = table(&kinds);
        for edge in EDGES {
            for scale in [1.0, 1.5, 2.0] {
                let dock = Dock {
                    edge,
                    ..Dock::default()
                };
                let all = whole(dock.size(kinds.into_iter()), scale);
                let laid = dock.lay_out(&dock.separators(Some(&table)), all, scale);
                let p = laid.panel;
                match edge {
                    Edge::Bottom => assert_eq!(p.y + p.h, all.h),
                    Edge::Top => assert_eq!(p.y, 0.0),
                    Edge::Left => assert_eq!(p.x, 0.0),
                    Edge::Right => assert_eq!(p.x + p.w, all.w),
                }
                assert_eq!(laid.cells.len(), 4);
                for (cell, separator) in laid.cells.iter().zip(kinds) {
                    assert!(p.holds(cell.x, cell.y), "{edge:?} x{scale}: {cell:?}");
                    assert!(p.holds(cell.x + cell.w, cell.y + cell.h));
                    let long = if edge.lies() { cell.w } else { cell.h };
                    let of = if separator { SEPARATOR } else { dock.icon };
                    assert!((long - of * scale).abs() < 0.01);
                }
            }
        }
    }

    #[test]
    fn a_bar_too_long_for_its_screen_is_made_smaller() {
        let kinds = [false; 40];
        let dock = Dock::default();
        let all = Px {
            x: 0.0,
            y: 0.0,
            w: 800.0,
            h: 98.0,
        };
        let laid = dock.lay_out(&kinds, all, 1.0);
        assert!(laid.panel.x >= 0.0 && laid.panel.w <= 800.0);
        let last = laid.cells[39];
        assert!(last.x + last.w <= 800.0 && last.w > 8.0);
    }

    #[test]
    fn a_menu_is_in_line_with_its_item_and_off_the_bar() {
        let kinds = [false; 3];
        for edge in EDGES {
            let dock = Dock {
                edge,
                ..Dock::default()
            };
            let all = whole(dock.size(kinds.into_iter()), 1.5);
            let laid = dock.lay_out(&kinds, all, 1.5);
            let at = dock.past(&laid.panel, &laid.cells[2], 1.5);
            assert_eq!(dock.along(at), dock.middle(&laid.cells[2]), "{edge:?}");
            assert!(!laid.panel.holds(at.0, at.1), "{edge:?}");
            assert!(all.holds(at.0, at.1), "{edge:?}");
        }
    }

    #[test]
    fn a_point_on_the_bar_is_on_its_nearest_item_and_never_on_a_separator() {
        let kinds = [false, true, false];
        for edge in EDGES {
            let dock = Dock {
                edge,
                ..Dock::default()
            };
            let all = whole(dock.size(kinds.into_iter()), 1.0);
            let laid = dock.lay_out(&kinds, all, 1.0);
            let hit = |n: usize| {
                let c = laid.cells[n];
                dock.hit(&kinds, &laid, (c.x + c.w / 2.0, c.y + c.h / 2.0))
            };
            assert_eq!((hit(0), hit(1), hit(2)), (Some(0), None, Some(2)));
            // The bar's own margin is its end item's; the clear part is
            // nobody's.
            let p = laid.panel;
            assert_eq!(dock.hit(&kinds, &laid, (p.x + 1.0, p.y + 1.0)), Some(0));
            let clear = match edge {
                Edge::Bottom => (all.w / 2.0, 2.0),
                Edge::Top => (all.w / 2.0, all.h - 2.0),
                Edge::Left => (all.w - 2.0, all.h / 2.0),
                Edge::Right => (2.0, all.h / 2.0),
            };
            assert_eq!(dock.hit(&kinds, &laid, clear), None);
        }
    }

    #[test]
    fn a_dock_with_nothing_on_it_is_still_there() {
        let dock = Dock::default();
        let all = whole(dock.size(std::iter::empty()), 1.0);
        let laid = dock.lay_out(&[], all, 1.0);
        assert!(laid.panel.w >= dock.icon && laid.cells.is_empty());
    }
}
