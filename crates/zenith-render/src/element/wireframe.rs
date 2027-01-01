//! The `wireframe` element: a solid shape drawn as its outline only, seen
//! turning (docs/specs/elements.md §4.22).

mod coast;
mod emblems;
mod flower;
mod landmarks;
mod lines;
mod map;
mod models;
mod racer;

use std::f32::consts::{PI, TAU};
use std::sync::OnceLock;

use tiny_skia::{Color, FillRule, PathBuilder, Pixmap, Transform};
use zenith_core::value::Key;

use self::lines::Trace;
pub use self::map::{Map, Pin, Tint, dusk, sun};
use super::{Frame, Px, solid};
use crate::theme::{Ink, Token};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Globe,
    Cube,
    Pyramid,
    /// An octahedron.
    Diamond,
    Icosahedron,
    Torus,
    /// Two strands twisted round each other, with rungs between them.
    Helix,
    /// A made-up planet with mountains and craters.
    Planet,
    Earth,
    Rocket,
    Spaceship,
    Satellite,
    Ufo,
    Jet,
    Building,
    Skyline,
    Bridge,
    RadioTower,
    WindTurbine,
    Stadium,
    Man,
    Woman,
    Alien,
    Robot,
    Skull,
    /// A powered suit.
    Exoskeleton,
    Heart,
    Car,
    /// The KLCC towers.
    TwinTowers,
    PenangBridge,
    AFamosa,
    Kinabalu,
    PalaceOfJustice,
    IstanaNegara,
    ShahAlamMosque,
    FederalMosque,
    AlAzimMosque,
    Eagle,
    /// A site with several aerials.
    GroundStation,
    /// One large dish.
    SatelliteDish,
    /// A Malayan tiger, the whole of it.
    Tiger,
    /// Malaysia's, waving on its pole.
    Flag,
    MalaysiaEmblem,
    MalaccaEmblem,
    SelangorEmblem,
    FormulaOne,
    /// Malaysia's bunga raya.
    Hibiscus,
}

impl Shape {
    /// Every shape by the name a skin writes, in the order of the enum.
    pub const ALL: [(&'static str, Self); 47] = [
        ("globe", Self::Globe),
        ("cube", Self::Cube),
        ("pyramid", Self::Pyramid),
        ("diamond", Self::Diamond),
        ("icosahedron", Self::Icosahedron),
        ("torus", Self::Torus),
        ("helix", Self::Helix),
        ("planet", Self::Planet),
        ("earth", Self::Earth),
        ("rocket", Self::Rocket),
        ("spaceship", Self::Spaceship),
        ("satellite", Self::Satellite),
        ("ufo", Self::Ufo),
        ("jet", Self::Jet),
        ("building", Self::Building),
        ("skyline", Self::Skyline),
        ("bridge", Self::Bridge),
        ("radio_tower", Self::RadioTower),
        ("wind_turbine", Self::WindTurbine),
        ("stadium", Self::Stadium),
        ("man", Self::Man),
        ("woman", Self::Woman),
        ("alien", Self::Alien),
        ("robot", Self::Robot),
        ("skull", Self::Skull),
        ("exoskeleton", Self::Exoskeleton),
        ("heart", Self::Heart),
        ("car", Self::Car),
        ("twin_towers", Self::TwinTowers),
        ("penang_bridge", Self::PenangBridge),
        ("a_famosa", Self::AFamosa),
        ("kinabalu", Self::Kinabalu),
        ("palace_of_justice", Self::PalaceOfJustice),
        ("istana_negara", Self::IstanaNegara),
        ("shah_alam_mosque", Self::ShahAlamMosque),
        ("federal_mosque", Self::FederalMosque),
        ("al_azim_mosque", Self::AlAzimMosque),
        ("eagle", Self::Eagle),
        ("ground_station", Self::GroundStation),
        ("satellite_dish", Self::SatelliteDish),
        ("tiger", Self::Tiger),
        ("flag", Self::Flag),
        ("malaysia_emblem", Self::MalaysiaEmblem),
        ("malacca_emblem", Self::MalaccaEmblem),
        ("selangor_emblem", Self::SelangorEmblem),
        ("formula_one", Self::FormulaOne),
        ("hibiscus", Self::Hibiscus),
    ];

    /// Whether it has ground a dot can be on.
    pub fn is_planet(self) -> bool {
        matches!(self, Self::Planet | Self::Earth)
    }

    /// Its lines, made the first time they are asked for.
    fn drawing(self) -> &'static Drawing {
        static MADE: [OnceLock<Drawing>; Shape::ALL.len()] =
            [const { OnceLock::new() }; Shape::ALL.len()];
        MADE[self as usize].get_or_init(|| match self {
            Self::Globe
            | Self::Cube
            | Self::Pyramid
            | Self::Diamond
            | Self::Icosahedron
            | Self::Torus
            | Self::Helix => Drawing {
                lines: solid_lines(self),
                ..Drawing::default()
            },
            _ => models::drawing(self),
        })
    }
}

/// The world's coastline: lines of points, each its longitude and latitude
/// in tenths of a degree.
pub(super) fn coast() -> &'static [&'static [[i16; 2]]] {
    coast::COAST
}

/// A shape turning on its upright axis.
#[derive(Clone, Debug, PartialEq)]
pub struct Wireframe {
    pub shape: Shape,
    /// Turns a minute.
    pub speed: f32,
    /// Where it starts, in degrees.
    pub angle: f32,
    /// The lines' thickness in DIPs.
    pub thickness: f32,
    pub color: Token,
    /// Each part in the colour it has on the real thing, not in `color`; a
    /// solid has none, and keeps `color`.
    pub real: bool,
    /// A dot on a planet that sends out a signal, and where it is, in
    /// degrees.
    pub dot: bool,
    pub latitude: f32,
    pub longitude: f32,
    pub dot_color: Token,
    /// A place the dot follows in their stead while it is known: a series
    /// of a latitude and a longitude.
    pub bind: Option<Key>,
}

type Point = [f32; 3];
type Lines = Vec<Vec<Point>>;

/// A shape as it is kept.
#[derive(Default)]
struct Drawing {
    lines: Lines,
    /// The real colours in it; none in a solid.
    used: Vec<Ink>,
    /// For each line which of `used` each of its pieces has; the last one
    /// goes on to the line's end.
    inks: Vec<Vec<u8>>,
}

/// Seen from this far above the middle, in degrees.
const ABOVE: f32 = 20.0;
/// How far away it is seen from, in radii: the nearer, the stronger the
/// perspective.
const AWAY: f32 = 4.0;
/// The steps a line's strength has from the back to the front.
const STEPS: usize = 8;
/// How much of the colour a line at the very back has.
const BACK: f32 = 0.22;
/// Into how many pieces a straight edge is cut, so its strength follows
/// its depth.
const PIECES: usize = 8;
/// How large a planet's dot is, in thicknesses of a line.
const DOT: f32 = 3.0;
/// How far a ring goes from the dot, in radians, and how many are on their
/// way at once.
const REACH: f32 = 0.42;
const RINGS: usize = 2;
/// How long a ring is on its way.
const SIGNAL: std::time::Duration = std::time::Duration::from_millis(2400);

impl Wireframe {
    /// The turns a minute it may be given.
    pub const SPEED: std::ops::RangeInclusive<i64> = 0..=60;

    pub fn new(shape: Shape) -> Self {
        Self {
            shape,
            speed: 5.0,
            angle: 30.0,
            thickness: 1.5,
            color: Token::Accent,
            real: false,
            dot: false,
            latitude: 0.0,
            longitude: 0.0,
            dot_color: Token::AccentAlt,
            bind: None,
        }
    }

    /// How far the dot's signal is at `now` (0–255); `None` without a dot.
    pub(super) fn signal(&self, now: std::time::Duration) -> Option<u8> {
        let part = (now.as_millis() % SIGNAL.as_millis()) * 256 / SIGNAL.as_millis();
        (self.dot && self.shape.is_planet()).then_some(part as u8)
    }

    /// The shape `round` of a turn round (0–1), its dot's signal as far as
    /// `signal` says, or still.
    pub(super) fn paint(
        &self,
        round: f32,
        signal: Option<u8>,
        at: Option<(f32, f32)>,
        rect: Px,
        frame: &Frame<'_>,
        pixmap: &mut Pixmap,
    ) {
        let thickness = (self.thickness * frame.scale).max(1.0);
        let Some(view) = View::new(self.shape, round, rect, thickness) else {
            return;
        };
        let drawing = self.shape.drawing();
        let real = self.real && !drawing.used.is_empty();
        let colors: Vec<Color> = if real {
            // What is behind it, or the skin's panel where that is clear.
            let behind = if frame.background.alpha() > 0.5 {
                frame.background
            } else {
                frame.theme.bg
            };
            drawing.used.iter().map(|ink| ink.on(behind)).collect()
        } else {
            vec![frame.theme.color(self.color)]
        };
        let traces = self.traces(&view, colors.len(), real);
        for (n, trace) in traces.iter().enumerate() {
            let near = (n / colors.len()) as f32 / (STEPS - 1) as f32;
            let whole = colors[n % colors.len()];
            let mut color = whole;
            color.set_alpha(whole.alpha() * (BACK + (1.0 - BACK) * near));
            lines::stroke(pixmap, trace, thickness, color);
        }
        if !(self.dot && self.shape.is_planet()) {
            return;
        }
        let (latitude, longitude) = at.unwrap_or((self.latitude, self.longitude));
        let place = models::on_ball(latitude, longitude);
        let out = models::ground(self.shape, place);
        // Beyond this the ground itself is in the way.
        let shown = |p: (f32, f32, f32)| p.2 > out * out / AWAY;
        let whole = frame.theme.color(self.dot_color);
        let faded = |part: f32| {
            let mut color = whole;
            color.set_alpha(whole.alpha() * part);
            color
        };
        // Still, one ring stands half-way.
        let (rings, along) = match signal {
            Some(part) => (RINGS, f32::from(part) / 256.0),
            None => (1, 0.5),
        };
        for n in 0..rings {
            let gone = (along + n as f32 / RINGS as f32) % 1.0;
            let mut ring = Trace::default();
            let mut drawing = false;
            for t in 0..=32 {
                let p = models::around(place, gone * REACH, t as f32 / 32.0);
                let p = view.seen(p.map(|c| c * out));
                match (shown(p), drawing) {
                    (true, true) => ring.line_to(p.0, p.1),
                    (true, false) => ring.move_to(p.0, p.1),
                    (false, _) => {}
                }
                drawing = shown(p);
            }
            lines::stroke(pixmap, &ring, thickness, faded(1.0 - gone));
        }
        let at = view.seen(place.map(|c| c * out));
        if let Some(dot) = PathBuilder::from_circle(at.0, at.1, thickness * DOT)
            && shown(at)
        {
            // Bright as each ring leaves it.
            let part = signal.map_or(1.0, |_| 1.0 - 0.7 * (along * RINGS as f32 % 1.0));
            let paint = solid(faded(part));
            pixmap.fill_path(&dot, &paint, FillRule::Winding, Transform::identity(), None);
        }
    }

    /// Its lines as `view` has them: a trace for each step from the back to
    /// the front and, in it, each of `colors` colours.
    fn traces(&self, view: &View, colors: usize, real: bool) -> Vec<Trace> {
        let drawing = self.shape.drawing();
        let mut traces: Vec<Trace> = Vec::new();
        traces.resize_with(STEPS * colors, Trace::default);
        for (n, line) in drawing.lines.iter().enumerate() {
            let inks = drawing.inks.get(n).filter(|_| real);
            // A line goes on in its trace for as long as it stays in that
            // step and that colour.
            let mut going = None;
            for (piece, pair) in line.windows(2).enumerate() {
                let (a, b) = (view.seen(pair[0]), view.seen(pair[1]));
                let depth = ((a.2 + b.2) / 4.0 + 0.5).clamp(0.0, 1.0);
                let step = ((depth * STEPS as f32) as usize).min(STEPS - 1);
                let ink = inks.and_then(|inks| inks.get(piece).or(inks.last()));
                let trace = step * colors + ink.map_or(0, |&ink| usize::from(ink));
                if going != Some(trace) {
                    traces[trace].move_to(a.0, a.1);
                    going = Some(trace);
                }
                traces[trace].line_to(b.0, b.1);
            }
        }
        traces
    }
}

/// Where a shape is seen from, and how large.
struct View {
    middle: (f32, f32),
    reach: f32,
    /// The sine and cosine of its turn, and of how far above it is seen
    /// from.
    turn: (f32, f32),
    tip: (f32, f32),
}

impl View {
    /// `shape`, `round` of a turn round, in `rect` with lines `thickness`
    /// wide; `None` if there is no room for it.
    fn new(shape: Shape, round: f32, rect: Px, thickness: f32) -> Option<Self> {
        let mut reach = rect.w.min(rect.h) / 2.0 - thickness / 2.0;
        if shape.is_planet() {
            // Room for a dot at the very edge.
            reach -= thickness * DOT;
        }
        (reach > 0.0).then(|| Self {
            middle: (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0),
            // A ball of radius 1 looks this much larger with the
            // perspective.
            reach: reach * (1.0 - 1.0 / (AWAY * AWAY)).sqrt(),
            turn: (round * TAU).sin_cos(),
            tip: ABOVE.to_radians().sin_cos(),
        })
    }

    /// Where a point is on the picture, turned and tipped towards the
    /// viewer, and how deep it is: 1 is the nearest a point can be and -1
    /// the farthest.
    fn seen(&self, [x, y, z]: Point) -> (f32, f32, f32) {
        let ((sin, cos), (up, along)) = (self.turn, self.tip);
        let (x, z) = (x * cos + z * sin, z * cos - x * sin);
        let (y, z) = (y * along - z * up, y * up + z * along);
        let near = self.reach * AWAY / (AWAY - z);
        (self.middle.0 + x * near, self.middle.1 - y * near, z)
    }
}

/// The lines of a solid, none of them farther than 1 from the middle; y is
/// up and is the axis it turns on.
fn solid_lines(shape: Shape) -> Lines {
    match shape {
        Shape::Globe => {
            // Twelve half circles from pole to pole and five across.
            let mut lines: Vec<Vec<Point>> = (0..12)
                .map(|n| {
                    let (sin, cos) = (n as f32 / 12.0 * TAU).sin_cos();
                    curve(24, |t| {
                        let (out, y) = (t * PI).sin_cos();
                        [out * cos, y, out * sin]
                    })
                })
                .collect();
            lines.extend([-60.0_f32, -30.0, 0.0, 30.0, 60.0].map(|latitude| {
                let (y, out) = latitude.to_radians().sin_cos();
                curve(48, |t| ring(t, out, y))
            }));
            lines
        }
        Shape::Cube => {
            let a = 1.0 / 3.0_f32.sqrt();
            let corner = |n: usize| [0, 1, 2].map(|bit| if n >> bit & 1 == 1 { a } else { -a });
            // Corners one coordinate apart are joined.
            (0..8)
                .flat_map(|n| [1, 2, 4].map(|bit| (n, n | bit)))
                .filter(|(from, to)| from != to)
                .map(|(from, to)| edge(corner(from), corner(to)))
                .collect()
        }
        Shape::Pyramid => {
            let base = |n: usize| ring(n as f32 / 4.0, 0.75_f32.sqrt(), -0.5);
            (0..4)
                .flat_map(|n| [edge(base(n), base(n + 1)), edge(base(n), [0.0, 1.0, 0.0])])
                .collect()
        }
        Shape::Diamond => {
            let middle = |n: usize| ring(n as f32 / 4.0, 1.0, 0.0);
            (0..4)
                .flat_map(|n| {
                    [
                        edge(middle(n), middle(n + 1)),
                        edge(middle(n), [0.0, 1.0, 0.0]),
                        edge(middle(n), [0.0, -1.0, 0.0]),
                    ]
                })
                .collect()
        }
        Shape::Icosahedron => {
            // A point at each pole and two rings of five, half a step
            // apart, as high as makes every edge the same length.
            let (y, out) = (1.0 / 5.0_f32.sqrt(), 2.0 / 5.0_f32.sqrt());
            let upper = |n: usize| ring(n as f32 / 5.0, out, y);
            let lower = |n: usize| ring((n as f32 + 0.5) / 5.0, out, -y);
            (0..5)
                .flat_map(|n| {
                    [
                        edge([0.0, 1.0, 0.0], upper(n)),
                        edge(upper(n), upper(n + 1)),
                        edge(upper(n), lower(n)),
                        edge(lower(n), upper(n + 1)),
                        edge(lower(n), lower(n + 1)),
                        edge(lower(n), [0.0, -1.0, 0.0]),
                    ]
                })
                .collect()
        }
        Shape::Torus => {
            // Standing up, so that it is seen to turn.
            const RING: f32 = 0.68;
            const TUBE: f32 = 0.32;
            let at = |round: f32, tube: f32| {
                let (z, out) = (tube * TAU).sin_cos();
                let (y, x) = (round * TAU).sin_cos();
                let out = RING + TUBE * out;
                [out * x, out * y, TUBE * z]
            };
            let mut lines: Vec<Vec<Point>> = (0..20)
                .map(|n| curve(16, |t| at(n as f32 / 20.0, t)))
                .collect();
            lines.extend((0..8).map(|n| curve(48, |t| at(t, n as f32 / 8.0))));
            lines
        }
        Shape::Helix => {
            const TURNS: f32 = 1.5;
            const TALL: f32 = 0.9;
            const RUNGS: usize = 13;
            let at = |t: f32, strand: f32| ring(t * TURNS + strand, 0.42, TALL * (2.0 * t - 1.0));
            let mut lines = vec![curve(48, |t| at(t, 0.0)), curve(48, |t| at(t, 0.5))];
            lines.extend((0..RUNGS).map(|n| {
                let t = n as f32 / (RUNGS - 1) as f32;
                edge(at(t, 0.0), at(t, 0.5))
            }));
            lines
        }
        _ => Lines::new(),
    }
}

/// The point `t` of the way round a level circle `out` wide at height `y`.
fn ring(t: f32, out: f32, y: f32) -> Point {
    let (sin, cos) = (t * TAU).sin_cos();
    [out * cos, y, out * sin]
}

/// A line through `at` from 0 to 1 in `pieces` pieces.
fn curve(pieces: usize, at: impl Fn(f32) -> Point) -> Vec<Point> {
    (0..=pieces).map(|n| at(n as f32 / pieces as f32)).collect()
}

fn edge(from: Point, to: Point) -> Vec<Point> {
    curve(PIECES, |t| {
        std::array::from_fn(|i| from[i] + (to[i] - from[i]) * t)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [(Shape, usize); 7] = [
        (Shape::Globe, 17),
        (Shape::Cube, 12),
        (Shape::Pyramid, 8),
        (Shape::Diamond, 12),
        (Shape::Icosahedron, 30),
        (Shape::Torus, 28),
        (Shape::Helix, 15),
    ];

    #[test]
    fn every_shape_has_its_lines_and_fits_in_the_ball() {
        for (shape, count) in ALL {
            let lines = solid_lines(shape);
            assert_eq!(lines.len(), count, "{shape:?}");
            let far = lines
                .iter()
                .flatten()
                .map(|p| p.iter().map(|c| c * c).sum::<f32>().sqrt())
                .fold(0.0, f32::max);
            assert!((0.97..1.0001).contains(&far), "{shape:?} reaches {far}");
        }
    }

    /// What a frame costs goes by the pieces (docs/specs/elements.md §4.22).
    #[test]
    fn every_shape_is_in_its_place_fits_and_has_few_enough_pieces() {
        for (n, (name, shape)) in Shape::ALL.into_iter().enumerate() {
            assert_eq!(shape as usize, n, "{name}");
            let lines = &shape.drawing().lines;
            let far = lines
                .iter()
                .flatten()
                .map(|p| p.iter().map(|c| c * c).sum::<f32>().sqrt())
                .fold(0.0, f32::max);
            assert!((0.95..1.0001).contains(&far), "{name} reaches {far}");
            let pieces: usize = lines.iter().map(|line| line.len() - 1).sum();
            assert!((1..=2000).contains(&pieces), "{name} has {pieces} pieces");
            assert!(lines.iter().all(|line| line.len() > 1), "{name}");
        }
    }

    /// The seven solids have no colour of their own.
    #[test]
    fn every_line_of_a_real_thing_has_its_colours() {
        for (name, shape) in Shape::ALL {
            let drawing = shape.drawing();
            if ALL.iter().any(|(solid, _)| *solid == shape) {
                assert!(drawing.used.is_empty() && drawing.inks.is_empty(), "{name}");
                continue;
            }
            assert_eq!(drawing.inks.len(), drawing.lines.len(), "{name}");
            for (inks, line) in drawing.inks.iter().zip(&drawing.lines) {
                assert!((1..line.len()).contains(&inks.len()), "{name}");
            }
            // Each colour once, and all of them used.
            let used: std::collections::HashSet<Ink> = drawing.used.iter().copied().collect();
            assert_eq!(used.len(), drawing.used.len(), "{name}");
            for n in 0..drawing.used.len() {
                let worn = drawing
                    .inks
                    .iter()
                    .flatten()
                    .any(|&ink| usize::from(ink) == n);
                assert!(worn, "{name} has {:?} for nothing", drawing.used[n]);
            }
        }
    }

    #[test]
    fn a_place_on_a_planet_is_where_a_map_has_it() {
        let near = |a: Point, b: Point| (0..3).all(|i| (a[i] - b[i]).abs() < 1e-5);
        assert!(near(models::on_ball(0.0, 0.0), [0.0, 0.0, 1.0]));
        assert!(near(models::on_ball(90.0, 0.0), [0.0, 1.0, 0.0]));
        // East is to the right.
        assert!(near(models::on_ball(0.0, 90.0), [1.0, 0.0, 0.0]));
    }

    #[test]
    fn a_regular_solids_edges_are_all_as_long() {
        for shape in [Shape::Cube, Shape::Diamond, Shape::Icosahedron] {
            let lengths: Vec<f32> = solid_lines(shape)
                .iter()
                .map(|line| {
                    let (a, b) = (line[0], line[line.len() - 1]);
                    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt()
                })
                .collect();
            for length in &lengths {
                assert!((length - lengths[0]).abs() < 1e-4, "{shape:?}: {lengths:?}");
            }
        }
    }
}
