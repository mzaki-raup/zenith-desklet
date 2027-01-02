//! The drawing in the room a panel's shape leaves at its edge
//! (docs/specs/edge-fillers.md). Drawn once, with the static layer, behind
//! everything a widget shows, and only where the room is free.

use std::f32::consts::{PI, TAU};

use tiny_skia::{FillRule, IntSize, Mask, PathBuilder, Pixmap, Rect, Stroke, Transform};
use zenith_core::filler::Filler;

use super::solid;

/// How much of the accent colour its lines have, and its filled parts.
const LINE: f32 = 0.30;
const FILL: f32 = 0.40;
/// DIPs a filler keeps from the panel's edge, and from what the widget
/// shows.
pub(super) const MARGIN: f32 = 5.0;
pub(super) const GAP: f32 = 6.0;
/// DIPs the box behind a title reaches past it, sideways and up and down,
/// and the radius of its corners.
pub(super) const TITLE_PAD: (f32, f32) = (GAP, 4.0);
pub(super) const TITLE_RADIUS: f32 = 6.0;
/// The side of a square of the map of where there is room, in pixels.
const BLOCK: usize = 8;

/// Which squares of [`BLOCK`] pixels have any room.
struct Roomy {
    wide: usize,
    high: usize,
    any: Vec<bool>,
}

impl Roomy {
    fn new(free: &[u8], (wide, high): (usize, usize)) -> Self {
        let (across, down) = (wide.div_ceil(BLOCK), high.div_ceil(BLOCK));
        let mut any = vec![false; across * down];
        for (y, row) in free.chunks(wide).enumerate() {
            for (x, _) in row.iter().enumerate().filter(|(_, free)| **free > 0) {
                any[y / BLOCK * across + x / BLOCK] = true;
            }
        }
        Self {
            wide: across,
            high: down,
            any,
        }
    }

    /// Whether anything within `reach` pixels of a point could show.
    fn near(&self, x: f32, y: f32, reach: f32) -> bool {
        let block = BLOCK as f32;
        let first = |at: f32| ((at - reach) / block).floor().max(0.0) as usize;
        let last = |at: f32, count: usize| (((at + reach) / block).floor() as usize).min(count - 1);
        if x + reach < 0.0 || y + reach < 0.0 || self.wide == 0 || self.high == 0 {
            return false;
        }
        let (x0, x1) = (first(x), last(x, self.wide));
        let (y0, y1) = (first(y), last(y, self.high));
        (y0..=y1).any(|y| (x0..=x1).any(|x| self.any[y * self.wide + x]))
    }
}

/// The lines and the filled parts of one filler, in pixels.
struct Ink {
    lines: PathBuilder,
    fills: PathBuilder,
}

impl Ink {
    fn line(&mut self, a: (f32, f32), b: (f32, f32)) {
        self.lines.move_to(a.0, a.1);
        self.lines.line_to(b.0, b.1);
    }

    /// A line through every point of `points`, back to the first when
    /// `closed`.
    fn path(&mut self, points: &[(f32, f32)], closed: bool) {
        let mut points = points.iter();
        if let Some(first) = points.next() {
            self.lines.move_to(first.0, first.1);
            for point in points {
                self.lines.line_to(point.0, point.1);
            }
            if closed {
                self.lines.close();
            }
        }
    }

    fn dot(&mut self, x: f32, y: f32, radius: f32) {
        self.fills.push_circle(x, y, radius);
    }
}

/// A number from 0 to 1 that is always the same for the same cell.
fn chance(x: i32, y: i32, n: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1)
        ^ (y as u32).wrapping_mul(0x85EB_CA77)
        ^ n.wrapping_mul(0xC2B2_AE3D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    (h >> 8) as f32 / (1u32 << 24) as f32
}

/// Draws `filler` on `pixmap` wherever `free`, a byte for each of its
/// pixels, is not nothing: faintly in `accent`, its DIPs `scale` pixels.
pub(super) fn paint(
    filler: Filler,
    free: Vec<u8>,
    (accent, scale): (tiny_skia::Color, f32),
    pixmap: &mut Pixmap,
) {
    let (wide, high) = (pixmap.width(), pixmap.height());
    if filler == Filler::None || free.len() != (wide * high) as usize {
        return;
    }
    let roomy = Roomy::new(&free, (wide as usize, high as usize));
    if !roomy.any.contains(&true) {
        return;
    }
    let Some(mask) = IntSize::from_wh(wide, high).and_then(|size| Mask::from_vec(free, size))
    else {
        return;
    };
    let mut ink = Ink {
        lines: PathBuilder::new(),
        fills: PathBuilder::new(),
    };
    draw(filler, (wide as f32, high as f32), scale, &roomy, &mut ink);
    let faint = |part: f32| {
        let mut color = accent;
        color.set_alpha(accent.alpha() * part);
        solid(color)
    };
    let still = Transform::identity();
    if let Some(lines) = ink.lines.finish() {
        let stroke = Stroke {
            width: scale.max(1.0),
            ..Stroke::default()
        };
        pixmap.stroke_path(&lines, &faint(LINE), &stroke, still, Some(&mask));
    }
    if let Some(fills) = ink.fills.finish() {
        let rule = FillRule::Winding;
        pixmap.fill_path(&fills, &faint(FILL), rule, still, Some(&mask));
    }
}

/// Calls `each` with the column, the row and the middle of every cell of
/// `cell` pixels that has room near it, every other row moved half a cell
/// along when `bricks`.
fn cells(
    (wide, high): (f32, f32),
    cell: (f32, f32),
    bricks: bool,
    roomy: &Roomy,
    each: &mut dyn FnMut(i32, i32, f32, f32),
) {
    let reach = cell.0.max(cell.1) * 1.5;
    let (across, down) = ((wide / cell.0) as i32 + 1, (high / cell.1) as i32 + 1);
    for j in -1..=down {
        let along = if bricks && j % 2 != 0 {
            cell.0 / 2.0
        } else {
            0.0
        };
        for i in -1..=across {
            let (x, y) = ((i as f32 + 0.5) * cell.0 + along, (j as f32 + 0.5) * cell.1);
            if roomy.near(x, y, reach) {
                each(i, j, x, y);
            }
        }
    }
}

/// The corners of a figure of `sides` around a point, the first `turn`
/// radians round from the right.
fn around((x, y): (f32, f32), radius: f32, sides: usize, turn: f32) -> Vec<(f32, f32)> {
    let corner = |n: usize| {
        let angle = turn + TAU * n as f32 / sides as f32;
        (x + radius * angle.cos(), y + radius * angle.sin())
    };
    (0..sides).map(corner).collect()
}

fn draw(filler: Filler, size: (f32, f32), u: f32, roomy: &Roomy, ink: &mut Ink) {
    let (wide, high) = size;
    let middle = (wide / 2.0, high / 2.0);
    let far = wide.hypot(high) / 2.0;
    let tiles = |cell: (f32, f32), bricks: bool, each: &mut dyn FnMut(i32, i32, f32, f32)| {
        cells(size, (cell.0 * u, cell.1 * u), bricks, roomy, each);
    };
    match filler {
        Filler::None => {}
        Filler::Dots => tiles((10.0, 10.0), false, &mut |_, _, x, y| ink.dot(x, y, u)),
        Filler::Hatching => {
            let step = 9.0 * u;
            let mut x = -high;
            while x < wide {
                ink.line((x, high), (x + high, 0.0));
                x += step;
            }
        }
        Filler::Grid => {
            let step = 12.0 * u;
            let mut at = step / 2.0;
            while at < wide.max(high) {
                ink.line((at, 0.0), (at, high));
                ink.line((0.0, at), (wide, at));
                at += step;
            }
        }
        Filler::Honeycomb => {
            let radius = 8.0 * u;
            let cell = (radius * 3.0_f32.sqrt() / u, radius * 1.5 / u);
            tiles(cell, true, &mut |_, _, x, y| {
                ink.path(&around((x, y), radius, 6, PI / 6.0), true);
            });
        }
        Filler::Waves => {
            let (apart, tall, long) = (10.0 * u, 3.0 * u, 28.0 * u);
            let mut y = apart / 2.0;
            while y < high {
                let count = (wide / (2.0 * u)).ceil() as i32;
                let wave = |n: i32| {
                    let x = n as f32 * 2.0 * u;
                    (x, y + tall * (TAU * x / long).sin())
                };
                ink.path(&(0..=count).map(wave).collect::<Vec<_>>(), false);
                y += apart;
            }
        }
        Filler::Triangles => tiles((14.0, 12.0), true, &mut |_, _, x, y| {
            let (half, tall) = (7.0 * u, 6.0 * u);
            let corners = [(x - half, y + tall), (x + half, y + tall), (x, y - tall)];
            ink.path(&corners, true);
        }),
        Filler::Rings => {
            let mut radius = 12.0 * u;
            while radius < far {
                ink.lines.push_circle(middle.0, middle.1, radius);
                radius += 12.0 * u;
            }
        }
        Filler::PlusMarks => tiles((16.0, 16.0), false, &mut |_, _, x, y| {
            let arm = 3.0 * u;
            ink.line((x - arm, y), (x + arm, y));
            ink.line((x, y - arm), (x, y + arm));
        }),
        Filler::Diamonds => tiles((16.0, 10.0), true, &mut |_, _, x, y| {
            ink.path(&around((x, y), 4.0 * u, 4, 0.0), true);
        }),
        Filler::WireCubes => tiles((30.0, 26.0), true, &mut |_, _, x, y| {
            let corners = around((x, y), 9.0 * u, 6, PI / 6.0);
            ink.path(&corners, true);
            for corner in corners.iter().skip(1).step_by(2) {
                ink.line((x, y), *corner);
            }
        }),
        Filler::WireGems => tiles((28.0, 30.0), true, &mut |_, _, x, y| {
            let at = |dx: f32, dy: f32| (x + dx * u, y + dy * u);
            let (top, bottom) = (at(0.0, -10.0), at(0.0, 10.0));
            let (left, right, front) = (at(-7.0, -2.0), at(7.0, -2.0), at(0.0, 1.0));
            ink.path(&[top, right, bottom, left], true);
            ink.path(&[left, front, right], false);
            ink.path(&[top, front, bottom], false);
        }),
        Filler::WirePyramids => tiles((30.0, 26.0), true, &mut |_, _, x, y| {
            let at = |dx: f32, dy: f32| (x + dx * u, y + dy * u);
            let top = at(0.0, -9.0);
            let (left, front, right) = (at(-9.0, 5.0), at(1.0, 9.0), at(9.0, 3.0));
            ink.path(&[left, top, right, front], true);
            ink.line(top, front);
        }),
        Filler::Binary => tiles((7.0, 12.0), false, &mut |i, j, x, y| {
            let tall = 3.0 * u;
            if chance(i, j, 1) < 0.5 {
                ink.line((x, y - tall), (x, y + tall));
            } else if let Some(nought) =
                Rect::from_ltrb(x - 1.6 * u, y - tall, x + 1.6 * u, y + tall)
            {
                ink.lines.push_oval(nought);
            }
        }),
        Filler::BarCode => tiles((4.0, 16.0), false, &mut |i, j, x, y| {
            // A bar, a thin one or none, by the cell.
            let thick = match chance(i, j, 2) {
                c if c < 0.3 => return,
                c if c < 0.7 => 1.0,
                _ => 2.4,
            };
            let bar = Rect::from_ltrb(x - 2.0 * u, y - 5.0 * u, x + (thick - 2.0) * u, y + 5.0 * u);
            if let Some(bar) = bar {
                ink.fills.push_rect(bar);
            }
        }),
        Filler::RulerTicks => tiles((4.0, 18.0), false, &mut |i, _, x, y| {
            let tall = match i.rem_euclid(10) {
                0 => 9.0,
                5 => 6.0,
                _ => 3.0,
            };
            ink.line((x, y + 4.5 * u), (x, y + (4.5 - tall) * u));
        }),
        Filler::Radar => {
            let mut radius = 24.0 * u;
            while radius < far {
                ink.lines.push_circle(middle.0, middle.1, radius);
                radius += 24.0 * u;
            }
            for spoke in around(middle, far, 12, 0.0) {
                ink.line(middle, spoke);
            }
        }
        Filler::Circuit => tiles((14.0, 14.0), false, &mut |i, j, x, y| {
            let step = 14.0 * u;
            if chance(i, j, 3) < 0.45 {
                ink.line((x, y), (x + step, y));
            }
            if chance(i, j, 4) < 0.45 {
                ink.line((x, y), (x, y + step));
            }
            if chance(i, j, 5) < 0.2 {
                ink.dot(x, y, 1.8 * u);
            }
        }),
        Filler::Constellation => {
            let cell = 26.0;
            // Where the star of a cell is.
            let star = |i: i32, j: i32| {
                let along = |n: u32| (chance(i, j, n) - 0.5) * 0.7 * cell * u;
                (
                    (i as f32 + 0.5) * cell * u + along(6),
                    (j as f32 + 0.5) * cell * u + along(7),
                )
            };
            tiles((cell, cell), false, &mut |i, j, _, _| {
                let (x, y) = star(i, j);
                ink.dot(x, y, (1.0 + chance(i, j, 8)) * u);
                if chance(i, j, 9) < 0.5 {
                    ink.line((x, y), star(i + 1, j));
                }
                if chance(i, j, 10) < 0.35 {
                    ink.line((x, y), star(i, j + 1));
                }
            });
        }
        Filler::Stardust => tiles((9.0, 9.0), false, &mut |i, j, x, y| {
            if chance(i, j, 11) < 0.55 {
                let along = |n: u32| (chance(i, j, n) - 0.5) * 8.0 * u;
                let radius = (0.5 + 1.1 * chance(i, j, 14).powi(3)) * u;
                ink.dot(x + along(12), y + along(13), radius);
            }
        }),
        Filler::Shards => tiles((24.0, 24.0), false, &mut |i, j, x, y| {
            if chance(i, j, 15) < 0.7 {
                let corner = |n: u32| {
                    let along = |n: u32| (chance(i, j, n) - 0.5) * 22.0 * u;
                    (x + along(n), y + along(n + 1))
                };
                ink.path(&[corner(16), corner(18), corner(20)], true);
            }
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture of `size` with a filler drawn where `free` says.
    fn drawn(filler: Filler, size: (u32, u32), free: Vec<u8>) -> Pixmap {
        let mut pixmap = Pixmap::new(size.0, size.1).expect("a picture");
        paint(filler, free, (tiny_skia::Color::WHITE, 1.0), &mut pixmap);
        pixmap
    }

    #[test]
    fn every_filler_draws_in_the_free_room_and_nowhere_else() {
        let (wide, high) = (160u32, 120u32);
        // The left half is free, but for a band across its middle.
        let is_free = |x: u32, y: u32| x < wide / 2 && !(50..70).contains(&y);
        let free: Vec<u8> = (0..wide * high)
            .map(|n| if is_free(n % wide, n / wide) { 255 } else { 0 })
            .collect();
        for filler in Filler::ALL {
            let pixmap = drawn(filler, (wide, high), free.clone());
            let alpha = |n: u32| pixmap.pixels()[n as usize].alpha();
            let inked = (0..wide * high).filter(|n| alpha(*n) > 0).count();
            let outside = (0..wide * high).any(|n| alpha(n) > 0 && !is_free(n % wide, n / wide));
            assert!(!outside, "{filler:?} drew where there was no room");
            assert_eq!(inked > 0, filler != Filler::None, "{filler:?}");
        }
    }

    #[test]
    fn a_filler_is_the_same_every_time_and_nothing_where_there_is_no_room() {
        let size = (96u32, 96u32);
        let all = vec![255u8; (size.0 * size.1) as usize];
        for filler in Filler::ALL {
            let (one, two) = (
                drawn(filler, size, all.clone()),
                drawn(filler, size, all.clone()),
            );
            assert_eq!(one.data(), two.data(), "{filler:?}");
            let none = drawn(filler, size, vec![0; all.len()]);
            assert!(none.data().iter().all(|byte| *byte == 0), "{filler:?}");
            // A map for another size is not used.
            let wrong = drawn(filler, size, vec![255; 10]);
            assert!(wrong.data().iter().all(|byte| *byte == 0), "{filler:?}");
        }
    }
}
