//! The weather's drawings in colours of their own (docs/specs/elements.md
//! §4.25): each one made of pieces, each piece one thing (the sun, a cloud,
//! the rain) in that thing's colours, and the looks they are painted in.

use tiny_skia::{
    BlendMode, Color, FillRule, GradientStop, LineCap, LineJoin, LinearGradient, Paint, Path,
    PathBuilder, Pixmap, PixmapPaint, Point, RadialGradient, Rect, SpreadMode, Stroke, Transform,
};

use super::icon::{GRID, Glyph};
use super::icon_art::{
    DETAILS_FROM, HAZE_RAYS, OVER_HAZE, Put, RAISED, WHOLE, flake, flake_of, line, push, rays, wave,
};
use super::{Px, solid};
use crate::theme::pigment::sky::{
    BOLT, CLOUD, DUST, GLOOM, HEAT, MIST, MOON, RAIN, SHADE, SNOW, SUN, Tint,
};
use crate::theme::pigment::{DARK, LIGHT};

/// How an icon of the weather is painted in its own colours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkyLook {
    /// Filled and shaded, the sun and the moon in their own light.
    Colour,
    /// Panes of tinted glass with a bright rim.
    Glass,
    /// Lines, each thing's in its own colour.
    Lines,
    /// The same lines as glowing tubes.
    Neon,
}

impl SkyLook {
    /// Every look and the word a skin has for it.
    pub const NAMES: [(&'static str, Self); 4] = [
        ("colour", Self::Colour),
        ("glass", Self::Glass),
        ("lines", Self::Lines),
        ("neon", Self::Neon),
    ];

    pub fn named(name: &str) -> Option<Self> {
        let found = Self::NAMES.iter().find(|(word, _)| *word == name);
        found.map(|(_, look)| *look)
    }
}

/// A cloud low and to the left, the sun or the moon behind its shoulder.
const LOW: Put = Put(1.6, 5.0, 0.8);

/// How a piece is made.
#[derive(Clone, Copy, PartialEq)]
enum Made {
    /// A closed shape.
    Solid,
    /// A closed shape that gives light.
    Orb,
    /// Lines, this many times as thick as an icon's lines are.
    Line(f32),
}

struct Piece {
    tint: Tint,
    made: Made,
    path: Path,
}

/// A drawing, its pieces from the back to the front.
#[derive(Default)]
struct Sky(Vec<Piece>);

/// The moment a drawing that moves is drawn at; none, and it stands still.
#[derive(Clone, Copy)]
struct Motion(Option<f32>);

/// Seconds after which every motion is where it began: each goes round a
/// whole number of times in it, so the drawing has no seam and its moment
/// can be counted within one loop, however long the PC has been on.
pub(super) const LOOP: f32 = 12.0;

impl Motion {
    /// Between -1 and 1, round once in `seconds`, `ahead` of a turn early.
    fn sway(self, seconds: f32, ahead: f32) -> f32 {
        self.0.map_or(0.0, |t| {
            ((t / seconds + ahead) * std::f32::consts::TAU).sin()
        })
    }

    /// From 0 up to 1 and again, once in `seconds`; none while it stands
    /// still.
    fn through(self, seconds: f32, ahead: f32) -> Option<f32> {
        self.0.map(|t| (t / seconds + ahead).rem_euclid(1.0))
    }
}

impl Sky {
    fn add(&mut self, tint: Tint, made: Made, draw: impl FnOnce(&mut PathBuilder)) {
        let mut shape = PathBuilder::new();
        draw(&mut shape);
        if let Some(path) = shape.finish() {
            self.0.push(Piece { tint, made, path });
        }
    }

    fn solid(&mut self, tint: Tint, draw: impl FnOnce(&mut PathBuilder)) {
        self.add(tint, Made::Solid, draw);
    }

    fn lines(&mut self, tint: Tint, thick: f32, draw: impl FnOnce(&mut PathBuilder)) {
        self.add(tint, Made::Line(thick), draw);
    }

    /// A sun at `centre`, its rays from `near` to `far` of it; moving,
    /// the rays go slowly round, every other one reaching out as the ones
    /// between draw in, and the sun swells a little.
    fn sun(&mut self, centre: (f32, f32), r: f32, reach: (f32, f32), at: Motion) {
        // An eighth of a turn and the rays are where they were.
        let turned = at.through(6.0, 0.0).unwrap_or(0.0) * 45.0;
        let breath = 0.4 * at.sway(3.0, 0.0);
        let (near, far) = reach;
        let long = [0.0, 90.0, 180.0, 270.0].map(|a| a + turned);
        let short = [45.0, 135.0, 225.0, 315.0].map(|a| a + turned);
        let r = r * (1.0 + 0.04 * at.sway(3.0, 0.25));
        self.lines(SUN, 1.0, |p| {
            rays(p, centre, (near, far + breath), &long);
            rays(p, centre, (near, far - breath), &short);
        });
        self.add(SUN, Made::Orb, |p| p.push_circle(centre.0, centre.1, r));
    }

    /// `put` as the air carries it at this moment: a slow drift with a
    /// quicker, smaller one on it, a rise and fall, and a breath.
    fn carried(put: Put, at: Motion, ahead: f32) -> Put {
        let aside = 0.5 * at.sway(LOOP, ahead) + 0.15 * at.sway(4.0, ahead + 0.3);
        let up = 0.12 * at.sway(6.0, ahead + 0.25);
        let breath = 1.0 + 0.012 * at.sway(6.0, ahead);
        // It breathes about its middle, not its corner.
        let (dx, dy) = (12.0 * put.2 * (1.0 - breath), 12.0 * put.2 * (1.0 - breath));
        Put(put.0 + aside + dx, put.1 + up + dy, put.2 * breath)
    }

    /// The cloud `put`, drifting a little to and fro while it moves.
    fn cloud(&mut self, tint: Tint, put: Put, at: Motion, ahead: f32) {
        let put = Self::carried(put, at, ahead);
        self.solid(tint, |p| put.cloud(p));
    }

    /// A cloud with what falls from it under it; moving, it stays over
    /// what falls and only rises, falls and breathes.
    fn raised(&mut self, tint: Tint, at: Motion) {
        let moved = Self::carried(RAISED, at, 0.0);
        // Half as far aside as a cloud with nothing under it.
        let put = Put((RAISED.0 + moved.0) / 2.0, moved.1, moved.2);
        self.solid(tint, |p| put.cloud(p));
    }

    /// Rain from (`x`, 16.2), each line `(x, how far left, how far down)`;
    /// moving, a drop falls down its line faster and faster, one after
    /// another, and where it lands a small splash opens and is gone.
    fn rain(&mut self, thick: f32, drops: &[(f32, f32, f32)], at: Motion) {
        let moment = |n: usize| at.through(1.0, n as f32 * 0.37);
        self.lines(RAIN, thick, |p| {
            for (n, &(x, left, down)) in drops.iter().enumerate() {
                // Half the line long, from above its top to under its end,
                // and all the way down in two thirds of its time.
                let (from, to) = match moment(n) {
                    Some(through) => {
                        let fallen = (through / FALL).min(1.0);
                        let head = fallen * fallen.sqrt() * 1.5;
                        ((head - 0.5).max(0.0), head.min(1.0))
                    }
                    None => (0.0, 1.0),
                };
                if to - from > 0.05 {
                    let on = |part: f32| (x - left * part, 16.2 + down * part);
                    line(p, &[on(from), on(to)]);
                }
            }
        });
        if at.0.is_none() {
            return;
        }
        self.lines(RAIN, thick * 0.6, |p| {
            for (n, &(x, left, down)) in drops.iter().enumerate() {
                let Some(through) = moment(n).filter(|through| *through > FALL) else {
                    continue;
                };
                // Out from where it landed, and fading as it opens.
                let opened = (through - FALL) / (1.0 - FALL);
                let (cx, cy) = (x - left, 16.2 + down);
                let (near, far) = (1.2 * opened, 1.2 * opened + 0.6 * (1.0 - opened));
                if far - near > 0.08 {
                    for side in [-1.0, 1.0] {
                        let on = |out: f32| (cx + side * out, cy - 0.45 * out);
                        line(p, &[on(near), on(far)]);
                    }
                }
            }
        });
    }

    /// Snow under a raised cloud, each flake `(x, ahead)`: it comes small
    /// out of the cloud, falls swaying and turning, and is gone small at
    /// the foot, so none appears or vanishes at once.
    fn snow(&mut self, flakes: &[(f32, f32)], at: Motion) {
        self.lines(SNOW, 0.9, |p| {
            for &(x, ahead) in flakes {
                let Some(through) = at.through(6.0, ahead) else {
                    continue;
                };
                let r = 1.5 * (through * std::f32::consts::PI).sin().sqrt();
                if r > 0.15 {
                    let aside = 0.8 * at.sway(3.0, ahead * 2.0);
                    // A sixth of a turn and a flake is as it was.
                    let turned = at.through(3.0, ahead).unwrap_or(0.0) * 60.0;
                    flake_of(p, (x + aside, 16.4 + 5.0 * through), r, turned);
                }
            }
        });
    }

    /// Half a sun on the horizon and an arrow over it, from `tail` to
    /// `head`.
    fn horizon(&mut self, tail: f32, head: f32) {
        let up = [205.0, 245.0, 295.0, 335.0];
        self.lines(SUN, 1.0, |p| rays(p, (12.0, 17.0), (7.3, 9.3), &up));
        self.add(SUN, Made::Orb, |p| {
            WHOLE.arc(p, (12.0, 17.0), 5.0, (180.0, 360.0));
            p.close();
        });
        self.lines(MIST, 1.0, |p| {
            line(p, &[(2.0, 17.0), (22.0, 17.0)]);
            line(p, &[(7.5, 20.5), (16.5, 20.5)]);
        });
        let wing = head + (tail - head).signum() * 2.6;
        self.lines(BOLT, 1.1, |p| {
            line(p, &[(12.0, tail), (12.0, head)]);
            line(p, &[(9.4, wing), (12.0, head), (14.6, wing)]);
        });
    }

    /// Two waves of dust in the air, sliding past each other.
    fn dust(&mut self, at: Motion) {
        self.lines(DUST, 1.2, |p| {
            let (upper, lower) = (0.7 * at.sway(6.0, 0.0), 0.7 * at.sway(6.0, 0.5));
            wave(p, (4.0 + upper, 20.0 + upper), 15.8);
            wave(p, (6.0 + lower, 18.0 + lower), 20.0);
        });
    }

    /// `glyph` in pieces, if it is one of the weather's. A `small` one has
    /// no small details. With a moment in `at` it is drawn as it is then:
    /// the sun's rays go round, clouds drift, rain falls, snow sways, stars
    /// twinkle and lightning flickers.
    fn of(glyph: Glyph, small: bool, at: Motion) -> Option<Self> {
        let mut sky = Self::default();
        match glyph {
            Glyph::Sun => sky.sun((12.0, 12.0), 4.6, (7.3, 9.9), at),
            Glyph::Moon => {
                sky.add(MOON, Made::Orb, |p| WHOLE.moon(p));
                if !small {
                    sky.lines(MOON, 0.8, |p| {
                        // Each in its own time, so they never blink as one.
                        let stars = [(16.6, 6.6, 1.3, 2.4, 0.0), (20.2, 11.4, 0.9, 4.0, 0.4)];
                        for (x, y, r, seconds, ahead) in stars {
                            let r = r * (0.7 + 0.3 * at.sway(seconds, ahead));
                            let r = if at.0.is_some() { r } else { r / 0.7 };
                            line(p, &[(x - r, y), (x + r, y)]);
                            line(p, &[(x, y - r), (x, y + r)]);
                        }
                    });
                }
            }
            Glyph::CloudSun => {
                sky.sun((15.4, 8.5), 3.5, (5.2, 6.9), at);
                sky.cloud(CLOUD, LOW, at, 0.0);
            }
            Glyph::CloudMoon => {
                sky.add(MOON, Made::Orb, |p| Put(10.2, 1.0, 0.52).moon(p));
                sky.cloud(CLOUD, LOW, at, 0.0);
            }
            Glyph::Cloud => {
                sky.cloud(GLOOM, Put(7.5, 1.2, 0.66), at, 0.5);
                sky.cloud(CLOUD, Put(0.0, 3.4, 0.92), at, 0.0);
            }
            Glyph::Fog => {
                sky.raised(CLOUD, at);
                sky.lines(MIST, 1.1, |p| {
                    // The two banks slide past each other, and each grows
                    // and thins as it goes.
                    let (upper, lower) = (0.8 * at.sway(6.0, 0.0), 0.8 * at.sway(6.0, 0.5));
                    let (wide, thin) = (0.6 * at.sway(4.0, 0.25), 0.6 * at.sway(4.0, 0.75));
                    line(
                        p,
                        &[(4.0 + upper - wide, 16.6), (20.0 + upper + wide, 16.6)],
                    );
                    line(
                        p,
                        &[(6.5 + lower - thin, 19.9), (17.5 + lower + thin, 19.9)],
                    );
                });
            }
            Glyph::Haze => {
                sky.lines(SUN, 1.0, |p| rays(p, (12.0, 8.6), (5.6, 7.6), &HAZE_RAYS));
                let r = 3.6 * (1.0 + 0.05 * at.sway(3.0, 0.0));
                sky.add(SUN, Made::Orb, |p| p.push_circle(12.0, 8.6, r));
                sky.dust(at);
            }
            Glyph::HazeMoon => {
                sky.add(MOON, Made::Orb, |p| OVER_HAZE.moon(p));
                sky.dust(at);
            }
            Glyph::Drizzle => {
                sky.raised(CLOUD, at);
                sky.lines(RAIN, 1.1, |p| {
                    // Moving, each drop falls and comes again from the
                    // top, short where it comes and where it goes.
                    let fallen = at.through(1.5, 0.0).map(|through| through * 5.0);
                    for (x, y) in [
                        (8.0, 16.3),
                        (12.0, 16.3),
                        (16.0, 16.3),
                        (10.0, 19.8),
                        (14.0, 19.8),
                    ] {
                        let (y, long) = match fallen {
                            Some(fallen) => {
                                let down = (y - 16.3 + fallen).rem_euclid(5.0);
                                let long = (down / 5.0 * std::f32::consts::PI).sin().sqrt();
                                (16.3 + down, long)
                            }
                            None => (y, 1.0),
                        };
                        if long > 0.1 {
                            line(p, &[(x, y), (x - 0.5 * long, y + 1.6 * long)]);
                        }
                    }
                });
            }
            Glyph::Rain => {
                sky.raised(GLOOM, at);
                let drops = [(9.0, 2.0, 5.4), (13.0, 2.0, 5.4), (17.0, 2.0, 5.4)];
                sky.rain(1.25, &drops, at);
            }
            Glyph::Sleet => {
                sky.raised(GLOOM, at);
                sky.rain(1.2, &[(8.8, 1.5, 4.6), (17.3, 1.5, 4.6)], at);
                if at.0.is_some() {
                    sky.snow(&[(12.3, 0.0), (12.9, 0.5)], at);
                } else {
                    sky.lines(SNOW, 0.9, |p| flake(p, (12.3, 19.0)));
                }
            }
            Glyph::Snow => {
                sky.raised(CLOUD, at);
                if at.0.is_some() {
                    let flakes = [
                        (8.0, 0.0),
                        (12.0, 0.35),
                        (16.0, 0.7),
                        (10.0, 0.55),
                        (14.0, 0.15),
                    ];
                    sky.snow(&flakes, at);
                } else {
                    sky.lines(SNOW, 0.9, |p| {
                        for at in [(8.0, 17.8), (12.0, 20.3), (16.0, 17.8)] {
                            flake(p, at);
                        }
                    });
                }
            }
            Glyph::Storm => {
                sky.raised(GLOOM, at);
                sky.rain(1.2, &[(7.0, 1.1, 3.4), (18.6, 1.1, 3.4)], at);
                // Moving, the lightning is gone twice in a blink, now and
                // then.
                let flicker = at.through(3.0, 0.0).unwrap_or(0.0);
                let dark = (0.62..0.68).contains(&flicker) || (0.76..0.86).contains(&flicker);
                sky.solid(BOLT, |p| {
                    if dark {
                        return;
                    }
                    line(
                        p,
                        &[
                            (12.4, 13.6),
                            (15.2, 13.6),
                            (13.5, 16.9),
                            (16.0, 16.9),
                            (10.6, 22.7),
                            (11.9, 18.7),
                            (9.5, 18.7),
                        ],
                    );
                    p.close();
                });
            }
            Glyph::Thermometer => {
                // A tube into a bulb, and what has risen in it.
                sky.solid(CLOUD, |p| {
                    line(p, &[(10.0, 14.04), (10.0, 5.0)]);
                    WHOLE.arc(p, (12.0, 5.0), 2.0, (180.0, 360.0));
                    p.line_to(14.0, 14.04);
                    WHOLE.arc(p, (12.0, 17.5), 4.0, (-60.0, 240.0));
                    p.close();
                });
                sky.solid(HEAT, |p| p.push_circle(12.0, 17.5, 2.2));
                sky.lines(HEAT, 1.2, |p| line(p, &[(12.0, 9.0), (12.0, 15.5)]));
                sky.lines(MIST, 0.9, |p| {
                    for (y, to) in [(5.5, 19.0), (8.5, 18.2), (11.5, 19.0)] {
                        line(p, &[(16.8, y), (to, y)]);
                    }
                });
            }
            Glyph::Humidity => {
                // A point over a round, its sides touching the round.
                sky.solid(RAIN, |p| {
                    p.move_to(12.0, 3.0);
                    WHOLE.arc(p, (12.0, 14.5), 6.5, (325.6, 574.4));
                    p.close();
                });
                if !small {
                    sky.lines(SNOW, 0.8, |p| {
                        WHOLE.arc(p, (12.0, 14.5), 3.6, (100.0, 165.0));
                    });
                }
            }
            Glyph::Wind => {
                // Each line ends in a curl: (its height, its end, the
                // curl's middle and size, how far it turns).
                let gusts = [
                    (8.5, 11.5, 6.0, 2.5, (90.0, -135.0)),
                    (12.5, 18.5, 9.7, 2.8, (90.0, -135.0)),
                    (16.5, 13.5, 19.0, 2.5, (270.0, 495.0)),
                ];
                sky.lines(MIST, 1.1, |p| {
                    for (y, end, middle, r, turn) in gusts {
                        let mut gust = PathBuilder::new();
                        gust.move_to(2.5, y);
                        WHOLE.arc(&mut gust, (end, middle), r, turn);
                        push(p, gust);
                    }
                });
            }
            Glyph::Umbrella => {
                sky.lines(MIST, 1.1, |p| {
                    let mut handle = PathBuilder::new();
                    handle.move_to(12.0, 9.4);
                    handle.line_to(12.0, 19.3);
                    WHOLE.arc(&mut handle, (14.0, 19.3), 2.0, (180.0, 0.0));
                    push(p, handle);
                    line(p, &[(12.0, 3.0), (12.0, 1.8)]);
                });
                // A dome, its edge in three scallops.
                sky.solid(SHADE, |p| {
                    let mut dome = PathBuilder::new();
                    WHOLE.arc(&mut dome, (12.0, 12.5), 9.5, (180.0, 360.0));
                    for x in [18.333, 12.0, 5.667] {
                        WHOLE.arc(&mut dome, (x, 12.5), 3.167, (360.0, 180.0));
                    }
                    dome.close();
                    push(p, dome);
                });
            }
            Glyph::Sunrise => sky.horizon(9.5, 3.0),
            Glyph::Sunset => sky.horizon(3.0, 9.5),
            _ => return None,
        }
        Some(sky)
    }
}

/// The part of a raindrop's time it falls in; in the rest its splash
/// opens.
const FALL: f32 = 0.67;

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

fn stops(of: &[(f32, Rgb, f32)]) -> Vec<GradientStop> {
    of.iter()
        .map(|&(at, rgb, alpha)| GradientStop::new(at, color(rgb, alpha)))
        .collect()
}

fn shaded(shader: Option<tiny_skia::Shader<'static>>, or: (Rgb, f32)) -> Paint<'static> {
    let mut paint = ink(or.0, or.1);
    if let Some(shader) = shader {
        paint.shader = shader;
    }
    paint
}

/// Colours one after another down `over`, the light a little from the left.
fn down(over: Rect, of: &[(f32, Rgb, f32)]) -> Paint<'static> {
    let lean = over.width() * 0.2;
    let middle = over.left() + over.width() / 2.0;
    let from = Point::from_xy(middle - lean, over.top());
    let to = Point::from_xy(middle + lean, over.bottom());
    let last = of
        .last()
        .map_or((LIGHT, 1.0), |&(_, rgb, alpha)| (rgb, alpha));
    let shader = LinearGradient::new(from, to, stops(of), SpreadMode::Pad, Transform::identity());
    shaded(shader, last)
}

/// Colours one after another out from `centre` to `r` of it.
fn out(centre: (f32, f32), r: f32, of: &[(f32, Rgb, f32)]) -> Paint<'static> {
    let at = Point::from_xy(centre.0, centre.1);
    let last = of
        .last()
        .map_or((LIGHT, 1.0), |&(_, rgb, alpha)| (rgb, alpha));
    let shader = RadialGradient::new(
        at,
        0.0,
        at,
        r,
        stops(of),
        SpreadMode::Pad,
        Transform::identity(),
    );
    shaded(shader, last)
}

/// One drawing being painted, on a picture of its own.
struct Canvas {
    pixmap: Pixmap,
    /// From the grid to the picture.
    place: Transform,
    /// An icon's line, in units of the grid.
    width: f32,
}

impl Canvas {
    fn fill(&mut self, path: &Path, paint: &Paint<'_>) {
        self.pixmap
            .fill_path(path, paint, FillRule::Winding, self.place, None);
    }

    fn stroke(&mut self, path: &Path, paint: &Paint<'_>, width: f32) {
        let stroke = Stroke {
            width,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        self.pixmap
            .stroke_path(path, paint, &stroke, self.place, None);
    }

    /// The light round an orb.
    fn shine(&mut self, piece: &Piece, strength: f32) {
        let over = piece.path.bounds();
        let centre = (
            over.left() + over.width() / 2.0,
            over.top() + over.height() / 2.0,
        );
        // No further than the icon's own edge, where it would be cut off.
        let edge = centre
            .0
            .min(centre.1)
            .min(GRID - centre.0)
            .min(GRID - centre.1);
        let r = (over.width().max(over.height()) * 0.95).min(edge);
        let base = piece.tint.base;
        let glow = [(0.4, base, strength), (1.0, base, 0.0)];
        let mut round = PathBuilder::new();
        round.push_circle(centre.0, centre.1, r);
        if let Some(round) = round.finish() {
            self.fill(&round, &out(centre, r, &glow));
        }
    }

    /// Filled and shaded.
    fn colour(&mut self, piece: &Piece) {
        let Tint { light, base, dark } = piece.tint;
        let over = piece.path.bounds();
        match piece.made {
            Made::Line(thick) => self.stroke(&piece.path, &ink(base, 1.0), self.width * thick),
            Made::Orb => {
                self.shine(piece, 0.4);
                let lit = (
                    over.left() + over.width() * 0.35,
                    over.top() + over.height() * 0.3,
                );
                let r = over.width().max(over.height()) * 0.8;
                let ball = [(0.0, light, 1.0), (0.55, base, 1.0), (1.0, dark, 1.0)];
                self.fill(&piece.path, &out(lit, r, &ball));
            }
            Made::Solid => {
                let body = [(0.0, light, 1.0), (0.5, base, 1.0), (1.0, dark, 1.0)];
                self.fill(&piece.path, &down(over, &body));
                // An edge, so that a white cloud shows on a light panel.
                let rim = [(0.0, mix(light, LIGHT, 0.6), 0.9), (1.0, dark, 0.9)];
                self.stroke(&piece.path, &down(over, &rim), 0.45);
            }
        }
    }

    /// Tinted panes with a bright rim.
    fn glass(&mut self, piece: &Piece) {
        let Tint { light, base, .. } = piece.tint;
        let over = piece.path.bounds();
        if let Made::Line(thick) = piece.made {
            let paint = ink(mix(base, LIGHT, 0.3), 0.95);
            self.stroke(&piece.path, &paint, self.width * thick);
            return;
        }
        if piece.made == Made::Orb {
            self.shine(piece, 0.3);
        }
        let pane = [(0.0, light, 0.92), (0.5, base, 0.6), (1.0, base, 0.36)];
        self.fill(&piece.path, &down(over, &pane));
        let rim = [(0.0, LIGHT, 0.95), (0.5, base, 0.5), (1.0, light, 0.75)];
        self.stroke(&piece.path, &down(over, &rim), 0.6);
    }

    /// Clears what a closed piece stands in front of.
    fn clear_behind(&mut self, piece: &Piece) {
        if matches!(piece.made, Made::Line(_)) {
            return;
        }
        let mut cut = ink(DARK, 1.0);
        cut.blend_mode = BlendMode::DestinationOut;
        self.fill(&piece.path, &cut);
        self.stroke(&piece.path, &cut, self.width * 2.4);
    }

    fn thick(&self, piece: &Piece) -> f32 {
        match piece.made {
            Made::Line(thick) => self.width * thick,
            _ => self.width,
        }
    }

    /// Lines in the piece's colour.
    fn lines(&mut self, piece: &Piece) {
        self.clear_behind(piece);
        let width = self.thick(piece);
        self.stroke(&piece.path, &ink(piece.tint.base, 1.0), width);
    }

    /// Bright tubes in their own glow.
    fn neon(&mut self, piece: &Piece) {
        self.clear_behind(piece);
        let (width, base) = (self.thick(piece), piece.tint.base);
        for (wider, alpha) in [(4.2_f32, 0.07), (3.0, 0.12), (2.0, 0.22)] {
            self.stroke(&piece.path, &ink(base, alpha), wider * width.min(2.0));
        }
        self.stroke(&piece.path, &ink(base, 1.0), width);
        let hot = ink(mix(base, LIGHT, 0.75), 1.0);
        self.stroke(&piece.path, &hot, width * 0.45);
    }
}

/// Whether `glyph` in a look of the weather's has anything that moves.
pub(super) fn moves(glyph: Glyph) -> bool {
    use Glyph::{
        Cloud, CloudMoon, CloudSun, Drizzle, Fog, Haze, HazeMoon, Moon, Rain, Sleet, Snow, Storm,
        Sun,
    };
    matches!(
        glyph,
        Sun | Moon
            | CloudSun
            | CloudMoon
            | Cloud
            | Fog
            | Haze
            | HazeMoon
            | Drizzle
            | Rain
            | Sleet
            | Snow
            | Storm
    )
}

/// Draws `glyph` in `look` in the square `area`, an icon's lines
/// `thickness` pixels wide, as it is `seconds` after any fixed moment if
/// it moves. False if `glyph` is not one of the weather's: nothing is
/// drawn then.
pub(super) fn paint(
    glyph: Glyph,
    look: SkyLook,
    area: Px,
    (thickness, opacity): (f32, f32),
    seconds: Option<f32>,
    onto: &mut Pixmap,
) -> bool {
    let Some(sky) = Sky::of(glyph, area.w < DETAILS_FROM, Motion(seconds)) else {
        return false;
    };
    // On a picture of its own, because a piece clears what is behind it.
    let (left, top) = (area.x.floor(), area.y.floor());
    let side = (area.x - left + area.w).max(area.y - top + area.h).ceil() as u32;
    let Some(pixmap) = Pixmap::new(side, side) else {
        return true;
    };
    let unit = area.w / GRID;
    let mut canvas = Canvas {
        pixmap,
        place: Transform::from_row(unit, 0.0, 0.0, unit, area.x - left, area.y - top),
        // Never thinner than what still shows, nor so thick that it closes up.
        width: (thickness / unit).clamp(1.2, 3.0),
    };
    for piece in &sky.0 {
        match look {
            SkyLook::Colour => canvas.colour(piece),
            SkyLook::Glass => canvas.glass(piece),
            SkyLook::Lines => canvas.lines(piece),
            SkyLook::Neon => canvas.neon(piece),
        }
    }
    let shown = PixmapPaint {
        opacity,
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
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_of_the_weathers_drawings_is_in_pieces_inside_the_grid() {
        let mut drawn = 0;
        for (name, glyph) in Glyph::NAMES {
            let Some(sky) = Sky::of(glyph, false, Motion(None)) else {
                continue;
            };
            drawn += 1;
            assert!(!sky.0.is_empty(), "{name}");
            for piece in &sky.0 {
                let bounds = piece.path.bounds();
                let inside = bounds.left() >= 1.0
                    && bounds.top() >= 1.0
                    && bounds.right() <= 23.0
                    && bounds.bottom() <= 23.0;
                assert!(inside, "{name}: {bounds:?}");
            }
            // A small one loses details, never the thing itself.
            let small = Sky::of(glyph, true, Motion(None)).expect(name);
            assert!(
                !small.0.is_empty() && small.0.len() <= sky.0.len(),
                "{name}"
            );
        }
        // Every icon the weather has, and none of the others.
        assert_eq!(drawn, 19);
        assert!(Sky::of(Glyph::Clock, false, Motion(None)).is_none());
        for (name, look) in SkyLook::NAMES {
            assert_eq!(SkyLook::named(name), Some(look));
        }
        assert_eq!(SkyLook::named("plain"), None);
    }

    /// FEAT-0113.
    #[test]
    fn a_moving_drawing_stays_inside_the_grid_and_is_not_the_same_all_the_time() {
        let outline = |glyph: Glyph, seconds: Option<f32>| -> Vec<[i32; 4]> {
            let sky = Sky::of(glyph, false, Motion(seconds)).expect("one of the weather's");
            let bounds = sky.0.iter().map(|piece| piece.path.bounds());
            bounds
                .map(|b| [b.left(), b.top(), b.right(), b.bottom()].map(|v| (v * 100.0) as i32))
                .collect()
        };
        for (name, glyph) in Glyph::NAMES {
            if Sky::of(glyph, false, Motion(None)).is_none() {
                continue;
            }
            let mut seen = std::collections::HashSet::new();
            for tenth in 0..400 {
                let pieces = outline(glyph, Some(tenth as f32 / 10.0));
                for [left, top, right, bottom] in &pieces {
                    let inside = *left >= 100 && *top >= 100 && *right <= 2300 && *bottom <= 2300;
                    assert!(inside, "{name} after {tenth} tenths: {pieces:?}");
                }
                seen.insert(pieces);
            }
            assert_eq!(seen.len() > 1, moves(glyph), "{name}");
        }
    }

    /// FEAT-0119: a loop later every piece is where it was, and between
    /// two frames nothing leaps.
    #[test]
    fn a_moving_drawing_ends_where_it_began_and_never_leaps() {
        let boxes = |glyph: Glyph, seconds: f32| -> Vec<[f32; 4]> {
            let sky = Sky::of(glyph, false, Motion(Some(seconds))).expect("one of the weather's");
            let bounds = sky.0.iter().map(|piece| piece.path.bounds());
            bounds
                .map(|b| [b.left(), b.top(), b.right(), b.bottom()])
                .collect()
        };
        let apart = |a: &[[f32; 4]], b: &[[f32; 4]]| -> f32 {
            let sides = a.iter().flatten().zip(b.iter().flatten());
            sides.map(|(a, b)| (a - b).abs()).fold(0.0, f32::max)
        };
        for (name, glyph) in Glyph::NAMES {
            if Sky::of(glyph, false, Motion(None)).is_none() || !moves(glyph) {
                continue;
            }
            for moment in [0.013, 1.7, 3.21, 5.05, 7.9, 11.37] {
                let (now, later) = (boxes(glyph, moment), boxes(glyph, moment + LOOP));
                assert_eq!(now.len(), later.len(), "{name} at {moment}");
                assert!(apart(&now, &later) < 0.01, "{name} at {moment}");
            }
            // Clouds, the sun, fog and haze are always all there, so a
            // frame (a thirtieth of a second) moves them a hair. What
            // falls comes and goes small, which the eye checks.
            if matches!(
                glyph,
                Glyph::Sun | Glyph::Cloud | Glyph::CloudSun | Glyph::Fog | Glyph::Haze
            ) {
                for frame in 0..360 {
                    let moment = frame as f32 / 30.0;
                    let (now, next) = (boxes(glyph, moment), boxes(glyph, moment + 1.0 / 30.0));
                    assert!(apart(&now, &next) < 0.25, "{name} at frame {frame}");
                }
            }
        }
    }

    #[test]
    fn a_drawing_is_painted_where_it_is_put_and_another_icon_is_left_alone() {
        let area = Px {
            x: 8.0,
            y: 8.0,
            w: 48.0,
            h: 48.0,
        };
        for (name, look) in SkyLook::NAMES {
            let mut pixmap = Pixmap::new(64, 64).expect("a size");
            assert!(!paint(
                Glyph::Clock,
                look,
                area,
                (1.25, 1.0),
                None,
                &mut pixmap
            ));
            assert!(pixmap.pixels().iter().all(|p| p.alpha() == 0), "{name}");
            assert!(paint(
                Glyph::Storm,
                look,
                area,
                (1.25, 1.0),
                None,
                &mut pixmap
            ));
            let painted = |x: u32, y: u32| pixmap.pixel(x, y).is_some_and(|p| p.alpha() > 0);
            let all = (0..64).flat_map(|y| (0..64).map(move |x| (x, y)));
            let (inside, outside): (Vec<_>, Vec<_>) = all
                .filter(|&(x, y)| painted(x, y))
                .partition(|&(x, y)| (8..56).contains(&x) && (8..56).contains(&y));
            assert!(inside.len() > 200, "{name}: {}", inside.len());
            assert_eq!(outside, [], "{name}");
        }
    }
}
