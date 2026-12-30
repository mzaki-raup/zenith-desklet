//! Zenith's own drawing of thin lines (docs/specs/elements.md §4.22,
//! ADR-056). A wireframe is hundreds of short, thin pieces drawn anew at
//! every frame, for which `tiny-skia` first makes an outline and then
//! fills it. Here each piece goes straight to how much of each pixel it
//! covers, which is worked out and not sampled.

use std::cell::RefCell;
use std::f32::consts::TAU;
use std::sync::OnceLock;

use tiny_skia::{Color, Pixmap};

/// Lines of one colour, each a row of points.
#[derive(Default)]
pub(super) struct Trace {
    points: Vec<(f32, f32)>,
    /// Where in `points` each line begins.
    starts: Vec<usize>,
}

impl Trace {
    pub(super) fn move_to(&mut self, x: f32, y: f32) {
        self.starts.push(self.points.len());
        self.points.push((x, y));
    }

    pub(super) fn line_to(&mut self, x: f32, y: f32) {
        self.points.push((x, y));
    }

    fn lines(&self) -> impl Iterator<Item = &[(f32, f32)]> {
        let ends = self.starts.iter().skip(1).copied();
        self.starts
            .iter()
            .zip(ends.chain([self.points.len()]))
            .map(|(&from, to)| &self.points[from..to])
    }
}

/// What of a pixel is covered.
#[derive(Clone, Copy, Default)]
struct Pixel {
    /// How much, worked out exactly for each piece.
    part: f32,
    touched: bool,
    /// Which of 64 points spread over it: what tells pieces that lie over
    /// each other, which cover a pixel once, from ones side by side.
    points: u64,
}

impl Pixel {
    /// Adds a piece that covers `part` of it, `points` of its points.
    fn add(&mut self, part: f32, points: u64) {
        let new = if points & self.points == 0 && points != 0 || self.points == 0 {
            // Nothing in common, as for most.
            1.0
        } else if points == 0 {
            // Between the points: as likely as not under what is there.
            1.0 - self.points.count_ones() as f32 / 64.0
        } else {
            (points & !self.points).count_ones() as f32 / points.count_ones() as f32
        };
        self.part += part * new;
        self.points |= points;
    }
}

/// The widest gap, in pixels, that two pieces may leave on the outside of a
/// bend without a joint.
const GAP: f32 = 0.2;

#[derive(Default)]
struct Sheet {
    pixels: Vec<Pixel>,
    /// The pixels that were touched: the only ones to be coloured, and
    /// cleared again.
    touched: Vec<u32>,
}

thread_local! {
    /// Kept from frame to frame; clear between two traces.
    static SHEET: RefCell<Sheet> = RefCell::default();
}

/// Draws `trace` in one colour, `width` pixels wide, with round joints and
/// straight ends. Where lines of it lie over each other the colour is no
/// stronger.
pub(super) fn stroke(pixmap: &mut Pixmap, trace: &Trace, width: f32, color: Color) {
    let (w, h) = (pixmap.width() as usize, pixmap.height() as usize);
    SHEET.with_borrow_mut(|sheet| {
        if sheet.pixels.len() < w * h {
            sheet.pixels.resize(w * h, Pixel::default());
        }
        let mut pen = Pen {
            sheet,
            sides: sides(),
            size: (w, h),
            half: width / 2.0,
        };
        for line in trace.lines() {
            pen.line(line);
        }
        let ink = [color.red(), color.green(), color.blue(), 1.0].map(|c| c * color.alpha());
        let pixels = pixmap.data_mut().as_chunks_mut::<4>().0;
        for at in sheet.touched.drain(..) {
            let covered = std::mem::take(&mut sheet.pixels[at as usize]).part.min(1.0);
            let keep = 1.0 - ink[3] * covered;
            for (channel, ink) in pixels[at as usize].iter_mut().zip(ink) {
                let mixed = ink * 255.0 * covered + f32::from(*channel) * keep;
                *channel = (mixed + 0.5) as u8;
            }
        }
    });
}

/// The directions and the distances [`Sides`] has.
const TURNS: usize = 128;
const STEPS: usize = 64;
/// The farthest a point of a pixel is from its middle.
const CORNER: f32 = 0.71;

/// For each direction, and each distance in it from a pixel's middle, the
/// points of the pixel on the near side.
type Sides = [[u64; STEPS]; TURNS];

fn sides() -> &'static Sides {
    static SIDES: OnceLock<Box<Sides>> = OnceLock::new();
    SIDES.get_or_init(|| {
        // Hammersley's points: no two in one row or one column.
        let points: [(f32, f32); 64] = std::array::from_fn(|n| {
            let down = (n as u8).reverse_bits() >> 2;
            let at = |n: f32| (n + 0.5) / 64.0 - 0.5;
            (at(n as f32), at(f32::from(down)))
        });
        let mut sides = Box::new([[0; STEPS]; TURNS]);
        for (turn, steps) in sides.iter_mut().enumerate() {
            let (y, x) = (turn as f32 / TURNS as f32 * TAU).sin_cos();
            for (step, side) in steps.iter_mut().enumerate() {
                let beyond = (step as f32 / (STEPS - 1) as f32 * 2.0 - 1.0) * CORNER;
                for (n, p) in points.iter().enumerate() {
                    if p.0 * x + p.1 * y <= beyond {
                        *side |= 1 << n;
                    }
                }
            }
        }
        sides
    })
}

/// Puts lines on the sheet.
struct Pen<'a> {
    sheet: &'a mut Sheet,
    sides: &'static Sides,
    size: (usize, usize),
    half: f32,
}

impl Pen<'_> {
    fn line(&mut self, points: &[(f32, f32)]) {
        let Some(&first) = points.first() else {
            return;
        };
        let mut from = first;
        let mut came: Option<Slope> = None;
        for &to in &points[1..] {
            // Points on one spot say nothing of a direction.
            if near(from, to) {
                continue;
            }
            let long = (to.0 - from.0).hypot(to.1 - from.1);
            let along = Slope::new((to.0 - from.0) / long, (to.1 - from.1) / long);
            self.piece(from, long, &along);
            // Each piece ends square, which leaves a gap on the outside of
            // a bend; in a slight one the overlap inside makes up for it.
            let bent = |came: Slope| {
                let back = came.x * along.x + came.y * along.y < 0.0;
                back || (came.x * along.y - came.y * along.x).abs() * self.half > GAP
            };
            if came.is_some_and(bent) {
                self.joint(from);
            }
            came = Some(along);
            from = to;
        }
    }

    /// The rows or columns of pixels a shape from `low` to `high` may touch,
    /// out of `size`.
    fn clip(low: f32, high: f32, size: usize) -> std::ops::Range<usize> {
        (low.floor().max(0.0) as usize)..(high.ceil().max(0.0) as usize).min(size)
    }

    /// The piece from `a`, `long` pixels `along`, both ends square.
    fn piece(&mut self, a: (f32, f32), long: f32, along: &Slope) {
        let across = Slope::new(-along.y, along.x);
        let (over, onward) = (across.turn(), along.turn());
        let middle = (a.0 + along.x * long / 2.0, a.1 + along.y * long / 2.0);
        // How far it goes across and down. No pixel beyond is visited: at
        // its corners the two strips would find a trace of it there.
        let reach = |along: f32, across: f32| along.abs() * long / 2.0 + across.abs() * self.half;
        let (wide, high) = (reach(along.x, across.x), reach(along.y, across.y));
        let columns = (middle.0 - wide, middle.0 + wide);
        for y in Self::clip(middle.1 - high, middle.1 + high, self.size.1) {
            let down = y as f32 + 0.5 - middle.1;
            // Of a slanting piece each row has only a short part.
            let (mut from, mut to) = columns;
            for (slope, far) in [(&across, self.half + CORNER), (along, long / 2.0 + CORNER)] {
                if slope.x.abs() > 0.01 {
                    let at = middle.0 - down * slope.y / slope.x;
                    let reach = far / slope.x.abs();
                    from = from.max(at - reach);
                    to = to.min(at + reach);
                }
            }
            for x in Self::clip(from, to, self.size.0) {
                let right = x as f32 + 0.5 - middle.0;
                let off = right * across.x + down * across.y;
                let done = right * along.x + down * along.y;
                let part = across.strip(off, self.half) * along.strip(done, long / 2.0);
                if part > 0.0 {
                    let points =
                        self.points(over, off, self.half) & self.points(onward, done, long / 2.0);
                    self.pixel(x, y).add(part, points);
                }
            }
        }
    }

    /// A round joint at `at`.
    fn joint(&mut self, at: (f32, f32)) {
        let far = self.half;
        for y in Self::clip(at.1 - far, at.1 + far, self.size.1) {
            for x in Self::clip(at.0 - far, at.0 + far, self.size.0) {
                let (right, down) = (x as f32 + 0.5 - at.0, y as f32 + 0.5 - at.1);
                let off = right.hypot(down);
                // In the very middle every direction is as good.
                let out = if off < 1e-3 {
                    Slope::new(1.0, 0.0)
                } else {
                    Slope::new(right / off, down / off)
                };
                let part = out.strip(off, self.half);
                if part > 0.0 {
                    let points = self.points(out.turn(), off, self.half);
                    self.pixel(x, y).add(part, points);
                }
            }
        }
    }

    /// The points of a pixel in a strip `half` to each side of a middle
    /// that is `off` away in the direction `turn`.
    fn points(&self, turn: usize, off: f32, half: f32) -> u64 {
        let step = |beyond: f32| {
            let step = (beyond / CORNER + 1.0) / 2.0 * (STEPS - 1) as f32 + 0.5;
            (step as usize).min(STEPS - 1)
        };
        self.sides[turn][step(half - off)]
            & self.sides[(turn + TURNS / 2) % TURNS][step(half + off)]
    }

    /// The pixel at (`x`, `y`), to be covered.
    fn pixel(&mut self, x: usize, y: usize) -> &mut Pixel {
        let at = y * self.size.0 + x;
        let pixel = &mut self.sheet.pixels[at];
        if !pixel.touched {
            pixel.touched = true;
            self.sheet.touched.push(at as u32);
        }
        pixel
    }
}

fn near(a: (f32, f32), b: (f32, f32)) -> bool {
    (a.0 - b.0).abs() + (a.1 - b.1).abs() < 1e-3
}

/// A direction, one long, and what an edge square to it leaves of a pixel.
struct Slope {
    x: f32,
    y: f32,
    /// How far from the middle of a pixel its first corner is, and its
    /// second.
    outer: f32,
    inner: f32,
    /// One by the length of the edge in a pixel it goes through from side
    /// to side.
    whole: f32,
    /// The corner's share: half of one by the product of the two sides.
    corner: f32,
}

impl Slope {
    fn new(x: f32, y: f32) -> Self {
        let (long, short) = (x.abs().max(y.abs()), x.abs().min(y.abs()));
        Self {
            x,
            y,
            outer: (long + short) / 2.0,
            inner: (long - short) / 2.0,
            whole: 1.0 / long,
            corner: 0.5 / (long * short).max(1e-9),
        }
    }

    /// Which of the [`TURNS`] it is nearest to.
    fn turn(&self) -> usize {
        let turn = self.y.atan2(self.x) / TAU * TURNS as f32;
        turn.round().rem_euclid(TURNS as f32) as usize % TURNS
    }

    /// The part of a pixel on the near side of an edge `beyond` its middle.
    fn half_plane(&self, beyond: f32) -> f32 {
        let off = beyond.abs();
        if off >= self.outer {
            return if beyond > 0.0 { 1.0 } else { 0.0 };
        }
        if off <= self.inner {
            return 0.5 + beyond * self.whole;
        }
        let corner = (self.outer - off).powi(2) * self.corner;
        if beyond > 0.0 { 1.0 - corner } else { corner }
    }

    /// The part of a pixel in a strip `half` to each side of a middle that
    /// is `off` away.
    fn strip(&self, off: f32, half: f32) -> f32 {
        (self.half_plane(half - off) + self.half_plane(half + off) - 1.0).max(0.0)
    }
}

#[cfg(test)]
mod tests {
    use tiny_skia::{LineCap, LineJoin, PathBuilder, Stroke, Transform};

    use super::super::{Shape, View, Wireframe};
    use super::*;

    /// What `tiny-skia` makes of `trace`.
    fn filled(trace: &Trace, side: u32, width: f32) -> Pixmap {
        let mut pixmap = Pixmap::new(side, side).expect("a size");
        let mut path = PathBuilder::new();
        for line in trace.lines() {
            path.move_to(line[0].0, line[0].1);
            for p in &line[1..] {
                path.line_to(p.0, p.1);
            }
        }
        let stroke = Stroke {
            width,
            line_cap: LineCap::Butt,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        if let Some(path) = path.finish() {
            let white = super::super::super::solid(Color::WHITE);
            pixmap.stroke_path(&path, &white, &stroke, Transform::identity(), None);
        }
        pixmap
    }

    fn strengths(pixmap: &Pixmap) -> Vec<f32> {
        let pixels = pixmap.data().as_chunks::<4>().0;
        pixels.iter().map(|p| f32::from(p[3])).collect()
    }

    /// How strong each pixel should be: how many of 256 points in it are in
    /// a piece or in a round joint between two, each tried by itself.
    fn truth(trace: &Trace, side: u32, width: f32) -> Vec<f32> {
        const ACROSS: usize = 16;
        let (side, half) = (side as usize, width / 2.0);
        let mut hit = vec![[0u16; ACROSS]; side * side];
        // No two points of a pixel are in one row or one column.
        let point =
            |n: usize, m: usize| (n as f32 + (m as f32 + 0.5) / ACROSS as f32) / ACROSS as f32;
        let mut mark = |a: (f32, f32), b: (f32, f32), inside: &dyn Fn(f32, f32) -> bool| {
            let range = |p: f32, q: f32| {
                let low = (p.min(q) - half - 1.0).max(0.0) as usize;
                low..((p.max(q) + half + 2.0).max(0.0) as usize).min(side)
            };
            for y in range(a.1, b.1) {
                for x in range(a.0, b.0) {
                    for n in 0..ACROSS * ACROSS {
                        let (i, j) = (n % ACROSS, n / ACROSS);
                        if inside(x as f32 + point(i, j), y as f32 + point(j, i)) {
                            hit[y * side + x][j] |= 1 << i;
                        }
                    }
                }
            }
        };
        for line in trace.lines() {
            for (n, pair) in line.windows(2).enumerate() {
                let (a, b) = (pair[0], pair[1]);
                let long = (b.0 - a.0).hypot(b.1 - a.1);
                if long == 0.0 {
                    continue;
                }
                let along = ((b.0 - a.0) / long, (b.1 - a.1) / long);
                mark(a, b, &|x, y| {
                    let (right, down) = (x - a.0, y - a.1);
                    let done = right * along.0 + down * along.1;
                    let off = down * along.0 - right * along.1;
                    (0.0..=long).contains(&done) && off.abs() <= half
                });
                if n > 0 {
                    mark(a, a, &|x, y| (x - a.0).hypot(y - a.1) <= half);
                }
            }
        }
        let part = |rows: &[u16; ACROSS]| {
            let points: u32 = rows.iter().map(|row| row.count_ones()).sum();
            points as f32 / 256.0 * 255.0
        };
        hit.iter().map(part).collect()
    }

    /// How far off the truth `ours` and `tiny-skia` are, as the root of the
    /// mean square over the pixels a line touches, in 255ths.
    fn errors(shape: Shape, round: f32, side: u32, width: f32) -> (f32, f32) {
        let rect = super::super::Px {
            x: 0.0,
            y: 0.0,
            w: side as f32,
            h: side as f32,
        };
        let view = View::new(shape, round, rect, width).expect("room for it");
        let (mut ours_off, mut theirs_off, mut count) = (0.0, 0.0, 0);
        for trace in Wireframe::new(shape).traces(&view, 1, false) {
            let mut pixmap = Pixmap::new(side, side).expect("a size");
            stroke(&mut pixmap, &trace, width, Color::WHITE);
            let ours = strengths(&pixmap);
            let theirs = strengths(&filled(&trace, side, width));
            let truth = truth(&trace, side, width);
            for ((ours, theirs), truth) in ours.iter().zip(&theirs).zip(&truth) {
                if *truth > 0.0 || *ours > 0.0 || *theirs > 0.0 {
                    ours_off += (ours - truth).powi(2);
                    theirs_off += (theirs - truth).powi(2);
                    count += 1;
                }
            }
        }
        let root = |sum: f32| (sum / count as f32).sqrt();
        (root(ours_off), root(theirs_off))
    }

    /// The owner, 2026-12-30: "don't compromise quality".
    #[test]
    fn lines_are_as_near_the_truth_as_the_ones_they_replace() {
        let shapes = [Shape::Globe, Shape::Cube, Shape::Earth, Shape::Tiger];
        for shape in shapes {
            for width in [1.0, 1.5, 3.0] {
                let (ours, theirs) = errors(shape, 0.1, 100, width);
                println!("{shape:?} {width} wide: off {ours} and {theirs}");
                assert!(
                    ours <= theirs,
                    "{shape:?} {width} wide: {ours}, not {theirs}"
                );
            }
        }
    }

    /// Every shape, and how long a frame takes both ways: `cargo test
    /// --release -p zenith-render -- --ignored --nocapture every_shapes`.
    #[test]
    #[ignore = "a measurement, for a release build"]
    fn every_shapes_error_and_time() {
        for (name, shape) in Shape::ALL {
            let (ours, theirs) = errors(shape, 0.1, 200, 1.5);
            let rect = super::super::Px {
                x: 0.0,
                y: 0.0,
                w: 200.0,
                h: 200.0,
            };
            let view = View::new(shape, 0.1, rect, 1.5).expect("room for it");
            let traces = Wireframe::new(shape).traces(&view, 1, false);
            let mut pixmap = Pixmap::new(200, 200).expect("a size");
            let clock = std::time::Instant::now();
            for _ in 0..100 {
                for trace in &traces {
                    stroke(&mut pixmap, trace, 1.5, Color::WHITE);
                }
            }
            let quick = clock.elapsed().as_secs_f32() * 10.0;
            let clock = std::time::Instant::now();
            for _ in 0..20 {
                for trace in &traces {
                    filled(trace, 200, 1.5);
                }
            }
            let slow = clock.elapsed().as_secs_f32() * 50.0;
            println!("{name:18} off {ours:5.2} / {theirs:5.2}   ms {quick:.3} / {slow:.3}");
        }
    }

    #[test]
    fn a_straight_line_covers_exactly_what_it_should() {
        let mut trace = Trace::default();
        trace.move_to(2.0, 3.25);
        trace.line_to(5.0, 3.25);
        trace.line_to(8.5, 3.25);
        let mut pixmap = Pixmap::new(10, 6).expect("a size");
        stroke(&mut pixmap, &trace, 1.0, Color::WHITE);
        let at = |x: u32, y: u32| pixmap.pixel(x, y).expect("inside").alpha();
        // Three quarters in one row and a quarter in the row above, the
        // joint no stronger, and half of the last pixel.
        assert_eq!([at(1, 3), at(2, 3), at(4, 3), at(5, 3)], [0, 191, 191, 191]);
        assert_eq!([at(3, 2), at(8, 3), at(9, 3), at(3, 4)], [64, 96, 0, 0]);
    }

    #[test]
    fn lines_over_each_other_are_no_stronger_and_leave_nothing_behind() {
        let mut trace = Trace::default();
        for _ in 0..3 {
            trace.move_to(-20.0, 4.0);
            trace.line_to(40.0, 4.0);
        }
        // One spot is no line, nor is one off the picture.
        trace.move_to(6.0, 6.5);
        trace.line_to(6.0, 6.5);
        trace.move_to(-9.0, -9.0);
        trace.line_to(-5.0, -7.0);
        let half = Color::from_rgba(1.0, 1.0, 1.0, 0.5).expect("a colour");
        for _ in 0..2 {
            let mut pixmap = Pixmap::new(12, 8).expect("a size");
            stroke(&mut pixmap, &trace, 2.0, half);
            let row = |y: u32| pixmap.pixel(5, y).expect("inside").alpha();
            assert_eq!(
                [row(2), row(3), row(4), row(5), row(6)],
                [0, 128, 128, 0, 0]
            );
        }
    }
}
