//! The `scenery` element: a wireframe scene that moves, seen as from a seat
//! (docs/specs/animation.md). Everything in a scene is placed by the part
//! of its loop that has passed, and goes round a whole number of times in
//! one loop, so the loop has no seam.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use tiny_skia::{Color, LineCap, LineJoin, PathBuilder, Pixmap, Stroke, Transform};

use super::{Frame, Px, solid};
use crate::theme::Token;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Vista {
    /// A spaceship's cockpit, among meteors over a planet.
    Cockpit,
    /// A network, and somebody getting at a server through it unseen.
    Hack,
    /// A pair of tall towers being built, seen from all round.
    Tower,
    /// A war room's map of the world: a made-up exchange of missiles.
    War,
}

impl Vista {
    pub const ALL: [(&'static str, Self); 4] = [
        ("cockpit", Self::Cockpit),
        ("hack", Self::Hack),
        ("tower", Self::Tower),
        ("war", Self::War),
    ];
}

/// A scene that moves.
#[derive(Clone, Debug, PartialEq)]
pub struct Scenery {
    pub scene: Vista,
    /// 1 to 60: a loop takes 120 seconds divided by it. 0 stands still.
    pub speed: f32,
    /// The lines' thickness in DIPs.
    pub thickness: f32,
    pub color: Token,
    /// Lamps, instruments and the sun.
    pub light: Token,
}

impl Scenery {
    pub fn new(scene: Vista) -> Self {
        Self {
            scene,
            speed: 5.0,
            thickness: 1.2,
            color: Token::Accent,
            light: Token::AccentAlt,
        }
    }

    /// How long one loop takes, in milliseconds; `None` standing still.
    pub(super) fn loop_ms(&self) -> Option<u128> {
        (self.speed > 0.0).then(|| (120_000.0 / self.speed).max(1000.0) as u128)
    }

    /// Draws the scene with `part` of its loop passed (0 to 1).
    pub(super) fn paint(&self, part: f32, rect: Px, frame: &Frame<'_>, pixmap: &mut Pixmap) {
        if rect.w < 8.0 || rect.h < 8.0 {
            return;
        }
        let mut pen = Pen {
            pixmap,
            rect,
            round: None,
            path: PathBuilder::new(),
            inked: (false, 1.0, 1.0),
            colors: (frame.theme.color(self.color), frame.theme.color(self.light)),
            thick: (self.thickness * frame.scale).max(1.0),
        };
        match self.scene {
            Vista::Cockpit => cockpit(&mut pen, part),
            Vista::Hack => hack(&mut pen, part),
            Vista::Tower => tower(&mut pen, part),
            Vista::War => war(&mut pen, part),
        }
        pen.flush();
    }
}

type Point = (f32, f32);

/// Draws lines inside the element's area, many to a stroke.
struct Pen<'a> {
    pixmap: &'a mut Pixmap,
    rect: Px,
    /// A window: only what is inside this box of rounded corners is drawn.
    round: Option<(Px, f32)>,
    path: PathBuilder,
    /// In the lamps' colour, how clear, and how thick: what the lines
    /// gathered so far are drawn with.
    inked: (bool, f32, f32),
    colors: (Color, Color),
    thick: f32,
}

impl Pen<'_> {
    /// What the next lines are drawn with: `width` in thicknesses.
    fn ink(&mut self, light: bool, alpha: f32, width: f32) {
        // A few steps of clearness, so that many lines share a stroke.
        let alpha = ((alpha.clamp(0.0, 1.0) * 8.0).round() / 8.0).max(0.125);
        let inked = (light, alpha, width);
        if inked != self.inked {
            self.flush();
            self.inked = inked;
        }
    }

    fn flush(&mut self) {
        let Some(path) = std::mem::take(&mut self.path).finish() else {
            return;
        };
        let (light, alpha, width) = self.inked;
        let mut color = if light { self.colors.1 } else { self.colors.0 };
        color.set_alpha(color.alpha() * alpha);
        let stroke = Stroke {
            width: self.thick * width,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        self.pixmap
            .stroke_path(&path, &solid(color), &stroke, Transform::identity(), None);
    }

    fn inside(&self, at: Point) -> bool {
        let Some((window, radius)) = self.round else {
            return true;
        };
        let (cx, cy) = (window.x + window.w / 2.0, window.y + window.h / 2.0);
        let qx = (at.0 - cx).abs() - (window.w / 2.0 - radius);
        let qy = (at.1 - cy).abs() - (window.h / 2.0 - radius);
        qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) <= radius
    }

    fn line(&mut self, a: Point, b: Point) {
        let Some((a, b)) = clipped(a, b, self.rect) else {
            return;
        };
        if self.round.is_none() {
            self.path.move_to(a.0, a.1);
            self.path.line_to(b.0, b.1);
            return;
        }
        // Through a window: in short pieces, those inside it kept.
        let pieces = ((b.0 - a.0).hypot(b.1 - a.1) / 3.0).ceil().max(1.0) as usize;
        let at = |n: usize| {
            let t = n as f32 / pieces as f32;
            (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
        };
        let mut drawing = false;
        for n in 0..pieces {
            let (from, to) = (at(n), at(n + 1));
            let middle = ((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0);
            if self.inside(middle) {
                if !drawing {
                    self.path.move_to(from.0, from.1);
                }
                self.path.line_to(to.0, to.1);
                drawing = true;
            } else {
                drawing = false;
            }
        }
    }

    fn poly(&mut self, points: &[Point], closed: bool) {
        for pair in points.windows(2) {
            self.line(pair[0], pair[1]);
        }
        if let (true, Some(first), Some(last)) = (closed, points.first(), points.last()) {
            self.line(*last, *first);
        }
    }

    /// Part of an oval round `c`, from `from` to `to` in turns, clockwise
    /// from the right.
    fn ring(&mut self, c: Point, (rx, ry): Point, (from, to): Point) {
        let steps = ((rx.max(ry) * (to - from).abs() * TAU / 4.0).ceil() as usize).clamp(6, 96);
        let at = |n: usize| {
            let a = (from + (to - from) * n as f32 / steps as f32) * TAU;
            (c.0 + rx * a.cos(), c.1 + ry * a.sin())
        };
        for n in 0..steps {
            self.line(at(n), at(n + 1));
        }
    }

    /// A place in the area, by parts of its width and height.
    fn at(&self, u: f32, v: f32) -> Point {
        (self.rect.x + u * self.rect.w, self.rect.y + v * self.rect.h)
    }

    /// Lines through places given by parts of the area.
    fn trace(&mut self, parts: &[Point], closed: bool) {
        let points: Vec<Point> = parts.iter().map(|(u, v)| self.at(*u, *v)).collect();
        self.poly(&points, closed);
    }
}

/// The part of the line from `a` to `b` that is inside `rect`.
fn clipped(a: Point, b: Point, rect: Px) -> Option<(Point, Point)> {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let (mut from, mut to) = (0.0f32, 1.0f32);
    let edges = [
        (-dx, a.0 - rect.x),
        (dx, rect.x + rect.w - a.0),
        (-dy, a.1 - rect.y),
        (dy, rect.y + rect.h - a.1),
    ];
    for (p, q) in edges {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else if p < 0.0 {
            from = from.max(q / p);
        } else {
            to = to.min(q / p);
        }
    }
    (from <= to).then_some((
        (a.0 + dx * from, a.1 + dy * from),
        (a.0 + dx * to, a.1 + dy * to),
    ))
}

/// The part of `x` after its whole number.
fn fr(x: f32) -> f32 {
    x - x.floor()
}

/// A wave that goes round once as `x` goes from 0 to 1.
fn wave(x: f32) -> f32 {
    (x * TAU).sin()
}

/// A number from 0 to 1 that is always the same for `n` and `salt`: where
/// a scene's things are, and how large.
fn rnd(n: usize, salt: u32) -> f32 {
    let mut x = (n as u32).wrapping_mul(0x9E37_79B1) ^ salt.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    x = x.wrapping_mul(0x297A_2D39);
    x ^= x >> 15;
    (x & 0x00FF_FFFF) as f32 / 16_777_216.0
}

/// The twelve edges of a box between two corners, each seen through `see`.
fn boxed(pen: &mut Pen<'_>, see: &dyn Fn(f32, f32, f32) -> Point, x: Point, y: Point, z: Point) {
    let corner = |n: usize| {
        see(
            if n & 1 == 0 { x.0 } else { x.1 },
            if n & 2 == 0 { y.0 } else { y.1 },
            if n & 4 == 0 { z.0 } else { z.1 },
        )
    };
    for n in 0..8usize {
        for bit in [1usize, 2, 4] {
            if n & bit == 0 {
                pen.line(corner(n), corner(n | bit));
            }
        }
    }
}

fn cockpit(pen: &mut Pen<'_>, p: f32) {
    let r = pen.rect;
    let (w, h) = (r.w, r.h);
    let m = w.min(h);
    // The ship rolls and sways: what is outside turns about its middle.
    let roll = 0.10 * wave(p);
    let c = (
        r.x + w * (0.5 + 0.05 * wave(p * 2.0)),
        r.y + h * (0.42 + 0.03 * wave(p * 3.0 + 0.25)),
    );
    let (sin, cos) = roll.sin_cos();
    let out = move |x: f32, y: f32| (c.0 + x * cos - y * sin, c.1 + x * sin + y * cos);
    let far = w.hypot(h) * 0.75;
    // The planet: its top is seen under the middle.
    let big = w * 0.95;
    let below = h * 0.16 + big;
    let on_planet = |x: f32, y: f32| x.hypot(y - below) < big;
    // Stars come out of the middle, faster as they near.
    for level in 0..4usize {
        pen.ink(false, 0.4 + 0.2 * level as f32, 1.0);
        for n in 0..80usize {
            let z = fr(rnd(n, 2) + p * (2.0 + (n % 2) as f32));
            if ((z * 4.0) as usize).min(3) != level {
                continue;
            }
            let a = rnd(n, 1) * TAU;
            let d = far * (0.04 + z * z);
            let (x, y) = (a.cos() * d, a.sin() * d);
            if on_planet(x, y) {
                continue;
            }
            let tail = d * (1.0 - 0.10 * z);
            pen.line(out(x, y), out(a.cos() * tail, a.sin() * tail));
        }
    }
    // A place on the planet, which is tipped towards the ship and turns
    // once a loop; `None` on its far side.
    let tip: f32 = 0.55;
    let turn = p * TAU;
    let ground = |lat: f32, lon: f32, high: f32| -> Option<Point> {
        let (x, y, z) = (lat.cos() * lon.sin(), lat.sin(), lat.cos() * lon.cos());
        let up = y * tip.cos() + z * tip.sin();
        let near = z * tip.cos() - y * tip.sin();
        (near > 0.0).then(|| out(big * high * x, below - big * high * up))
    };
    let curve = |pen: &mut Pen<'_>, points: &mut dyn Iterator<Item = Option<Point>>| {
        let mut last = None;
        for point in points {
            if let (Some(a), Some(b)) = (last, point) {
                pen.line(a, b);
            }
            last = point;
        }
    };
    pen.ink(false, 0.45, 0.8);
    for k in 0..18usize {
        let lon = k as f32 / 18.0 * TAU + turn;
        curve(
            pen,
            &mut (0..=14usize).map(|n| ground(n as f32 / 14.0 * FRAC_PI_2, lon, 1.0)),
        );
    }
    for j in 1..7usize {
        let lat = j as f32 / 7.0 * FRAC_PI_2;
        curve(
            pen,
            &mut (0..=48usize).map(|n| ground(lat, n as f32 / 48.0 * TAU, 1.0)),
        );
    }
    pen.ink(false, 1.0, 1.2);
    let middle = out(0.0, below);
    pen.ring(middle, (big, big), (0.5, 1.0));
    // Its terrain: craters, and ranges that stand up from it.
    pen.ink(false, 0.8, 1.0);
    for n in 0..12usize {
        let (lat, lon) = (0.45 + rnd(n, 21) * 0.95, rnd(n, 22) * TAU + turn);
        let wide = 0.025 + 0.05 * rnd(n, 23);
        curve(
            pen,
            &mut (0..=10usize).map(|k| {
                let a = k as f32 / 10.0 * TAU;
                ground(lat + wide * a.sin(), lon + wide * a.cos() / lat.cos(), 1.0)
            }),
        );
    }
    for n in 0..9usize {
        let (lat, lon) = (0.5 + rnd(n, 31) * 0.8, rnd(n, 32) * TAU + turn);
        curve(
            pen,
            &mut (0..=10usize).map(|k| {
                let peak = if k % 2 == 1 {
                    0.015 + 0.035 * rnd(n * 16 + k, 33)
                } else {
                    0.0
                };
                ground(lat, lon + k as f32 * 0.03, 1.0 + peak)
            }),
        );
    }
    // Meteors of every size pass on the left and on the right, tumbling.
    for n in 0..11usize {
        let z = fr(rnd(n, 3) + p * (1.0 + (n % 2) as f32));
        let side = if n % 2 == 0 { PI } else { 0.0 };
        let a = side + (rnd(n, 4) - 0.5) * 1.5;
        let d = far * (0.06 + z.powf(1.8));
        let size = m * (0.02 + 0.09 * rnd(n, 5)) * (0.25 + z * z * 2.0);
        let (x, y) = (a.cos() * d, a.sin() * d * 0.75 - m * 0.08);
        let spin = TAU * (p * (1 + n % 3) as f32 + rnd(n, 7));
        let rock: Vec<Point> = (0..8usize)
            .map(|k| {
                let reach = size * (0.65 + 0.5 * rnd(n * 8 + k, 6));
                let b = k as f32 / 8.0 * TAU + spin;
                out(x + reach * b.cos(), y + reach * b.sin())
            })
            .collect();
        pen.ink(false, 0.35 + 0.65 * z, 1.0);
        pen.poly(&rock, true);
        pen.line(rock[0], rock[3]);
        pen.line(rock[3], rock[6]);
    }
    // The canopy and the panel under it stay still.
    pen.ink(false, 1.0, 2.0);
    pen.trace(
        &[
            (0.0, 0.86),
            (0.14, 0.06),
            (0.5, 0.0),
            (0.86, 0.06),
            (1.0, 0.86),
        ],
        false,
    );
    pen.trace(&[(0.0, 0.86), (0.3, 0.8), (0.7, 0.8), (1.0, 0.86)], false);
    pen.ink(false, 0.7, 1.0);
    pen.trace(&[(0.14, 0.06), (0.3, 0.8)], false);
    pen.trace(&[(0.86, 0.06), (0.7, 0.8)], false);
    for (u, v) in [(0.12, 0.9), (0.26, 0.88), (0.68, 0.88), (0.82, 0.9)] {
        pen.trace(
            &[(u, v), (u + 0.08, v), (u + 0.08, v + 0.07), (u, v + 0.07)],
            true,
        );
    }
    // Lit: the sight, its ladder, and the scanner.
    pen.ink(true, 1.0, 1.0);
    let sight = pen.at(0.5, 0.42);
    let ring = m * 0.05;
    pen.ring(sight, (ring, ring), (0.0, 1.0));
    for (dx, dy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
        pen.line(
            (sight.0 + dx * ring * 1.3, sight.1 + dy * ring * 1.3),
            (sight.0 + dx * ring * 2.0, sight.1 + dy * ring * 2.0),
        );
    }
    pen.ink(true, 0.6, 1.0);
    for step in [-2.0f32, -1.0, 1.0, 2.0] {
        let y = step * m * 0.11;
        for side in [-1.0f32, 1.0] {
            pen.line(out(side * m * 0.10, y), out(side * m * 0.18, y));
        }
    }
    let scanner = pen.at(0.5, 0.91);
    let reach = (h * 0.07).min(w * 0.07);
    pen.ring(scanner, (reach, reach), (0.0, 1.0));
    let sweep = p * 6.0 * TAU;
    pen.line(
        scanner,
        (
            scanner.0 + reach * sweep.cos(),
            scanner.1 + reach * sweep.sin(),
        ),
    );
}

/// The levels of one tower of the pair being built, after the KLCC
/// towers: from which height it is how far out, of a star of sixteen
/// points. Above the last it is the pinnacle.
const STOREYS: [(f32, f32); 5] = [
    (0.0, 0.15),
    (1.08, 0.128),
    (1.32, 0.104),
    (1.5, 0.076),
    (1.6, 0.05),
];
/// Where a tower's body ends and its pinnacle begins, and where the
/// pinnacle's mast ends.
const ROOF: f32 = 1.68;
const TOP: f32 = 2.02;
/// How deep the piles go.
const DEEP: f32 = 0.14;
/// How far each tower stands from the middle.
const APART: f32 = 0.28;
/// The part of the loop at which the pair is finished, and at which it is
/// taken down again for the next loop.
const BUILT: f32 = 0.82;
const CLEARED: f32 = 0.94;

type Point3 = [f32; 3];

/// Every line of the finished pair of towers, each given to `line`: the
/// piles and the slab they stand on, the two towers with their floors,
/// their pinnacles, the round annexes behind them and the bridge between.
fn towers(line: &mut dyn FnMut(Point3, Point3)) {
    let star: [(f32, f32); 16] = std::array::from_fn(|n| {
        let (sin, cos) = (n as f32 / 16.0 * TAU).sin_cos();
        let out = if n % 2 == 0 { 1.0 } else { 0.84 };
        (cos * out, sin * out)
    });
    // The slab.
    let (sx, sz) = (0.56, 0.34);
    for y in [-0.03, 0.03] {
        let corners = [[-sx, y, -sz], [sx, y, -sz], [sx, y, sz], [-sx, y, sz]];
        for n in 0..4 {
            line(corners[n], corners[(n + 1) % 4]);
        }
    }
    for (x, z) in [(-sx, -sz), (sx, -sz), (sx, sz), (-sx, sz)] {
        line([x, -0.03, z], [x, 0.03, z]);
    }
    for side in [-1.0f32, 1.0] {
        let x = side * APART;
        // Eight piles under it.
        for n in 0..8 {
            let (u, v) = star[n * 2];
            let at = [x + u * 0.1, 0.0, v * 0.1];
            line([at[0], -DEEP, at[2]], [at[0], -0.03, at[2]]);
        }
        let mut ring = |y: f32, out: f32, points: usize| {
            let step = 16 / points;
            for n in 0..points {
                let (a, b) = (star[n * step], star[(n + 1) * step % 16]);
                line([x + a.0 * out, y, a.1 * out], [x + b.0 * out, y, b.1 * out]);
            }
        };
        // The body: a floor every so often, and where it steps in both
        // the wider and the narrower one.
        for (n, &(from, out)) in STOREYS.iter().enumerate() {
            let to = STOREYS.get(n + 1).map_or(ROOF, |next| next.0);
            let floors = ((to - from) / 0.06).round().max(1.0) as usize;
            for floor in 0..=floors {
                ring(from + (to - from) * floor as f32 / floors as f32, out, 16);
            }
        }
        // The pinnacle: a cone, a ball and a mast.
        for (y, out) in [(ROOF, 0.034), (1.74, 0.024), (1.8, 0.014)] {
            ring(y, out, 8);
        }
        ring(1.83, 0.024, 8);
        for (n, &(from, out)) in STOREYS.iter().enumerate() {
            let to = STOREYS.get(n + 1).map_or(ROOF, |next| next.0);
            for (u, v) in star {
                line([x + u * out, from, v * out], [x + u * out, to, v * out]);
            }
        }
        for n in 0..8 {
            let (u, v) = star[n * 2];
            line(
                [x + u * 0.034, ROOF, v * 0.034],
                [x + u * 0.014, 1.8, v * 0.014],
            );
        }
        line([x, 1.8, 0.0], [x, TOP, 0.0]);
        // The round annexe behind it.
        let (ax, az, out) = (side * (APART + 0.05), -0.2, 0.075);
        for n in 0..8 {
            let (a, b) = (star[n * 2], star[(n + 1) * 2 % 16]);
            for y in [0.24, 0.48, 0.72] {
                line(
                    [ax + a.0 * out, y, az + a.1 * out],
                    [ax + b.0 * out, y, az + b.1 * out],
                );
            }
            line(
                [ax + a.0 * out, 0.03, az + a.1 * out],
                [ax + a.0 * out, 0.72, az + a.1 * out],
            );
        }
        // A leg of the bridge, leaning in.
        for z in [-0.02, 0.02] {
            line([side * 0.135, 0.5, z], [side * 0.008, 0.72, z]);
        }
    }
    // The bridge of two decks.
    for z in [-0.025, 0.025] {
        for y in [0.72, 0.755, 0.79] {
            line([-0.14, y, z], [0.14, y, z]);
        }
        for n in 0..=6 {
            let x = n as f32 * 0.046 - 0.138;
            line([x, 0.72, z], [x, 0.79, z]);
        }
    }
}

/// How far out a tower's body is at the height `y`.
fn storey(y: f32) -> f32 {
    let at = STOREYS.iter().rev().find(|(from, _)| y >= *from);
    at.map_or(STOREYS[0].1, |(_, out)| *out)
}

/// A pair of towers going up, from the piles to the masts, seen from a
/// place that goes round them twice while they rise and draws back as
/// they grow; finished, they stand lit for a while and are taken down.
fn tower(pen: &mut Pen<'_>, p: f32) {
    // Its loop is counted from the finished pair: that is what stands
    // when nothing moves.
    let p = fr(p + (BUILT + CLEARED) / 2.0);
    let r = pen.rect;
    let whole = TOP + DEEP;
    // How high it stands: what is above is not built yet.
    let done = if p < BUILT {
        p / BUILT
    } else if p < CLEARED {
        1.0
    } else {
        1.0 - (p - CLEARED) / (1.0 - CLEARED)
    };
    let cap = -DEEP + whole * done;
    let building = p < BUILT;
    // The eye: round the pair twice, a little above, looking at what is
    // being built, nearer while it is low.
    // Turned so that the finished pair is seen side by side when still.
    let (sin, cos) = ((p * 2.0 + 0.31) * TAU).sin_cos();
    let (tilt_sin, tilt_cos) = 0.24f32.sin_cos();
    let look = 0.35 + 0.6 * done;
    let far = 4.2;
    let size = r.h.min(r.w * 0.8) * (0.74 - 0.34 * done);
    let middle = (r.x + r.w * 0.54, r.y + r.h * 0.56);
    let turned = |[x, y, z]: Point3| -> Point3 {
        let (x, z) = (x * cos - z * sin, x * sin + z * cos);
        let y = y - look;
        [x, y * tilt_cos - z * tilt_sin, y * tilt_sin + z * tilt_cos]
    };
    let see = |at: Point3| -> Point {
        let [x, y, z] = turned(at);
        let scale = size * far / (far + z);
        (middle.0 + x * scale, middle.1 - y * scale)
    };
    // The site: a grid on the ground, and the pit's edge.
    pen.ink(false, 0.25, 0.8);
    for n in -3..=3 {
        let at = n as f32 * 0.3;
        pen.line(see([at, 0.0, -0.9]), see([at, 0.0, 0.9]));
        pen.line(see([-0.9, 0.0, at]), see([0.9, 0.0, at]));
    }
    // What is built, the far side fainter than the near one.
    for near in [false, true] {
        pen.ink(
            false,
            if near { 0.875 } else { 0.375 },
            if near { 1.0 } else { 0.8 },
        );
        towers(&mut |a, b| {
            let (a, b) = if a[1] <= b[1] { (a, b) } else { (b, a) };
            if a[1] > cap {
                return;
            }
            // Cut where the building has got to.
            let b = if b[1] > cap {
                let t = (cap - a[1]) / (b[1] - a[1]);
                [a[0] + (b[0] - a[0]) * t, cap, a[2] + (b[2] - a[2]) * t]
            } else {
                b
            };
            // Nearer than the axis of the tower it belongs to.
            let axis = if a[0] + b[0] < 0.0 { -APART } else { APART };
            let depth = (turned(a)[2] + turned(b)[2]) / 2.0 - turned([axis, a[1], 0.0])[2];
            if (depth < 0.0) == near {
                pen.line(see(a), see(b));
            }
        });
    }
    let top = cap.clamp(0.0, ROOF);
    for (n, side) in [-1.0f32, 1.0].into_iter().enumerate() {
        let x = side * APART;
        if building && cap > 0.03 && cap < ROOF {
            // The floor being made, lit.
            let out = storey(top);
            pen.ink(true, 1.0, 1.2);
            for k in 0..16 {
                let at = |k: usize| {
                    let (v, u) = (k as f32 / 16.0 * TAU).sin_cos();
                    let out = if k % 2 == 0 { out } else { out * 0.84 };
                    see([x + u * out, top, v * out])
                };
                pen.line(at(k), at(k + 1));
            }
            // A crane on it, its jib going round three times, a load
            // hanging from it.
            let (v, u) = ((p * 3.0 + n as f32 * 0.5) * TAU).sin_cos();
            let tip = [x + u * 0.24, top + 0.17, v * 0.24];
            let tail = [x - u * 0.08, top + 0.17, -v * 0.08];
            let hung = [x + u * 0.17, top + 0.17, v * 0.17];
            pen.ink(true, 0.875, 1.0);
            pen.line(see([x, top, 0.0]), see([x, top + 0.21, 0.0]));
            pen.line(see(tail), see(tip));
            pen.line(see([x, top + 0.21, 0.0]), see(tip));
            pen.line(see([x, top + 0.21, 0.0]), see(tail));
            let swing = 0.5 + 0.5 * wave(p * 9.0 + n as f32 * 0.3);
            pen.line(see(hung), see([hung[0], top + 0.03 + 0.1 * swing, hung[2]]));
            // A hoist going up and down its outer side.
            let way = fr(p * 10.0 + n as f32 * 0.5);
            let high = top * (1.0 - (way * 2.0 - 1.0).abs());
            let at = x + side * (storey(high) + 0.02);
            boxed(
                pen,
                &|x, y, z| see([x, y, z]),
                (at, at + side * 0.03),
                (high, high + 0.04),
                (-0.015, 0.015),
            );
            pen.ink(true, 0.375, 0.8);
            pen.line(see([at, 0.03, 0.0]), see([at, top, 0.0]));
        }
        if !building && p < CLEARED {
            // Finished: a lamp blinks on each mast, and a band of light
            // climbs each tower twice.
            let lamp = see([x, TOP, 0.0]);
            if fr(p * 30.0) < 0.5 {
                pen.ink(true, 1.0, 1.2);
                let u = r.h * 0.012;
                pen.ring(lamp, (u, u), (0.0, 1.0));
            }
            let high = ROOF * fr((p - BUILT) / (CLEARED - BUILT) * 2.0);
            let out = storey(high);
            pen.ink(true, 0.75, 1.2);
            for k in 0..16 {
                let at = |k: usize| {
                    let (v, u) = (k as f32 / 16.0 * TAU).sin_cos();
                    let out = if k % 2 == 0 { out } else { out * 0.84 };
                    see([x + u * out, high, v * out])
                };
                pen.line(at(k), at(k + 1));
            }
        }
    }
    // How high it has got, on a staff at the side.
    let (foot, head) = (pen.at(0.05, 0.92), pen.at(0.05, 0.1));
    pen.ink(false, 0.5, 0.8);
    pen.line(foot, head);
    for n in 0..=10 {
        let y = foot.1 + (head.1 - foot.1) * n as f32 / 10.0;
        let long = if n % 5 == 0 { 0.02 } else { 0.01 };
        pen.line((foot.0, y), (foot.0 + r.w * long, y));
    }
    let y = foot.1 + (head.1 - foot.1) * done;
    let u = r.w * 0.012;
    pen.ink(true, 1.0, 1.2);
    pen.poly(
        &[
            (foot.0 + u * 2.2, y),
            (foot.0 + u * 3.6, y - u),
            (foot.0 + u * 3.6, y + u),
        ],
        true,
    );
}

/// The network of the intrusion: where each node is, by parts of the
/// area. The first is the intruder's own machine, the last the server it
/// is after, behind its firewall; the others relay.
const NODES: [(f32, f32); 16] = [
    (0.06, 0.50),
    (0.17, 0.24),
    (0.18, 0.74),
    (0.28, 0.48),
    (0.33, 0.14),
    (0.35, 0.84),
    (0.43, 0.34),
    (0.44, 0.66),
    (0.54, 0.12),
    (0.55, 0.50),
    (0.56, 0.88),
    (0.65, 0.30),
    (0.66, 0.70),
    (0.74, 0.14),
    (0.76, 0.50),
    (0.93, 0.50),
];

/// Which nodes have a line between them.
const LINKS: [(usize, usize); 27] = [
    (0, 1),
    (0, 2),
    (0, 3),
    (1, 3),
    (1, 4),
    (2, 3),
    (2, 5),
    (3, 6),
    (3, 7),
    (4, 6),
    (4, 8),
    (5, 7),
    (5, 10),
    (6, 8),
    (6, 9),
    (7, 9),
    (7, 10),
    (8, 11),
    (8, 13),
    (9, 11),
    (9, 12),
    (10, 12),
    (11, 13),
    (11, 14),
    (12, 14),
    (13, 14),
    (9, 14),
];

/// The way the intruder takes, node by node: never the straight one.
const ROUTE: [usize; 12] = [0, 2, 5, 7, 3, 6, 8, 13, 11, 9, 12, 14];
/// The hop of the route that is cut behind the intruder, so that who
/// follows the way back finds its end there.
const CUT: usize = 6;
/// When the first hop is made, and how long each takes, of a loop.
const HOP_FROM: f32 = 0.10;
const HOP: f32 = 0.03;
/// When the firewall is first tried, when it gives, when what is behind
/// it begins to flow, when the way back is followed, when the hop is cut,
/// and when all is as it was.
const PROBE: f32 = 0.43;
const BREACH: f32 = 0.538;
const FLOW: f32 = 0.58;
const TRACE: f32 = 0.70;
const BURN: f32 = 0.80;
const RESET: f32 = 0.93;

/// A network hung over a floor, seen from a place that goes round it, and
/// somebody getting at a server through it unseen: hop by hop by way of
/// other people's machines, through the cage round the server, out with
/// what was in it, and gone before the way back can be followed. Made
/// up, as a film shows it.
fn hack(pen: &mut Pen<'_>, p: f32) {
    let r = pen.rect;
    let live = p < RESET;
    // How much of a hop is made, and whether it has been wiped since.
    let laid = |k: usize| ((p - HOP_FROM - k as f32 * HOP) / HOP).clamp(0.0, 1.0);
    let wiped = |k: usize| k <= CUT && p >= BURN + (CUT - k) as f32 * 0.01;
    let taken = |n: usize| {
        let hop = ROUTE.iter().position(|&node| node == n);
        hop.is_some_and(|k| k > 0 && live && laid(k - 1) >= 1.0 && !wiped(k - 1))
    };
    let cut = (ROUTE[CUT], ROUTE[CUT + 1]);
    let burnt = live && p >= BURN;
    let open = live && p >= BREACH;
    let trying = (PROBE..BREACH).contains(&p);
    let flowing = (FLOW..BURN).contains(&p);

    // Where everything is: the machines hang at their own heights, the
    // server stands on the floor.
    let last = NODES.len() - 1;
    let place = |n: usize| -> Point3 {
        let high = if n == last {
            0.22
        } else {
            0.14 + 0.2 * rnd(n, 9)
        };
        [(NODES[n].0 - 0.5) * 2.5, high, (NODES[n].1 - 0.5) * 1.8]
    };
    let (home, gateway, server) = (place(0), place(ROUTE[ROUTE.len() - 1]), place(last));
    // The eye goes round once, above it all, and sways.
    let (sin, cos) = ((p + 0.06) * TAU).sin_cos();
    let (tilt_sin, tilt_cos) = (0.58 + 0.06 * wave(p * 2.0)).sin_cos();
    let far = 4.6;
    let size = (r.w * 0.27).min(r.h * 0.44);
    let middle = (r.x + r.w * 0.5, r.y + r.h * 0.6);
    let see = |[x, y, z]: Point3| -> Point {
        let (x, z) = (x * cos - z * sin, x * sin + z * cos);
        let (y, z) = (y * tilt_cos - z * tilt_sin, y * tilt_sin + z * tilt_cos);
        let scale = size * far / (far + z);
        (middle.0 + x * scale, middle.1 - y * scale)
    };
    // A line between two machines rises over the floor on its way.
    let arc = |a: Point3, b: Point3, t: f32| -> Point3 {
        let long = (b[0] - a[0]).hypot(b[2] - a[2]);
        let lift = (0.08 + 0.2 * long) * 4.0 * t * (1.0 - t);
        [
            a[0] + (b[0] - a[0]) * t,
            a[1] + (b[1] - a[1]) * t + lift,
            a[2] + (b[2] - a[2]) * t,
        ]
    };
    let span = |pen: &mut Pen<'_>, a: Point3, b: Point3, part: f32, steps: usize| {
        for n in 0..steps {
            let (from, to) = (
                part * n as f32 / steps as f32,
                part * (n + 1) as f32 / steps as f32,
            );
            pen.line(see(arc(a, b, from)), see(arc(a, b, to)));
        }
    };
    let cube = |pen: &mut Pen<'_>, c: Point3, half: f32, turn: f32| {
        let (sin, cos) = (turn * TAU).sin_cos();
        let corner = |n: usize| {
            let x = if n & 1 == 0 { -half } else { half };
            let y = if n & 2 == 0 { -half } else { half };
            let z = if n & 4 == 0 { -half } else { half };
            see([c[0] + x * cos - z * sin, c[1] + y, c[2] + x * sin + z * cos])
        };
        for n in 0..8usize {
            for bit in [1usize, 2, 4] {
                if n & bit == 0 {
                    pen.line(corner(n), corner(n | bit));
                }
            }
        }
    };
    let gem = |pen: &mut Pen<'_>, c: Point3, out: f32, turn: f32| {
        let round: [Point; 4] = std::array::from_fn(|n| {
            let (sin, cos) = ((turn + n as f32 / 4.0) * TAU).sin_cos();
            see([c[0] + cos * out, c[1], c[2] + sin * out])
        });
        let (up, down) = (
            see([c[0], c[1] + out * 1.5, c[2]]),
            see([c[0], c[1] - out * 1.5, c[2]]),
        );
        for n in 0..4 {
            pen.line(round[n], round[(n + 1) % 4]);
            pen.line(round[n], up);
            pen.line(round[n], down);
        }
    };
    // Part of a hoop lying flat round `c`, from `from` to `to` in turns.
    let hoop = |pen: &mut Pen<'_>, c: Point3, out: f32, (from, to): Point| {
        let steps = (((to - from).abs() * 28.0).ceil() as usize).max(2);
        let at = |n: usize| {
            let (sin, cos) = ((from + (to - from) * n as f32 / steps as f32) * TAU).sin_cos();
            see([c[0] + cos * out, c[1], c[2] + sin * out])
        };
        for n in 0..steps {
            pen.line(at(n), at(n + 1));
        }
    };
    let floor = |[x, _, z]: Point3| -> Point3 { [x, 0.0, z] };
    let unit = r.w.min(r.h) * 0.012;

    // The floor, and each machine's foot on it.
    pen.ink(false, 0.25, 0.8);
    for n in -5..=5 {
        let at = n as f32 * 0.3;
        pen.line(see([at, 0.0, -1.2]), see([at, 0.0, 1.2]));
    }
    for n in -4..=4 {
        let at = n as f32 * 0.3;
        pen.line(see([-1.5, 0.0, at]), see([1.5, 0.0, at]));
    }
    for n in 0..last {
        pen.line(see(place(n)), see(floor(place(n))));
        hoop(pen, floor(place(n)), 0.04, (0.0, 1.0));
    }
    // Every line of the network, and something going along each.
    pen.ink(false, 0.375, 0.8);
    for &(a, b) in &LINKS {
        if !(burnt && (a, b) == cut) {
            span(pen, place(a), place(b), 1.0, 8);
        }
    }
    pen.ink(false, 0.875, 2.0);
    for (n, &(a, b)) in LINKS.iter().enumerate() {
        if burnt && (a, b) == cut {
            continue;
        }
        let along = fr(p * (2 + n % 4) as f32 + rnd(n, 5));
        let along = if rnd(n, 6) < 0.5 { along } else { 1.0 - along };
        let c = see(arc(place(a), place(b), along));
        pen.ring(c, (unit * 0.25, unit * 0.25), (0.0, 1.0));
    }
    // The relays: a box each, turning slowly.
    pen.ink(false, 0.875, 1.0);
    for n in 1..last {
        if !taken(n) {
            cube(pen, place(n), 0.045, p * 2.0 + rnd(n, 3));
        }
    }
    // One in the intruder's hands turns fast, with a light standing on it
    // and a hoop under it.
    for n in 1..last {
        if taken(n) {
            let c = place(n);
            pen.ink(true, 1.0, 1.3);
            cube(pen, c, 0.058, p * 9.0 + rnd(n, 3));
            gem(pen, c, 0.022, -p * 9.0);
            let turn = fr(p * 6.0 + n as f32 * 0.13);
            hoop(pen, floor(c), 0.11, (turn, turn + 0.6));
            pen.ink(true, 0.375, 1.0);
            pen.line(
                see([c[0], c[1] + 0.06, c[2]]),
                see([c[0], c[1] + 0.5, c[2]]),
            );
        }
    }

    // The server: four machines one on the other, and over them what it
    // keeps, which grows small as it is taken.
    let base = floor(server);
    pen.ink(false, 1.0, 1.0);
    for n in 0..4 {
        let low = n as f32 * 0.1;
        boxed(
            pen,
            &|x, y, z| see([x, y, z]),
            (base[0] - 0.09, base[0] + 0.09),
            (low, low + 0.085),
            (base[2] - 0.09, base[2] + 0.09),
        );
    }
    let kept = if !live || p < FLOW {
        1.0
    } else {
        1.0 - ((p - FLOW) / (BURN - FLOW)).min(1.0)
    };
    pen.ink(flowing, 1.0, 1.3);
    gem(pen, [base[0], 0.62, base[2]], 0.03 + 0.07 * kept, p * 4.0);
    if flowing {
        // It is being emptied: its light goes up and down the machines.
        let high = 0.4 * fr(p * 30.0);
        hoop(pen, [base[0], high, base[2]], 0.14, (0.0, 1.0));
    }
    // The cage round it: bars that go round, and three hoops. Where it
    // gave, towards the last relay, there are none.
    let towards = (gateway[2] - base[2]).atan2(gateway[0] - base[0]) / TAU;
    let gap = |turn: f32| open && (fr(turn - towards + 0.5) - 0.5).abs() < 0.085;
    let cage = 0.34;
    let flash = trying && fr((p - PROBE) / 0.03) > 0.6;
    pen.ink(flash, 0.875, 1.0);
    for n in 0..20 {
        let turn = fr(n as f32 / 20.0 + p * 2.0);
        if gap(turn) {
            continue;
        }
        let (sin, cos) = (turn * TAU).sin_cos();
        let (x, z) = (base[0] + cos * cage, base[2] + sin * cage);
        pen.line(see([x, 0.0, z]), see([x, 0.5, z]));
    }
    for high in [0.0, 0.25, 0.5] {
        let c = [base[0], high, base[2]];
        if open {
            hoop(pen, c, cage, (towards + 0.085, towards + 0.915));
        } else {
            hoop(pen, c, cage, (0.0, 1.0));
        }
    }

    // The intruder's own machine: a stone turning over a stand.
    pen.ink(true, 1.0, 1.2);
    gem(pen, home, 0.06, p * 5.0);
    for n in 0..4 {
        let (sin, cos) = ((n as f32 / 4.0 + 0.125) * TAU).sin_cos();
        let foot = [home[0] + cos * 0.1, 0.0, home[2] + sin * 0.1];
        pen.line(see(foot), see([home[0], home[1] - 0.1, home[2]]));
    }
    // It looks round first: hoops go out over the floor.
    if (0.02..HOP_FROM).contains(&p) {
        for k in 0..3 {
            let gone = fr((p - 0.02) / (HOP_FROM - 0.02) * 2.0 + k as f32 / 3.0);
            pen.ink(true, 1.0 - gone, 0.8);
            hoop(pen, floor(home), 0.1 + gone * 1.1, (0.0, 1.0));
        }
    }

    // Who follows the way back: from the server, hop by hop, to where
    // the way was cut; there it stands, and gives up.
    let core = [base[0], 0.22, base[2]];
    let back = [
        core,
        gateway,
        place(ROUTE[10]),
        place(ROUTE[9]),
        place(ROUTE[8]),
        place(ROUTE[7]),
    ];
    let hops = (back.len() - 1) as f32;
    let traced = if p < TRACE {
        0.0
    } else if p < 0.85 {
        (p - TRACE) / (0.85 - TRACE) * hops
    } else if p < 0.88 {
        hops
    } else {
        hops * (1.0 - ((p - 0.88) / (RESET - 0.88)).min(1.0))
    };
    if traced > 0.0 {
        pen.ink(false, 1.0, 3.2);
        for (k, pair) in back.windows(2).enumerate() {
            let part = (traced - k as f32).clamp(0.0, 1.0);
            if part > 0.0 {
                span(pen, pair[0], pair[1], part, 10);
            }
        }
        // Its head: a light from above, and a sight going round on the
        // floor under it.
        let k = (traced.ceil() as usize).clamp(1, back.len() - 1);
        let head = arc(back[k - 1], back[k], traced - (k - 1) as f32);
        pen.ink(false, 1.0, 1.4);
        pen.line(see(floor(head)), see([head[0], 1.1, head[2]]));
        let turn = fr(p * 12.0);
        for quarter in 0..4 {
            let from = turn + quarter as f32 * 0.25;
            hoop(pen, floor(head), 0.16, (from, from + 0.15));
        }
        hoop(pen, floor(head), 0.07, (0.0, 1.0));
        if (0.85..0.88).contains(&p) {
            // Nothing beyond: it looks about.
            for k in 0..2 {
                let gone = fr((p - 0.85) / 0.03 * 2.0 + k as f32 / 2.0);
                pen.ink(false, 1.0 - gone, 0.8);
                hoop(pen, floor(head), 0.16 + gone * 0.5, (0.0, 1.0));
            }
        }
    }

    // The way taken, as far as it is made and not wiped.
    pen.ink(true, 1.0, 1.8);
    for k in 0..ROUTE.len() - 1 {
        let part = laid(k);
        if live && part > 0.0 && !wiped(k) {
            span(pen, place(ROUTE[k]), place(ROUTE[k + 1]), part, 12);
        }
    }
    let through = ((p - BREACH) / (FLOW - BREACH)).clamp(0.0, 1.0);
    if open && through > 0.0 {
        span(pen, gateway, core, through, 12);
    }
    // A relay just reached: a hoop goes out from under it.
    for k in 0..ROUTE.len() - 1 {
        let since = (p - HOP_FROM - (k + 1) as f32 * HOP) / HOP;
        if live && (0.0..1.0).contains(&since) {
            pen.ink(true, 1.0 - since, 1.0);
            hoop(
                pen,
                floor(place(ROUTE[k + 1])),
                0.11 + since * 0.3,
                (0.0, 1.0),
            );
        }
    }
    if burnt {
        // Where it was cut: a burst, and the ends left hanging.
        let (a, b) = (place(cut.0), place(cut.1));
        let c = see(arc(a, b, 0.5));
        let since = ((p - BURN) / 0.04).min(1.0);
        pen.ink(true, 1.0, 1.2);
        span(pen, a, b, 0.3, 4);
        span(pen, b, a, 0.3, 4);
        if since < 1.0 {
            pen.ink(true, 1.0 - since, 1.2);
            for ray in 0..10 {
                let (sin, cos) = (ray as f32 / 10.0 * TAU).sin_cos();
                let (near, out) = (unit * (1.0 + since * 5.0), unit * (2.5 + since * 9.0));
                pen.line(
                    (c.0 + cos * near, c.1 + sin * near),
                    (c.0 + cos * out, c.1 + sin * out),
                );
            }
        }
    }
    // The cage tried three times, and the fourth goes through.
    if trying {
        let turn = fr((p - PROBE) / 0.03);
        let (sin, cos) = (towards * TAU).sin_cos();
        let bar = [base[0] + cos * cage, 0.25, base[2] + sin * cage];
        if turn < 0.6 {
            pen.ink(true, 1.0, 2.0);
            let c = see(arc(gateway, bar, turn / 0.6));
            pen.ring(c, (unit * 0.5, unit * 0.5), (0.0, 1.0));
        } else {
            let gone = (turn - 0.6) / 0.4;
            let c = see(bar);
            pen.ink(true, 1.0 - gone, 1.0);
            for ray in 0..8 {
                let (sin, cos) = (ray as f32 / 8.0 * TAU).sin_cos();
                let (near, out) = (unit * (0.8 + gone * 2.0), unit * (2.0 + gone * 5.0));
                pen.line(
                    (c.0 + cos * near, c.1 + sin * near),
                    (c.0 + cos * out, c.1 + sin * out),
                );
            }
        }
    }
    // What is asked for going in, and what is taken coming out, all the
    // way along.
    if flowing {
        let along = |q: f32| {
            let q = q.clamp(0.0, 0.9999) * ROUTE.len() as f32;
            let k = q as usize;
            let to = ROUTE.get(k + 1).map_or(core, |&n| place(n));
            arc(place(ROUTE[k]), to, q - k as f32)
        };
        pen.ink(true, 1.0, 2.0);
        for m in 0..6 {
            let c = see(along(fr(p * 20.0 + m as f32 / 6.0)));
            pen.ring(c, (unit * 0.3, unit * 0.3), (0.0, 1.0));
        }
        pen.ink(true, 1.0, 1.2);
        for m in 0..8 {
            gem(
                pen,
                along(1.0 - fr(p * 14.0 + m as f32 / 8.0)),
                0.016,
                p * 20.0,
            );
        }
    }

    // How many machines it has gone through, in a row at the foot.
    for k in 0..ROUTE.len() - 1 {
        let made = live && laid(k) >= 1.0 && !wiped(k);
        pen.ink(made, if made { 1.0 } else { 0.25 }, 0.8);
        let x = r.x + r.w * (0.04 + k as f32 * 0.028);
        let y = r.y + r.h * 0.95;
        let side = unit * 1.2;
        pen.poly(
            &[(x, y), (x + side, y), (x + side, y + side), (x, y + side)],
            true,
        );
    }
}

/// Where the war room's factions launch from and are struck: a latitude
/// and a longitude. Washington and the west coast of the USA, Moscow and
/// Siberia, Beijing, Delhi, Pyongyang and Seoul, Brussels, Ankara, Tokyo,
/// Tehran, Brasília and Canberra.
const SITES: [(f32, f32); 14] = [
    (38.9, -77.0),
    (47.6, -122.3),
    (55.8, 37.6),
    (56.0, 92.9),
    (39.9, 116.4),
    (28.6, 77.2),
    (39.0, 125.8),
    (37.6, 127.0),
    (50.8, 4.4),
    (39.9, 32.9),
    (35.7, 139.7),
    (35.7, 51.4),
    (-15.8, -47.9),
    (-35.3, 149.1),
];

/// Submarines, in the Pacific, the Atlantic and the Indian Ocean: numbered
/// on after the sites.
const SUBS: [(f32, f32); 3] = [(28.0, -152.0), (46.0, -38.0), (-8.0, 74.0)];

/// The exchange, as it is played every loop: from where to where, the part
/// of the loop at which it is launched, how long it flies, and whether it
/// is caught on its way. It opens with one shot over the Sea of Japan,
/// widens pair by pair, brings in the submarines and ends in a salvo.
const FLIGHTS: [(usize, usize, f32, f32, bool); 28] = [
    (6, 10, 0.10, 0.07, true),
    (7, 6, 0.13, 0.05, false),
    (1, 6, 0.15, 0.12, true),
    (4, 10, 0.20, 0.08, false),
    (4, 1, 0.22, 0.14, true),
    (2, 8, 0.26, 0.08, true),
    (8, 2, 0.28, 0.08, true),
    (0, 2, 0.30, 0.13, true),
    (2, 0, 0.31, 0.13, true),
    (3, 1, 0.34, 0.13, false),
    (11, 9, 0.38, 0.06, true),
    (9, 11, 0.40, 0.06, false),
    (5, 4, 0.42, 0.08, true),
    (4, 5, 0.43, 0.08, false),
    (14, 4, 0.47, 0.09, false),
    (15, 8, 0.50, 0.08, false),
    (16, 9, 0.52, 0.08, false),
    (12, 0, 0.55, 0.11, true),
    (0, 12, 0.57, 0.11, false),
    (13, 7, 0.60, 0.12, true),
    (4, 13, 0.62, 0.12, false),
    (10, 3, 0.66, 0.09, false),
    (2, 7, 0.68, 0.10, false),
    (0, 3, 0.74, 0.13, true),
    (2, 0, 0.74, 0.13, false),
    (14, 2, 0.75, 0.13, false),
    (15, 2, 0.76, 0.10, true),
    (16, 5, 0.77, 0.07, true),
];

/// The part of the loop at which the exchange is over and every place
/// comes back, ready for the next.
const CALM: f32 = 0.93;
/// How much of its way a missile that is caught gets.
const CAUGHT: f32 = 0.72;
/// How long what came of a flight is seen, of a loop.
const AFTER: f32 = 0.05;

/// A war room's map of the world with a made-up exchange of missiles on
/// it: every place signals until it is struck, and all are back at the end.
fn war(pen: &mut Pen<'_>, p: f32) {
    let r = pen.rect;
    let h = r.h.min(r.w / 2.0);
    let area = Px {
        x: r.x + (r.w - 2.0 * h) / 2.0,
        y: r.y + (r.h - h) / 2.0,
        w: 2.0 * h,
        h,
    };
    // Nothing is drawn outside the map.
    pen.rect = area;
    let spot = |lat: f32, lon: f32| {
        (
            area.x + (lon + 180.0) / 360.0 * area.w,
            area.y + (90.0 - lat) / 180.0 * area.h,
        )
    };
    let place = |n: usize| match SITES.get(n) {
        Some(site) => *site,
        None => SUBS[(n - SITES.len()) % SUBS.len()],
    };
    pen.ink(false, 0.25, 0.8);
    pen.trace(&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)], true);
    // A radar's line goes over it four times.
    let sweep = area.x + fr(p * 4.0) * area.w;
    pen.line((sweep, area.y), (sweep, area.y + area.h));
    pen.ink(false, 0.5, 0.8);
    for line in super::wireframe::coast() {
        let at = |[lon, lat]: [i16; 2]| spot(f32::from(lat) / 10.0, f32::from(lon) / 10.0);
        for pair in line.windows(2) {
            pen.line(at(pair[0]), at(pair[1]));
        }
    }
    let diamond = |c: Point, u: f32| {
        [
            (c.0 - u, c.1),
            (c.0, c.1 - u),
            (c.0 + u, c.1),
            (c.0, c.1 + u),
        ]
    };
    // Two satellites, each three times round the world.
    pen.ink(false, 0.75, 0.8);
    for k in 0..2 {
        let along = fr(p * 3.0 + k as f32 * 0.5);
        let c = spot(
            52.0 * wave(along * 2.0 + k as f32 * 0.25),
            -180.0 + 360.0 * along,
        );
        pen.poly(&diamond(c, h * 0.014), true);
        pen.line((c.0 - h * 0.03, c.1), (c.0 + h * 0.03, c.1));
    }
    // How far it has come: five lamps, one more at each turn for the worse.
    let lamps = [0.10, 0.22, 0.38, 0.55, 0.74];
    for (n, from) in lamps.into_iter().enumerate() {
        let lit = p >= from && p < CALM;
        let (u, v) = (0.03 + n as f32 * 0.045, 0.9);
        pen.ink(lit, if lit { 1.0 } else { 0.25 }, 0.8);
        pen.trace(
            &[(u, v), (u + 0.03, v), (u + 0.03, v + 0.05), (u, v + 0.05)],
            true,
        );
        if lit {
            pen.trace(&[(u, v + 0.05), (u + 0.03, v)], false);
        }
    }
    // Every place, with its signal until it is struck.
    let struck = |n: usize| {
        let hits = FLIGHTS.iter().filter(|f| f.1 == n && !f.4);
        hits.map(|f| f.2 + f.3).fold(f32::INFINITY, f32::min)
    };
    let unit = h * 0.012;
    for n in 0..SITES.len() + SUBS.len() {
        let (lat, lon) = place(n);
        let c = spot(lat, lon);
        let down = p >= struck(n);
        let life = match (down, p < CALM) {
            (false, _) => 1.0,
            (true, true) => 0.25,
            (true, false) => 0.25 + 0.75 * (p - CALM) / (1.0 - CALM),
        };
        if n < SITES.len() {
            pen.ink(true, life, 2.0);
            pen.ring(c, (unit * 0.5, unit * 0.5), (0.0, 1.0));
        } else {
            pen.ink(true, life, 1.0);
            pen.poly(&diamond(c, unit), true);
        }
        if !down || p >= CALM {
            let gone = fr(p * 12.0 + rnd(n, 7));
            let reach = unit + gone * h * 0.06;
            pen.ink(true, (1.0 - gone) * life, 0.8);
            pen.ring(c, (reach, reach), (0.0, 1.0));
        }
    }
    // The missiles, the shorter way round the world, and what comes of each.
    for &(from, to, start, length, caught) in &FLIGHTS {
        let t = (p - start) / length;
        if t < 0.0 {
            continue;
        }
        let (a, b) = (place(from), place(to));
        let (begin, end) = (spot(a.0, a.1), spot(b.0, b.1));
        let wide = ((b.1 - a.1 + 540.0).rem_euclid(360.0) - 180.0) / 360.0 * area.w;
        let far = wide.hypot(end.1 - begin.1);
        let room = begin.1.min(end.1) - area.y;
        let bulge = (far * 0.22).min(room * 0.8).min(h * 0.2);
        let at = |t: f32| {
            (
                begin.0 + wide * t,
                begin.1 + (end.1 - begin.1) * t - bulge * (t * PI).sin(),
            )
        };
        // Over the edge of the map it comes in on the other side.
        let sides = [-area.w, 0.0, area.w];
        let last = if caught { CAUGHT } else { 1.0 };
        if t < last {
            let tail = (t - 0.45).max(0.0);
            for bright in [false, true] {
                pen.ink(true, if bright { 0.875 } else { 0.375 }, 1.0);
                for n in 0..6 {
                    let n = n + if bright { 6 } else { 0 };
                    let (q, s) = (
                        at(tail + (t - tail) * n as f32 / 12.0),
                        at(tail + (t - tail) * (n + 1) as f32 / 12.0),
                    );
                    for side in sides {
                        pen.line((q.0 + side, q.1), (s.0 + side, s.1));
                    }
                }
            }
            let head = at(t);
            for side in sides {
                pen.ring(
                    (head.0 + side, head.1),
                    (unit * 0.7, unit * 0.7),
                    (0.0, 1.0),
                );
            }
            // What rises from where it is going, to meet it.
            if caught && t >= 0.4 {
                let meet = at(CAUGHT);
                let risen = (t - 0.4) / (CAUGHT - 0.4);
                let target = (begin.0 + wide, end.1);
                let tip = (
                    target.0 + (meet.0 - target.0) * risen,
                    target.1 + (meet.1 - target.1) * risen,
                );
                pen.ink(false, 0.875, 1.0);
                for side in sides {
                    pen.line((target.0 + side, target.1), (tip.0 + side, tip.1));
                }
            }
            continue;
        }
        let since = (p - (start + length * last)) / AFTER;
        if since >= 1.0 {
            continue;
        }
        let c = at(last);
        let c = (area.x + (c.0 - area.x).rem_euclid(area.w), c.1);
        if caught {
            // A burst in the air.
            pen.ink(false, 1.0 - since, 1.0);
            for ray in 0..6 {
                let (sin, cos) = (ray as f32 / 6.0 * TAU).sin_cos();
                let (near, out) = (since * h * 0.02, since * h * 0.045 + unit);
                pen.line(
                    (c.0 + cos * near, c.1 + sin * near),
                    (c.0 + cos * out, c.1 + sin * out),
                );
            }
        } else {
            // Rings going out from where it fell, and a cross on it.
            pen.ink(true, 1.0 - since, 1.2);
            for reach in [0.07, 0.04] {
                let reach = unit + since * h * reach;
                pen.ring(c, (reach, reach), (0.0, 1.0));
            }
            let u = unit * 1.6;
            pen.line((c.0 - u, c.1 - u), (c.0 + u, c.1 + u));
            pen.line((c.0 - u, c.1 + u), (c.0 + u, c.1 - u));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_kept_to_the_area() {
        let area = Px {
            x: 10.0,
            y: 10.0,
            w: 100.0,
            h: 50.0,
        };
        assert_eq!(
            clipped((0.0, 20.0), (200.0, 20.0), area),
            Some(((10.0, 20.0), (110.0, 20.0)))
        );
        assert_eq!(clipped((0.0, 0.0), (5.0, 200.0), area), None);
        let within = ((20.0, 20.0), (30.0, 40.0));
        assert_eq!(clipped(within.0, within.1, area), Some(within));
    }

    #[test]
    fn what_places_a_scenes_things_is_always_the_same() {
        assert!((0.0..1.0).contains(&rnd(7, 3)));
        assert_eq!(rnd(7, 3), rnd(7, 3));
    }

    /// The intruder's way is along lines the network has, never twice
    /// through one machine, and everything is as it was before the loop
    /// ends.
    #[test]
    fn the_intruders_way_is_one_the_network_has() {
        for pair in ROUTE.windows(2) {
            let linked = |a, b| LINKS.contains(&(a, b)) || LINKS.contains(&(b, a));
            assert!(linked(pair[0], pair[1]), "{pair:?}");
        }
        let mut seen = ROUTE.to_vec();
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen.len(), ROUTE.len());
        assert_eq!((ROUTE[0], NODES.len() - 1), (0, 15));
        assert!(LINKS.iter().all(|&(a, b)| a < b && b < NODES.len() - 1));
        // The last hop is made before the firewall is tried, and each
        // stage follows the one before.
        let made = HOP_FROM + (ROUTE.len() - 1) as f32 * HOP;
        let stages = [made, PROBE, BREACH, FLOW, TRACE, BURN, RESET, 1.0];
        assert!(
            stages.windows(2).all(|pair| pair[0] <= pair[1]),
            "{stages:?}"
        );
        // The hop that is cut is on the way back that is followed.
        assert!(LINKS.contains(&(ROUTE[CUT], ROUTE[CUT + 1])));
    }

    /// The towers are whole between the piles' feet and the masts' tops,
    /// alike on both sides, and narrower the higher they are.
    #[test]
    fn the_towers_stand_between_their_piles_and_their_masts() {
        let (mut low, mut high, mut sum, mut lines) = (f32::MAX, f32::MIN, 0.0, 0);
        towers(&mut |a, b| {
            for at in [a, b] {
                low = low.min(at[1]);
                high = high.max(at[1]);
                sum += at[0];
            }
            lines += 1;
        });
        assert_eq!((low, high), (-DEEP, TOP));
        assert!(sum.abs() < 1e-2, "{sum}");
        assert!((500..2500).contains(&lines), "{lines}");
        assert_eq!(
            (storey(0.5), storey(1.4), storey(1.65)),
            (0.15, 0.104, 0.05)
        );
    }

    /// The war room's loop has no seam: every flight, and what came of it,
    /// is over before every place comes back, and the first is not yet up
    /// when the loop begins.
    #[test]
    fn the_exchange_is_over_before_its_loop_is() {
        let places = SITES.len() + SUBS.len();
        for &(from, to, start, length, _) in &FLIGHTS {
            assert!(from < places && to < SITES.len() && from != to);
            assert!(start > 0.0 && length > 0.0);
            assert!(start + length + AFTER <= CALM + 1e-6, "{from} to {to}");
        }
        // Each faction is shot at, and a submarine is never the one struck.
        for site in 0..SITES.len() {
            assert!(FLIGHTS.iter().any(|f| f.1 == site), "{site}");
        }
        // Several are in the air together.
        let flying = |p: f32| FLIGHTS.iter().filter(move |f| p >= f.2 && p < f.2 + f.3);
        assert!(flying(0.78).count() >= 4);
        assert_eq!(flying(0.05).count() + flying(0.95).count(), 0);
    }
}
