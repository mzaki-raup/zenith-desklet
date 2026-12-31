//! The weather's drawings in colours of their own (docs/specs/elements.md
//! §4.25): each one made of pieces, each piece one thing (the sun, a cloud,
//! the rain) in that thing's colours, and the looks they are painted in.

use tiny_skia::{
    BlendMode, Color, FillRule, GradientStop, LineCap, LineJoin, LinearGradient, Paint, Path,
    PathBuilder, Pixmap, PixmapPaint, Point, RadialGradient, Rect, SpreadMode, Stroke, Transform,
};

use super::icon::{GRID, Glyph};
use super::icon_art::{DETAILS_FROM, HAZE_RAYS, Put, RAISED, WHOLE, flake, line, push, rays, wave};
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

    /// A sun at `centre`, its rays from `near` to `far` of it.
    fn sun(&mut self, centre: (f32, f32), r: f32, reach: (f32, f32)) {
        let round = [0.0, 45.0, 90.0, 135.0, 180.0, 225.0, 270.0, 315.0];
        self.lines(SUN, 1.0, |p| rays(p, centre, reach, &round));
        self.add(SUN, Made::Orb, |p| p.push_circle(centre.0, centre.1, r));
    }

    /// A cloud with what falls from it under it.
    fn raised(&mut self, tint: Tint) {
        self.solid(tint, |p| RAISED.cloud(p));
    }

    /// Rain from (`x`, 16.2), each line `(x, how far left, how far down)`.
    fn rain(&mut self, thick: f32, drops: &[(f32, f32, f32)]) {
        self.lines(RAIN, thick, |p| {
            for &(x, left, down) in drops {
                line(p, &[(x, 16.2), (x - left, 16.2 + down)]);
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

    /// `glyph` in pieces, if it is one of the weather's. A `small` one has
    /// no small details.
    fn of(glyph: Glyph, small: bool) -> Option<Self> {
        let mut sky = Self::default();
        match glyph {
            Glyph::Sun => sky.sun((12.0, 12.0), 4.6, (7.3, 9.9)),
            Glyph::Moon => {
                sky.add(MOON, Made::Orb, |p| WHOLE.moon(p));
                if !small {
                    sky.lines(MOON, 0.8, |p| {
                        for (x, y, r) in [(16.6, 6.6, 1.3), (20.2, 11.4, 0.9)] {
                            line(p, &[(x - r, y), (x + r, y)]);
                            line(p, &[(x, y - r), (x, y + r)]);
                        }
                    });
                }
            }
            Glyph::CloudSun => {
                sky.sun((15.4, 8.5), 3.5, (5.2, 6.9));
                sky.solid(CLOUD, |p| LOW.cloud(p));
            }
            Glyph::CloudMoon => {
                sky.add(MOON, Made::Orb, |p| Put(10.2, 1.0, 0.52).moon(p));
                sky.solid(CLOUD, |p| LOW.cloud(p));
            }
            Glyph::Cloud => {
                sky.solid(GLOOM, |p| Put(7.5, 1.2, 0.66).cloud(p));
                sky.solid(CLOUD, |p| Put(0.0, 3.4, 0.92).cloud(p));
            }
            Glyph::Fog => {
                sky.raised(CLOUD);
                sky.lines(MIST, 1.1, |p| {
                    line(p, &[(4.0, 16.6), (20.0, 16.6)]);
                    line(p, &[(6.5, 19.9), (17.5, 19.9)]);
                });
            }
            Glyph::Haze => {
                sky.lines(SUN, 1.0, |p| rays(p, (12.0, 8.6), (5.6, 7.6), &HAZE_RAYS));
                sky.add(SUN, Made::Orb, |p| p.push_circle(12.0, 8.6, 3.6));
                sky.lines(DUST, 1.2, |p| {
                    wave(p, (4.0, 20.0), 15.8);
                    wave(p, (6.0, 18.0), 20.0);
                });
            }
            Glyph::Drizzle => {
                sky.raised(CLOUD);
                sky.lines(RAIN, 1.1, |p| {
                    for (x, y) in [
                        (8.0, 16.3),
                        (12.0, 16.3),
                        (16.0, 16.3),
                        (10.0, 19.8),
                        (14.0, 19.8),
                    ] {
                        line(p, &[(x, y), (x - 0.5, y + 1.6)]);
                    }
                });
            }
            Glyph::Rain => {
                sky.raised(GLOOM);
                sky.rain(1.25, &[(9.0, 2.0, 5.4), (13.0, 2.0, 5.4), (17.0, 2.0, 5.4)]);
            }
            Glyph::Sleet => {
                sky.raised(GLOOM);
                sky.rain(1.2, &[(8.8, 1.5, 4.6), (17.3, 1.5, 4.6)]);
                sky.lines(SNOW, 0.9, |p| flake(p, (12.3, 19.0)));
            }
            Glyph::Snow => {
                sky.raised(CLOUD);
                sky.lines(SNOW, 0.9, |p| {
                    for at in [(8.0, 17.8), (12.0, 20.3), (16.0, 17.8)] {
                        flake(p, at);
                    }
                });
            }
            Glyph::Storm => {
                sky.raised(GLOOM);
                sky.rain(1.2, &[(7.0, 1.1, 3.4), (18.6, 1.1, 3.4)]);
                sky.solid(BOLT, |p| {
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

/// Draws `glyph` in `look` in the square `area`, an icon's lines
/// `thickness` pixels wide. False if `glyph` is not one of the weather's:
/// nothing is drawn then.
pub(super) fn paint(
    glyph: Glyph,
    look: SkyLook,
    area: Px,
    thickness: f32,
    opacity: f32,
    onto: &mut Pixmap,
) -> bool {
    let Some(sky) = Sky::of(glyph, area.w < DETAILS_FROM) else {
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
            let Some(sky) = Sky::of(glyph, false) else {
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
            let small = Sky::of(glyph, true).expect(name);
            assert!(
                !small.0.is_empty() && small.0.len() <= sky.0.len(),
                "{name}"
            );
        }
        // Every icon the weather has, and none of the others.
        assert_eq!(drawn, 18);
        assert!(Sky::of(Glyph::Clock, false).is_none());
        for (name, look) in SkyLook::NAMES {
            assert_eq!(SkyLook::named(name), Some(look));
        }
        assert_eq!(SkyLook::named("plain"), None);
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
            assert!(!paint(Glyph::Clock, look, area, 1.25, 1.0, &mut pixmap));
            assert!(pixmap.pixels().iter().all(|p| p.alpha() == 0), "{name}");
            assert!(paint(Glyph::Storm, look, area, 1.25, 1.0, &mut pixmap));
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
