//! The shapes of many lines (docs/specs/elements.md §4.22): planets,
//! machines, buildings and heads. x is to the right, y up and z towards the
//! viewer; each is made in whatever size is handy and then fitted.

use std::f32::consts::{PI, TAU};

use super::coast::COAST;
use super::{Drawing, Lines, Point, Shape, curve, emblems, flower, landmarks, racer, ring};
use crate::theme::Ink;

/// The longest a straight piece is once a shape is fitted, so a line's
/// strength follows its depth.
const LONGEST: f32 = 0.22;

pub(super) fn drawing(shape: Shape) -> Drawing {
    match shape {
        Shape::Planet => planet(),
        Shape::Earth => earth(),
        Shape::Rocket => rocket(),
        Shape::Spaceship => spaceship(),
        Shape::Satellite => satellite(),
        Shape::Ufo => ufo(),
        Shape::Jet => jet(),
        Shape::Building => building(),
        Shape::Skyline => skyline(),
        Shape::Bridge => bridge(),
        Shape::RadioTower => radio_tower(),
        Shape::WindTurbine => wind_turbine(),
        Shape::Stadium => stadium(),
        Shape::Man => human(&MAN),
        Shape::Woman => human(&WOMAN),
        Shape::Alien => alien(),
        Shape::Robot => robot(),
        Shape::Skull => skull(),
        Shape::Exoskeleton => exoskeleton(),
        Shape::Heart => heart(),
        Shape::Car => car(),
        Shape::TwinTowers => landmarks::twin_towers(),
        Shape::PenangBridge => landmarks::penang_bridge(),
        Shape::AFamosa => landmarks::a_famosa(),
        Shape::Kinabalu => landmarks::kinabalu(),
        Shape::PalaceOfJustice => landmarks::palace_of_justice(),
        Shape::IstanaNegara => landmarks::istana_negara(),
        Shape::ShahAlamMosque => landmarks::shah_alam_mosque(),
        Shape::FederalMosque => landmarks::federal_mosque(),
        Shape::AlAzimMosque => landmarks::al_azim_mosque(),
        Shape::Eagle => landmarks::eagle(),
        Shape::GroundStation => landmarks::ground_station(),
        Shape::SatelliteDish => landmarks::satellite_dish(),
        Shape::Tiger => emblems::tiger(),
        Shape::Flag => emblems::flag(),
        Shape::MalaysiaEmblem => emblems::malaysia_emblem(),
        Shape::MalaccaEmblem => emblems::malacca_emblem(),
        Shape::SelangorEmblem => emblems::selangor_emblem(),
        Shape::FormulaOne => racer::formula_one(),
        Shape::Hibiscus => flower::hibiscus(),
        // The seven solids are made beside the element.
        _ => Drawing::default(),
    }
}

/// Lines being gathered, and their real colours.
pub(super) struct Model(pub(super) Lines, Inks);

struct Inks {
    /// What the lines from now on are.
    now: Ink,
    /// What each line before is: one for all of it, or one a piece.
    each: Vec<Vec<Ink>>,
}

impl Model {
    pub(super) fn of(ink: Ink) -> Self {
        let each = Vec::new();
        Self(Lines::new(), Inks { now: ink, each })
    }

    /// What comes next is this colour.
    pub(super) fn ink(&mut self, ink: Ink) {
        self.settle();
        self.1.now = ink;
    }

    /// Gives every line without a colour the one that is on.
    fn settle(&mut self) {
        let now = self.1.now;
        self.1.each.resize(self.0.len(), vec![now]);
    }

    /// Colours the lines since `from` by where each piece's middle is.
    pub(super) fn shade(&mut self, from: usize, ink: impl Fn(Point) -> Ink) {
        self.settle();
        for (line, inks) in self.0.iter().zip(&mut self.1.each).skip(from) {
            *inks = line
                .windows(2)
                .map(|p| ink(std::array::from_fn(|i| (p[0][i] + p[1][i]) / 2.0)))
                .collect();
        }
    }

    /// The lines since `from` once more, each point where `to` has it.
    pub(super) fn again(&mut self, from: usize, to: impl Fn(Point) -> Point) {
        self.settle();
        for n in from..self.0.len() {
            let other = self.0[n].iter().map(|&point| to(point)).collect();
            self.0.push(other);
            self.1.each.push(self.1.each[n].clone());
        }
    }

    pub(super) fn path(&mut self, points: &[Point]) {
        self.0.push(points.to_vec());
    }

    pub(super) fn closed(&mut self, points: &[Point]) {
        let mut line = points.to_vec();
        line.extend(points.first());
        self.0.push(line);
    }

    /// An ellipse round `middle`, reaching `a` one way and `b` the other.
    pub(super) fn hoop(&mut self, middle: Point, a: Point, b: Point, pieces: usize) {
        self.0.push(curve(pieces, |t| {
            let (sin, cos) = (t * TAU).sin_cos();
            std::array::from_fn(|i| middle[i] + a[i] * cos + b[i] * sin)
        }));
    }

    /// Outlines of as many points each, one after another: each closed, and
    /// joined to the next at every point.
    pub(super) fn loft(&mut self, sections: &[Vec<Point>]) {
        for section in sections {
            self.closed(section);
        }
        for n in 0..sections.first().map_or(0, Vec::len) {
            let along: Vec<Point> = sections.iter().filter_map(|s| s.get(n).copied()).collect();
            self.0.push(along);
        }
    }

    pub(super) fn boxed(&mut self, middle: Point, half: Point) {
        let [x, y, z] = middle;
        let [w, h, d] = half;
        self.loft(&[-h, h].map(|h| {
            [(-w, -d), (w, -d), (w, d), (-w, d)]
                .map(|(w, d)| [x + w, y + h, z + d])
                .to_vec()
        }));
    }

    /// A body turned round the upright axis: heights and how far out.
    pub(super) fn lathe(&mut self, profile: &[(f32, f32)], sides: usize, pieces: usize) {
        for &(y, out) in profile.iter().filter(|(_, out)| *out > 0.0) {
            self.0.push(curve(pieces, |t| ring(t, out, y)));
        }
        for n in 0..sides {
            let turn = n as f32 / sides as f32;
            self.0
                .push(profile.iter().map(|&(y, out)| ring(turn, out, y)).collect());
        }
    }

    /// A body along z: where, how high its middle is, and half its width and
    /// height there.
    pub(super) fn hull(&mut self, sections: &[(f32, f32, f32, f32)], sides: usize) {
        let sections: Vec<Vec<Point>> = sections
            .iter()
            .map(|&(z, y, w, h)| {
                (0..sides)
                    .map(|n| {
                        let (sin, cos) = ((n as f32 + 0.5) / sides as f32 * TAU).sin_cos();
                        [w * cos, y + h * sin, z]
                    })
                    .collect()
            })
            .collect();
        self.loft(&sections);
    }

    /// A limb from one point to another, as thick as said at each.
    pub(super) fn rod(&mut self, from: (Point, f32), to: (Point, f32), sides: usize) {
        let along: Point = std::array::from_fn(|i| to.0[i] - from.0[i]);
        // Two directions square to it and to each other.
        let aside = if along[1].abs() > along[0].abs() + along[2].abs() {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        let a = unit(cross(along, aside));
        let b = unit(cross(along, a));
        let end = |(at, out): (Point, f32)| -> Vec<Point> {
            (0..sides)
                .map(|n| {
                    let (sin, cos) = ((n as f32 + 0.5) / sides as f32 * TAU).sin_cos();
                    std::array::from_fn(|i| at[i] + (a[i] * cos + b[i] * sin) * out)
                })
                .collect()
        };
        self.loft(&[end(from), end(to)]);
    }

    /// A small ball: a hoop each way.
    pub(super) fn joint(&mut self, at: Point, out: f32) {
        let ways = [[out, 0.0, 0.0], [0.0, out, 0.0], [0.0, 0.0, out]];
        for n in 0..3 {
            self.hoop(at, ways[n], ways[(n + 1) % 3], 12);
        }
    }

    /// The lines since `from` once more, on the other side.
    pub(super) fn mirror(&mut self, from: usize) {
        self.across(from, 0);
    }

    /// The lines since `from` once more, mirrored along `axis`.
    pub(super) fn across(&mut self, from: usize, axis: usize) {
        self.again(from, |mut point| {
            point[axis] = -point[axis];
            point
        });
    }

    /// Moves the lines since `from`.
    pub(super) fn shift(&mut self, from: usize, by: Point) {
        for point in self.0[from..].iter_mut().flatten() {
            for (at, by) in point.iter_mut().zip(by) {
                *at += by;
            }
        }
    }

    /// The lines, moved to the middle and as large as fits in the ball,
    /// with long straight pieces cut.
    pub(super) fn fitted(self) -> Drawing {
        let points = || self.0.iter().flatten();
        let middle: Point = std::array::from_fn(|i| {
            let low = points().map(|p| p[i]).fold(f32::MAX, f32::min);
            let high = points().map(|p| p[i]).fold(f32::MIN, f32::max);
            (low + high) / 2.0
        });
        let moved = |p: &Point| -> Point { std::array::from_fn(|i| p[i] - middle[i]) };
        let far = points().map(|p| length(moved(p))).fold(1e-6, f32::max);
        self.drawn(|p| moved(p).map(|c| c / far))
    }

    /// The lines with each point where `to` has it, and their colours.
    fn drawn(mut self, to: impl Fn(&Point) -> Point) -> Drawing {
        self.settle();
        let mut drawing = Drawing::default();
        for (line, inks) in self.0.iter().zip(&self.1.each) {
            let inks: Vec<u8> = inks
                .iter()
                .map(|ink| {
                    let used = &mut drawing.used;
                    let at = used.iter().position(|one| one == ink);
                    at.unwrap_or_else(|| {
                        used.push(*ink);
                        used.len() - 1
                    }) as u8
                })
                .collect();
            let (line, inks) = cut(line.iter().map(&to), &inks);
            drawing.lines.push(line);
            drawing.inks.push(inks);
        }
        drawing
    }
}

/// `line` with no piece longer than [`LONGEST`], and the colours of its
/// pieces as `inks` has those of the whole ones.
fn cut(line: impl Iterator<Item = Point>, inks: &[u8]) -> (Vec<Point>, Vec<u8>) {
    let mut out: Vec<Point> = Vec::new();
    let mut each = Vec::new();
    for (n, to) in line.enumerate() {
        if let Some(&from) = out.last() {
            let step: Point = std::array::from_fn(|i| to[i] - from[i]);
            let pieces = (length(step) / LONGEST).ceil().max(1.0) as usize;
            for n in 1..pieces {
                let t = n as f32 / pieces as f32;
                out.push(std::array::from_fn(|i| from[i] + step[i] * t));
            }
            if inks.len() > 1 {
                each.extend(std::iter::repeat_n(inks[n - 1], pieces));
            }
        }
        out.push(to);
    }
    if inks.len() == 1 {
        each.push(inks[0]);
    }
    (out, each)
}

fn length(p: Point) -> f32 {
    p.iter().map(|c| c * c).sum::<f32>().sqrt()
}

fn unit(p: Point) -> Point {
    let far = length(p).max(1e-6);
    p.map(|c| c / far)
}

fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// The point of a ball of radius 1 at a latitude and longitude in degrees:
/// east is to the right of the one that faces the viewer.
pub(super) fn on_ball(latitude: f32, longitude: f32) -> Point {
    let (y, out) = latitude.to_radians().sin_cos();
    let (east, front) = longitude.to_radians().sin_cos();
    [out * east, y, out * front]
}

/// How far from its middle the made-up planet's sea is; its highest
/// mountain is 1.
const SEA: f32 = 0.86;
/// The craters: where, and how wide in degrees.
const CRATERS: [(f32, f32, f32); 5] = [
    (24.0, -30.0, 13.0),
    (-34.0, 40.0, 16.0),
    (8.0, 118.0, 11.0),
    (-20.0, -122.0, 15.0),
    (48.0, 172.0, 12.0),
];

/// How far out the ground of a planet is in the direction of `p`.
pub(super) fn ground(shape: Shape, p: Point) -> f32 {
    if shape != Shape::Planet {
        return 1.0;
    }
    let [x, y, z] = p;
    let land = (3.1 * x + 1.7 * y + 0.4).sin()
        + (2.7 * y - 3.3 * z + 1.1).sin()
        + (3.7 * z + 2.1 * x + 2.0).sin();
    let peaks = (9.0 * x + 2.0).sin() * (8.0 * y + 1.0).sin() + (10.0 * z + 5.0 * x).sin() * 0.6;
    let mut high = (land * 0.33 + peaks * 0.38).clamp(0.0, 1.0);
    for (latitude, longitude, wide) in CRATERS {
        let to = on_ball(latitude, longitude);
        let off = (x * to[0] + y * to[1] + z * to[2]).clamp(-1.0, 1.0).acos();
        let off = off.to_degrees() / wide;
        if off < 1.0 {
            // A flat floor up to the rim.
            high = 0.35 * off.powi(4);
        } else if off < 1.5 {
            let t = (off - 1.0) * 2.0;
            high = 0.35 * (1.0 - t) + high * t;
        }
    }
    SEA + (1.0 - SEA) * high
}

fn planet() -> Drawing {
    let at = |latitude: f32, longitude: f32| {
        let p = on_ball(latitude, longitude);
        let out = ground(Shape::Planet, p);
        p.map(|c| c * out)
    };
    let mut m = Model::of(Ink::Rust);
    m.0 = (0..18)
        .map(|n| curve(36, |t| at(t * 180.0 - 90.0, n as f32 * 20.0)))
        .collect();
    m.0.extend((-4..=4).map(|n| curve(72, |t| at(n as f32 * 18.0, t * 360.0))));
    for (latitude, longitude, wide) in CRATERS {
        let middle = on_ball(latitude, longitude);
        for part in [0.6, 1.0] {
            m.0.push(curve(20, |t| {
                let p = around(middle, (wide * part).to_radians(), t);
                let out = ground(Shape::Planet, p);
                p.map(|c| c * out)
            }));
        }
    }
    // Its lowlands, its hills and its snow.
    m.shade(0, |p| match (length(p) - SEA) / (1.0 - SEA) {
        high if high < 0.08 => Ink::Rust,
        high if high < 0.5 => Ink::Sand,
        _ => Ink::White,
    });
    m.drawn(|p| *p)
}

/// The point `t` of the way round the circle on the ball that is `wide`
/// radians from `middle`.
pub(super) fn around(middle: Point, wide: f32, t: f32) -> Point {
    let aside = if middle[1].abs() > 0.99 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let east = unit(cross(aside, middle));
    let north = cross(middle, east);
    let (sin, cos) = (t * TAU).sin_cos();
    let (out, on) = wide.sin_cos();
    std::array::from_fn(|i| middle[i] * on + (east[i] * cos + north[i] * sin) * out)
}

fn earth() -> Drawing {
    let mut m = Model::of(Ink::Leaf);
    m.0 = COAST
        .iter()
        .map(|line| {
            line.iter()
                .map(|&[x, y]| on_ball(f32::from(y) / 10.0, f32::from(x) / 10.0))
                .collect()
        })
        .collect();
    // Few enough lines of the globe that the land stands out.
    m.ink(Ink::Sea);
    m.0.extend((0..6).map(|n| curve(24, |t| on_ball(t * 180.0 - 90.0, n as f32 * 60.0))));
    m.0.extend([-45.0, 0.0, 45.0].map(|y| curve(48, |t| on_ball(y, t * 360.0))));
    m.drawn(|p| *p)
}

fn rocket() -> Drawing {
    let mut m = Model::of(Ink::White);
    m.lathe(
        &[
            (1.0, 0.0),
            (0.9, 0.07),
            (0.74, 0.14),
            (0.52, 0.19),
            (0.25, 0.21),
            (-0.1, 0.21),
            (-0.4, 0.19),
            (-0.66, 0.14),
            (-0.72, 0.09),
            (-0.8, 0.12),
            (-0.9, 0.16),
        ],
        12,
        28,
    );
    m.shade(0, |[_, y, _]| match y {
        y if y > 0.62 => Ink::Red,
        y if y < -0.7 => Ink::Grey,
        _ => Ink::White,
    });
    m.ink(Ink::Sky);
    // The porthole, and a fin on each side.
    for out in [0.055, 0.08] {
        m.hoop([0.0, 0.38, 0.205], [out, 0.0, 0.0], [0.0, out, 0.0], 14);
    }
    m.ink(Ink::Red);
    for n in 0..4 {
        let turn = (n as f32 + 0.5) / 4.0;
        let at = |(out, y): (f32, f32)| ring(turn, out, y);
        m.closed(&[(0.2, -0.28), (0.44, -0.72), (0.44, -1.0), (0.15, -0.64)].map(at));
        m.path(&[(0.17, -0.46), (0.44, -0.86)].map(at));
    }
    m.fitted()
}

fn spaceship() -> Drawing {
    let mut m = Model::of(Ink::Silver);
    m.hull(
        &[
            (1.0, -0.02, 0.02, 0.015),
            (0.78, 0.0, 0.07, 0.04),
            (0.5, 0.02, 0.12, 0.075),
            (0.2, 0.04, 0.18, 0.11),
            (-0.15, 0.05, 0.23, 0.14),
            (-0.5, 0.05, 0.22, 0.13),
            (-0.8, 0.04, 0.15, 0.09),
        ],
        8,
    );
    m.ink(Ink::Sky);
    // The canopy.
    m.path(&[
        [0.0, 0.09, 0.52],
        [0.0, 0.18, 0.36],
        [0.0, 0.21, 0.18],
        [0.0, 0.18, -0.1],
    ]);
    let from = m.0.len();
    m.path(&[
        [0.0, 0.09, 0.52],
        [0.06, 0.13, 0.36],
        [0.08, 0.15, 0.18],
        [0.0, 0.18, -0.1],
    ]);
    m.path(&[[0.0, 0.18, 0.36], [0.06, 0.13, 0.36]]);
    m.path(&[[0.0, 0.21, 0.18], [0.08, 0.15, 0.18]]);
    m.ink(Ink::Sea);
    // A wing: its top and its underside, with ribs.
    let wing = |t: f32, back: f32, y: f32| -> Point {
        let front = 0.28 - 0.72 * t;
        let rear = -0.62 - 0.16 * t;
        [
            0.2 + 0.72 * t,
            y * (1.0 - 0.8 * t) - 0.12 * t,
            front + (rear - front) * back,
        ]
    };
    for y in [0.05, 0.0] {
        m.closed(&[
            wing(0.0, 0.0, y),
            wing(1.0, 0.0, y),
            wing(1.0, 1.0, y),
            wing(0.0, 1.0, y),
        ]);
    }
    for t in [0.25, 0.5, 0.75] {
        m.path(&[wing(t, 0.0, 0.05), wing(t, 1.0, 0.05)]);
    }
    m.path(&[wing(0.0, 0.5, 0.05), wing(1.0, 0.5, 0.05)]);
    m.ink(Ink::Red);
    // The upright at its tip, with a gun under it.
    m.closed(&[
        [0.92, -0.26, -0.5],
        [0.92, -0.12, -0.36],
        [0.95, 0.16, -0.72],
        [0.95, 0.16, -0.88],
        [0.92, -0.26, -0.8],
    ]);
    m.ink(Ink::Grey);
    m.rod(
        ([0.92, -0.12, -0.36], 0.022),
        ([0.92, -0.12, 0.2], 0.014),
        6,
    );
    // An engine.
    let engine = [(-0.35, 0.05), (-0.45, 0.1), (-0.75, 0.11), (-0.95, 0.08)];
    let at = |(z, out): (f32, f32)| -> Vec<Point> {
        (0..10)
            .map(|n| {
                let (sin, cos) = (n as f32 / 10.0 * TAU).sin_cos();
                [0.3 + out * cos, 0.08 + out * sin, z]
            })
            .collect()
    };
    m.loft(&engine.map(at));
    m.ink(Ink::Orange);
    m.hoop([0.3, 0.08, -0.95], [0.045, 0.0, 0.0], [0.0, 0.045, 0.0], 10);
    m.mirror(from);
    m.ink(Ink::Red);
    // The fin along its back.
    m.closed(&[
        [0.0, 0.18, -0.25],
        [0.0, 0.42, -0.72],
        [0.0, 0.42, -0.86],
        [0.0, 0.12, -0.8],
    ]);
    m.fitted()
}

fn satellite() -> Drawing {
    let mut m = Model::of(Ink::Gold);
    m.boxed([0.0, 0.0, 0.0], [0.14, 0.22, 0.14]);
    for y in [-0.08, 0.08] {
        m.closed(&[
            [-0.14, y, -0.14],
            [0.14, y, -0.14],
            [0.14, y, 0.14],
            [-0.14, y, 0.14],
        ]);
    }
    m.ink(Ink::Silver);
    let from = m.0.len();
    // A wing of cells, leaning a little.
    let at = |x: f32, y: f32| [x, y * 0.94, y * 0.34];
    m.path(&[[0.14, 0.0, 0.0], [0.26, 0.0, 0.0]]);
    m.path(&[[0.26, 0.0, 0.0], at(0.32, 0.2)]);
    m.path(&[[0.26, 0.0, 0.0], at(0.32, -0.2)]);
    m.ink(Ink::Blue);
    for n in 0..=6 {
        let x = 0.32 + n as f32 * 0.113;
        m.path(&[at(x, -0.22), at(x, 0.22)]);
    }
    for y in [-0.22, -0.073, 0.073, 0.22] {
        m.path(&[at(0.32, y), at(0.998, y)]);
    }
    m.mirror(from);
    m.ink(Ink::White);
    // The dish, open to the front and upwards.
    let dish = |out: f32, t: f32| -> Point {
        let (sin, cos) = (t * TAU).sin_cos();
        let deep = 0.2 + out * out * 1.6;
        [
            out * cos,
            0.36 + out * sin * 0.86 + deep * 0.3,
            deep * 0.86 - out * sin * 0.5,
        ]
    };
    m.path(&[[0.0, 0.22, 0.05], dish(0.0, 0.0)]);
    for out in [0.1, 0.19, 0.27] {
        m.0.push(curve(24, |t| dish(out, t)));
    }
    for n in 0..8 {
        m.0.push(curve(4, |t| dish(t * 0.27, n as f32 / 8.0)));
    }
    m.ink(Ink::Silver);
    let feed = [0.0, 0.49, 0.42];
    m.joint(feed, 0.025);
    for n in 0..3 {
        m.path(&[dish(0.27, n as f32 / 3.0 + 0.25), feed]);
    }
    m.ink(Ink::Grey);
    // Its engine, and two whips.
    m.lathe(&[(-0.22, 0.05), (-0.34, 0.1)], 8, 14);
    m.path(&[[0.08, -0.22, 0.08], [0.2, -0.5, 0.22]]);
    m.path(&[[-0.08, -0.22, 0.08], [-0.2, -0.5, 0.22]]);
    m.fitted()
}

fn ufo() -> Drawing {
    let mut m = Model::of(Ink::Silver);
    m.lathe(
        &[
            (-0.2, 0.16),
            (-0.17, 0.36),
            (-0.09, 0.7),
            (0.0, 1.0),
            (0.04, 0.98),
            (0.1, 0.72),
            (0.15, 0.42),
        ],
        24,
        48,
    );
    m.ink(Ink::Sky);
    m.lathe(
        &[
            (0.15, 0.4),
            (0.27, 0.37),
            (0.38, 0.28),
            (0.45, 0.15),
            (0.47, 0.0),
        ],
        12,
        32,
    );
    m.ink(Ink::Yellow);
    // Lights round the rim.
    for n in 0..12 {
        let turn = (n as f32 + 0.5) / 12.0;
        let [x, y, z] = ring(turn, 0.84, 0.075);
        let (sin, cos) = (turn * TAU).sin_cos();
        m.hoop(
            [x, y, z],
            [-0.05 * sin, 0.0, 0.05 * cos],
            [0.05 * cos, -0.012, 0.05 * sin],
            8,
        );
    }
    m.ink(Ink::Grey);
    for n in 0..3 {
        let turn = n as f32 / 3.0 + 0.25;
        m.path(&[ring(turn, 0.36, -0.17), ring(turn, 0.52, -0.42)]);
        m.path(&[ring(turn, 0.6, -0.115), ring(turn, 0.52, -0.42)]);
        let foot = ring(turn, 0.52, -0.42);
        m.hoop(foot, [0.07, 0.0, 0.0], [0.0, 0.0, 0.07], 10);
    }
    m.fitted()
}

fn jet() -> Drawing {
    let mut m = Model::of(Ink::Silver);
    m.hull(
        &[
            (1.0, -0.02, 0.004, 0.004),
            (0.86, -0.01, 0.035, 0.03),
            (0.65, 0.0, 0.065, 0.06),
            (0.4, 0.01, 0.09, 0.085),
            (0.1, 0.01, 0.13, 0.085),
            (-0.25, 0.01, 0.16, 0.08),
            (-0.6, 0.01, 0.15, 0.075),
            (-0.8, 0.01, 0.12, 0.06),
        ],
        10,
    );
    m.ink(Ink::Sky);
    m.path(&[
        [0.0, 0.055, 0.66],
        [0.0, 0.13, 0.5],
        [0.0, 0.15, 0.36],
        [0.0, 0.095, 0.1],
    ]);
    m.ink(Ink::Grey);
    m.path(&[[0.0, -0.02, 1.0], [0.0, -0.02, 1.12]]);
    let from = m.0.len();
    m.ink(Ink::Sky);
    m.path(&[
        [0.0, 0.055, 0.66],
        [0.045, 0.08, 0.5],
        [0.05, 0.09, 0.36],
        [0.0, 0.095, 0.1],
    ]);
    m.path(&[[0.0, 0.13, 0.5], [0.045, 0.08, 0.5]]);
    m.path(&[[0.0, 0.15, 0.36], [0.05, 0.09, 0.36]]);
    m.ink(Ink::Grey);
    // The wing, its flap and its rib; a missile at its tip.
    m.closed(&[
        [0.09, 0.02, 0.42],
        [0.16, 0.02, 0.18],
        [0.74, -0.01, -0.36],
        [0.74, -0.01, -0.5],
        [0.16, 0.02, -0.5],
    ]);
    m.path(&[[0.16, 0.02, -0.38], [0.74, -0.01, -0.43]]);
    m.path(&[[0.42, 0.005, -0.06], [0.42, 0.005, -0.5]]);
    m.path(&[[0.16, 0.02, 0.0], [0.62, 0.0, -0.4]]);
    m.ink(Ink::White);
    m.rod(
        ([0.75, -0.01, -0.12], 0.015),
        ([0.75, -0.01, -0.56], 0.015),
        6,
    );
    m.ink(Ink::Dark);
    // The intake.
    m.closed(&[
        [0.09, -0.06, 0.32],
        [0.17, -0.06, 0.28],
        [0.17, 0.03, 0.24],
        [0.09, 0.03, 0.28],
    ]);
    m.path(&[[0.17, -0.06, 0.28], [0.17, -0.05, -0.4]]);
    m.ink(Ink::Grey);
    // The tail and the tailplane.
    m.closed(&[
        [0.12, 0.07, -0.42],
        [0.21, 0.36, -0.76],
        [0.21, 0.36, -0.9],
        [0.12, 0.07, -0.76],
    ]);
    m.path(&[[0.12, 0.07, -0.68], [0.21, 0.36, -0.86]]);
    m.closed(&[
        [0.14, 0.0, -0.62],
        [0.42, -0.01, -0.86],
        [0.42, -0.01, -0.98],
        [0.13, 0.0, -0.86],
    ]);
    m.ink(Ink::Orange);
    // The nozzle.
    for (z, out) in [(-0.8, 0.06), (-0.88, 0.055), (-0.95, 0.04)] {
        m.hoop([0.065, 0.01, z], [out, 0.0, 0.0], [0.0, out, 0.0], 12);
    }
    for n in 0..6 {
        let (sin, cos) = (n as f32 / 6.0 * TAU).sin_cos();
        m.path(&[
            [0.065 + 0.06 * cos, 0.01 + 0.06 * sin, -0.8],
            [0.065 + 0.04 * cos, 0.01 + 0.04 * sin, -0.95],
        ]);
    }
    m.mirror(from);
    m.fitted()
}

/// A tower whose floors turn as they rise.
fn building() -> Drawing {
    const FLOORS: usize = 22;
    let mut m = Model::of(Ink::Sky);
    let corner = |floor: f32, n: usize| -> Point {
        let up = floor / FLOORS as f32;
        let out = 0.42 - 0.13 * up;
        // Two points a corner, so it is a cut-off square.
        let turn = (n / 2) as f32 / 4.0 + if n % 2 == 0 { -0.085 } else { 0.085 };
        ring(turn + up * 0.27, out, up * 1.7 - 0.8)
    };
    let floors: Vec<Vec<Point>> = (0..=FLOORS)
        .map(|floor| (0..8).map(|n| corner(floor as f32, n)).collect())
        .collect();
    m.loft(&floors);
    m.ink(Ink::Silver);
    // The crown and its mast.
    let top = 0.9;
    let roof: Vec<Point> = (0..8).map(|n| corner(FLOORS as f32, n)).collect();
    for &[x, y, z] in &roof {
        m.path(&[[x, y, z], [x * 0.35, top + 0.09, z * 0.35]]);
    }
    m.closed(
        &roof
            .iter()
            .map(|&[x, _, z]| [x * 0.35, top + 0.09, z * 0.35])
            .collect::<Vec<_>>(),
    );
    m.ink(Ink::Red);
    m.path(&[[0.0, top + 0.09, 0.0], [0.0, top + 0.32, 0.0]]);
    m.ink(Ink::Stone);
    // What it stands on.
    m.boxed([0.0, -0.87, 0.0], [0.5, 0.07, 0.5]);
    m.boxed([0.0, -0.95, 0.0], [0.62, 0.01, 0.62]);
    for n in 0..5 {
        let x = -0.4 + n as f32 * 0.2;
        for z in [-0.5, 0.5] {
            m.path(&[[x, -0.94, z], [x, -0.8, z]]);
            m.path(&[[z, -0.94, x], [z, -0.8, x]]);
        }
    }
    m.fitted()
}

fn skyline() -> Drawing {
    /// How high the tower on each plot is; 0 is a park.
    const HIGH: [[f32; 5]; 5] = [
        [0.3, 0.55, 0.4, 0.7, 0.25],
        [0.5, 0.95, 0.65, 0.35, 0.6],
        [0.75, 0.45, 1.35, 0.85, 0.3],
        [0.35, 0.8, 0.5, 1.05, 0.55],
        [0.2, 0.4, 0.7, 0.0, 0.35],
    ];
    let mut m = Model::of(Ink::Grey);
    for (row, plots) in HIGH.iter().enumerate() {
        for (column, &high) in plots.iter().enumerate() {
            let (x, z) = (column as f32 * 0.36 - 0.72, row as f32 * 0.36 - 0.72);
            if high == 0.0 {
                m.ink(Ink::Leaf);
                m.hoop([x, 0.0, z], [0.12, 0.0, 0.0], [0.0, 0.0, 0.12], 14);
                continue;
            }
            let w = 0.12 - 0.02 * ((row + 2 * column) % 3) as f32;
            m.ink([Ink::Sky, Ink::Silver, Ink::Sand, Ink::Teal][(row * 2 + column) % 4]);
            m.boxed([x, high / 2.0, z], [w, high / 2.0, w]);
            // Its floors, and on the highest a step and a mast.
            let floors = (high / 0.15) as usize;
            for n in 1..floors {
                let y = high * n as f32 / floors as f32;
                m.closed(&[
                    [x - w, y, z - w],
                    [x + w, y, z - w],
                    [x + w, y, z + w],
                    [x - w, y, z + w],
                ]);
            }
            if high > 0.9 {
                m.boxed([x, high + 0.06, z], [w * 0.6, 0.06, w * 0.6]);
                m.ink(Ink::Red);
                m.path(&[[x, high + 0.12, z], [x, high + 0.34, z]]);
            }
        }
    }
    m.ink(Ink::Grey);
    let edge = 0.92;
    m.closed(&[
        [-edge, 0.0, -edge],
        [edge, 0.0, -edge],
        [edge, 0.0, edge],
        [-edge, 0.0, edge],
    ]);
    for n in 0..4 {
        let at = n as f32 * 0.36 - 0.54;
        m.path(&[[at, 0.0, -edge], [at, 0.0, edge]]);
        m.path(&[[-edge, 0.0, at], [edge, 0.0, at]]);
    }
    m.fitted()
}

fn bridge() -> Drawing {
    const WIDE: f32 = 0.11;
    const TOWER: f32 = 0.52;
    const TOP: f32 = 0.42;
    let mut m = Model::of(Ink::Grey);
    let from = m.0.len();
    // One side: the road and the truss under it.
    let z = WIDE;
    m.path(&[[-1.0, 0.0, z], [1.0, 0.0, z]]);
    m.path(&[[-1.0, -0.07, z], [1.0, -0.07, z]]);
    m.path(
        &(0..=40)
            .map(|n| {
                [
                    n as f32 / 20.0 - 1.0,
                    if n % 2 == 0 { 0.0 } else { -0.07 },
                    z,
                ]
            })
            .collect::<Vec<_>>(),
    );
    m.ink(Ink::Red);
    // The cable: it sags between the towers and runs down to the ends.
    let cable = |x: f32| {
        let off = x.abs();
        if off <= TOWER {
            0.05 + (TOP - 0.05) * (off / TOWER).powi(2)
        } else {
            TOP * (1.0 - (off - TOWER) / (1.0 - TOWER)).powf(1.25)
        }
    };
    m.0.push(curve(40, |t| [t * 2.0 - 1.0, cable(t * 2.0 - 1.0), z]));
    for n in 1..32 {
        let x = n as f32 / 16.0 - 1.0;
        m.path(&[[x, 0.0, z], [x, cable(x), z]]);
    }
    for x in [-TOWER, TOWER] {
        for off in [-0.03, 0.03] {
            m.path(&[[x + off, -0.4, z + 0.02], [x + off * 0.6, TOP + 0.03, z]]);
        }
    }
    m.across(from, 2);
    m.ink(Ink::Grey);
    // What joins the two sides.
    for n in 0..=20 {
        let x = n as f32 / 10.0 - 1.0;
        m.path(&[[x, 0.0, -WIDE], [x, 0.0, WIDE]]);
    }
    for x in [-TOWER, TOWER] {
        m.ink(Ink::Red);
        for y in [TOP + 0.03, 0.28, 0.14, -0.2] {
            m.path(&[[x, y, -WIDE], [x, y, WIDE]]);
        }
        for (low, high) in [(0.14, 0.28), (0.28, TOP + 0.03), (-0.2, -0.07)] {
            m.path(&[[x, low, -WIDE], [x, high, WIDE]]);
            m.path(&[[x, low, WIDE], [x, high, -WIDE]]);
        }
        m.ink(Ink::Stone);
        m.boxed([x, -0.43, 0.0], [0.09, 0.03, 0.18]);
    }
    m.fitted()
}

fn radio_tower() -> Drawing {
    /// How high each stage starts, and how far out its legs are.
    const STAGES: [(f32, f32); 10] = [
        (-1.0, 0.36),
        (-0.72, 0.28),
        (-0.48, 0.22),
        (-0.27, 0.175),
        (-0.08, 0.14),
        (0.09, 0.115),
        (0.24, 0.095),
        (0.38, 0.08),
        (0.5, 0.07),
        (0.6, 0.06),
    ];
    let mut m = Model::of(Ink::White);
    let leg = |(y, out): (f32, f32), n: usize| ring(n as f32 / 4.0 + 0.125, out, y);
    m.loft(&STAGES.map(|stage| (0..4).map(|n| leg(stage, n)).collect()));
    for pair in STAGES.windows(2) {
        for n in 0..4 {
            m.path(&[leg(pair[0], n), leg(pair[1], n + 1)]);
            m.path(&[leg(pair[0], n + 1), leg(pair[1], n)]);
        }
    }
    // Red and white in turn, as an aircraft has to see it.
    m.shade(0, |[_, y, _]| {
        let below = STAGES.iter().filter(|stage| stage.0 <= y).count();
        if below % 2 == 1 { Ink::Red } else { Ink::White }
    });
    m.ink(Ink::Grey);
    // Two platforms, the dishes on them, and the mast with its rods.
    for (y, out) in [(0.09, 0.2), (0.5, 0.14)] {
        m.0.push(curve(20, |t| ring(t, out, y)));
        m.0.push(curve(20, |t| ring(t, out, y + 0.05)));
        for n in 0..8 {
            let turn = n as f32 / 8.0;
            m.path(&[ring(turn, out, y), ring(turn, out, y + 0.05)]);
        }
    }
    m.ink(Ink::White);
    for (turn, y, out) in [(0.1, 0.2, 0.08), (0.45, 0.17, 0.065), (0.78, 0.24, 0.075)] {
        let (sin, cos) = (turn * TAU).sin_cos();
        let at = |far: f32| [far * cos, y, far * sin];
        let across = |out: f32| [-out * sin, 0.0, out * cos];
        m.hoop(at(0.24), across(out), [0.0, out, 0.0], 16);
        m.hoop(at(0.2), across(out * 0.6), [0.0, out * 0.6, 0.0], 12);
        for n in 0..6 {
            let (up, side) = (n as f32 / 6.0 * TAU).sin_cos();
            let [x, _, z] = at(0.24);
            m.path(&[
                [x - out * side * sin, y + out * up, z + out * side * cos],
                at(0.17),
            ]);
        }
        m.path(&[at(0.17), at(0.1)]);
    }
    m.ink(Ink::Red);
    m.path(&[[0.0, 0.6, 0.0], [0.0, 1.0, 0.0]]);
    for (y, out) in [(0.7, 0.09), (0.78, 0.07), (0.86, 0.05)] {
        m.path(&[[-out, y, 0.0], [out, y, 0.0]]);
        m.path(&[[0.0, y, -out], [0.0, y, out]]);
    }
    m.fitted()
}

fn wind_turbine() -> Drawing {
    const HUB: f32 = 0.3;
    let mut m = Model::of(Ink::White);
    m.lathe(
        &[
            (-1.0, 0.06),
            (-0.7, 0.054),
            (-0.4, 0.048),
            (-0.1, 0.042),
            (HUB - 0.05, 0.034),
        ],
        8,
        16,
    );
    m.ink(Ink::Leaf);
    for out in [0.16, 0.26] {
        m.0.push(curve(28, |t| ring(t, out, -1.0)));
    }
    m.ink(Ink::White);
    m.hull(
        &[
            (0.12, HUB, 0.045, 0.045),
            (0.04, HUB, 0.055, 0.055),
            (-0.18, HUB, 0.055, 0.055),
            (-0.28, HUB, 0.035, 0.04),
        ],
        8,
    );
    m.hull(
        &[
            (0.21, HUB, 0.01, 0.01),
            (0.18, HUB, 0.035, 0.035),
            (0.13, HUB, 0.045, 0.045),
        ],
        8,
    );
    let blades = m.0.len();
    for n in 0..3 {
        // Along the blade and across it, leaning out of the turning plane.
        let (cos, sin) = (n as f32 / 3.0 * TAU).sin_cos();
        let at = |along: f32, across: f32| -> Point {
            [
                sin * across + cos * along,
                HUB + sin * along - cos * across,
                0.155 + across * 0.5,
            ]
        };
        let outline = [
            (0.045, -0.015),
            (0.12, -0.03),
            (0.4, -0.02),
            (0.72, 0.0),
            (0.74, 0.012),
            (0.4, 0.05),
            (0.18, 0.085),
            (0.1, 0.045),
            (0.045, 0.015),
        ];
        m.closed(&outline.map(|(along, across)| at(along, across)));
        m.path(&[at(0.045, 0.0), at(0.73, 0.006)]);
        for along in [0.18, 0.32, 0.46, 0.6] {
            let back = 0.115 * (1.0 - along) - 0.012;
            m.path(&[at(along, -0.028 * (1.0 - along * 0.9)), at(along, back)]);
        }
    }
    m.shade(blades, |[x, y, _]| {
        if x.hypot(y - HUB) > 0.58 {
            Ink::Red
        } else {
            Ink::White
        }
    });
    m.fitted()
}

fn stadium() -> Drawing {
    let mut m = Model::of(Ink::Stone);
    let oval = |t: f32, out: f32, y: f32| -> Point {
        let [x, y, z] = ring(t, 1.0, y);
        [x * (0.44 + out), y, z * (0.3 + out)]
    };
    // The stand, the wall behind it and the roof over it, inside to out.
    let profile = [
        (0.06, 0.02),
        (0.14, 0.07),
        (0.22, 0.13),
        (0.24, 0.17),
        (0.34, 0.26),
        (0.44, 0.36),
        (0.5, 0.2),
        (0.48, 0.0),
    ];
    for (out, y) in profile {
        m.ink(if out > 0.45 { Ink::Stone } else { Ink::Red });
        m.0.push(curve(56, |t| oval(t, out, y)));
    }
    for n in 0..32 {
        let t = n as f32 / 32.0;
        m.ink(Ink::Red);
        m.path(&profile.map(|(out, y)| oval(t, out, y)));
        m.ink(Ink::White);
        // A rib of the roof, bowed, up to its open middle.
        m.path(
            &[(0.5, 0.2), (0.52, 0.42), (0.42, 0.5), (0.24, 0.46)].map(|(out, y)| oval(t, out, y)),
        );
    }
    m.ink(Ink::White);
    for (out, y) in [(0.52, 0.42), (0.42, 0.5), (0.24, 0.46)] {
        m.0.push(curve(56, |t| oval(t, out, y)));
    }
    m.ink(Ink::Leaf);
    // The pitch.
    let (w, d) = (0.32, 0.2);
    m.closed(&[[-w, 0.0, -d], [w, 0.0, -d], [w, 0.0, d], [-w, 0.0, d]]);
    m.ink(Ink::White);
    m.path(&[[0.0, 0.0, -d], [0.0, 0.0, d]]);
    m.hoop([0.0; 3], [0.07, 0.0, 0.0], [0.0, 0.0, 0.07], 16);
    let from = m.0.len();
    m.path(&[
        [w, 0.0, -0.1],
        [w - 0.09, 0.0, -0.1],
        [w - 0.09, 0.0, 0.1],
        [w, 0.0, 0.1],
    ]);
    m.mirror(from);
    m.fitted()
}

/// The skin of a head: its cross-sections from the top down, each a height,
/// half its width, how far back it goes, how far forward its broad front is,
/// and how far a ridge down its middle (a nose, lips, a chin) stands out of
/// that and how wide the ridge is.
struct Head(&'static [[f32; 6]]);

impl Head {
    fn section(&self, y: f32) -> [f32; 6] {
        let rows = self.0;
        let below = rows
            .iter()
            .position(|row| row[0] <= y)
            .unwrap_or(rows.len() - 1);
        let (a, b) = (rows[below.saturating_sub(1)], rows[below]);
        let t = if a[0] > b[0] {
            ((a[0] - y) / (a[0] - b[0])).clamp(0.0, 1.0)
        } else {
            0.0
        };
        std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
    }

    /// The point at height `y`, `turn` radians from the front.
    fn at(&self, y: f32, turn: f32) -> Point {
        let [_, w, back, front, ridge, wide] = self.section(y);
        let (sin, cos) = turn.sin_cos();
        let x = w * sin;
        let z = if cos >= 0.0 {
            front * cos.powf(0.8) + ridge * (-(x / wide.max(1e-3)).powi(2)).exp()
        } else {
            back * cos
        };
        [x, y, z]
    }

    /// The point of the front at `x` and `y`, a little in front of the skin.
    fn front(&self, x: f32, y: f32) -> Point {
        let w = self.section(y)[1].max(1e-3);
        let [x, y, z] = self.at(y, (x / w).clamp(-1.0, 1.0).asin());
        [x, y, z + 0.012]
    }

    /// Its outline at each of `heights`, and lines down it.
    fn draw(&self, m: &mut Model, heights: &[f32], down: usize) {
        for &y in heights {
            m.0.push(curve(44, |t| self.at(y, t * TAU)));
        }
        for n in 0..down {
            let turn = n as f32 / down as f32 * TAU;
            m.0.push(self.0.iter().map(|row| self.at(row[0], turn)).collect());
        }
    }

    /// The bridge of the nose and its foot, on both sides, from the brow at
    /// `top` to `tip`, `wide` across at its foot.
    fn nose(&self, m: &mut Model, top: f32, tip: f32, wide: f32) {
        let from = m.0.len();
        m.path(&[
            self.front(wide * 0.75, top),
            self.front(wide * 0.45, top - 0.12),
            self.front(wide * 0.5, (top + tip) / 2.0 - 0.04),
            self.front(wide * 0.75, tip + 0.06),
            self.front(wide, tip + 0.01),
            self.front(wide * 0.9, tip - 0.05),
            self.front(wide * 0.45, tip - 0.035),
            self.front(0.0, tip - 0.06),
        ]);
        m.mirror(from);
    }

    /// A closed line on its front through `points`, on both sides.
    fn pair(&self, m: &mut Model, points: &[(f32, f32)]) {
        let from = m.0.len();
        m.closed(
            &points
                .iter()
                .map(|&(x, y)| self.front(x, y))
                .collect::<Vec<_>>(),
        );
        m.mirror(from);
    }

    /// An almond on its front: its middle, half its size, and how far its
    /// outer end is lifted; on both sides.
    fn almond(&self, m: &mut Model, (x, y): (f32, f32), (w, h): (f32, f32), lift: f32) {
        let points: Vec<(f32, f32)> = (0..18)
            .map(|n| {
                let (sin, cos) = (n as f32 / 18.0 * TAU).sin_cos();
                let up = sin * h * (1.0 - 0.35 * cos * cos);
                (x + w * cos, y + up + lift * cos)
            })
            .collect();
        self.pair(m, &points);
    }
}

/// What a man's and a woman's head differ in.
struct Person {
    skin: Head,
    eye: (f32, f32),
    brow: f32,
    /// Half the mouth's width, and how full its lips are.
    mouth: (f32, f32),
    neck: f32,
    shoulders: f32,
    long_hair: bool,
}

const MAN: Person = Person {
    skin: Head(&[
        [1.0, 0.02, 0.02, 0.02, 0.0, 0.1],
        [0.96, 0.26, 0.4, 0.28, 0.0, 0.1],
        [0.86, 0.44, 0.64, 0.48, 0.0, 0.1],
        [0.7, 0.57, 0.79, 0.61, 0.0, 0.1],
        [0.5, 0.64, 0.87, 0.68, 0.0, 0.1],
        [0.3, 0.66, 0.88, 0.71, 0.0, 0.1],
        [0.17, 0.66, 0.86, 0.72, 0.03, 0.2],
        [0.06, 0.65, 0.82, 0.66, 0.04, 0.09],
        [-0.06, 0.64, 0.77, 0.66, 0.1, 0.09],
        [-0.18, 0.62, 0.7, 0.66, 0.19, 0.1],
        [-0.27, 0.6, 0.64, 0.65, 0.25, 0.12],
        [-0.33, 0.59, 0.58, 0.65, 0.12, 0.13],
        [-0.4, 0.57, 0.52, 0.65, 0.08, 0.16],
        [-0.47, 0.55, 0.46, 0.65, 0.12, 0.17],
        [-0.53, 0.53, 0.42, 0.65, 0.08, 0.17],
        [-0.6, 0.51, 0.38, 0.64, 0.1, 0.15],
        [-0.7, 0.47, 0.32, 0.62, 0.05, 0.17],
        [-0.82, 0.4, 0.26, 0.58, 0.13, 0.19],
        [-0.92, 0.31, 0.2, 0.52, 0.13, 0.19],
        [-0.98, 0.2, 0.14, 0.42, 0.06, 0.19],
    ]),
    eye: (0.12, 0.045),
    brow: 0.17,
    mouth: (0.2, 0.05),
    neck: 0.37,
    shoulders: 1.0,
    long_hair: false,
};

const WOMAN: Person = Person {
    skin: Head(&[
        [1.0, 0.02, 0.02, 0.02, 0.0, 0.1],
        [0.96, 0.25, 0.4, 0.27, 0.0, 0.1],
        [0.86, 0.43, 0.63, 0.47, 0.0, 0.1],
        [0.7, 0.55, 0.77, 0.6, 0.0, 0.1],
        [0.5, 0.61, 0.83, 0.67, 0.0, 0.1],
        [0.3, 0.625, 0.84, 0.7, 0.0, 0.1],
        [0.17, 0.62, 0.81, 0.69, 0.01, 0.2],
        [0.06, 0.61, 0.77, 0.65, 0.03, 0.08],
        [-0.06, 0.6, 0.72, 0.65, 0.07, 0.075],
        [-0.18, 0.585, 0.65, 0.65, 0.14, 0.08],
        [-0.25, 0.57, 0.6, 0.65, 0.2, 0.095],
        [-0.31, 0.55, 0.55, 0.64, 0.09, 0.11],
        [-0.38, 0.52, 0.5, 0.63, 0.07, 0.14],
        [-0.46, 0.49, 0.45, 0.63, 0.14, 0.15],
        [-0.52, 0.465, 0.41, 0.63, 0.09, 0.15],
        [-0.59, 0.44, 0.36, 0.62, 0.13, 0.14],
        [-0.69, 0.39, 0.3, 0.6, 0.05, 0.14],
        [-0.8, 0.31, 0.24, 0.56, 0.1, 0.14],
        [-0.89, 0.22, 0.18, 0.5, 0.1, 0.14],
        [-0.95, 0.13, 0.12, 0.4, 0.05, 0.14],
    ]),
    eye: (0.13, 0.06),
    brow: 0.19,
    mouth: (0.17, 0.075),
    neck: 0.28,
    shoulders: 0.82,
    long_hair: true,
};

fn human(person: &Person) -> Drawing {
    let mut m = Model::of(Ink::Skin);
    let skin = &person.skin;
    // Fewer lines over the skull than over the face, where they show it.
    let heights = if person.long_hair {
        &[0.4, -0.38, -0.8][..]
    } else {
        &[0.4, -0.4, -0.82][..]
    };
    skin.draw(&mut m, heights, 10);
    m.ink(Ink::White);
    // The eyes, what looks out of them, and the brows.
    let eye = (0.26, 0.02);
    skin.almond(&mut m, eye, person.eye, 0.012);
    m.ink(Ink::Brown);
    let round: Vec<(f32, f32)> = (0..10)
        .map(|n| {
            let (sin, cos) = (n as f32 / 10.0 * TAU).sin_cos();
            (eye.0 + 0.042 * cos, eye.1 + 0.042 * sin)
        })
        .collect();
    skin.pair(&mut m, &round);
    let thick = if person.long_hair { 0.018 } else { 0.04 };
    let y = person.brow;
    skin.pair(
        &mut m,
        &[
            (0.11, y - 0.02),
            (0.26, y + 0.03),
            (0.41, y - 0.03),
            (0.26, y + 0.03 - thick),
        ],
    );
    m.ink(Ink::Rose);
    // The mouth: the lips' outline and the line between them.
    let (w, full) = person.mouth;
    let y = -0.53;
    let lips = [
        (-w, y),
        (-w * 0.45, y + full * 0.9),
        (-w * 0.15, y + full * 1.15),
        (0.0, y + full * 0.9),
        (w * 0.15, y + full * 1.15),
        (w * 0.45, y + full * 0.9),
        (w, y),
        (w * 0.5, y - full),
        (0.0, y - full * 1.35),
        (-w * 0.5, y - full),
    ];
    m.closed(&lips.map(|(x, y)| skin.front(x, y)));
    m.0.push(curve(8, |t| skin.front((t * 2.0 - 1.0) * w, y)));
    m.ink(Ink::Skin);
    if person.long_hair {
        skin.nose(&mut m, 0.14, -0.25, 0.1);
    } else {
        skin.nose(&mut m, 0.13, -0.27, 0.135);
    }
    // The neck and the shoulders.
    let neck = person.neck;
    let wide = person.shoulders;
    let hoops = [
        (-0.82, neck, neck, -0.2),
        (-0.95, neck * 0.96, neck * 0.98, -0.18),
        (-1.2, neck * 1.06, neck, -0.2),
        (-1.34, neck * 1.7, neck * 1.1, -0.22),
        (-1.46, wide * 0.86, neck * 1.25, -0.22),
        (-1.62, wide, neck * 1.4, -0.22),
    ];
    let hoops: Vec<Vec<Point>> = hoops
        .iter()
        .map(|&(y, w, d, z)| {
            (0..24)
                .map(|n| {
                    let (sin, cos) = (n as f32 / 24.0 * TAU).sin_cos();
                    [w * sin, y, z + d * cos]
                })
                .collect()
        })
        .collect();
    let body = m.0.len();
    for hoop in &hoops {
        m.closed(hoop);
    }
    for n in (0..24).step_by(3) {
        m.0.push(hoops.iter().map(|hoop| hoop[n]).collect());
    }
    let shirt = if person.long_hair {
        Ink::Teal
    } else {
        Ink::Sea
    };
    m.shade(body, |[_, y, _]| if y < -1.25 { shirt } else { Ink::Skin });
    m.ink(Ink::Brown);
    let from = m.0.len();
    if person.long_hair {
        // Strands from the parting over the head and down to the shoulders.
        for n in 0..11 {
            let turn = 0.62 + n as f32 / 10.0 * (PI - 0.62);
            let mut strand: Vec<Point> = [1.0, 0.96, 0.86, 0.7, 0.5, 0.3]
                .map(|y| {
                    let [x, y, z] = skin.at(y, turn);
                    [x * 1.1, y * 1.05 + 0.02, z * 1.08]
                })
                .to_vec();
            let (sin, cos) = turn.sin_cos();
            strand.extend((1..=10).map(|step| {
                let t = step as f32 / 10.0;
                let wave = (t * 7.0 + n as f32 * 0.35).sin() * 0.035;
                let out = 0.72 + 0.06 * t + wave;
                let z = if cos > 0.0 { cos * 0.6 } else { cos * 0.95 };
                [sin * out, 0.33 - t * 1.6, z * (1.0 - 0.12 * t) + wave]
            }));
            m.0.push(strand);
        }
    } else {
        // Short hair: from the brow's edge over the head to the neck.
        for n in 0..6 {
            let x = 0.04 + n as f32 * 0.095;
            let line = curve(20, |t| {
                // From the hairline up over the crown and down the back.
                let turn = t * 2.75 + 0.62;
                let (y, z) = turn.sin_cos();
                let (y, z) = (y.max(-0.4), z);
                let side = (1.0 - (x / 0.7_f32).powi(2)).sqrt();
                let deep = if z > 0.0 { 0.76 } else { 0.94 };
                [
                    x * (1.08 - 0.12 * t),
                    0.18 + y * 0.9 * side,
                    z * deep * side,
                ]
            });
            m.0.push(line);
        }
        let hairline = [
            (0.0, 0.66),
            (0.2, 0.68),
            (0.4, 0.6),
            (0.52, 0.42),
            (0.6, 0.2),
            (0.62, -0.05),
        ];
        m.path(&hairline.map(|(x, y)| skin.front(x, y)));
        m.ink(Ink::Skin);
        // The ear.
        for out in [1.0, 0.6] {
            m.0.push(curve(14, |t| {
                let (sin, cos) = (t * TAU).sin_cos();
                [
                    0.68 + 0.05 * out - 0.03 * cos,
                    -0.06 + 0.2 * out * sin,
                    -0.12 + 0.1 * out * cos - 0.04 * sin,
                ]
            }));
        }
    }
    m.mirror(from);
    m.fitted()
}

fn alien() -> Drawing {
    let mut m = Model::of(Ink::Leaf);
    let skin = Head(&[
        [1.0, 0.02, 0.02, 0.02, 0.0, 0.1],
        [0.96, 0.3, 0.38, 0.3, 0.0, 0.1],
        [0.86, 0.52, 0.62, 0.5, 0.0, 0.1],
        [0.7, 0.68, 0.78, 0.63, 0.0, 0.1],
        [0.5, 0.76, 0.84, 0.69, 0.0, 0.1],
        [0.3, 0.76, 0.8, 0.69, 0.0, 0.1],
        [0.1, 0.7, 0.7, 0.66, 0.0, 0.1],
        [-0.1, 0.61, 0.56, 0.62, 0.01, 0.1],
        [-0.3, 0.49, 0.42, 0.57, 0.03, 0.1],
        [-0.5, 0.36, 0.28, 0.51, 0.03, 0.1],
        [-0.7, 0.23, 0.17, 0.44, 0.02, 0.1],
        [-0.85, 0.13, 0.1, 0.36, 0.01, 0.1],
        [-0.92, 0.04, 0.04, 0.28, 0.0, 0.1],
    ]);
    skin.draw(&mut m, &[0.86, 0.6, -0.3, -0.62], 10);
    // Large eyes, lifted at their outer ends, with a glint in each.
    for part in [1.0, 0.85, 0.7, 0.55, 0.4] {
        m.ink(if part > 0.5 { Ink::Dark } else { Ink::White });
        let size = (0.25 * part, 0.19 * part);
        skin.almond(&mut m, (0.33, 0.08), size, 0.17 * part);
    }
    m.ink(Ink::Forest);
    skin.pair(&mut m, &[(0.03, -0.32), (0.045, -0.28), (0.05, -0.33)]);
    m.0.push(curve(8, |t| {
        let x = t * 2.0 - 1.0;
        skin.front(x * 0.12, -0.56 + 0.015 * x * x)
    }));
    m.ink(Ink::Leaf);
    m.loft(
        &[
            (-0.82, 0.1, 0.11),
            (-0.95, 0.1, 0.11),
            (-1.2, 0.12, 0.12),
            (-1.32, 0.3, 0.17),
            (-1.42, 0.56, 0.22),
            (-1.6, 0.66, 0.25),
        ]
        .map(|(y, w, d)| {
            (0..12)
                .map(|n| {
                    let (sin, cos) = (n as f32 / 12.0 * TAU).sin_cos();
                    [w * sin, y, d * cos - 0.02]
                })
                .collect()
        }),
    );
    m.fitted()
}

/// An outline with its corners cut off, level at `y`.
fn slab(y: f32, w: f32, d: f32, z: f32) -> Vec<Point> {
    let c = w.min(d) * 0.35;
    [
        (w - c, d),
        (w, d - c),
        (w, c - d),
        (w - c, -d),
        (c - w, -d),
        (-w, c - d),
        (-w, d - c),
        (c - w, d),
    ]
    .map(|(x, deep)| [x, y, z + deep])
    .to_vec()
}

fn robot() -> Drawing {
    let mut m = Model::of(Ink::Silver);
    m.loft(&[
        slab(-0.55, 0.42, 0.4, 0.0),
        slab(-0.42, 0.56, 0.5, 0.0),
        slab(0.2, 0.6, 0.54, 0.0),
        slab(0.48, 0.54, 0.48, 0.0),
        slab(0.6, 0.34, 0.3, 0.0),
    ]);
    m.ink(Ink::Dark);
    // The visor and the eyes in it.
    let front = |x: f32, y: f32| {
        [
            x,
            y,
            0.5 + 0.04 * ((y + 0.42) / 0.62).clamp(0.0, 1.0) + 0.02,
        ]
    };
    m.closed(
        &[
            (-0.42, 0.24),
            (0.42, 0.24),
            (0.46, 0.14),
            (0.42, -0.02),
            (-0.42, -0.02),
            (-0.46, 0.14),
        ]
        .map(|(x, y)| front(x, y)),
    );
    // The grille.
    m.closed(
        &[(-0.24, -0.18), (0.24, -0.18), (0.2, -0.36), (-0.2, -0.36)].map(|(x, y)| front(x, y)),
    );
    for n in 0..5 {
        let x = -0.14 + n as f32 * 0.07;
        m.path(&[front(x, -0.18), front(x, -0.36)]);
    }
    let from = m.0.len();
    m.ink(Ink::Sky);
    for out in [0.09, 0.055, 0.02] {
        m.hoop(front(0.21, 0.11), [out, 0.0, 0.0], [0.0, out, 0.0], 14);
    }
    m.ink(Ink::Silver);
    m.closed(&[
        [0.34, 0.36, 0.52],
        [0.18, 0.36, 0.52],
        [0.18, 0.4, 0.5],
        [0.34, 0.4, 0.5],
    ]);
    m.ink(Ink::Orange);
    // The ear and its aerial.
    for (x, out) in [(0.6, 0.18), (0.68, 0.18), (0.72, 0.1)] {
        m.hoop([x, 0.05, 0.0], [0.0, out, 0.0], [0.0, 0.0, out], 18);
    }
    for n in 0..8 {
        let (sin, cos) = (n as f32 / 8.0 * TAU).sin_cos();
        m.path(&[
            [0.6, 0.05 + 0.18 * sin, 0.18 * cos],
            [0.68, 0.05 + 0.18 * sin, 0.18 * cos],
            [0.72, 0.05 + 0.1 * sin, 0.1 * cos],
        ]);
    }
    m.ink(Ink::Grey);
    m.path(&[[0.7, 0.14, 0.0], [0.74, 0.7, -0.05]]);
    m.ink(Ink::Red);
    m.joint([0.74, 0.73, -0.05], 0.03);
    m.mirror(from);
    m.ink(Ink::Yellow);
    // The light on top, the neck, and the collar.
    m.lathe(
        &[(0.6, 0.14), (0.66, 0.14), (0.74, 0.1), (0.78, 0.0)],
        8,
        16,
    );
    m.ink(Ink::Grey);
    m.lathe(
        &[
            (-0.55, 0.24),
            (-0.61, 0.28),
            (-0.67, 0.24),
            (-0.73, 0.28),
            (-0.79, 0.24),
            (-0.85, 0.28),
        ],
        10,
        20,
    );
    m.ink(Ink::Silver);
    m.loft(&[
        slab(-0.85, 0.5, 0.32, 0.0),
        slab(-1.0, 0.82, 0.42, 0.0),
        slab(-1.12, 0.86, 0.44, 0.0),
    ]);
    m.fitted()
}

fn skull() -> Drawing {
    let mut m = Model::of(Ink::Bone);
    let skin = Head(&[
        [1.0, 0.02, 0.02, 0.02, 0.0, 0.1],
        [0.96, 0.27, 0.42, 0.29, 0.0, 0.1],
        [0.86, 0.46, 0.67, 0.49, 0.0, 0.1],
        [0.7, 0.59, 0.82, 0.61, 0.0, 0.1],
        [0.5, 0.65, 0.89, 0.67, 0.0, 0.1],
        [0.3, 0.655, 0.88, 0.69, 0.0, 0.1],
        [0.17, 0.62, 0.84, 0.7, 0.02, 0.3],
        [0.02, 0.58, 0.77, 0.63, 0.04, 0.1],
        [-0.12, 0.61, 0.64, 0.62, 0.05, 0.1],
        [-0.24, 0.58, 0.46, 0.62, 0.0, 0.1],
        [-0.34, 0.44, 0.28, 0.62, 0.02, 0.2],
        [-0.46, 0.37, 0.2, 0.62, 0.04, 0.25],
    ]);
    skin.draw(&mut m, &[0.86, 0.7, 0.5, 0.3, 0.17, -0.24, -0.34], 18);
    m.ink(Ink::Brown);
    // The sockets: the rim and two steps into the dark.
    for (part, deep) in [(1.0, 0.0), (0.78, 0.09), (0.5, 0.16)] {
        let from = m.0.len();
        m.closed(
            &[
                (-0.17, 0.02),
                (-0.14, 0.12),
                (0.0, 0.15),
                (0.14, 0.11),
                (0.18, 0.0),
                (0.13, -0.12),
                (0.0, -0.15),
                (-0.12, -0.1),
            ]
            .map(|(x, y)| {
                let [x, y, z] = skin.front(0.27 + x * part, 0.0 + y * part);
                [x, y, z - deep]
            }),
        );
        m.mirror(from);
    }
    // The nose.
    for (part, deep) in [(1.0, 0.0), (0.6, 0.08)] {
        m.closed(
            &[
                (0.0, 0.0),
                (0.055, -0.08),
                (0.1, -0.2),
                (0.05, -0.23),
                (0.0, -0.19),
                (-0.05, -0.23),
                (-0.1, -0.2),
                (-0.055, -0.08),
            ]
            .map(|(x, y)| {
                let [x, y, z] = skin.front(x * part, -0.07 + y * part);
                [x, y, z - deep]
            }),
        );
    }
    let from = m.0.len();
    m.ink(Ink::Bone);
    // The cheekbone, back to the ear.
    m.closed(&[
        [0.5, -0.16, 0.38],
        [0.64, -0.1, 0.12],
        [0.63, -0.08, -0.14],
        [0.63, -0.15, -0.14],
        [0.63, -0.18, 0.12],
        [0.5, -0.26, 0.36],
    ]);
    // The jaw: up to its joint, along its edge and to the chin.
    m.closed(&[
        [0.57, -0.14, -0.1],
        [0.52, -0.62, 0.02],
        [0.38, -0.82, 0.32],
        [0.15, -0.92, 0.6],
        [0.0, -0.93, 0.63],
        [0.0, -0.64, 0.66],
        [0.2, -0.64, 0.6],
        [0.36, -0.6, 0.36],
        [0.48, -0.42, 0.14],
        [0.5, -0.2, 0.06],
    ]);
    m.path(&[
        [0.0, -0.78, 0.67],
        [0.18, -0.77, 0.61],
        [0.37, -0.71, 0.34],
        [0.5, -0.5, 0.08],
    ]);
    m.path(&[[0.2, -0.64, 0.6], [0.15, -0.92, 0.6]]);
    m.path(&[[0.36, -0.6, 0.36], [0.38, -0.82, 0.32]]);
    m.mirror(from);
    m.ink(Ink::White);
    // The teeth: three level lines, and one between each two.
    let bite = |t: f32, y: f32| -> Point {
        let (sin, cos) = (t * 1.25).sin_cos();
        [0.34 * sin, y, 0.28 + 0.38 * cos]
    };
    for y in [-0.45, -0.545, -0.64] {
        m.0.push(curve(16, |t| bite(t * 2.0 - 1.0, y)));
    }
    for n in 0..=10 {
        let t = n as f32 / 5.0 - 1.0;
        m.path(&[bite(t, -0.45), bite(t, -0.64)]);
    }
    m.fitted()
}

/// A suit a person would stand in: plates, joints and the pistons between.
fn exoskeleton() -> Drawing {
    let mut m = Model::of(Ink::Yellow);
    // The helmet, its visor and the crest.
    m.loft(&[
        slab(0.68, 0.07, 0.08, 0.02),
        slab(0.74, 0.1, 0.12, 0.02),
        slab(0.86, 0.11, 0.13, 0.01),
        slab(0.94, 0.07, 0.09, 0.0),
    ]);
    m.ink(Ink::Sky);
    m.closed(&[
        [-0.08, 0.86, 0.15],
        [0.08, 0.86, 0.15],
        [0.06, 0.8, 0.155],
        [-0.06, 0.8, 0.155],
    ]);
    m.ink(Ink::Yellow);
    // The trunk.
    m.loft(&[
        slab(0.62, 0.15, 0.1, 0.0),
        slab(0.54, 0.26, 0.17, 0.0),
        slab(0.36, 0.24, 0.17, 0.0),
        slab(0.2, 0.14, 0.11, 0.0),
        slab(0.1, 0.13, 0.1, 0.0),
        slab(0.02, 0.18, 0.12, 0.0),
        slab(-0.08, 0.13, 0.1, 0.0),
    ]);
    m.ink(Ink::Sky);
    // The light in its chest.
    for out in [0.065, 0.04] {
        m.hoop([0.0, 0.44, 0.185], [out, 0.0, 0.0], [0.0, out, 0.0], 14);
    }
    m.ink(Ink::Grey);
    m.path(&[[0.0, 0.62, 0.1], [0.0, 0.505, 0.18]]);
    m.path(&[[0.0, 0.375, 0.18], [0.0, 0.2, 0.11]]);
    let from = m.0.len();
    m.ink(Ink::Grey);
    // The pack on its back, and its jet.
    m.boxed([0.11, 0.42, -0.25], [0.085, 0.15, 0.07]);
    m.rod(([0.11, 0.27, -0.25], 0.04), ([0.11, 0.18, -0.27], 0.07), 8);
    m.ink(Ink::Yellow);
    // The arm.
    m.loft(
        &[
            slab(0.63, 0.06, 0.07, 0.0),
            slab(0.58, 0.1, 0.12, 0.0),
            slab(0.46, 0.09, 0.11, 0.0),
        ]
        .map(|plate| plate.iter().map(|&[x, y, z]| [x + 0.36, y, z]).collect()),
    );
    m.ink(Ink::Grey);
    m.rod(([0.37, 0.46, 0.0], 0.05), ([0.42, 0.24, -0.02], 0.045), 6);
    m.joint([0.43, 0.2, -0.02], 0.055);
    m.ink(Ink::Yellow);
    m.rod(([0.44, 0.17, 0.0], 0.06), ([0.47, -0.08, 0.12], 0.075), 8);
    m.ink(Ink::Silver);
    m.path(&[[0.46, 0.44, -0.07], [0.5, 0.12, -0.05]]);
    m.path(&[[0.51, 0.2, -0.02], [0.55, -0.04, 0.09]]);
    m.ink(Ink::Dark);
    m.boxed([0.48, -0.14, 0.15], [0.045, 0.045, 0.05]);
    for x in [0.45, 0.48, 0.51] {
        m.path(&[[x, -0.18, 0.18], [x, -0.24, 0.2], [x, -0.27, 0.17]]);
    }
    m.ink(Ink::Grey);
    // The leg.
    m.joint([0.17, -0.06, 0.0], 0.075);
    m.ink(Ink::Yellow);
    m.rod(([0.18, -0.12, 0.0], 0.1), ([0.21, -0.42, 0.03], 0.075), 8);
    m.ink(Ink::Grey);
    m.joint([0.215, -0.47, 0.03], 0.06);
    m.ink(Ink::Orange);
    m.closed(&[
        [0.17, -0.42, 0.11],
        [0.26, -0.42, 0.11],
        [0.25, -0.53, 0.11],
        [0.18, -0.53, 0.11],
    ]);
    m.ink(Ink::Yellow);
    m.rod(
        ([0.22, -0.52, 0.02], 0.08),
        ([0.23, -0.84, -0.02], 0.055),
        8,
    );
    m.ink(Ink::Silver);
    m.path(&[
        [0.27, -0.06, -0.02],
        [0.31, -0.46, 0.0],
        [0.31, -0.84, -0.02],
    ]);
    m.path(&[[0.22, -0.56, -0.1], [0.23, -0.86, -0.12]]);
    m.ink(Ink::Dark);
    m.loft(
        &[
            slab(-0.86, 0.06, 0.09, 0.0),
            slab(-0.93, 0.08, 0.16, 0.05),
            slab(-0.98, 0.08, 0.17, 0.05),
        ]
        .map(|foot| foot.iter().map(|&[x, y, z]| [x + 0.235, y, z]).collect()),
    );
    m.mirror(from);
    m.fitted()
}

fn heart() -> Drawing {
    let mut m = Model::of(Ink::Red);
    let at = |round: f32, deep: f32| -> Point {
        let t = round * TAU;
        let x = 16.0 * t.sin().powi(3) / 17.0;
        let y = (13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos())
            / 17.0;
        let (z, out) = (deep * PI / 2.0).sin_cos();
        // Rounder towards its middle: the notch closes.
        [x * out, (y - 0.1) * out + 0.1, z * 0.42]
    };
    for deep in [-0.8, -0.55, -0.28, 0.0, 0.28, 0.55, 0.8] {
        m.0.push(curve(56, |t| at(t, deep)));
    }
    for n in 0..20 {
        m.0.push(curve(16, |t| at(n as f32 / 20.0, t * 2.0 - 1.0)));
    }
    m.fitted()
}

fn car() -> Drawing {
    let mut m = Model::of(Ink::Red);
    // The body along z, nose first: how high its top and its underside are,
    // and half its width.
    let body = [
        (1.0, 0.0, -0.13, 0.3),
        (0.93, 0.05, -0.17, 0.38),
        (0.7, 0.1, -0.17, 0.42),
        (0.4, 0.14, -0.17, 0.41),
        (0.0, 0.15, -0.17, 0.41),
        (-0.4, 0.18, -0.17, 0.43),
        (-0.75, 0.19, -0.16, 0.43),
        (-0.95, 0.17, -0.1, 0.39),
        (-1.0, 0.06, -0.08, 0.36),
    ];
    m.loft(&body.map(|(z, top, under, w)| {
        vec![
            [-w * 0.8, top, z],
            [0.0, top + 0.012, z],
            [w * 0.8, top, z],
            [w, (top + under) / 2.0 + 0.04, z],
            [w * 0.94, under, z],
            [-w * 0.94, under, z],
            [-w, (top + under) / 2.0 + 0.04, z],
        ]
    }));
    let cabin = m.0.len();
    // The cabin.
    m.loft(
        &[
            (0.42, 0.14, 0.33),
            (0.12, 0.32, 0.25),
            (-0.12, 0.36, 0.24),
            (-0.35, 0.33, 0.24),
            (-0.72, 0.19, 0.3),
        ]
        .map(|(z, y, w)| vec![[-w, y, z], [0.0, y + 0.01, z], [w, y, z]]),
    );
    // Its windows, before and behind.
    m.shade(cabin, |[_, _, z]| {
        if (-0.35..0.12).contains(&z) {
            Ink::Red
        } else {
            Ink::Sky
        }
    });
    let from = m.0.len();
    m.ink(Ink::Sky);
    // The side windows and the door.
    m.closed(&[
        [0.35, 0.16, 0.34],
        [0.26, 0.31, 0.1],
        [0.25, 0.32, -0.34],
        [0.34, 0.19, -0.56],
    ]);
    m.ink(Ink::Red);
    m.path(&[
        [0.25, 0.35, -0.12],
        [0.35, 0.17, -0.14],
        [0.41, 0.03, -0.14],
        [0.39, -0.14, -0.12],
    ]);
    m.path(&[[0.35, 0.15, 0.32], [0.41, 0.03, 0.34], [0.39, -0.14, 0.3]]);
    for z in [0.6, -0.6] {
        for (x, out) in [(0.44, 0.17), (0.44, 0.115), (0.3, 0.17)] {
            m.ink(if out < 0.15 { Ink::Silver } else { Ink::Dark });
            m.hoop([x, -0.13, z], [0.0, out, 0.0], [0.0, 0.0, out], 20);
        }
        m.ink(Ink::Silver);
        for n in 0..5 {
            let (sin, cos) = (n as f32 / 5.0 * TAU).sin_cos();
            m.path(&[
                [0.44, -0.13, z],
                [0.44, -0.13 + 0.115 * cos, z + 0.115 * sin],
            ]);
        }
    }
    m.ink(Ink::White);
    // The lights, the mirror and half of the spoiler.
    m.closed(&[
        [0.2, 0.05, 0.95],
        [0.34, 0.06, 0.88],
        [0.35, 0.02, 0.92],
        [0.22, 0.01, 0.98],
    ]);
    m.ink(Ink::Orange);
    m.closed(&[
        [0.16, 0.14, -0.99],
        [0.35, 0.14, -0.97],
        [0.34, 0.09, -1.0],
        [0.16, 0.09, -1.01],
    ]);
    m.ink(Ink::Red);
    m.closed(&[[0.36, 0.19, 0.24], [0.45, 0.21, 0.22], [0.45, 0.17, 0.22]]);
    m.ink(Ink::Dark);
    m.path(&[
        [0.0, 0.3, -0.86],
        [0.38, 0.3, -0.86],
        [0.38, 0.3, -1.0],
        [0.0, 0.31, -1.0],
    ]);
    m.path(&[[0.28, 0.18, -0.86], [0.28, 0.3, -0.9]]);
    m.mirror(from);
    m.fitted()
}
