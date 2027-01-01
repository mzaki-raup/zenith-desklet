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
    /// The road ahead through the windscreen of a right-hand-drive car.
    Car,
    /// A spaceship's cockpit, among meteors over a planet.
    Cockpit,
    /// A lit grid running to a low sun.
    Grid,
    /// The window seat of a plane.
    Plane,
    /// A submarine's porthole.
    Porthole,
}

impl Vista {
    pub const ALL: [(&'static str, Self); 5] = [
        ("car", Self::Car),
        ("cockpit", Self::Cockpit),
        ("grid", Self::Grid),
        ("plane", Self::Plane),
        ("porthole", Self::Porthole),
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
            Vista::Car => car(&mut pen, part),
            Vista::Cockpit => cockpit(&mut pen, part),
            Vista::Grid => grid(&mut pen, part),
            Vista::Plane => plane(&mut pen, part),
            Vista::Porthole => porthole(&mut pen, part),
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

/// A line of hills that comes round again every 2 of `x`: 0 to 1.
fn ridge(x: f32, salt: u32) -> f32 {
    let mut high = 0.0;
    for k in 1..=5usize {
        let size = 1.0 / k as f32;
        high += size * (0.5 + 0.5 * wave(k as f32 * x / 2.0 + rnd(k, salt)));
    }
    (high / 2.28).powf(1.5)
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

/// How far the road goes in one loop, in metres: what stands beside it
/// comes round again after that.
const TRIP: f32 = 432.0;

fn car(pen: &mut Pen<'_>, p: f32) {
    let r = pen.rect;
    let (w, h) = (r.w, r.h);
    let horizon = r.y + h * 0.46;
    let middle = r.x + w * 0.5;
    let focal = w * 0.95;
    // The driver sits on the right of a car in the left lane, and steers a
    // little from side to side.
    let eye = (-1.3 + 0.15 * wave(p * 2.0), 1.25);
    let see = move |x: f32, y: f32, z: f32| {
        (
            middle + focal * (x - eye.0) / z,
            horizon + focal * (eye.1 - y) / z,
        )
    };
    let near = 2.4;
    let clear = |z: f32| ((130.0 - z) / 45.0).clamp(0.0, 1.0);
    let ahead = |base: f32, times: f32| (base - p * TRIP * times).rem_euclid(TRIP);
    // Hills on the horizon.
    pen.ink(false, 0.45, 0.8);
    let hills: Vec<Point> = (0..=32usize)
        .map(|n| {
            let u = n as f32 / 32.0;
            (r.x + u * w, horizon - h * 0.07 * ridge(u * 4.0, 41))
        })
        .collect();
    pen.poly(&hills, false);
    pen.line((r.x, horizon), (r.x + w, horizon));
    // The road, its edges and the broken line down its middle.
    pen.ink(false, 0.9, 1.2);
    for x in [-3.6f32, 3.6] {
        pen.line(see(x, 0.0, near), see(x, 0.0, 160.0));
    }
    pen.ink(false, 0.8, 1.0);
    let gone = fr(p * 48.0) * 9.0;
    for k in 0..16usize {
        let from = k as f32 * 9.0 - gone + near;
        pen.line(see(0.0, 0.0, from.max(near)), see(0.0, 0.0, from + 3.0));
    }
    // Trees on both sides.
    for n in 0..18usize {
        let z = ahead(rnd(n, 11) * TRIP, 1.0);
        if !(near..130.0).contains(&z) {
            continue;
        }
        let side = if n % 2 == 0 { -1.0 } else { 1.0 };
        let x = side * (6.0 + 3.0 * rnd(n, 12));
        let tall = 4.0 + 3.0 * rnd(n, 13);
        pen.ink(false, clear(z), 1.0);
        pen.line(see(x, 0.0, z), see(x, tall * 0.35, z));
        if n % 3 == 0 {
            let crown = (see(x, tall * 0.7, z), focal * tall * 0.3 / z);
            pen.ring(crown.0, (crown.1, crown.1), (0.0, 1.0));
        } else {
            for (low, high, wide) in [(0.3, 0.7, 1.3), (0.55, 1.0, 0.9)] {
                pen.poly(
                    &[
                        see(x - wide, tall * low, z),
                        see(x, tall * high, z),
                        see(x + wide, tall * low, z),
                    ],
                    true,
                );
            }
        }
    }
    // Buildings behind them, with their floors marked on the near wall.
    for n in 0..8usize {
        let z = ahead(rnd(n, 14) * TRIP, 1.0);
        if !(near + 1.0..130.0).contains(&z) {
            continue;
        }
        let side = if n % 2 == 0 { -1.0 } else { 1.0 };
        let inner = side * (12.0 + 4.0 * rnd(n, 15));
        let (tall, deep) = (6.0 + 12.0 * rnd(n, 16), 8.0 + 6.0 * rnd(n, 17));
        pen.ink(false, clear(z) * 0.85, 1.0);
        boxed(
            pen,
            &see,
            (inner, inner + side * 7.0),
            (0.0, tall),
            (z, z + deep),
        );
        let mut floor = 3.0;
        while floor < tall {
            pen.line(see(inner, floor, z), see(inner, floor, z + deep));
            floor += 3.0;
        }
    }
    // Cars: stopped on the left, coming the other way on the right, and
    // one ahead in this lane.
    let motor = |pen: &mut Pen<'_>, x: f32, z: f32, lamps: Option<f32>| {
        if !(near + 0.5..130.0).contains(&z) {
            return;
        }
        pen.ink(false, clear(z), 1.0);
        boxed(pen, &see, (x - 0.9, x + 0.9), (0.25, 0.85), (z, z + 4.2));
        boxed(
            pen,
            &see,
            (x - 0.75, x + 0.75),
            (0.85, 1.4),
            (z + 1.0, z + 3.2),
        );
        if let Some(wide) = lamps {
            pen.ink(true, clear(z), 1.0);
            let lamp = focal * wide / z;
            for side in [-0.65f32, 0.65] {
                pen.ring(see(x + side, 0.65, z), (lamp, lamp), (0.0, 1.0));
            }
        }
    };
    for n in 0..3usize {
        motor(pen, -5.3, ahead(rnd(n, 18) * TRIP, 1.0), None);
        motor(pen, 1.8, ahead(rnd(n, 19) * TRIP, 2.0), Some(0.14));
    }
    motor(pen, -1.8, 24.0 + 4.0 * wave(p), Some(0.1));
    // Inside: the bonnet, the dashboard, the pillars and the mirror.
    pen.ink(false, 1.0, 1.6);
    pen.trace(
        &[(0.0, 0.8), (0.25, 0.745), (0.75, 0.745), (1.0, 0.8)],
        false,
    );
    pen.ink(false, 1.0, 2.0);
    pen.trace(&[(0.0, 0.87), (0.5, 0.845), (1.0, 0.87)], false);
    pen.trace(
        &[(0.0, 0.62), (0.09, 0.03), (0.91, 0.03), (1.0, 0.62)],
        false,
    );
    pen.ink(false, 1.0, 1.2);
    pen.trace(
        &[(0.41, 0.06), (0.59, 0.06), (0.585, 0.13), (0.415, 0.13)],
        true,
    );
    pen.trace(&[(0.5, 0.03), (0.5, 0.06)], false);
    // The wheel is on the right, and the dials behind it.
    let hub = pen.at(0.74, 1.04);
    let rim = h * 0.3;
    pen.ink(false, 1.0, 2.0);
    pen.ring(hub, (rim, rim), (0.5, 1.0));
    pen.ring(hub, (rim * 0.86, rim * 0.86), (0.5, 1.0));
    let steer = 0.16 * wave(p * 2.0);
    pen.ink(false, 1.0, 1.4);
    for spoke in [-0.5f32, 0.0, 0.5] {
        let a = -FRAC_PI_2 + spoke * 2.2 + steer;
        pen.line(
            (hub.0 + rim * 0.2 * a.cos(), hub.1 + rim * 0.2 * a.sin()),
            (hub.0 + rim * 0.86 * a.cos(), hub.1 + rim * 0.86 * a.sin()),
        );
    }
    pen.ink(true, 0.9, 1.0);
    let dial = h * 0.045;
    for (u, swing) in [(0.66f32, 0.0f32), (0.82, 0.3)] {
        let at = pen.at(u, 0.905);
        pen.ring(at, (dial, dial), (0.5, 1.0));
        let a = PI * (1.2 + 0.5 * (0.5 + 0.5 * wave(p * 3.0 + swing)));
        pen.line(at, (at.0 + dial * a.cos(), at.1 + dial * a.sin()));
    }
    pen.trace(
        &[(0.36, 0.89), (0.52, 0.885), (0.52, 0.97), (0.36, 0.975)],
        true,
    );
}

fn plane(pen: &mut Pen<'_>, p: f32) {
    let r = pen.rect;
    // The window: taller than wide, its corners very round.
    let tall = r.h * 0.86;
    let wide = (tall * 0.68).min(r.w * 0.7);
    let window = Px {
        x: r.x + (r.w - wide) / 2.0,
        y: r.y + (r.h - tall) / 2.0,
        w: wide,
        h: tall,
    };
    let radius = wide * 0.42;
    let c = (window.x + wide / 2.0, window.y + tall / 2.0);
    // The plane banks a little one way and the other.
    let (sin, cos) = (0.05 * wave(p)).sin_cos();
    let level = tall * (0.04 + 0.02 * wave(p * 2.0));
    // A place outside, from the middle of the horizon.
    let out = move |x: f32, y: f32| {
        let y = y + level;
        (c.0 + x * cos - y * sin, c.1 + x * sin + y * cos)
    };
    pen.round = Some((window, radius));
    // The horizon, with mountains for half the way round and sea for the
    // rest.
    pen.ink(false, 0.9, 1.0);
    let land = |x: f32| (wave(x / 2.0 + 0.1) * 1.6).clamp(0.0, 1.0);
    let far: Vec<Point> = (0..=48usize)
        .map(|n| {
            let u = n as f32 / 24.0 - 1.0;
            let x = u + p * 2.0;
            out(u * wide * 0.8, -tall * 0.09 * ridge(x * 3.0, 51) * land(x))
        })
        .collect();
    pen.poly(&far, false);
    pen.ink(false, 0.5, 0.8);
    pen.line(out(-wide, 0.0), out(wide, 0.0));
    // The sea: short waves, nearer ones larger and faster.
    for row in 1..8usize {
        let t = row as f32 / 7.0;
        let y = tall * 0.5 * t.powf(1.6);
        pen.ink(false, 0.3 + 0.5 * t, 0.8);
        for k in 0..6usize {
            let x = (1.0 - 2.0 * fr(rnd(row * 7 + k, 52) + p * (1 + row) as f32)) * wide * 0.8;
            let long = wide * 0.03 * (0.5 + t);
            pen.line(out(x - long, y), out(x + long, y));
        }
    }
    // An island goes by below.
    pen.ink(false, 0.8, 1.0);
    let isle = (1.0 - 2.0 * fr(p + 0.3)) * wide * 1.4;
    let shore: Vec<Point> = (0..14usize)
        .map(|k| {
            let a = k as f32 / 14.0 * TAU;
            let reach = 0.7 + 0.5 * rnd(k, 53);
            out(
                isle + wide * 0.34 * reach * a.cos(),
                tall * (0.2 + 0.035 * reach * a.sin()),
            )
        })
        .collect();
    pen.poly(&shore, true);
    for k in 0..3usize {
        let x = isle + wide * (k as f32 * 0.12 - 0.14);
        let peak = tall * (0.03 + 0.02 * rnd(k, 54));
        pen.poly(
            &[
                out(x - wide * 0.06, tall * 0.2),
                out(x, tall * 0.2 - peak),
                out(x + wide * 0.06, tall * 0.2),
            ],
            false,
        );
    }
    // Clouds, above the horizon and under the plane.
    for n in 0..8usize {
        let x = (1.0 - 2.0 * fr(rnd(n, 55) + p * (1 + n % 2) as f32)) * wide * 1.3;
        let low = n % 4 == 3;
        let y = if low {
            tall * (0.08 + 0.1 * rnd(n, 56))
        } else {
            -tall * (0.1 + 0.28 * rnd(n, 56))
        };
        let size = wide * (0.13 + 0.14 * rnd(n, 57));
        pen.ink(false, if low { 0.9 } else { 0.6 }, 1.0);
        let puff: Vec<Point> = (0..=20usize)
            .map(|k| {
                let a = PI + k as f32 / 20.0 * PI;
                let lump = 1.0 + 0.3 * (k as f32 / 20.0 * PI * 4.0 + rnd(n, 58) * TAU).sin().abs();
                out(x + size * a.cos(), y + size * 0.4 * lump * a.sin())
            })
            .collect();
        pen.poly(&puff, true);
    }
    // The wing, which bends a little in the air.
    let bend = tall * 0.006 * wave(p * 6.0);
    let wing = |u: f32, v: f32| (window.x + u * wide, window.y + v * tall + bend * u);
    pen.ink(false, 1.0, 1.6);
    pen.poly(
        &[
            wing(-0.05, 0.74),
            wing(0.74, 0.6),
            wing(0.8, 0.595),
            wing(0.82, 0.62),
            wing(-0.05, 0.92),
        ],
        false,
    );
    pen.poly(
        &[
            wing(0.74, 0.6),
            wing(0.83, 0.52),
            wing(0.86, 0.525),
            wing(0.82, 0.62),
        ],
        false,
    );
    pen.ink(false, 0.7, 1.0);
    pen.line(wing(-0.05, 0.86), wing(0.7, 0.655));
    for u in [0.15f32, 0.35, 0.55] {
        let (top, foot) = (0.75 - 0.177 * u, 0.88 - 0.345 * u);
        pen.line(wing(u, top), wing(u + 0.03, foot));
    }
    // The lamp at its tip, which blinks.
    if fr(p * 24.0) < 0.2 {
        pen.ink(true, 1.0, 1.4);
        let lamp = wide * 0.018;
        pen.ring(wing(0.845, 0.52), (lamp, lamp), (0.0, 1.0));
    }
    // The blind, a little down.
    pen.ink(false, 0.6, 1.0);
    let blind = window.y + tall * 0.1;
    pen.line((window.x, blind), (window.x + wide, blind));
    pen.round = None;
    // The window's frame and the wall round it.
    pen.ink(false, 1.0, 2.0);
    rounded(pen, window, radius);
    pen.ink(false, 0.6, 1.2);
    let edge = wide * 0.07;
    let outer = Px {
        x: window.x - edge,
        y: window.y - edge,
        w: wide + 2.0 * edge,
        h: tall + 2.0 * edge,
    };
    rounded(pen, outer, radius + edge);
    pen.ink(false, 0.35, 1.0);
    for v in [0.2f32, 0.8] {
        pen.line(pen.at(0.0, v), (outer.x, r.y + v * r.h));
        pen.line((outer.x + outer.w, r.y + v * r.h), pen.at(1.0, v));
    }
}

/// The outline of a box with corners of `radius`.
fn rounded(pen: &mut Pen<'_>, b: Px, radius: f32) {
    let radius = radius.min(b.w / 2.0).min(b.h / 2.0);
    let (left, right) = (b.x + radius, b.x + b.w - radius);
    let (top, foot) = (b.y + radius, b.y + b.h - radius);
    pen.line((left, b.y), (right, b.y));
    pen.line((left, b.y + b.h), (right, b.y + b.h));
    pen.line((b.x, top), (b.x, foot));
    pen.line((b.x + b.w, top), (b.x + b.w, foot));
    let turns = [
        ((right, top), 0.75),
        ((right, foot), 0.0),
        ((left, foot), 0.25),
        ((left, top), 0.5),
    ];
    for (c, from) in turns {
        pen.ring(c, (radius, radius), (from, from + 0.25));
    }
}

fn grid(pen: &mut Pen<'_>, p: f32) {
    let r = pen.rect;
    let (w, h) = (r.w, r.h);
    let m = w.min(h);
    let horizon = r.y + h * 0.58;
    let middle = r.x + w * 0.5;
    let foot = r.y + h;
    // Stars that twinkle.
    for n in 0..36usize {
        let at = (r.x + rnd(n, 61) * w, r.y + rnd(n, 62) * h * 0.5);
        let lit = 0.5 + 0.5 * wave(p * (2 + n % 3) as f32 + rnd(n, 63));
        pen.ink(false, 0.25 + 0.75 * lit, 1.0);
        pen.line((at.0 - 0.6, at.1), (at.0 + 0.6, at.1));
    }
    // The sun, low, with bands that sink through it.
    let sun = m * 0.27;
    pen.ink(true, 1.0, 1.4);
    pen.ring((middle, horizon), (sun, sun), (0.5, 1.0));
    pen.ink(true, 0.8, 1.0);
    for j in 0..7usize {
        let t = fr(j as f32 / 7.0 + p * 2.0);
        let up = sun * (1.0 - t) * 0.95;
        let half = (sun * sun - up * up).max(0.0).sqrt();
        pen.line((middle - half, horizon - up), (middle + half, horizon - up));
    }
    // Mountains to the left and to the right of it.
    pen.ink(false, 0.9, 1.2);
    for side in [-1.0f32, 1.0] {
        let range: Vec<Point> = (0..=14usize)
            .map(|n| {
                let u = n as f32 / 14.0;
                let peak = if n % 2 == 1 {
                    h * 0.2 * u * (0.45 + 0.55 * rnd(n + 20 * usize::from(side > 0.0), 64))
                } else {
                    h * 0.06 * u
                };
                (
                    middle + side * (sun * 1.05 + u * (w * 0.5 - sun)),
                    horizon - peak,
                )
            })
            .collect();
        pen.poly(&range, false);
    }
    pen.line((r.x, horizon), (r.x + w, horizon));
    // The ground: lines to the horizon, and lines across that come nearer.
    pen.ink(false, 0.7, 1.0);
    for k in -14i32..=14 {
        let k = k as f32;
        pen.line(
            (middle + k * w * 0.03, horizon),
            (middle + k * w * 0.3, foot),
        );
    }
    for j in 0..14usize {
        let z = fr(j as f32 / 14.0 + p * 4.0);
        let y = horizon + (foot - horizon) * z.powf(2.4);
        pen.ink(false, 0.3 + 0.7 * z, 1.0);
        pen.line((r.x, y), (r.x + w, y));
    }
}

fn porthole(pen: &mut Pen<'_>, p: f32) {
    let r = pen.rect;
    let glass = r.w.min(r.h) * 0.41;
    let c = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let window = Px {
        x: c.0 - glass,
        y: c.1 - glass,
        w: glass * 2.0,
        h: glass * 2.0,
    };
    pen.round = Some((window, glass));
    // Light from above.
    pen.ink(false, 0.25, 1.0);
    for n in 0..5usize {
        let x = c.0 + glass * (n as f32 * 0.4 - 0.8 + 0.05 * wave(p * 2.0 + rnd(n, 71)));
        pen.line((x, c.1 - glass), (x - glass * 0.35, c.1 + glass * 0.5));
    }
    // The sea bed goes by, with weed that sways on it.
    let floor = |u: f32| c.1 + glass * (0.72 - 0.16 * ridge((u + p * 2.0) * 3.0, 72));
    pen.ink(false, 0.9, 1.2);
    let bed: Vec<Point> = (0..=40usize)
        .map(|n| {
            let u = n as f32 / 20.0 - 1.0;
            (c.0 + u * glass, floor(u))
        })
        .collect();
    pen.poly(&bed, false);
    pen.ink(false, 0.7, 1.0);
    for n in 0..7usize {
        let u = fr(rnd(n, 73) - p) * 2.0 - 1.0;
        let tall = glass * (0.2 + 0.3 * rnd(n, 74));
        let weed: Vec<Point> = (0..=8usize)
            .map(|k| {
                let t = k as f32 / 8.0;
                let sway = glass * 0.05 * t * wave(p * 6.0 + t * 0.6 + rnd(n, 75));
                (c.0 + u * glass + sway, floor(u) - tall * t)
            })
            .collect();
        pen.poly(&weed, false);
    }
    // Fish, each way, their tails going.
    for n in 0..10usize {
        let way = if n % 2 == 0 { 1.0 } else { -1.0 };
        let x = c.0 + way * (2.0 * fr(rnd(n, 76) + p * (1 + n % 3) as f32) - 1.0) * glass * 1.4;
        let y = c.1 + (rnd(n, 77) - 0.55) * glass * 1.1 + glass * 0.03 * wave(p * 4.0 + rnd(n, 78));
        let size = glass * (0.06 + 0.08 * rnd(n, 79));
        pen.ink(false, 0.6 + 0.4 * rnd(n, 80), 1.0);
        pen.ring((x, y), (size, size * 0.42), (0.0, 1.0));
        let wag = size * 0.3 * wave(p * 24.0 + rnd(n, 81));
        let tail = x - way * size;
        pen.poly(
            &[
                (tail, y),
                (tail - way * size * 0.6, y - size * 0.4 + wag),
                (tail - way * size * 0.6, y + size * 0.4 + wag),
            ],
            true,
        );
        let eye = size * 0.07;
        pen.ring(
            (x + way * size * 0.55, y - size * 0.1),
            (eye, eye),
            (0.0, 1.0),
        );
    }
    // Bubbles rise.
    pen.ink(true, 0.8, 0.8);
    for n in 0..16usize {
        let rise = fr(rnd(n, 82) + p * (1 + n % 2) as f32);
        let x = c.0 + (rnd(n, 83) - 0.5) * glass * 1.6 + glass * 0.03 * wave(p * 8.0 + rnd(n, 84));
        let size = glass * (0.012 + 0.03 * rnd(n, 85));
        pen.ring(
            (x, c.1 + glass - rise * glass * 2.0),
            (size, size),
            (0.0, 1.0),
        );
    }
    pen.round = None;
    // The frame, bolted.
    pen.ink(false, 1.0, 2.0);
    pen.ring(c, (glass, glass), (0.0, 1.0));
    let frame = glass * 1.17;
    pen.ring(c, (frame, frame), (0.0, 1.0));
    pen.ink(false, 0.8, 1.0);
    let bolt = glass * 0.03;
    for n in 0..12usize {
        let a = (n as f32 + 0.5) / 12.0 * TAU;
        let at = (c.0 + glass * 1.085 * a.cos(), c.1 + glass * 1.085 * a.sin());
        pen.ring(at, (bolt, bolt), (0.0, 1.0));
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

    /// What a scene is placed by comes round: the hills meet themselves.
    #[test]
    fn the_hills_come_round_again() {
        for n in 0..20 {
            let x = n as f32 * 0.37;
            assert!((ridge(x, 41) - ridge(x + 2.0, 41)).abs() < 1e-3, "{x}");
            assert!((0.0..=1.0).contains(&ridge(x, 41)), "{x}");
        }
        assert!((0.0..1.0).contains(&rnd(7, 3)));
        assert_eq!(rnd(7, 3), rnd(7, 3));
    }
}
