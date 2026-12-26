//! The `wireframe` element: a solid shape drawn as its outline only, seen
//! turning (docs/specs/elements.md §4.22).

use std::f32::consts::{PI, TAU};

use tiny_skia::{LineCap, LineJoin, PathBuilder, Pixmap, Stroke, Transform};

use super::{Frame, Px, solid};
use crate::theme::Token;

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
}

type Point = [f32; 3];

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
        }
    }

    /// The shape `round` of a turn round (0–1).
    pub(super) fn paint(&self, round: f32, rect: Px, frame: &Frame<'_>, pixmap: &mut Pixmap) {
        let thickness = (self.thickness * frame.scale).max(1.0);
        let reach = rect.w.min(rect.h) / 2.0 - thickness / 2.0;
        if reach <= 0.0 {
            return;
        }
        // A ball of radius 1 looks this much larger with the perspective.
        let reach = reach * (1.0 - 1.0 / (AWAY * AWAY)).sqrt();
        let (cx, cy) = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
        let (sin, cos) = (round * TAU).sin_cos();
        let (up, along) = ABOVE.to_radians().sin_cos();
        // Turned, tipped towards the viewer, and how deep it is: 1 is the
        // nearest a point can be and -1 the farthest.
        let seen = |[x, y, z]: Point| {
            let (x, z) = (x * cos + z * sin, z * cos - x * sin);
            let (y, z) = (y * along - z * up, y * up + z * along);
            let near = reach * AWAY / (AWAY - z);
            (cx + x * near, cy - y * near, z)
        };
        let mut steps: [PathBuilder; STEPS] = std::array::from_fn(|_| PathBuilder::new());
        for line in lines(self.shape) {
            // A line goes on in its step's path for as long as it stays in
            // that step.
            let mut drawing = None;
            for pair in line.windows(2) {
                let (a, b) = (seen(pair[0]), seen(pair[1]));
                let depth = ((a.2 + b.2) / 4.0 + 0.5).clamp(0.0, 1.0);
                let step = ((depth * STEPS as f32) as usize).min(STEPS - 1);
                if drawing != Some(step) {
                    steps[step].move_to(a.0, a.1);
                    drawing = Some(step);
                }
                steps[step].line_to(b.0, b.1);
            }
        }
        let stroke = Stroke {
            width: thickness,
            line_cap: LineCap::Butt,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        let whole = frame.theme.color(self.color);
        for (step, path) in steps.into_iter().enumerate() {
            let Some(path) = path.finish() else {
                continue;
            };
            let near = step as f32 / (STEPS - 1) as f32;
            let mut color = whole;
            color.set_alpha(whole.alpha() * (BACK + (1.0 - BACK) * near));
            pixmap.stroke_path(&path, &solid(color), &stroke, Transform::identity(), None);
        }
    }
}

/// The lines of `shape`, none of them farther than 1 from the middle; y is
/// up and is the axis it turns on.
fn lines(shape: Shape) -> Vec<Vec<Point>> {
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
            let lines = lines(shape);
            assert_eq!(lines.len(), count, "{shape:?}");
            let far = lines
                .iter()
                .flatten()
                .map(|p| p.iter().map(|c| c * c).sum::<f32>().sqrt())
                .fold(0.0, f32::max);
            assert!((0.97..1.0001).contains(&far), "{shape:?} reaches {far}");
        }
    }

    #[test]
    fn a_regular_solids_edges_are_all_as_long() {
        for shape in [Shape::Cube, Shape::Diamond, Shape::Icosahedron] {
            let lengths: Vec<f32> = lines(shape)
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
