//! The shapes a widget's panel can have, and their outlines
//! (docs/specs/panel-shapes.md). Only points: drawing them and laying
//! content out inside them is `zenith-render`'s.

/// A widget's panel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shape {
    /// A rectangle with round corners.
    #[default]
    Rounded,
    Circle,
    Oval,
    Capsule,
    Hexagon,
    Octagon,
    Diamond,
    Trapezium,
    Parallelogram,
    Triangle,
    /// A triangle that points to the right.
    SideTriangle,
    /// A triangle whose three sides are arcs.
    ArcTriangle,
    /// Its right and left sides bulge.
    Barrel,
    /// Its top is half an oval.
    Arch,
    /// Two corners across from each other are cut off.
    CutCorners,
    /// The top edge steps down on the right.
    Notched,
    /// Two round corners and two sharp ones.
    Leaf,
    Shield,
    /// A band along the top and the left, its inner edge an arc.
    CornerBand,
    WideCornerBand,
    /// A corner whose third side is an arc that bends into it.
    CornerCurve,
    /// Its right end is cut at a slant.
    SlantedEnd,
    SteepEnd,
}

/// Which way round a panel is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flip {
    /// Left is right.
    pub across: bool,
    /// Top is bottom.
    pub down: bool,
}

impl Flip {
    /// `points` in a box `w` by `h`, turned round.
    pub fn turn(self, points: &mut [(f32, f32)], w: f32, h: f32) {
        for (x, y) in points {
            if self.across {
                *x = w - *x;
            }
            if self.down {
                *y = h - *y;
            }
        }
    }
}

/// The instance settings that turn a widget's panel round.
pub const FLIP_ACROSS: &str = "flip_across";
pub const FLIP_DOWN: &str = "flip_down";

/// The instance setting that holds a widget's own shape, and the word in it
/// that follows the app's choice.
pub const PANEL_SHAPE: &str = "panel_shape";
pub const DEFAULT: &str = "default";

/// The instance setting that holds its corners' radius in DIPs, and the most
/// it can be.
pub const CORNER_RADIUS: &str = "corner_radius";
pub const CORNER_RADIUS_MAX: i64 = 60;

/// How many straight pieces a quarter of a curve is drawn with.
const PIECES: usize = 24;

/// A point of an outline, and whether it is a corner a radius rounds.
type Point = (f32, f32, bool);

/// How wide the top of a notched panel's raised part is, and how high the
/// part is.
pub type Raised = (f32, f32);

/// Points one after the other.
pub type Line = Vec<(f32, f32)>;

impl Shape {
    pub const ALL: [Self; 23] = [
        Self::Rounded,
        Self::Circle,
        Self::Oval,
        Self::Capsule,
        Self::Hexagon,
        Self::Octagon,
        Self::Diamond,
        Self::Trapezium,
        Self::Parallelogram,
        Self::Triangle,
        Self::SideTriangle,
        Self::ArcTriangle,
        Self::Barrel,
        Self::Arch,
        Self::CutCorners,
        Self::Notched,
        Self::Leaf,
        Self::Shield,
        Self::CornerBand,
        Self::WideCornerBand,
        Self::CornerCurve,
        Self::SlantedEnd,
        Self::SteepEnd,
    ];

    /// The word files and messages hold.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Rounded => "rounded",
            Self::Circle => "circle",
            Self::Oval => "oval",
            Self::Capsule => "capsule",
            Self::Hexagon => "hexagon",
            Self::Octagon => "octagon",
            Self::Diamond => "diamond",
            Self::Trapezium => "trapezium",
            Self::Parallelogram => "parallelogram",
            Self::Triangle => "triangle",
            Self::SideTriangle => "side-triangle",
            Self::ArcTriangle => "arc-triangle",
            Self::Barrel => "barrel",
            Self::Arch => "arch",
            Self::CutCorners => "cut-corners",
            Self::Notched => "notched",
            Self::Leaf => "leaf",
            Self::Shield => "shield",
            Self::CornerBand => "corner-band",
            Self::WideCornerBand => "wide-corner-band",
            Self::CornerCurve => "corner-curve",
            Self::SlantedEnd => "slanted-end",
            Self::SteepEnd => "steep-end",
        }
    }

    /// Reads what [`Self::as_str`] writes.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|s| s.as_str() == text)
    }

    /// Its name in Settings.
    pub fn title(self) -> &'static str {
        match self {
            Self::Rounded => "Rounded Rectangle",
            Self::Circle => "Circle",
            Self::Oval => "Oval",
            Self::Capsule => "Capsule",
            Self::Hexagon => "Hexagon",
            Self::Octagon => "Octagon",
            Self::Diamond => "Diamond",
            Self::Trapezium => "Trapezium",
            Self::Parallelogram => "Parallelogram",
            Self::Triangle => "Triangle",
            Self::SideTriangle => "Side Triangle",
            Self::ArcTriangle => "Arc Triangle",
            Self::Barrel => "Barrel",
            Self::Arch => "Arch",
            Self::CutCorners => "Cut Corners",
            Self::Notched => "Notched",
            Self::Leaf => "Leaf",
            Self::Shield => "Shield",
            Self::CornerBand => "Corner Band",
            Self::WideCornerBand => "Wide Corner Band",
            Self::CornerCurve => "Corner Curve",
            Self::SlantedEnd => "Slanted End",
            Self::SteepEnd => "Steep End",
        }
    }

    /// Whether it is another shape with left and right changed over.
    pub fn flips_across(self) -> bool {
        matches!(
            self,
            Self::Parallelogram
                | Self::SideTriangle
                | Self::CutCorners
                | Self::Notched
                | Self::Leaf
        ) || self.is_corner()
            || matches!(self, Self::SlantedEnd | Self::SteepEnd)
    }

    /// Whether it is another shape upside down, and one that
    /// [`Self::flips_across`] doesn't give already.
    pub fn flips_down(self) -> bool {
        matches!(
            self,
            Self::Trapezium
                | Self::Triangle
                | Self::ArcTriangle
                | Self::Arch
                | Self::Notched
                | Self::Shield
                | Self::SlantedEnd
                | Self::SteepEnd
        ) || self.is_corner()
    }

    fn is_corner(self) -> bool {
        matches!(
            self,
            Self::CornerBand | Self::WideCornerBand | Self::CornerCurve
        )
    }

    /// How large a widget made for a rectangle of `size` is in this shape,
    /// for its content to have about as much room.
    pub fn grown(self, (w, h): (f32, f32)) -> (f32, f32) {
        let (across, down) = match self {
            Self::Rounded => return (w, h),
            Self::Circle => {
                let side = (w.hypot(h) * 0.96).round();
                return (side, side);
            }
            // Its round ends are as wide as it is high.
            Self::Capsule => return ((w + h.min(w) * 0.5).round(), (h * 1.1).round()),
            Self::SlantedEnd => return ((w + h.min(w) * 0.8).round(), (h * 1.05).round()),
            Self::SteepEnd => return ((w + h.min(w) * 0.45).round(), (h * 1.05).round()),
            Self::Oval => (1.3, 1.3),
            Self::Hexagon => (1.25, 1.15),
            Self::Octagon => (1.12, 1.1),
            Self::Diamond => (1.6, 1.6),
            Self::Trapezium => (1.25, 1.05),
            Self::Parallelogram => (1.3, 1.05),
            Self::Triangle => (1.7, 1.6),
            Self::SideTriangle => (1.6, 1.7),
            Self::ArcTriangle => (1.45, 1.45),
            Self::Barrel => (1.15, 1.0),
            Self::Arch => (1.1, 1.25),
            Self::CutCorners => (1.05, 1.05),
            Self::Notched => (1.0, 1.1),
            Self::Leaf => (1.12, 1.12),
            Self::Shield => (1.15, 1.35),
            Self::CornerBand => (2.2, 2.2),
            Self::WideCornerBand => (1.8, 1.8),
            Self::CornerCurve => (2.8, 2.8),
        };
        ((w * across).round(), (h * down).round())
    }

    /// The same for the smallest a widget may be: its words don't shrink, so
    /// it needs a little more.
    pub fn grown_least(self, size: (f32, f32)) -> (f32, f32) {
        let (w, h) = self.grown(size);
        let more = match self {
            Self::Rounded => return (w, h),
            Self::Notched
            | Self::Hexagon
            | Self::Octagon
            | Self::Diamond
            | Self::Triangle
            | Self::SideTriangle => 1.2,
            Self::CutCorners | Self::Parallelogram => 1.16,
            Self::CornerBand | Self::WideCornerBand | Self::CornerCurve => 1.3,
            _ => 1.08,
        };
        ((w * more).round(), (h * more).round())
    }

    /// The outline in a box `w` by `h`, its corners rounded by `radius`,
    /// going round once from the top.
    pub fn outline(self, w: f32, h: f32, radius: f32) -> Vec<(f32, f32)> {
        self.outline_with((w, h), radius, None)
    }

    /// The same for a [`Self::Notched`] whose raised part is `raised`.
    pub fn outline_with(self, (w, h): (f32, f32), radius: f32, raised: Option<Raised>) -> Line {
        round_off(&self.points(w, h, raised), radius)
    }

    /// The raised part of a [`Self::Notched`] that holds nothing.
    pub fn raised(w: f32, h: f32) -> Raised {
        (w * 0.45, w.min(h) * 0.14)
    }

    /// The outline `inset` inside the one in a box `w` by `h`, and where the
    /// brackets on it go: its corners, or, for a shape with fewer than
    /// three, where lines from the middle to the box's corners cross it too.
    pub fn within(
        self,
        (w, h): (f32, f32),
        inset: f32,
        radius: f32,
        raised: Option<Raised>,
    ) -> (Line, Line) {
        let points = moved_in(self.points(w, h, raised), inset);
        let marks = self.marks(&points, w, h);
        (round_off(&points, (radius - inset).max(0.0)), marks)
    }

    fn marks(self, points: &[Point], w: f32, h: f32) -> Line {
        let corners = points.iter().filter(|p| p.2);
        let mut marks: Line = corners.map(|p| (p.0, p.1)).collect();
        // Its other two are needles with no room for one.
        if self == Self::CornerCurve {
            marks.truncate(1);
            return marks;
        }
        if marks.len() >= 3 {
            return marks;
        }
        let (cx, cy) = (w / 2.0, h / 2.0);
        for (x, y) in [(w, 0.0), (w, h), (0.0, h), (0.0, 0.0)] {
            let to = (y - cy).atan2(x - cx);
            let off = |p: &Point| {
                let turn = (p.1 - cy).atan2(p.0 - cx) - to;
                turn.sin().atan2(turn.cos()).abs()
            };
            let near = points.iter().min_by(|a, b| off(a).total_cmp(&off(b)));
            if let Some(p) = near
                && marks
                    .iter()
                    .all(|m| (m.0 - p.0).hypot(m.1 - p.1) > w.min(h) * 0.3)
            {
                marks.push((p.0, p.1));
            }
        }
        marks
    }

    /// The outline before its corners are rounded.
    fn points(self, w: f32, h: f32, raised: Option<Raised>) -> Vec<Point> {
        let least = w.min(h);
        let (cx, cy) = (w / 2.0, h / 2.0);
        let corners = |points: &[(f32, f32)]| -> Vec<Point> {
            points.iter().map(|(x, y)| (*x, *y, true)).collect()
        };
        match self {
            Self::Rounded => corners(&[(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)]),
            Self::Circle => ellipse((cx, cy), (least / 2.0, least / 2.0)),
            Self::Oval => ellipse((cx, cy), (cx, cy)),
            Self::Capsule => {
                let r = least / 2.0;
                let mut points = Vec::new();
                for (x, y, from) in [
                    (w - r, r, -90.0),
                    (w - r, h - r, 0.0),
                    (r, h - r, 90.0),
                    (r, r, 180.0),
                ] {
                    arc(&mut points, (x, y), (r, r), from, from + 90.0);
                }
                points
            }
            Self::Hexagon => {
                let side = (h * 0.288_7).min(w * 0.25);
                corners(&[
                    (side, 0.0),
                    (w - side, 0.0),
                    (w, cy),
                    (w - side, h),
                    (side, h),
                    (0.0, cy),
                ])
            }
            Self::Octagon => {
                let cut = least * 0.292_9;
                corners(&[
                    (cut, 0.0),
                    (w - cut, 0.0),
                    (w, cut),
                    (w, h - cut),
                    (w - cut, h),
                    (cut, h),
                    (0.0, h - cut),
                    (0.0, cut),
                ])
            }
            Self::Diamond => corners(&[(cx, 0.0), (w, cy), (cx, h), (0.0, cy)]),
            Self::Trapezium => {
                let side = w * 0.16;
                corners(&[(side, 0.0), (w - side, 0.0), (w, h), (0.0, h)])
            }
            Self::Parallelogram => {
                let slant = (h * 0.35).min(w * 0.2);
                corners(&[(slant, 0.0), (w, 0.0), (w - slant, h), (0.0, h)])
            }
            Self::Triangle => corners(&[(cx, 0.0), (w, h), (0.0, h)]),
            Self::SideTriangle => corners(&[(0.0, 0.0), (w, cy), (0.0, h)]),
            Self::ArcTriangle => {
                // Each side is an arc round the corner across from it, in a
                // box one side wide and high.
                let base = 0.75_f32.sqrt() * h;
                let mut points = Vec::new();
                for ((x, y), from) in [((0.0, base), -60.0), ((cx, 0.0), 60.0), ((w, base), 180.0)]
                {
                    let begin = points.len();
                    arc(&mut points, (x, y), (w, h), from, from + 60.0);
                    points[begin].2 = true;
                    points.pop();
                }
                points
            }
            Self::Barrel => {
                let bulge = w * 0.1;
                let mut points = vec![(bulge, 0.0, true), (w - bulge, 0.0, true)];
                side(
                    &mut points,
                    (w - bulge, 0.0),
                    (w + bulge, cy),
                    (w - bulge, h),
                );
                points.extend([(w - bulge, h, true), (bulge, h, true)]);
                side(&mut points, (bulge, h), (-bulge, cy), (bulge, 0.0));
                points
            }
            Self::Arch => {
                let high = cx.min(h * 0.45);
                let mut points = Vec::new();
                arc(&mut points, (cx, high), (cx, high), 180.0, 360.0);
                points.extend([(w, h, true), (0.0, h, true)]);
                points
            }
            Self::CutCorners => {
                let cut = least * 0.2;
                corners(&[
                    (cut, 0.0),
                    (w, 0.0),
                    (w, h - cut),
                    (w - cut, h),
                    (0.0, h),
                    (0.0, cut),
                ])
            }
            Self::Notched => {
                let (wide, step) = raised.unwrap_or_else(|| Self::raised(w, h));
                corners(&[
                    (0.0, 0.0),
                    (wide, 0.0),
                    (wide + step, step),
                    (w, step),
                    (w, h),
                    (0.0, h),
                ])
            }
            Self::Leaf => {
                let r = least * 0.5;
                let mut points = vec![(0.0, 0.0, true)];
                arc(&mut points, (w - r, r), (r, r), -90.0, 0.0);
                points.push((w, h, true));
                arc(&mut points, (r, h - r), (r, r), 90.0, 180.0);
                points
            }
            Self::Shield => {
                let brow = h * 0.05;
                let mut points = vec![(0.0, brow, true)];
                side(&mut points, (0.0, brow), (w * 0.3, brow), (cx, 0.0));
                points.push((cx, 0.0, true));
                side(&mut points, (cx, 0.0), (w * 0.7, brow), (w, brow));
                points.extend([(w, brow, true), (w, h * 0.5, false)]);
                side(&mut points, (w, h * 0.5), (w, h * 0.82), (cx, h));
                points.push((cx, h, true));
                side(&mut points, (cx, h), (0.0, h * 0.82), (0.0, h * 0.5));
                points.push((0.0, h * 0.5, false));
                points
            }
            Self::CornerBand => corner((w, h), least * 0.18),
            Self::WideCornerBand => corner((w, h), least * 0.32),
            Self::CornerCurve => corner((w, h), 0.0),
            Self::SlantedEnd => {
                let run = h.min(w * 0.5);
                corners(&[(0.0, 0.0), (w - run, 0.0), (w, h), (0.0, h)])
            }
            Self::SteepEnd => {
                let run = (h * 0.56).min(w * 0.4);
                corners(&[(0.0, 0.0), (w - run, 0.0), (w, h), (0.0, h)])
            }
        }
    }
}

/// The top left corner of a box, `thick` where it ends at the right and at
/// the bottom, with an arc round the box's opposite corner between.
fn corner((w, h): (f32, f32), thick: f32) -> Vec<Point> {
    let mut points = vec![(0.0, 0.0, true)];
    if thick > 0.0 {
        points.push((w, 0.0, true));
    }
    let begin = points.len();
    arc(&mut points, (w, h), (w - thick, h - thick), -90.0, -180.0);
    points[begin].2 = true;
    let end = points.len() - 1;
    points[end].2 = true;
    if thick > 0.0 {
        points.push((0.0, h, true));
    }
    points
}

/// `points` each moved in by `inset`, so that the sides stay beside the ones
/// they were.
fn moved_in(mut points: Vec<Point>, inset: f32) -> Vec<Point> {
    points.dedup_by(|b, a| {
        let same = (a.0 - b.0).hypot(a.1 - b.1) < 0.01;
        a.2 |= same && b.2;
        same
    });
    let count = points.len();
    // They go round clockwise, so inside is on the right.
    let inwards = |a: Point, b: Point| {
        let (x, y) = (b.0 - a.0, b.1 - a.1);
        let far = x.hypot(y).max(0.001);
        (-y / far, x / far)
    };
    (0..count)
        .map(|n| {
            let (x, y, is_corner) = points[n];
            let a = inwards(points[(n + count - 1) % count], points[n]);
            let b = inwards(points[n], points[(n + 1) % count]);
            // Not far away from a needle's point.
            let by = inset / (1.0 + a.0 * b.0 + a.1 * b.1).max(0.1);
            (x + (a.0 + b.0) * by, y + (a.1 + b.1) * by, is_corner)
        })
        .collect()
}

/// The points of an arc from `from` to `to` degrees, both ends among them.
fn arc(points: &mut Vec<Point>, (x, y): (f32, f32), (rx, ry): (f32, f32), from: f32, to: f32) {
    let pieces = ((to - from).abs() / 90.0 * PIECES as f32).ceil().max(1.0) as usize;
    points.extend((0..=pieces).map(|n| {
        let at = (from + (to - from) * n as f32 / pieces as f32).to_radians();
        (x + rx * at.cos(), y + ry * at.sin(), false)
    }));
}

fn ellipse(centre: (f32, f32), radii: (f32, f32)) -> Vec<Point> {
    let mut points = Vec::new();
    arc(&mut points, centre, radii, -90.0, 270.0);
    points.pop();
    points
}

/// The points between the ends of a curve that bends towards `by`.
fn side(points: &mut Vec<Point>, from: (f32, f32), by: (f32, f32), to: (f32, f32)) {
    points.extend((1..PIECES).map(|n| {
        let (x, y) = bend(from, by, to, n as f32 / PIECES as f32);
        (x, y, false)
    }));
}

fn bend(from: (f32, f32), by: (f32, f32), to: (f32, f32), t: f32) -> (f32, f32) {
    let (a, b, c) = ((1.0 - t) * (1.0 - t), 2.0 * t * (1.0 - t), t * t);
    (
        a * from.0 + b * by.0 + c * to.0,
        a * from.1 + b * by.1 + c * to.1,
    )
}

/// `points` with each corner replaced by a curve that starts and ends
/// `radius` along the outline from it, or half way to the next corner where
/// that is nearer.
fn round_off(points: &[Point], radius: f32) -> Vec<(f32, f32)> {
    let plain = || points.iter().map(|p| (p.0, p.1)).collect();
    let corners: Vec<usize> = (0..points.len()).filter(|n| points[*n].2).collect();
    if corners.is_empty() || radius <= 0.0 {
        return plain();
    }
    let count = points.len();
    let far = |a: Point, b: Point| (b.0 - a.0).hypot(b.1 - a.1);
    // Along the outline from one corner to the next.
    let between = |n: usize| {
        let (from, to) = (corners[n], corners[(n + 1) % corners.len()]);
        let steps = match (to + count - from) % count {
            0 => count,
            steps => steps,
        };
        (0..steps)
            .map(|i| far(points[(from + i) % count], points[(from + i + 1) % count]))
            .sum::<f32>()
    };
    let lengths: Vec<f32> = (0..corners.len()).map(between).collect();
    let mut out = Vec::with_capacity(count + corners.len() * 8);
    for (n, corner) in corners.iter().enumerate() {
        let before = lengths[(n + corners.len() - 1) % corners.len()];
        let reach = radius.min(before / 2.0).min(lengths[n] / 2.0);
        let next = corners[(n + 1) % corners.len()];
        let after = lengths[(n + 1) % corners.len()];
        let kept = lengths[n] - radius.min(lengths[n] / 2.0).min(after / 2.0);
        // A point `reach` from the corner, forwards or backwards.
        let along = |forwards: bool| {
            let (mut at, mut left) = (*corner, reach);
            loop {
                let to = if forwards {
                    (at + 1) % count
                } else {
                    (at + count - 1) % count
                };
                let step = far(points[at], points[to]);
                if step >= left || step <= 0.0 {
                    let t = if step > 0.0 { left / step } else { 0.0 };
                    let (a, b) = (points[at], points[to]);
                    return (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
                }
                left -= step;
                at = to;
            }
        };
        let (from, to) = (along(false), along(true));
        let by = (points[*corner].0, points[*corner].1);
        out.extend((0..=8).map(|t| bend(from, by, to, t as f32 / 8.0)));
        // What lies between this curve and the next corner's.
        let (mut at, mut gone) = (*corner, 0.0);
        loop {
            let to = (at + 1) % count;
            gone += far(points[at], points[to]);
            if to == next {
                break;
            }
            if gone > reach && gone < kept {
                out.push((points[to].0, points[to].1));
            }
            at = to;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shape_is_read_back_and_has_its_own_name() {
        for (n, shape) in Shape::ALL.into_iter().enumerate() {
            assert_eq!(Shape::parse(shape.as_str()), Some(shape));
            assert!(
                Shape::ALL[..n].iter().all(|s| s.title() != shape.title()),
                "{shape:?}"
            );
        }
        assert_eq!(Shape::parse(DEFAULT), None);
        assert_eq!(Shape::parse("blob"), None);
    }

    #[test]
    fn an_outline_fills_its_box_and_never_leaves_it() {
        for shape in Shape::ALL {
            for (w, h) in [(200.0, 200.0), (300.0, 90.0), (90.0, 300.0)] {
                for radius in [0.0, 12.0, 500.0] {
                    let points = shape.outline(w, h, radius);
                    assert!(points.len() >= 3, "{shape:?}");
                    let (mut right, mut bottom) = (0.0_f32, 0.0_f32);
                    for (x, y) in points {
                        assert!(
                            (-0.01..=w + 0.01).contains(&x) && (-0.01..=h + 0.01).contains(&y),
                            "{shape:?} {w}x{h} radius {radius}: {x}, {y}"
                        );
                        (right, bottom) = (right.max(x), bottom.max(y));
                    }
                    if radius == 0.0 && shape != Shape::Circle {
                        assert!(
                            right > w - 0.5 && bottom > h - 0.5,
                            "{shape:?} {right} {bottom}"
                        );
                    }
                }
            }
        }
        // A circle stays one in a box that is no square.
        let points = Shape::Circle.outline(300.0, 100.0, 0.0);
        assert!(
            points
                .iter()
                .all(|(x, y)| { ((x - 150.0).hypot(y - 50.0) - 50.0).abs() < 0.01 })
        );
    }

    #[test]
    fn a_line_within_an_outline_stays_as_far_from_its_edge() {
        // How far `p` is from the nearest side of `points`.
        let away = |p: (f32, f32), points: &[(f32, f32)]| {
            (0..points.len())
                .map(|n| {
                    let (a, b) = (points[n], points[(n + 1) % points.len()]);
                    let (x, y) = (b.0 - a.0, b.1 - a.1);
                    let long = (x * x + y * y).max(0.000_1);
                    let t = ((p.0 - a.0) * x + (p.1 - a.1) * y) / long;
                    let t = t.clamp(0.0, 1.0);
                    (p.0 - a.0 - t * x).hypot(p.1 - a.1 - t * y)
                })
                .fold(f32::MAX, f32::min)
        };
        for shape in Shape::ALL {
            let edge = shape.outline(300.0, 220.0, 0.0);
            let (_, marks) = shape.within((300.0, 220.0), 6.0, 0.0, None);
            assert!(!marks.is_empty(), "{shape:?}");
            for mark in marks {
                // In a corner that points inwards it is a little more.
                let far = away(mark, &edge);
                assert!((5.7..6.6).contains(&far), "{shape:?} {mark:?}: {far}");
            }
        }
    }

    #[test]
    fn a_shape_offers_only_the_flips_that_change_it() {
        // Whether a point is inside, for points all over the box.
        let filled = |shape: Shape, flip: Flip| -> Vec<bool> {
            let mut points = shape.outline(200.0, 200.0, 0.0);
            flip.turn(&mut points, 200.0, 200.0);
            let inside = |x: f32, y: f32| {
                let mut odd = false;
                for (n, a) in points.iter().enumerate() {
                    let b = points[(n + 1) % points.len()];
                    if (a.1 <= y) != (b.1 <= y) {
                        odd ^= x < a.0 + (b.0 - a.0) * (y - a.1) / (b.1 - a.1);
                    }
                }
                odd
            };
            let at = |n: usize| n as f32 * 10.0 + 5.3;
            (0..400).map(|n| inside(at(n % 20), at(n / 20))).collect()
        };
        let [none, across, down] = [(false, false), (true, false), (false, true)]
            .map(|(across, down)| Flip { across, down });
        let differs = |a: &[bool], b: &[bool]| {
            // The edge itself falls on either side.
            a.iter().zip(b).filter(|(a, b)| a != b).count() > 4
        };
        for shape in Shape::ALL {
            let plain = filled(shape, none);
            let (left, over) = (filled(shape, across), filled(shape, down));
            assert_eq!(shape.flips_across(), differs(&plain, &left), "{shape:?}");
            // Upside down is not offered where it is the other flip again.
            let new = differs(&plain, &over) && differs(&left, &over);
            assert_eq!(shape.flips_down(), new, "{shape:?}");
        }
    }

    #[test]
    fn a_radius_rounds_the_corners_and_nothing_else() {
        let nearest = |shape: Shape, radius, to: (f32, f32)| {
            let points = shape.outline(200.0, 200.0, radius).into_iter();
            points
                .map(|(x, y)| (x - to.0).hypot(y - to.1))
                .fold(f32::MAX, f32::min)
        };
        assert!(nearest(Shape::Triangle, 0.0, (100.0, 0.0)) < 0.01);
        assert!(nearest(Shape::Triangle, 30.0, (100.0, 0.0)) > 10.0);
        assert!(nearest(Shape::ArcTriangle, 30.0, (100.0, 0.0)) > 5.0);
        let oval = |radius| Shape::Oval.outline(200.0, 100.0, radius);
        assert_eq!(oval(0.0), oval(40.0));
    }
}
