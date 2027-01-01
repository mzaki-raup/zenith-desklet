//! The `icon` element in the looks other than Simple (docs/specs/elements.md
//! §4.25): each glyph with a body, its parts and its small details, and the
//! ways to paint them.

use tiny_skia::{
    BlendMode, Color, FillRule, GradientStop, LineCap, LineJoin, LinearGradient, Paint, Path,
    PathBuilder, Pixmap, PixmapPaint, Point, PremultipliedColorU8, SpreadMode, Stroke, Transform,
};
use zenith_core::config::WidgetIcons;

use super::icon::{GRID, Glyph};
use super::{Px, arc_on, push_arc, rounded_rect, solid};
use crate::theme::pigment::{DARK, LIGHT};

/// An icon with fewer pixels a side than this has no small details: they
/// would only blur it.
pub(super) const DETAILS_FROM: f32 = 24.0;

/// A glyph on the grid.
#[derive(Default)]
struct Art {
    /// The outline of the thing itself.
    body: PathBuilder,
    /// What stands out on it.
    part: PathBuilder,
    /// Lines outside the body: pins, waves, rings.
    legs: PathBuilder,
    /// Lines on the body.
    line: PathBuilder,
    /// Small details, left out of a small icon.
    fine: PathBuilder,
}

pub(super) fn line(path: &mut PathBuilder, points: &[(f32, f32)]) {
    for (n, &(x, y)) in points.iter().enumerate() {
        if n == 0 {
            path.move_to(x, y);
        } else {
            path.line_to(x, y);
        }
    }
}

fn closed(path: &mut PathBuilder, points: &[(f32, f32)]) {
    line(path, points);
    path.close();
}

/// A box with round corners, from its left top to its right bottom.
fn boxed(path: &mut PathBuilder, (l, t): (f32, f32), (r, b): (f32, f32), corner: f32) {
    if let Some(shape) = rounded_rect(l, t, r - l, b - t, corner) {
        path.push_path(&shape);
    }
}

/// Where a shape drawn on the grid is put: moved right and down by the
/// first two, after being made the third times as large.
#[derive(Clone, Copy)]
pub(super) struct Put(pub f32, pub f32, pub f32);

/// As it is drawn.
pub(super) const WHOLE: Put = Put(0.0, 0.0, 1.0);
/// A cloud with room under it for what falls from it.
pub(super) const RAISED: Put = Put(1.8, -2.5, 0.85);
/// A cloud low and to the left, the sun or the moon behind it.
const BESIDE: Put = Put(0.5, 4.6, 0.78);

impl Put {
    pub(super) fn arc(
        self,
        path: &mut PathBuilder,
        (cx, cy): (f32, f32),
        r: f32,
        turn: (f32, f32),
    ) {
        let Self(dx, dy, k) = self;
        let joined = !path.is_empty();
        arc_on(path, (dx + k * cx, dy + k * cy), k * r, turn, joined);
    }

    /// Three rounds on a flat foot, from 2.5 to 21.5 across and 5 to 18.5
    /// down. Each arc ends where it meets the next round.
    pub(super) fn cloud(self, body: &mut PathBuilder) {
        let mut cloud = PathBuilder::new();
        self.arc(&mut cloud, (7.0, 14.0), 4.5, (90.0, 271.2));
        self.arc(&mut cloud, (12.5, 10.5), 5.5, (190.5, 360.3));
        self.arc(&mut cloud, (17.5, 14.5), 4.0, (277.2, 450.0));
        cloud.close();
        push(body, cloud);
    }

    /// A round with a smaller one bitten out of its right top.
    pub(super) fn moon(self, body: &mut PathBuilder) {
        let mut moon = PathBuilder::new();
        self.arc(&mut moon, (11.5, 12.5), 8.5, (9.93, 260.07));
        self.arc(&mut moon, (15.5, 8.5), 7.0, (218.65, 51.35));
        moon.close();
        push(body, moon);
    }
}

pub(super) fn push(onto: &mut PathBuilder, shape: PathBuilder) {
    if let Some(shape) = shape.finish() {
        onto.push_path(&shape);
    }
}

/// The moon over haze: small, where the sun over haze is.
pub(super) const OVER_HAZE: Put = Put(6.8, 3.0, 0.45);

/// Where a sun over haze has its rays: up and to its sides.
pub(super) const HAZE_RAYS: [f32; 5] = [180.0, 225.0, 270.0, 315.0, 0.0];

/// A wavy line at `y` from `from` to `to`, up first, a bend every four.
pub(super) fn wave(path: &mut PathBuilder, (from, to): (f32, f32), y: f32) {
    path.move_to(from, y);
    let (mut x, mut bend) = (from, -1.3);
    while x + 0.01 < to {
        let next = (x + 4.0).min(to);
        path.quad_to((x + next) / 2.0, y + bend, next, y);
        (x, bend) = (next, -bend);
    }
}

/// Lines out from (`cx`, `cy`), from `near` to `far` of it, at each of
/// `angles`.
pub(super) fn rays(
    path: &mut PathBuilder,
    (cx, cy): (f32, f32),
    (near, far): (f32, f32),
    angles: &[f32],
) {
    for angle in angles {
        let (sin, cos) = angle.to_radians().sin_cos();
        let at = |r: f32| (cx + r * cos, cy + r * sin);
        line(path, &[at(near), at(far)]);
    }
}

/// A snowflake: three lines through (`x`, `y`).
pub(super) fn flake(path: &mut PathBuilder, at: (f32, f32)) {
    flake_of(path, at, 1.5, 0.0);
}

/// A snowflake with arms `r` long, `turned` degrees round.
pub(super) fn flake_of(path: &mut PathBuilder, (x, y): (f32, f32), r: f32, turned: f32) {
    for angle in [30.0_f32, 90.0, 150.0] {
        let (sin, cos) = (angle + turned).to_radians().sin_cos();
        let (dx, dy) = (r * cos, r * sin);
        line(path, &[(x - dx, y - dy), (x + dx, y + dy)]);
    }
}

/// Half a sun on the horizon and an arrow over it, from `tail` to `head`.
fn horizon(body: &mut PathBuilder, legs: &mut PathBuilder, tail: f32, head: f32) {
    push_arc(body, 12.0, 17.0, 5.0, 180.0, 360.0);
    body.close();
    line(legs, &[(2.0, 17.0), (22.0, 17.0)]);
    line(legs, &[(7.5, 20.5), (16.5, 20.5)]);
    rays(
        legs,
        (12.0, 17.0),
        (7.3, 9.3),
        &[205.0, 245.0, 295.0, 335.0],
    );
    line(legs, &[(12.0, tail), (12.0, head)]);
    let wing = head + (tail - head).signum() * 2.6;
    line(legs, &[(9.4, wing), (12.0, head), (14.6, wing)]);
}

/// The lines of `glyph` for the Simple look, on the grid: all of it but
/// its small details.
pub(super) fn lines(glyph: Glyph) -> Option<Path> {
    let art = Art::of(glyph, false);
    let mut all = PathBuilder::new();
    for shape in [art.body, art.part, art.legs, art.line] {
        push(&mut all, shape);
    }
    all.finish()
}

impl Art {
    /// A `small` one has fewer pins and wider waves, which would run into
    /// one another.
    fn of(glyph: Glyph, small: bool) -> Self {
        let mut art = Self::default();
        let Self {
            body,
            part,
            legs,
            line: on,
            fine,
        } = &mut art;
        match glyph {
            Glyph::Cpu => {
                boxed(body, (5.5, 5.5), (18.5, 18.5), 2.0);
                boxed(part, (9.5, 9.5), (14.5, 14.5), 0.8);
                let pins: &[f32] = if small {
                    &[9.0, 15.0]
                } else {
                    &[8.5, 12.0, 15.5]
                };
                for &at in pins {
                    line(legs, &[(at, 2.0), (at, 5.5)]);
                    line(legs, &[(at, 18.5), (at, 22.0)]);
                    line(legs, &[(2.0, at), (5.5, at)]);
                    line(legs, &[(18.5, at), (22.0, at)]);
                }
                for (x, y) in [(7.5, 7.5), (16.5, 7.5), (7.5, 16.5), (16.5, 16.5)] {
                    fine.push_circle(x, y, 0.35);
                }
            }
            Glyph::Memory => {
                boxed(body, (2.0, 6.0), (22.0, 16.0), 1.4);
                for x in [4.8, 10.2, 15.6] {
                    boxed(part, (x, 8.3), (x + 3.6, 13.4), 0.5);
                    line(fine, &[(x + 1.8, 9.6), (x + 1.8, 12.1)]);
                }
                let pins: &[f32] = if small {
                    &[6.0, 12.0, 18.0]
                } else {
                    &[5.0, 8.5, 12.0, 15.5, 19.0]
                };
                for &x in pins {
                    line(legs, &[(x, 16.0), (x, 19.5)]);
                }
            }
            Glyph::Gpu => {
                boxed(body, (4.5, 6.0), (22.0, 17.0), 1.5);
                part.push_circle(12.0, 11.5, 3.7);
                line(legs, &[(2.0, 4.0), (4.5, 4.0), (4.5, 21.0)]);
                line(
                    legs,
                    &[(8.0, 17.0), (8.0, 20.0), (15.0, 20.0), (15.0, 17.0)],
                );
                for blade in [-90.0_f32, 30.0, 150.0] {
                    let (sin, cos) = blade.to_radians().sin_cos();
                    line(fine, &[(12.0, 11.5), (12.0 + 3.0 * cos, 11.5 + 3.0 * sin)]);
                }
                for y in [9.3, 11.5, 13.7] {
                    line(on, &[(18.2, y), (19.7, y)]);
                }
            }
            Glyph::Download | Glyph::Upload => {
                let (tail, wing, head) = match glyph {
                    Glyph::Download => (2.5, 8.6, 15.8),
                    _ => (15.6, 9.6, 2.3),
                };
                closed(
                    body,
                    &[
                        (9.8, tail),
                        (14.2, tail),
                        (14.2, wing),
                        (18.6, wing),
                        (12.0, head),
                        (5.4, wing),
                        (9.8, wing),
                    ],
                );
                boxed(part, (3.0, 18.0), (21.0, 21.6), 1.2);
                line(fine, &[(16.5, 19.8), (18.5, 19.8)]);
            }
            Glyph::Drive => {
                closed(
                    body,
                    &[
                        (5.5, 4.5),
                        (18.5, 4.5),
                        (22.0, 13.0),
                        (22.0, 19.5),
                        (2.0, 19.5),
                        (2.0, 13.0),
                    ],
                );
                line(on, &[(2.4, 13.0), (21.6, 13.0)]);
                part.push_circle(18.3, 16.3, 1.2);
                for x in [5.0, 7.0, 9.0] {
                    line(fine, &[(x, 15.3), (x, 17.3)]);
                }
                line(fine, &[(8.0, 7.0), (16.0, 7.0)]);
            }
            Glyph::Volume => {
                closed(
                    body,
                    &[
                        (2.5, 8.8),
                        (6.5, 8.8),
                        (12.0, 4.4),
                        (12.0, 19.6),
                        (6.5, 15.2),
                        (2.5, 15.2),
                    ],
                );
                line(on, &[(6.5, 9.3), (6.5, 14.7)]);
                push_arc(legs, 11.5, 12.0, 4.4, -42.0, 42.0);
                let outer = if small { 9.0 } else { 7.2 };
                push_arc(legs, 11.5, 12.0, outer, -45.0, 45.0);
                push_arc(fine, 11.5, 12.0, 10.2, -45.0, 45.0);
            }
            Glyph::Calendar => {
                boxed(body, (3.0, 4.5), (21.0, 21.5), 2.0);
                boxed(part, (3.0, 4.5), (21.0, 10.0), 2.0);
                boxed(part, (10.7, 12.1), (13.3, 14.7), 0.4);
                for x in [8.0, 16.0] {
                    line(legs, &[(x, 2.0), (x, 6.3)]);
                }
                for (x, y) in [(7.4, 13.4), (16.6, 13.4), (7.4, 17.8), (12.0, 17.8)] {
                    fine.push_circle(x, y, 0.55);
                }
            }
            Glyph::Clock => {
                body.push_circle(12.0, 12.0, 10.0);
                line(on, &[(12.0, 6.2), (12.0, 12.0), (16.0, 14.4)]);
                for hour in 0..12 {
                    let (sin, cos) = (hour as f32 * 30.0).to_radians().sin_cos();
                    let at = |r: f32| (12.0 + r * cos, 12.0 + r * sin);
                    line(fine, &[at(8.0), at(8.5)]);
                }
            }
            Glyph::Battery => {
                boxed(body, (2.0, 6.5), (19.5, 17.5), 2.0);
                for x in [4.6, 8.9] {
                    boxed(part, (x, 9.0), (x + 2.9, 15.0), 0.5);
                }
                line(legs, &[(22.2, 10.3), (22.2, 13.7)]);
                line(fine, &[(14.8, 9.4), (14.8, 14.6)]);
            }
            Glyph::Log => {
                closed(
                    body,
                    &[
                        (4.0, 2.5),
                        (15.0, 2.5),
                        (20.0, 7.5),
                        (20.0, 21.5),
                        (4.0, 21.5),
                    ],
                );
                closed(part, &[(15.0, 2.5), (20.0, 7.5), (15.0, 7.5)]);
                for (y, to) in [(10.5, 16.5), (14.0, 16.5), (17.5, 13.0)] {
                    line(on, &[(7.5, y), (to, y)]);
                }
                line(fine, &[(7.5, 6.8), (11.5, 6.8)]);
            }
            Glyph::Code => {
                boxed(body, (2.0, 3.5), (22.0, 20.5), 2.0);
                boxed(part, (2.0, 3.5), (22.0, 7.8), 2.0);
                line(on, &[(8.8, 11.0), (5.8, 14.0), (8.8, 17.0)]);
                line(on, &[(15.2, 11.0), (18.2, 14.0), (15.2, 17.0)]);
                line(on, &[(13.2, 10.6), (10.8, 17.4)]);
                for x in [4.6, 6.8, 9.0] {
                    fine.push_circle(x, 5.7, 0.45);
                }
            }
            Glyph::Console => {
                boxed(body, (2.0, 3.5), (22.0, 20.5), 2.0);
                boxed(part, (2.0, 3.5), (22.0, 7.8), 2.0);
                line(on, &[(6.0, 11.0), (9.0, 13.8), (6.0, 16.6)]);
                line(on, &[(11.5, 16.6), (17.5, 16.6)]);
                for x in [4.6, 6.8, 9.0] {
                    fine.push_circle(x, 5.7, 0.45);
                }
            }
            Glyph::Globe => {
                body.push_circle(12.0, 12.0, 10.0);
                line(on, &super::icon::globe_meridian());
                line(on, &[(2.2, 12.0), (21.8, 12.0)]);
                for (y, half) in [(7.0, 8.5), (17.0, 8.5)] {
                    line(fine, &[(12.0 - half, y), (12.0 + half, y)]);
                }
            }
            Glyph::Uptime => {
                body.push_circle(12.0, 12.0, 10.0);
                push_arc(on, 12.0, 12.8, 4.9, -52.0, 232.0);
                line(on, &[(12.0, 5.8), (12.0, 11.8)]);
                push_arc(fine, 12.0, 12.0, 8.3, -60.0, 20.0);
            }
            Glyph::Mosque => {
                // The hall and its dome, as one outline.
                let mut hall = vec![(6.0, 21.0), (6.0, 13.5)];
                for step in 0..=12 {
                    let (sin, cos) = (180.0 + step as f32 * 15.0).to_radians().sin_cos();
                    hall.push((12.0 + 4.6 * cos, 13.5 + 4.6 * sin));
                }
                hall.extend([(18.0, 13.5), (18.0, 21.0)]);
                closed(body, &hall);
                for x in [2.2, 19.6] {
                    closed(
                        part,
                        &[
                            (x, 21.0),
                            (x, 9.5),
                            (x + 1.1, 6.6),
                            (x + 2.2, 9.5),
                            (x + 2.2, 21.0),
                        ],
                    );
                    line(fine, &[(x, 12.5), (x + 2.2, 12.5)]);
                }
                // The door, and the finial with its crescent.
                line(
                    on,
                    &[
                        (10.4, 21.0),
                        (10.4, 17.6),
                        (12.0, 16.0),
                        (13.6, 17.6),
                        (13.6, 21.0),
                    ],
                );
                line(legs, &[(12.0, 8.9), (12.0, 6.6)]);
                push_arc(legs, 12.0, 4.9, 1.7, 60.0, 300.0);
                line(legs, &[(1.0, 21.0), (23.0, 21.0)]);
                for x in [8.0, 16.0] {
                    line(fine, &[(x, 16.4), (x, 18.2)]);
                }
            }
            Glyph::Sun => {
                body.push_circle(12.0, 12.0, 4.4);
                let round = [0.0, 45.0, 90.0, 135.0, 180.0, 225.0, 270.0, 315.0];
                rays(legs, (12.0, 12.0), (7.4, 10.0), &round);
                push_arc(fine, 12.0, 12.0, 2.4, 190.0, 260.0);
            }
            Glyph::Moon => {
                WHOLE.moon(body);
                for (x, y) in [(16.0, 7.0), (19.5, 11.0)] {
                    fine.push_circle(x, y, 0.5);
                }
            }
            Glyph::CloudSun => {
                BESIDE.cloud(body);
                body.push_circle(16.0, 7.6, 3.0);
                // None where the cloud is.
                rays(
                    legs,
                    (16.0, 7.6),
                    (4.8, 6.0),
                    &[225.0, 270.0, 315.0, 0.0, 45.0],
                );
            }
            Glyph::CloudMoon => {
                BESIDE.cloud(body);
                Put(11.75, 0.4, 0.5).moon(body);
            }
            Glyph::Cloud => {
                WHOLE.cloud(body);
                push_arc(fine, 12.5, 10.5, 3.4, 200.0, 270.0);
            }
            Glyph::Fog => {
                RAISED.cloud(body);
                line(legs, &[(4.0, 16.8), (20.0, 16.8)]);
                line(legs, &[(7.0, 20.3), (17.0, 20.3)]);
            }
            Glyph::Haze => {
                body.push_circle(12.0, 8.6, 3.6);
                rays(legs, (12.0, 8.6), (5.6, 7.6), &HAZE_RAYS);
                wave(legs, (4.0, 20.0), 15.8);
                wave(legs, (6.0, 18.0), 20.0);
            }
            Glyph::HazeMoon => {
                OVER_HAZE.moon(body);
                wave(legs, (4.0, 20.0), 15.8);
                wave(legs, (6.0, 18.0), 20.0);
            }
            Glyph::Drizzle => {
                RAISED.cloud(body);
                for (x, y) in [
                    (8.0, 16.3),
                    (12.0, 16.3),
                    (16.0, 16.3),
                    (10.0, 19.8),
                    (14.0, 19.8),
                ] {
                    line(legs, &[(x, y), (x - 0.5, y + 1.6)]);
                }
            }
            Glyph::Rain => {
                RAISED.cloud(body);
                for x in [9.0, 13.0, 17.0] {
                    line(legs, &[(x, 16.2), (x - 2.0, 21.6)]);
                }
            }
            Glyph::Sleet => {
                RAISED.cloud(body);
                for x in [8.8, 17.3] {
                    line(legs, &[(x, 16.2), (x - 1.5, 20.8)]);
                }
                flake(legs, (12.3, 19.0));
            }
            Glyph::Snow => {
                RAISED.cloud(body);
                for at in [(8.0, 17.8), (12.0, 20.3), (16.0, 17.8)] {
                    flake(legs, at);
                }
            }
            Glyph::Storm => {
                RAISED.cloud(body);
                line(
                    legs,
                    &[(13.2, 15.2), (10.6, 18.7), (13.4, 18.7), (11.2, 22.2)],
                );
                for x in [7.3, 17.6] {
                    line(legs, &[(x, 16.2), (x - 1.1, 19.6)]);
                }
            }
            Glyph::Thermometer => {
                // A tube into a bulb.
                line(body, &[(10.0, 14.04), (10.0, 5.0)]);
                WHOLE.arc(body, (12.0, 5.0), 2.0, (180.0, 360.0));
                body.line_to(14.0, 14.04);
                WHOLE.arc(body, (12.0, 17.5), 4.0, (-60.0, 240.0));
                body.close();
                part.push_circle(12.0, 17.5, 2.0);
                line(on, &[(12.0, 9.0), (12.0, 15.5)]);
                for (y, to) in [(5.5, 19.0), (8.5, 18.2), (11.5, 19.0)] {
                    line(legs, &[(16.8, y), (to, y)]);
                }
            }
            Glyph::Humidity => {
                // A point over a round, its sides touching the round.
                body.move_to(12.0, 3.0);
                WHOLE.arc(body, (12.0, 14.5), 6.5, (325.6, 574.4));
                body.close();
                push_arc(fine, 12.0, 14.5, 3.6, 100.0, 165.0);
            }
            Glyph::Wind => {
                // Each line ends in a curl: (its height, its end, the
                // curl's middle and size, how far it turns).
                let gusts = [
                    (8.5, 11.5, 6.0, 2.5, (90.0, -135.0)),
                    (12.5, 18.5, 9.7, 2.8, (90.0, -135.0)),
                    (16.5, 13.5, 19.0, 2.5, (270.0, 495.0)),
                ];
                for (y, end, middle, r, turn) in gusts {
                    let mut gust = PathBuilder::new();
                    gust.move_to(2.5, y);
                    WHOLE.arc(&mut gust, (end, middle), r, turn);
                    push(legs, gust);
                }
            }
            Glyph::Umbrella => {
                // A dome, its edge in three scallops.
                let mut dome = PathBuilder::new();
                WHOLE.arc(&mut dome, (12.0, 12.5), 9.5, (180.0, 360.0));
                for x in [18.333, 12.0, 5.667] {
                    WHOLE.arc(&mut dome, (x, 12.5), 3.167, (360.0, 180.0));
                }
                dome.close();
                push(body, dome);
                let mut handle = PathBuilder::new();
                handle.move_to(12.0, 9.4);
                handle.line_to(12.0, 19.3);
                WHOLE.arc(&mut handle, (14.0, 19.3), 2.0, (180.0, 0.0));
                push(legs, handle);
                line(legs, &[(12.0, 3.0), (12.0, 1.8)]);
            }
            Glyph::Sunrise => horizon(body, legs, 9.5, 3.0),
            Glyph::Sunset => horizon(body, legs, 3.0, 9.5),
        }
        art
    }
}

type Rgb = [f32; 3];

fn mix(from: Rgb, to: Rgb, share: f32) -> Rgb {
    std::array::from_fn(|n| from[n] + (to[n] - from[n]) * share)
}

fn color(rgb: Rgb, alpha: f32) -> Color {
    let [r, g, b] = rgb.map(|c| c.clamp(0.0, 1.0));
    Color::from_rgba(r, g, b, alpha).unwrap_or(Color::TRANSPARENT)
}

fn ink(rgb: Rgb, alpha: f32) -> Paint<'static> {
    solid(color(rgb, alpha))
}

/// Colours one after another over the grid: straight down, or from the left
/// top to the right bottom.
fn across(down: bool, stops: &[(f32, Rgb, f32)]) -> Paint<'static> {
    let to = Point::from_xy(if down { 0.0 } else { GRID }, GRID);
    let stops: Vec<_> = stops
        .iter()
        .map(|&(at, rgb, alpha)| GradientStop::new(at, color(rgb, alpha)))
        .collect();
    let first = stops.first().map(|_| Paint {
        anti_alias: true,
        ..Paint::default()
    });
    let mut paint = first.unwrap_or_default();
    let from = Point::from_xy(0.0, 0.0);
    if let Some(shader) =
        LinearGradient::new(from, to, stops, SpreadMode::Pad, Transform::identity())
    {
        paint.shader = shader;
    }
    paint
}

/// One icon being painted: its shapes, and the picture they go on.
struct Canvas {
    pixmap: Pixmap,
    /// From the grid to the picture.
    place: Transform,
    body: Option<Path>,
    part: Option<Path>,
    legs: Option<Path>,
    line: Option<Path>,
    fine: Option<Path>,
}

impl Canvas {
    fn fill(&mut self, shape: fn(&Self) -> &Option<Path>, paint: &Paint<'_>) {
        if let Some(path) = shape(self).clone() {
            self.pixmap
                .fill_path(&path, paint, FillRule::Winding, self.place, None);
        }
    }

    /// Lines `width` units of the grid thick.
    fn stroke(&mut self, shape: fn(&Self) -> &Option<Path>, paint: &Paint<'_>, width: f32) {
        self.stroke_moved(shape, paint, width, 0.0);
    }

    /// The same, `right` units to the right.
    fn stroke_moved(
        &mut self,
        shape: fn(&Self) -> &Option<Path>,
        paint: &Paint<'_>,
        width: f32,
        right: f32,
    ) {
        let stroke = Stroke {
            width,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        if let Some(path) = shape(self).clone() {
            let place = self.place.pre_translate(right, 0.0);
            self.pixmap.stroke_path(&path, paint, &stroke, place, None);
        }
    }
}

const BODY: fn(&Canvas) -> &Option<Path> = |c| &c.body;
const PART: fn(&Canvas) -> &Option<Path> = |c| &c.part;
const LEGS: fn(&Canvas) -> &Option<Path> = |c| &c.legs;
const LINE: fn(&Canvas) -> &Option<Path> = |c| &c.line;
const FINE: fn(&Canvas) -> &Option<Path> = |c| &c.fine;

/// Draws `glyph` in `look` in the square `area`, its lines `thickness`
/// pixels wide, in `main` and, where a look has two colours, `second`.
pub(super) fn paint(
    glyph: Glyph,
    look: WidgetIcons,
    area: Px,
    thickness: f32,
    (main, second): (Color, Color),
    onto: &mut Pixmap,
) {
    // On a picture of its own, because some looks cut holes in it.
    let (left, top) = (area.x.floor(), area.y.floor());
    let side = (area.x - left + area.w).max(area.y - top + area.h).ceil() as u32;
    let Some(pixmap) = Pixmap::new(side, side) else {
        return;
    };
    let unit = area.w / GRID;
    let small = area.w < DETAILS_FROM;
    let art = Art::of(glyph, small);
    let mut canvas = Canvas {
        pixmap,
        place: Transform::from_row(unit, 0.0, 0.0, unit, area.x - left, area.y - top),
        body: art.body.finish(),
        part: art.part.finish(),
        legs: art.legs.finish(),
        line: art.line.finish(),
        fine: art.fine.finish().filter(|_| !small),
    };
    let rgb = |c: Color| [c.red(), c.green(), c.blue()];
    // Never thinner than what still shows, nor so thick that it closes up.
    let width = (thickness / unit).clamp(1.2, 3.0);
    let (a, b) = (rgb(main), rgb(second));
    match look {
        // Drawn as lines, by the element itself.
        WidgetIcons::Simple => {}
        WidgetIcons::Detailed => detailed(&mut canvas, a, width),
        WidgetIcons::Shaded => shaded(&mut canvas, a, width),
        WidgetIcons::Neon => neon(&mut canvas, a, width),
        WidgetIcons::Hologram => hologram(&mut canvas, a, b, width),
        WidgetIcons::Duotone => duotone(&mut canvas, a, b, width),
        WidgetIcons::Glass => glass(&mut canvas, a, width),
        WidgetIcons::Metal => metal(&mut canvas, width),
        WidgetIcons::Mono => mono(&mut canvas, a, glyph, width),
    }
    let shown = PixmapPaint {
        opacity: main.alpha(),
        ..PixmapPaint::default()
    };
    onto.draw_pixmap(
        left as i32,
        top as i32,
        canvas.pixmap.as_ref(),
        &shown,
        Transform::identity(),
        None,
    );
}

/// The outline over a soft fill, the parts stronger.
fn detailed(c: &mut Canvas, a: Rgb, width: f32) {
    c.fill(BODY, &ink(a, 0.2));
    c.fill(PART, &ink(a, 0.6));
    for shape in [BODY, LEGS, LINE] {
        c.stroke(shape, &ink(a, 1.0), width);
    }
    c.stroke(FINE, &ink(mix(a, LIGHT, 0.35), 0.95), width * 0.7);
}

/// Solid, with the light from the left top.
fn shaded(c: &mut Canvas, a: Rgb, width: f32) {
    c.stroke(LEGS, &ink(mix(a, DARK, 0.25), 1.0), width);
    let lit = [
        (0.0, mix(a, LIGHT, 0.5), 1.0),
        (0.45, a, 1.0),
        (1.0, mix(a, DARK, 0.6), 1.0),
    ];
    c.fill(BODY, &across(false, &lit));
    let sunk = [
        (0.2, mix(a, DARK, 0.75), 1.0),
        (0.8, mix(a, DARK, 0.45), 1.0),
    ];
    c.fill(PART, &across(false, &sunk));
    c.stroke(LINE, &ink(mix(a, DARK, 0.8), 1.0), width);
    c.stroke(FINE, &ink(mix(a, LIGHT, 0.6), 0.9), width * 0.65);
    let rim = [
        (0.0, mix(a, LIGHT, 0.8), 1.0),
        (0.5, mix(a, LIGHT, 0.1), 0.5),
        (1.0, mix(a, DARK, 0.7), 1.0),
    ];
    c.stroke(BODY, &across(false, &rim), width * 0.6);
}

/// Bright tubes in their own glow.
fn neon(c: &mut Canvas, a: Rgb, width: f32) {
    let tubes = [BODY, LEGS, LINE, PART];
    for (wider, alpha) in [(4.2_f32, 0.07), (3.0, 0.12), (2.0, 0.22)] {
        for tube in tubes {
            c.stroke(tube, &ink(a, alpha), wider * width.min(2.0));
        }
    }
    for tube in tubes {
        c.stroke(tube, &ink(a, 1.0), width);
    }
    for tube in tubes {
        c.stroke(tube, &ink(mix(a, LIGHT, 0.75), 1.0), width * 0.45);
    }
}

/// See-through, one colour into the other, a little doubled and lined.
fn hologram(c: &mut Canvas, a: Rgb, b: Rgb, width: f32) {
    let fade = |alpha| {
        let stops = [
            (0.0, mix(a, LIGHT, 0.25), alpha),
            (1.0, mix(b, LIGHT, 0.25), alpha),
        ];
        across(true, &stops)
    };
    c.fill(BODY, &fade(0.34));
    c.fill(PART, &fade(0.55));
    let lines = [BODY, LEGS, LINE];
    for shape in lines {
        c.stroke_moved(shape, &ink(b, 0.55), width * 0.8, width * 0.7);
    }
    for shape in lines {
        c.stroke(shape, &fade(1.0), width * 0.9);
    }
    let across = c.pixmap.width() as usize;
    let every = (across as f32 / 9.0).round().max(2.0) as usize;
    let dim = |part: u8| (u16::from(part) * 184 / 255) as u8;
    for row in c.pixmap.pixels_mut().chunks_mut(across).step_by(every) {
        for pixel in row {
            let [r, g, b, a] = [pixel.red(), pixel.green(), pixel.blue(), pixel.alpha()].map(dim);
            if let Some(dimmed) = PremultipliedColorU8::from_rgba(r, g, b, a) {
                *pixel = dimmed;
            }
        }
    }
}

/// The body in the second colour, what is on it in the first.
fn duotone(c: &mut Canvas, a: Rgb, b: Rgb, width: f32) {
    c.fill(BODY, &ink(b, 0.62));
    c.fill(PART, &ink(a, 1.0));
    c.stroke(LEGS, &ink(a, 1.0), width * 1.1);
    c.stroke(LINE, &ink(a, 1.0), width * 1.2);
}

/// A tinted pane with a bright rim.
fn glass(c: &mut Canvas, a: Rgb, width: f32) {
    let pane = [(0.0, LIGHT, 0.5), (0.45, a, 0.3), (1.0, a, 0.16)];
    c.fill(BODY, &across(false, &pane));
    let part = [(0.0, mix(a, LIGHT, 0.5), 0.95), (1.0, a, 0.75)];
    c.fill(PART, &across(false, &part));
    c.stroke(LEGS, &ink(mix(a, LIGHT, 0.45), 0.9), width);
    c.stroke(LINE, &ink(mix(a, LIGHT, 0.7), 1.0), width);
    let rim = [
        (0.0, LIGHT, 0.95),
        (0.5, mix(a, LIGHT, 0.3), 0.45),
        (1.0, mix(a, LIGHT, 0.6), 0.8),
    ];
    c.stroke(BODY, &across(false, &rim), width * 0.7);
}

/// Steel, whatever the colours.
fn metal(c: &mut Canvas, width: f32) {
    let steel = |v: f32| mix([0.0; 3], [1.0, 1.02, 1.06], v);
    c.stroke(LEGS, &ink(steel(0.7), 1.0), width * 1.1);
    let bands = [
        (0.0, 0.93),
        (0.42, 0.62),
        (0.5, 0.42),
        (0.56, 0.74),
        (1.0, 0.48),
    ]
    .map(|(at, v)| (at, steel(v), 1.0));
    c.fill(BODY, &across(true, &bands));
    c.fill(
        PART,
        &across(true, &[(0.2, steel(0.13), 1.0), (0.9, steel(0.32), 1.0)]),
    );
    c.stroke(LINE, &ink(steel(0.12), 1.0), width * 1.1);
    c.stroke(FINE, &ink(steel(0.85), 0.9), width * 0.6);
    c.stroke(
        BODY,
        &across(true, &[(0.0, LIGHT, 1.0), (1.0, steel(0.3), 1.0)]),
        width * 0.5,
    );
}

/// One solid colour, what is on the body cut out of it.
fn mono(c: &mut Canvas, a: Rgb, glyph: Glyph, width: f32) {
    let whole = ink(a, 1.0);
    let mut cut = ink(DARK, 1.0);
    cut.blend_mode = BlendMode::DestinationOut;
    c.fill(BODY, &whole);
    // The tray under an arrow is no part of it.
    let beside = matches!(glyph, Glyph::Download | Glyph::Upload);
    c.fill(PART, if beside { &whole } else { &cut });
    c.stroke(LINE, &cut, width * 1.15);
    c.stroke(LEGS, &whole, width * 1.15);
    // A detail is seen on what it lies on: in a hole it is solid.
    let in_a_hole = matches!(
        glyph,
        Glyph::Gpu | Glyph::Memory | Glyph::Code | Glyph::Console | Glyph::Volume
    );
    c.stroke(FINE, if in_a_hole { &whole } else { &cut }, width * 0.8);
    // A bar cut off the top leaves its edge.
    if matches!(glyph, Glyph::Calendar | Glyph::Code | Glyph::Console) {
        c.stroke(BODY, &whole, width * 0.7);
    }
}
