//! The views of a dock's folder or of an app's windows that lay their
//! entries out as cards, and how any view opens (docs/specs/dock.md §4.12).

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::f32::consts::{PI, TAU};
use std::time::Duration;

use tiny_skia::{FilterQuality, Pixmap, PixmapPaint, PremultipliedColorU8, Transform};

use super::dock::Edge;
use super::folder::{FolderView, Paper};
use super::{Ease, Px};
use crate::text::{Face, Fonts};
use crate::theme::{Theme, Token};

/// Around the cards.
const AROUND: f32 = 10.0;
/// The way to File Explorer, and what it takes.
const PILL: (f32, f32) = (280.0, 26.0);
const PILL_ROOM: f32 = 36.0;
/// The most places on a ring, and of a Cover Flow to each side.
const RING: (usize, usize) = (10, 8);
const SIDE: f32 = 4.0;
/// How large the ones at the back of a ring are.
const FAR: f32 = 0.55;
/// Of a card's height, what is mirrored below it.
const MIRRORED: f32 = 0.35;
/// Half circles of an Orbit there are at most.
const RINGS: usize = 3;
/// How many cards further out a Spiral's arm is after each turn.
const WINDS: f32 = 1.35;
/// The angle a hand of cards has, and the most from one to the next.
const HAND: f32 = 1.1;
const BETWEEN: f32 = 0.16;
/// How far the card under the pointer comes up.
const UP: f32 = 24.0;

/// How the entries are laid out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Spread {
    #[default]
    Grid,
    Fan,
    Carousel,
    CoverFlow,
    Orbit,
    Spiral,
    Cards,
    Honeycomb,
}

impl Spread {
    pub const ALL: [Self; 8] = [
        Self::Grid,
        Self::Fan,
        Self::Carousel,
        Self::CoverFlow,
        Self::Orbit,
        Self::Spiral,
        Self::Cards,
        Self::Honeycomb,
    ];

    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "grid" => Self::Grid,
            "fan" => Self::Fan,
            "carousel" => Self::Carousel,
            "coverflow" => Self::CoverFlow,
            "orbit" => Self::Orbit,
            "spiral" => Self::Spiral,
            "cards" => Self::Cards,
            "honeycomb" => Self::Honeycomb,
            _ => return None,
        })
    }

    /// The most entries it holds; `None` if it goes on with the wheel.
    pub fn most(self, windows: bool) -> Option<usize> {
        match (self, windows) {
            (Self::Fan, false) => Some(9),
            (Self::Fan, true) => Some(7),
            (Self::Orbit, false) => Some(18),
            (Self::Orbit, true) => Some(9),
            (Self::Spiral, false) => Some(16),
            (Self::Spiral, true) => Some(8),
            (Self::Cards, false) => Some(10),
            (Self::Cards, true) => Some(8),
            _ => None,
        }
    }

    /// This, or a grid where `count` entries can't be shown so: beside a
    /// dock on `edge` with `room` DIPs.
    pub fn fitting(self, count: usize, windows: bool, edge: Edge, room: (f32, f32)) -> Self {
        let bowed = matches!(self, Self::Fan | Self::Cards);
        let too_many = self.most(windows).is_some_and(|most| count > most);
        if count == 0 || too_many || (bowed && !edge.lies()) {
            return Self::Grid;
        }
        let view = FolderView {
            entries: vec![Default::default(); count],
            spread: self,
            windows,
            edge,
            ..FolderView::default()
        };
        let (w, h) = view.size();
        if w <= room.0 && h <= room.1 {
            self
        } else {
            Self::Grid
        }
    }

    /// The wheel goes from one entry to the next.
    pub fn turns(self) -> bool {
        matches!(self, Self::Carousel | Self::CoverFlow)
    }

    /// Its entries are cards of this module.
    pub(super) fn has_cards(self) -> bool {
        !matches!(self, Self::Grid | Self::Fan)
    }
}

/// How a view opens; it closes the same way backwards.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Opening {
    #[default]
    Grow,
    Burst,
    Deal,
    Swirl,
    Unfold,
    Domino,
    Hologram,
}

impl Opening {
    pub const ALL: [Self; 7] = [
        Self::Grow,
        Self::Burst,
        Self::Deal,
        Self::Swirl,
        Self::Unfold,
        Self::Domino,
        Self::Hologram,
    ];

    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "grow" => Self::Grow,
            "burst" => Self::Burst,
            "deal" => Self::Deal,
            "swirl" => Self::Swirl,
            "unfold" => Self::Unfold,
            "domino" => Self::Domino,
            "hologram" => Self::Hologram,
            _ => return None,
        })
    }

    /// How long it takes to open.
    pub fn length(self) -> Duration {
        Duration::from_millis(match self {
            Self::Grow => 220,
            Self::Burst | Self::Unfold => 450,
            Self::Deal | Self::Swirl | Self::Domino => 600,
            Self::Hologram => 750,
        })
    }

    /// How far open it is `t` of that time in.
    pub fn at(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Self::Grow | Self::Unfold => Ease::OutCubic.at(t),
            _ => t,
        }
    }

    /// Every entry comes by itself; else the view does as a whole.
    fn one_by_one(self) -> bool {
        matches!(self, Self::Burst | Self::Deal | Self::Swirl | Self::Domino)
    }
}

/// Where a card is: its middle in DIPs, and what is done to it there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Pose {
    pub x: f32,
    pub y: f32,
    pub size: f32,
    /// Of its height, for one that stands up.
    pub tall: f32,
    /// Turned in the plane, and away from the user, in radians.
    pub roll: f32,
    pub yaw: f32,
    pub alpha: f32,
    /// Of its light: one further back is darker, and hides what is behind it.
    pub light: f32,
    /// The larger, the nearer.
    pub near: f32,
}

impl Pose {
    pub fn new(x: f32, y: f32) -> Self {
        Self {
            x,
            y,
            size: 1.0,
            tall: 1.0,
            roll: 0.0,
            yaw: 0.0,
            alpha: 1.0,
            light: 1.0,
            near: 0.0,
        }
    }
}

/// The entries as they were last drawn, so that a frame of an animation only
/// moves them.
#[derive(Default)]
pub struct FolderCards {
    scale: f32,
    all: HashMap<(usize, bool), Pixmap>,
    whole: Option<Pixmap>,
}

impl FolderCards {
    /// The entry `n` looks another way now.
    pub fn forget(&mut self, n: usize) {
        self.whole = None;
        self.all.remove(&(n, false));
        self.all.remove(&(n, true));
    }
}

/// Overshoots a little and settles.
fn springs(t: f32) -> f32 {
    let (over, back) = (1.4, t - 1.0);
    1.0 + (over + 1.0) * back.powi(3) + over * back.powi(2)
}

impl FolderView {
    /// A card's size in DIPs.
    pub(super) fn card(&self) -> (f32, f32) {
        match (self.spread, self.windows) {
            (Spread::Cards, false) => (104.0, 140.0),
            (Spread::Honeycomb, false) => (108.0, 124.0),
            (Spread::Honeycomb, true) => (220.0, 254.0),
            (Spread::Orbit | Spread::Spiral, false) => (84.0, 82.0),
            (Spread::Orbit | Spread::Spiral, true) => (176.0, 130.0),
            (_, false) => (104.0, 100.0),
            (_, true) => (216.0, 156.0),
        }
    }

    /// The places of a ring: at most so many, and never so few that the
    /// ones at its back are behind each other.
    fn ring(&self) -> (usize, f32) {
        let most = if self.windows { RING.1 } else { RING.0 };
        let places = self.entries.len().clamp(3, most);
        let round = self.card().0 * places as f32 / TAU;
        (places, round.max(self.card().0 * 0.8))
    }

    /// How far the entry `n` is from the one in front; around the ring if
    /// all are on it.
    fn off(&self, n: usize) -> f32 {
        let off = n as f32 - self.front;
        let count = self.entries.len() as f32;
        if self.spread == Spread::Carousel && self.entries.len() <= self.ring().0 {
            return (off + count / 2.0).rem_euclid(count) - count / 2.0;
        }
        off
    }

    /// The half circles of an Orbit: how large each is, and its cards'
    /// angles.
    fn rings(&self) -> Vec<(f32, Vec<f32>)> {
        let (w, h) = self.card();
        let (first, next, apart) = if self.windows {
            (210.0, 165.0, 200.0)
        } else {
            (118.0, 100.0, 106.0)
        };
        let along = if self.edge.lies() { h } else { w };
        let mut left = self.entries.len();
        let mut rings = Vec::new();
        for n in 0..RINGS {
            if left == 0 {
                break;
            }
            let round = first + next * n as f32;
            // The first and last ones don't reach under the dock.
            let from = (along / 2.0 / round).asin();
            let span = PI - 2.0 * from;
            let here = left.min((span * round / apart) as usize + 1);
            left -= here;
            let angle = |k: usize| from + span * (k as f32 + 0.5) / here as f32;
            // A full one uses all of it.
            let full = |k: usize| from + span * k as f32 / (here.max(2) - 1) as f32;
            let is_full = here == (span * round / apart) as usize + 1;
            let at = |k| if is_full { full(k) } else { angle(k) };
            rings.push((round, (0..here).map(at).collect()));
        }
        rings
    }

    /// The middles of a Spiral's cards, from its own.
    fn winds(&self) -> Vec<(f32, f32)> {
        let (w, h) = self.card();
        let (w, h) = (w + 8.0, h + 8.0);
        let mut all: Vec<(f32, f32)> = Vec::with_capacity(self.entries.len());
        let mut turn = 0.0f32;
        while all.len() < self.entries.len() {
            let at = wound(turn, (w, h));
            let free = |b: &(f32, f32)| (at.0 - b.0).abs() >= w || (at.1 - b.1).abs() >= h;
            if all.iter().all(free) {
                all.push(at);
            }
            turn += 0.05;
        }
        all
    }

    /// How round the bow of a hand of cards is, and the angle between two.
    fn hand(&self) -> (f32, f32) {
        let gaps = self.entries.len().saturating_sub(1).max(1) as f32;
        let round = if self.windows { 640.0 } else { 420.0 };
        (round, (HAND / gaps).min(BETWEEN))
    }

    /// The size of the cards' field, in DIPs.
    fn field(&self) -> (f32, f32) {
        let (w, h) = self.card();
        let count = self.entries.len();
        let (wide, high) = match self.spread {
            Spread::Carousel => (2.0 * self.ring().1 + w, h * 1.35),
            Spread::CoverFlow => {
                let side = SIDE.min(count.saturating_sub(1) as f32);
                (2.0 * beside(side, w) + w, h * (1.0 + MIRRORED))
            }
            Spread::Orbit => {
                let round = self.rings().last().map_or(0.0, |ring| ring.0);
                let (along, away) = if self.edge.lies() { (w, h) } else { (h, w) };
                let size = (2.0 * round + along, round + away / 2.0);
                if self.edge.lies() {
                    size
                } else {
                    (size.1, size.0)
                }
            }
            Spread::Spiral => {
                let far = |of: fn(&(f32, f32)) -> f32| {
                    let all = self.winds();
                    all.iter().map(of).fold(0.0f32, |a, b| a.max(b.abs()))
                };
                (2.0 * far(|at| at.0) + w, 2.0 * far(|at| at.1) + h)
            }
            Spread::Cards => {
                let (round, step) = self.hand();
                let last = step * count.saturating_sub(1) as f32 / 2.0;
                // Its corners, turned as it is.
                let wide = round * last.sin() + (w * last.cos() + h * last.sin()) / 2.0;
                let low = round * (1.0 - last.cos());
                let high = low + (h * last.cos() + w * last.sin()) / 2.0 + h / 2.0;
                (2.0 * wide, high + UP)
            }
            _ => {
                let (all, shown) = self.rows();
                let half = if all > 1 { w / 2.0 } else { 0.0 };
                let rows = shown.saturating_sub(1) as f32;
                (self.across() as f32 * w + half, h + rows * h * 0.75)
            }
        };
        (wide + 2.0 * AROUND, high + 2.0 * AROUND)
    }

    pub(super) fn cards_size(&self) -> (f32, f32) {
        let (w, h) = self.field();
        if self.windows {
            return (w.ceil(), h.ceil());
        }
        (w.max(PILL.0 + 8.0).ceil(), (h + PILL_ROOM).ceil())
    }

    /// The way to File Explorer: on the far side from the dock.
    pub(super) fn pill(&self) -> Px {
        let (w, h) = self.size();
        Px {
            x: (w - PILL.0) / 2.0,
            y: if self.edge == Edge::Top {
                h - PILL.1 - 4.0
            } else {
                4.0
            },
            w: PILL.0,
            h: PILL.1,
        }
    }

    /// Where every entry is once it is open; `None` for one out of sight.
    pub(super) fn poses(&self) -> Vec<Option<Pose>> {
        let (w, h) = self.card();
        let (wide, high) = self.size();
        // The field is at the dock's side of the way to File Explorer.
        let field = self.field().1;
        let top = if self.edge == Edge::Top {
            0.0
        } else {
            high - field
        };
        let (middle, half) = (wide / 2.0, top + field / 2.0);
        let count = self.entries.len();
        match self.spread {
            Spread::Carousel => {
                let (places, round) = self.ring();
                let far = places as f32 / 2.0;
                let one = |n| {
                    let off = self.off(n);
                    // Those that wait behind come in by and by.
                    let hidden = if count > places {
                        (far - off.abs()).clamp(0.0, 1.0)
                    } else {
                        1.0
                    };
                    let angle = off * TAU / places as f32;
                    let near = (angle.cos() + 1.0) / 2.0;
                    let size = FAR + (1.0 - FAR) * near;
                    let front = top + field - AROUND - h / 2.0;
                    (hidden > 0.0).then_some(Pose {
                        size,
                        yaw: 0.7 * angle.sin(),
                        alpha: hidden,
                        light: 0.4 + 0.6 * near,
                        near,
                        ..Pose::new(
                            middle + round * angle.sin(),
                            front - (1.0 - near) * h * 0.55,
                        )
                    })
                };
                (0..count).map(one).collect()
            }
            Spread::CoverFlow => {
                let one = |n| {
                    let off = self.off(n);
                    let aside = off.abs().min(1.0);
                    let alpha = (SIDE + 1.0 - off.abs()).clamp(0.0, 1.0);
                    (alpha > 0.0).then_some(Pose {
                        size: 1.0 - 0.14 * aside,
                        yaw: 1.0 * off.clamp(-1.0, 1.0),
                        alpha,
                        light: 1.0 - 0.25 * aside,
                        near: -off.abs(),
                        ..Pose::new(
                            middle + off.signum() * beside(off.abs(), w),
                            top + AROUND + h / 2.0,
                        )
                    })
                };
                (0..count).map(one).collect()
            }
            Spread::Orbit => {
                let from = self.stem_at();
                let mut all = Vec::with_capacity(count);
                for (round, angles) in self.rings() {
                    for angle in angles {
                        let (along, away) = (-round * angle.cos(), round * angle.sin());
                        all.push(Some(match self.edge {
                            Edge::Bottom => Pose::new(from.0 + along, from.1 - away),
                            Edge::Top => Pose::new(from.0 + along, from.1 + away),
                            Edge::Left => Pose::new(from.0 + away, half + along),
                            Edge::Right => Pose::new(from.0 - away, half + along),
                        }));
                    }
                }
                all
            }
            Spread::Spiral => {
                let at = |(x, y)| Some(Pose::new(middle + x, half + y));
                self.winds().into_iter().map(at).collect()
            }
            Spread::Cards => {
                let (round, step) = self.hand();
                let one = |n: usize| {
                    let angle = step * (n as f32 - (count - 1) as f32 / 2.0);
                    let low = AROUND + UP + h / 2.0 + round * (1.0 - angle.cos());
                    // It opens away from the dock.
                    let (y, roll) = if self.edge == Edge::Top {
                        (top + field - low, -angle)
                    } else {
                        (top + low, angle)
                    };
                    Some(Pose {
                        roll,
                        near: n as f32,
                        ..Pose::new(middle + round * angle.sin(), y)
                    })
                };
                (0..count).map(one).collect()
            }
            _ => {
                let (across, (all, shown)) = (self.across(), self.rows());
                let half = if all > 1 { w / 2.0 } else { 0.0 };
                let left = middle - (across as f32 * w + half) / 2.0 + w / 2.0;
                let one = |n: usize| {
                    let row = (n / across).checked_sub(self.top).filter(|r| *r < shown)?;
                    let odd = if n / across % 2 == 1 { half } else { 0.0 };
                    Some(Pose::new(
                        left + (n % across) as f32 * w + odd,
                        top + AROUND + h / 2.0 + row as f32 * h * 0.75,
                    ))
                };
                (0..count).map(one).collect()
            }
        }
    }

    /// The entry whose card is at `at`, in DIPs: the nearest there.
    pub(super) fn card_at(&self, at: (f32, f32)) -> Option<usize> {
        let (w, h) = self.card();
        let mut found: Option<(f32, usize)> = None;
        for (n, pose) in self.poses().into_iter().enumerate() {
            let Some(pose) = pose else {
                continue;
            };
            let (x, y) = (at.0 - pose.x, at.1 - pose.y);
            let (sin, cos) = pose.roll.sin_cos();
            let (x, y) = (x * cos + y * sin, y * cos - x * sin);
            let (x, y) = (x.abs() / pose.size / pose.yaw.cos(), y.abs() / pose.size);
            let on = if self.spread == Spread::Honeycomb {
                x <= w / 2.0 && y <= h / 2.0 - x / (w / 2.0) * h / 4.0
            } else {
                x <= w / 2.0 && y <= h / 2.0
            };
            if on && found.is_none_or(|(near, _)| pose.near >= near) {
                found = Some((pose.near, n));
            }
        }
        found.map(|(_, n)| n)
    }

    /// Draws it as `through` of the way open, from 0 to 1, as
    /// [`Opening::at`] has it. `None` when there is no memory for a picture
    /// that size.
    pub fn draw(
        &self,
        face: &Face,
        fonts: &mut Fonts,
        theme: &Theme,
        scale: f32,
        through: f32,
        cards: &mut FolderCards,
    ) -> Option<Pixmap> {
        if cards.scale != scale {
            *cards = FolderCards {
                scale,
                ..FolderCards::default()
            };
        }
        let (w, h) = self.size();
        let new = || Pixmap::new((w * scale).ceil() as u32, (h * scale).ceil() as u32);
        let mut pixmap = new()?;
        let mut on = Paper {
            face,
            fonts,
            theme,
            scale,
            pixmap: &mut pixmap,
        };
        if self.spread == Spread::Fan && self.opening == Opening::Grow {
            self.draw_fan(&mut on, through);
            return Some(pixmap);
        }
        if self.opening.one_by_one() && through < 1.0 {
            let mut frame = new()?;
            self.draw_frame(&mut on.onto(&mut frame));
            let paint = PixmapPaint {
                opacity: (through * 2.0).clamp(0.0, 1.0),
                ..PixmapPaint::default()
            };
            let none = Transform::identity();
            on.pixmap
                .draw_pixmap(0, 0, frame.as_ref(), &paint, none, None);
            self.draw_cards(&mut on, through, cards)?;
            return Some(pixmap);
        }
        if through >= 1.0 {
            cards.whole = None;
            self.draw_whole(&mut on, cards)?;
            return Some(pixmap);
        }
        if cards.whole.is_none() {
            self.draw_whole(&mut on, cards)?;
            cards.whole = Some(pixmap);
        }
        let whole = cards.whole.as_ref()?;
        let from = self.stem_at();
        let from = (from.0 * scale, from.1 * scale);
        match self.opening {
            Opening::Unfold => unfolding(whole, self.edge, through),
            Opening::Hologram => {
                let accent = theme.color(Token::Accent);
                let accent = [accent.red(), accent.green(), accent.blue()];
                beamed(whole, self.edge, through, from, accent, scale)
            }
            _ => growing(whole, through, from),
        }
    }

    fn draw_whole(&self, on: &mut Paper<'_>, cards: &mut FolderCards) -> Option<()> {
        match self.spread {
            Spread::Grid => self.draw_grid(on),
            Spread::Fan => self.draw_fan(on, 1.0),
            _ => {
                self.draw_frame(on);
                self.draw_cards(on, 1.0, cards)?;
            }
        }
        Some(())
    }

    /// The entries by themselves, on their way.
    fn draw_cards(&self, on: &mut Paper<'_>, through: f32, cards: &mut FolderCards) -> Option<()> {
        let (size, poses) = match self.spread {
            Spread::Grid => (self.cell_size(), self.cell_poses()),
            Spread::Fan => (self.fan_size(), self.fan_poses()),
            _ => (self.card(), self.poses()),
        };
        let shown = poses.iter().flatten().count();
        let open = through >= 1.0;
        let mut all = Vec::with_capacity(shown);
        for (n, pose) in poses.into_iter().enumerate() {
            let Some(mut pose) = pose else {
                continue;
            };
            let lit = open && self.is_over(n);
            if lit && self.spread == Spread::Cards {
                let (sin, cos) = pose.roll.sin_cos();
                let up = if self.edge == Edge::Top { -UP } else { UP };
                pose.x += up * sin;
                pose.y -= up * cos;
                pose.near = f32::MAX;
            }
            let pose = if open {
                pose
            } else {
                self.on_its_way(pose, size.1, all.len() as f32 / shown as f32, through)
            };
            all.push((n, lit, pose));
        }
        all.sort_by(|a, b| a.2.near.total_cmp(&b.2.near));
        for (n, lit, pose) in all {
            if pose.alpha <= 0.0 || pose.size <= 0.0 || pose.tall <= 0.0 {
                continue;
            }
            if let Entry::Vacant(place) = cards.all.entry((n, lit)) {
                let scaled = |side: f32| (side * on.scale).ceil() as u32;
                let mut card = Pixmap::new(scaled(size.0), scaled(size.1))?;
                self.draw_card(&mut on.onto(&mut card), n, size, lit);
                place.insert(card);
            }
            let card = &cards.all[&(n, lit)];
            let mirrored = if self.spread == Spread::CoverFlow {
                MIRRORED
            } else {
                0.0
            };
            stamp(on.pixmap, card, &pose, on.scale, mirrored);
        }
        Some(())
    }

    /// Where a card is `through` of the way there. Those later in the row,
    /// from 0 to 1, start later.
    fn on_its_way(&self, there: Pose, high: f32, place: f32, through: f32) -> Pose {
        let wait = match self.opening {
            Opening::Burst => 0.15,
            Opening::Swirl => 0.35,
            _ => 0.6,
        };
        let t = ((through - wait * place) / (1.0 - wait)).clamp(0.0, 1.0);
        let eased = Ease::OutCubic.at(t);
        let from = self.stem_at();
        let between = |a: f32, b: f32, t: f32| a + (b - a) * t;
        let alpha = there.alpha * (t * 4.0).min(1.0);
        match self.opening {
            Opening::Burst => {
                let spring = springs(t);
                Pose {
                    x: between(from.0, there.x, spring),
                    y: between(from.1, there.y, spring),
                    size: there.size * between(0.1, 1.0, spring),
                    roll: there.roll + (1.0 - eased) * (place - 0.5) * 3.0,
                    alpha,
                    ..there
                }
            }
            Opening::Deal => Pose {
                x: between(from.0, there.x, eased),
                y: between(from.1, there.y, eased),
                size: there.size * between(0.4, 1.0, eased),
                roll: there.roll - (1.0 - eased) * 2.6,
                alpha,
                ..there
            },
            Opening::Swirl => {
                let (w, h) = self.size();
                let (x, y) = (there.x - w / 2.0, there.y - h / 2.0);
                let (sin, cos) = ((1.0 - eased) * -3.6).sin_cos();
                Pose {
                    x: w / 2.0 + (x * cos - y * sin) * eased,
                    y: h / 2.0 + (x * sin + y * cos) * eased,
                    size: there.size * between(0.1, 1.0, eased),
                    alpha,
                    ..there
                }
            }
            // It stands up on its lower side.
            _ => {
                let tall = springs(t).max(0.0);
                let down = high * there.size * (1.0 - tall) / 2.0;
                Pose {
                    x: there.x - down * there.roll.sin(),
                    y: there.y + down * there.roll.cos(),
                    tall,
                    alpha,
                    ..there
                }
            }
        }
    }

    fn draw_card(&self, on: &mut Paper<'_>, n: usize, (w, h): (f32, f32), lit: bool) {
        let whole = Px {
            x: 0.0,
            y: 0.0,
            w,
            h,
        };
        match self.spread {
            Spread::Grid => self.draw_cell(on, n, whole, lit),
            Spread::Fan => self.draw_fan_card(on, n, whole),
            Spread::Honeycomb => self.draw_hexagon(on, n, whole, lit),
            _ => {
                let line = if lit { Token::Accent } else { Token::PanelLine };
                // Twice: what is behind it does not shine through.
                on.bubble(whole, 10.0, line);
                on.bubble(whole, 10.0, line);
                if lit {
                    on.plate(whole);
                }
                if self.spread == Spread::Cards && !self.windows {
                    self.draw_playing_card(on, n, whole);
                } else {
                    self.draw_inside(on, n, whole);
                }
            }
        }
    }

    /// What does not move while it opens one by one: all but the entries.
    fn draw_frame(&self, on: &mut Paper<'_>) {
        match self.spread {
            Spread::Grid => return self.draw_panel(on),
            Spread::Fan => return self.draw_fan_end(on),
            Spread::Orbit => {
                let from = self.stem_at();
                for (round, _) in self.rings() {
                    on.circle(from, round, Token::PanelLine);
                }
            }
            Spread::Spiral => {
                let ((w, h), field) = (self.card(), self.field().1);
                let (wide, high) = self.size();
                let top = if self.edge == Edge::Top {
                    0.0
                } else {
                    high - field
                };
                let end = self.winds().last().copied().unwrap_or_default();
                let mut arm = Vec::new();
                let mut turn = 0.0f32;
                loop {
                    let (x, y) = wound(turn, (w + 8.0, h + 8.0));
                    arm.push((wide / 2.0 + x, top + field / 2.0 + y));
                    if x.hypot(y) >= end.0.hypot(end.1) && (x - end.0).hypot(y - end.1) < 12.0 {
                        break;
                    }
                    turn += 0.05;
                    if turn > 8.0 * TAU {
                        break;
                    }
                }
                on.line(&arm, Token::PanelLine);
            }
            _ => {}
        }
        if !self.windows {
            self.draw_pill(on);
        }
    }

    /// Where it comes from: next to the icon, in DIPs from its corner.
    pub(super) fn stem_at(&self) -> (f32, f32) {
        let (w, h) = self.size();
        match self.edge {
            Edge::Bottom => (self.stem(), h),
            Edge::Top => (self.stem(), 0.0),
            Edge::Left => (0.0, h / 2.0),
            Edge::Right => (w, h / 2.0),
        }
    }
}

/// Where a Spiral's arm is after it wound by `turn`, for cards of a size.
fn wound(turn: f32, (w, h): (f32, f32)) -> (f32, f32) {
    let out = WINDS * turn / TAU;
    (out * w * turn.cos(), out * h * turn.sin())
}

/// How far from the middle of a Cover Flow the one `off` places on is.
fn beside(off: f32, w: f32) -> f32 {
    w * (0.78 * off.min(1.0) + 0.4 * (off - 1.0).max(0.0))
}

/// It grows out of the icon.
fn growing(whole: &Pixmap, through: f32, (x, y): (f32, f32)) -> Option<Pixmap> {
    let size = 0.8 + 0.2 * through;
    let mut coming = Pixmap::new(whole.width(), whole.height())?;
    let paint = PixmapPaint {
        opacity: through.max(0.0),
        quality: FilterQuality::Bilinear,
        ..PixmapPaint::default()
    };
    let place =
        Transform::from_scale(size, size).post_translate(x * (1.0 - size), y * (1.0 - size));
    coming.draw_pixmap(0, 0, whole.as_ref(), &paint, place, None);
    Some(coming)
}

/// Draws `card` as `pose` has it, and `mirrored` of its height below it.
fn stamp(onto: &mut Pixmap, card: &Pixmap, pose: &Pose, scale: f32, mirrored: f32) {
    let (w, h) = (card.width() as f32, card.height() as f32);
    let (mut x, mut y) = (pose.x * scale, pose.y * scale);
    let level = pose.tall == 1.0 && pose.roll == 0.0 && pose.yaw == 0.0;
    let still = level && pose.size == 1.0 && pose.light == 1.0;
    if still {
        // Whole pixels keep its words sharp.
        x = (x - w / 2.0).round() + w / 2.0;
        y = (y - h / 2.0).round() + h / 2.0;
    }
    if still && mirrored == 0.0 {
        let paint = PixmapPaint {
            opacity: pose.alpha,
            ..PixmapPaint::default()
        };
        let (x, y) = ((x - w / 2.0) as i32, (y - h / 2.0) as i32);
        let none = Transform::identity();
        onto.draw_pixmap(x, y, card.as_ref(), &paint, none, None);
        return;
    }
    // Turned away, it is seen from a point in front of its middle: each
    // column is as high as it is near.
    let (sin, cos) = pose.yaw.sin_cos();
    let (rsin, rcos) = pose.roll.sin_cos();
    let eye = 3.0 * w;
    // Its near side is a little larger than it is.
    let larger = pose.size * (1.0 + 0.25 * sin.abs());
    let (half, tall) = (w * larger / 2.0, h * larger * pose.tall * (0.5 + mirrored));
    let across = half * rcos.abs() + tall * rsin.abs() + 1.0;
    let down = half * rsin.abs() + tall * rcos.abs() + 1.0;
    let (width, height) = (onto.width() as i32, onto.height() as i32);
    let columns = ((x - across) as i32).max(0)..((x + across).ceil() as i32).min(width);
    let rows = ((y - down) as i32).max(0)..((y + down).ceil() as i32).min(height);
    let pixels = onto.pixels_mut();
    for row in rows {
        for column in columns.clone() {
            let (dx, dy) = (column as f32 + 0.5 - x, row as f32 + 0.5 - y);
            let (dx, dy) = (dx * rcos + dy * rsin, dy * rcos - dx * rsin);
            let (dx, dy) = (dx / pose.size, dy / pose.size / pose.tall);
            let along = dx * eye / (cos * eye - dx * sin);
            let near = eye / (eye + along * sin);
            if near <= 0.0 {
                continue;
            }
            let (u, mut v) = (along + w / 2.0, dy / near + h / 2.0);
            let mut alpha = pose.alpha;
            if v > h {
                let below = (v - h) / (h * mirrored.max(f32::EPSILON));
                if below >= 1.0 {
                    continue;
                }
                alpha *= 0.3 * (1.0 - below);
                v = 2.0 * h - v;
            }
            let Some(seen) = sampled(card, u, v) else {
                continue;
            };
            let at = (row * width + column) as usize;
            let [r, g, b, a] = seen.map(|c| c * alpha);
            let light = pose.light;
            pixels[at] = over([r * light, g * light, b * light, a], pixels[at]);
        }
    }
}

/// The colour of `card` at a point in pixels, between those around it;
/// `None` outside.
fn sampled(card: &Pixmap, u: f32, v: f32) -> Option<[f32; 4]> {
    let (w, h) = (card.width() as i32, card.height() as i32);
    let (u, v) = (u - 0.5, v - 0.5);
    if u <= -1.0 || v <= -1.0 || u >= w as f32 || v >= h as f32 {
        return None;
    }
    let (left, top) = (u.floor(), v.floor());
    let (right, low) = (u - left, v - top);
    let pixels = card.pixels();
    let mut sum = [0.0f32; 4];
    for (dx, dy, part) in [
        (0, 0, (1.0 - right) * (1.0 - low)),
        (1, 0, right * (1.0 - low)),
        (0, 1, (1.0 - right) * low),
        (1, 1, right * low),
    ] {
        let (x, y) = (left as i32 + dx, top as i32 + dy);
        if part > 0.0 && (0..w).contains(&x) && (0..h).contains(&y) {
            for (sum, c) in sum.iter_mut().zip(parts(pixels[(y * w + x) as usize])) {
                *sum += c * part;
            }
        }
    }
    Some(sum)
}

/// A premultiplied pixel's red, green, blue and alpha, from 0 to 1.
fn parts(pixel: PremultipliedColorU8) -> [f32; 4] {
    [pixel.red(), pixel.green(), pixel.blue(), pixel.alpha()].map(|c| f32::from(c) / 255.0)
}

fn pixel([r, g, b, a]: [f32; 4]) -> PremultipliedColorU8 {
    let byte = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() as u8;
    let a = byte(a);
    // No colour is more than its alpha.
    PremultipliedColorU8::from_rgba(byte(r).min(a), byte(g).min(a), byte(b).min(a), a)
        .unwrap_or(PremultipliedColorU8::TRANSPARENT)
}

fn over(upper: [f32; 4], lower: PremultipliedColorU8) -> PremultipliedColorU8 {
    if upper[3] <= 0.0 {
        return lower;
    }
    let mut both = parts(lower);
    for (c, up) in both.iter_mut().zip(upper) {
        *c = up + *c * (1.0 - upper[3]);
    }
    pixel(both)
}

/// Makes a picture pixel by pixel: `at` is given how far from the dock's
/// side a pixel is and how far along it, and how to get at the picture's
/// pixels by the same.
fn made(
    whole: &Pixmap,
    edge: Edge,
    mut at: impl FnMut(f32, f32, &dyn Fn(f32, f32) -> [f32; 4]) -> [f32; 4],
) -> Option<Pixmap> {
    let (w, h) = (whole.width() as usize, whole.height() as usize);
    let mut coming = Pixmap::new(whole.width(), whole.height())?;
    let source = whole.pixels();
    let get = |away: f32, along: f32| {
        if away < 0.0 || along < 0.0 {
            return [0.0; 4];
        }
        let (away, along) = (away as usize, along as usize);
        let (x, y) = match edge {
            Edge::Bottom => (along, h.wrapping_sub(1 + away)),
            Edge::Top => (along, away),
            Edge::Left => (away, along),
            Edge::Right => (w.wrapping_sub(1 + away), along),
        };
        if x < w && y < h {
            parts(source[y * w + x])
        } else {
            [0.0; 4]
        }
    };
    for (n, out) in coming.pixels_mut().iter_mut().enumerate() {
        let (x, y) = (n % w, n / w);
        let (away, along) = match edge {
            Edge::Bottom => (h - 1 - y, x),
            Edge::Top => (y, x),
            Edge::Left => (x, y),
            Edge::Right => (w - 1 - x, y),
        };
        *out = pixel(at(away as f32 + 0.5, along as f32 + 0.5, &get));
    }
    Some(coming)
}

/// How long the picture is away from the dock, and along it.
fn lengths(whole: &Pixmap, edge: Edge) -> (f32, f32) {
    let (w, h) = (whole.width() as f32, whole.height() as f32);
    if edge.lies() { (h, w) } else { (w, h) }
}

/// It unfolds from the dock in four pleats, every other one in shade.
fn unfolding(whole: &Pixmap, edge: Edge, through: f32) -> Option<Pixmap> {
    let (long, wide) = lengths(whole, edge);
    let folded = 1.0 - through;
    made(whole, edge, |away, along, get| {
        let away = away / through.max(0.001);
        if away >= long {
            return [0.0; 4];
        }
        let pleat = away / long * 4.0;
        let odd = pleat as u32 % 2 == 1;
        let out = if odd {
            1.0 - pleat.fract()
        } else {
            pleat.fract()
        };
        // The folds that stand out are nearer, and so wider.
        let size = 1.0 - folded * 0.16 * (1.0 - out);
        let along = (along - wide / 2.0) / size + wide / 2.0;
        let light = 1.0 - folded * if odd { 0.6 } else { 0.15 };
        let [r, g, b, a] = get(away, along);
        let shown = (through * 3.0).min(1.0);
        [
            r * light * shown,
            g * light * shown,
            b * light * shown,
            a * shown,
        ]
    })
}

/// A beam from `from` draws it line by line in the colour `accent`, and it
/// then takes its own colours.
fn beamed(
    whole: &Pixmap,
    edge: Edge,
    through: f32,
    from: (f32, f32),
    accent: [f32; 3],
    scale: f32,
) -> Option<Pixmap> {
    let (long, wide) = lengths(whole, edge);
    let stem = if edge.lies() { from.0 } else { from.1 };
    let front = long * (through / 0.7).min(1.0);
    let light = 1.0 - ((through - 0.6) / 0.4).clamp(0.0, 1.0);
    let line = 1.5 * scale;
    made(whole, edge, |away, along, get| {
        if away > front {
            return [0.0; 4];
        }
        let seen = get(away, along);
        let bright = seen[0].max(seen[1]).max(seen[2]);
        let dark = (away / (2.0 * scale)) as u32 % 2 == 1;
        let shown = 1.0 - light * if dark { 0.6 } else { 0.1 };
        let mut out = [0.0; 4];
        for (n, out) in out.iter_mut().enumerate().take(3) {
            let lit = accent[n] * (0.25 * seen[3] + bright);
            *out = (seen[n] + (lit - seen[n]) * light * 0.85) * shown;
        }
        out[3] = seen[3] * shown;
        // The beam is behind it.
        let half = 8.0 * scale + (wide / 2.0).max(1.0) * away / front.max(1.0);
        let beam = (1.0 - (along - stem).abs() / half).max(0.0) * 0.3 * light;
        let mut beam = beam * (1.0 - out[3]);
        if front - away < line && (along - stem).abs() < half {
            beam += 0.9 * light * (1.0 - beam);
        }
        for (n, out) in out.iter_mut().enumerate() {
            *out += beam * accent.get(n).copied().unwrap_or(1.0);
        }
        out
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::element::{FolderEntry, FolderHit};

    const EDGES: [Edge; 4] = [Edge::Bottom, Edge::Top, Edge::Left, Edge::Right];

    fn view(spread: Spread, windows: bool, edge: Edge, count: usize) -> FolderView {
        FolderView {
            entries: vec![FolderEntry::default(); count],
            spread,
            windows,
            edge,
            ..FolderView::default()
        }
    }

    fn all(mut check: impl FnMut(FolderView)) {
        for spread in Spread::ALL.into_iter().filter(|l| l.has_cards()) {
            for windows in [false, true] {
                for edge in EDGES {
                    let most = spread.most(windows).unwrap_or(40);
                    for count in [1, 2, 3, 5, most] {
                        check(view(spread, windows, edge, count));
                    }
                }
            }
        }
    }

    #[test]
    fn every_card_is_on_the_picture() {
        all(|view| {
            let (wide, high) = view.size();
            let (w, h) = view.card();
            let mut any = 0;
            for pose in view.poses().into_iter().flatten() {
                any += 1;
                let (sin, cos) = (pose.roll.sin().abs(), pose.roll.cos());
                let half = (
                    (w * cos * pose.yaw.cos() + h * sin) * pose.size / 2.0,
                    (h * cos + w * sin) * pose.size / 2.0,
                );
                let name = (view.spread, view.windows, view.edge, view.entries.len());
                assert!(pose.x - half.0 >= -0.5, "{name:?} left {pose:?}");
                assert!(pose.x + half.0 <= wide + 0.5, "{name:?} right {pose:?}");
                assert!(pose.y - half.1 >= -0.5, "{name:?} top {pose:?}");
                assert!(pose.y + half.1 <= high + 0.5, "{name:?} bottom {pose:?}");
            }
            assert!(any > 0);
        });
    }

    #[test]
    fn every_entry_can_be_clicked_at_some_time() {
        all(|mut view| {
            let count = view.entries.len();
            let mut seen = vec![false; count];
            loop {
                let (w, h) = view.size();
                for y in (0..h as i32).step_by(6) {
                    for x in (0..w as i32).step_by(6) {
                        if let Some(FolderHit::Entry(n)) = view.hit((x as f32, y as f32)) {
                            seen[n] = true;
                        }
                    }
                }
                if view.spread.turns() {
                    view.front += 1.0;
                    if view.front >= count as f32 {
                        break;
                    }
                } else if !view.scroll(1) {
                    break;
                }
            }
            let name = (view.spread, view.windows, view.edge, count);
            assert!(seen.iter().all(|seen| *seen), "{name:?} {seen:?}");
        });
    }

    #[test]
    fn the_most_a_view_holds_is_what_it_has_room_for() {
        for (windows, edge) in [false, true].into_iter().zip([Edge::Bottom, Edge::Bottom]) {
            let most = Spread::Orbit.most(windows).expect("it has an end");
            let rings = view(Spread::Orbit, windows, edge, most).rings();
            assert_eq!(rings.iter().map(|ring| ring.1.len()).sum::<usize>(), most);
        }
        // On any edge of a full HD screen.
        for spread in Spread::ALL {
            for windows in [false, true] {
                for edge in [Edge::Bottom, Edge::Top] {
                    let count = spread.most(windows).unwrap_or(200);
                    let fits = spread.fitting(count, windows, edge, (1920.0, 900.0));
                    assert_eq!(fits, spread, "{windows} {:?}", {
                        view(spread, windows, edge, count).size()
                    });
                }
            }
        }
    }

    #[test]
    fn what_cannot_be_shown_so_is_a_grid() {
        let room = (1920.0, 900.0);
        let fitting =
            |count, windows, edge, room| Spread::Cards.fitting(count, windows, edge, room);
        assert_eq!(fitting(5, true, Edge::Bottom, room), Spread::Cards);
        assert_eq!(fitting(9, true, Edge::Bottom, room), Spread::Grid);
        assert_eq!(fitting(0, false, Edge::Bottom, room), Spread::Grid);
        assert_eq!(fitting(5, true, Edge::Left, room), Spread::Grid);
        assert_eq!(fitting(5, true, Edge::Bottom, (300.0, 900.0)), Spread::Grid);
    }

    #[test]
    fn every_way_to_open_starts_with_nothing_and_ends_at_the_view() {
        use zenith_core::fonts::{FontId, Role};
        let mut fonts = Fonts::bundled();
        let face = fonts.face(&FontId::Default, Role::DockLabels);
        let theme = Theme::nova();
        for spread in Spread::ALL {
            let mut settled = None;
            for opening in Opening::ALL {
                let mut view = view(spread, false, Edge::Bottom, 6);
                view.opening = opening;
                let mut cards = FolderCards::default();
                let mut draw = |through: f32| {
                    let drawn = view.draw(&face, &mut fonts, &theme, 1.0, through, &mut cards);
                    drawn.expect("a size")
                };
                let covered = |picture: &Pixmap| {
                    let all = picture.pixels().iter();
                    all.map(|p| u64::from(p.alpha())).sum::<u64>()
                };
                let first = covered(&draw(opening.at(0.0)));
                let half = draw(opening.at(0.5));
                let last = draw(opening.at(1.0));
                let name = (spread, opening);
                assert!(first * 50 < covered(&last), "{name:?} {first}");
                assert!(covered(&half) > 0 && half != last, "{name:?}");
                let settled = settled.get_or_insert_with(|| last.clone());
                assert!(*settled == last, "{name:?} ends as another does");
            }
        }
    }
}
