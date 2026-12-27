//! A widget coming onto the desktop or leaving it (docs/specs/elements.md
//! §4.24): one frame of an entrance, made from the widget's finished
//! picture. It knows nothing of what is in the picture, so it plays for
//! every widget of every skin, and nothing is drawn outside the widget's
//! own rectangle.

use zenith_core::entrance::Entrance;

/// Where an entrance is.
#[derive(Clone, Copy, Debug)]
pub struct Step {
    /// How far in the widget is, eased: 0 is not there, 1 is in, and it
    /// may be a little past that on the way.
    pub open: f32,
    /// How much of the entrance's time has gone, from 0 to 1.
    pub time: f32,
    /// What its chance parts follow; the same for the whole entrance.
    pub seed: u32,
    /// Pixels to a DIP.
    pub scale: f32,
    /// The colour of its lines and light.
    pub accent: tiny_skia::Color,
}

type Px = [u8; 4];

/// A premultiplied picture.
struct Picture<'a> {
    px: &'a [Px],
    w: i32,
    h: i32,
}

impl Picture<'_> {
    /// The pixel there; nothing outside the picture.
    fn at(&self, x: i32, y: i32) -> Px {
        if x < 0 || y < 0 || x >= self.w || y >= self.h {
            return [0; 4];
        }
        self.px[(y * self.w + x) as usize]
    }

    /// Between the four pixels around a place.
    fn between(&self, x: f32, y: f32) -> Px {
        let (left, top) = (x.floor(), y.floor());
        let (fx, fy) = (x - left, y - top);
        let (left, top) = (left as i32, top as i32);
        let [a, b, c, d] = [
            self.at(left, top),
            self.at(left + 1, top),
            self.at(left, top + 1),
            self.at(left + 1, top + 1),
        ];
        std::array::from_fn(|n| {
            let above = f32::from(a[n]) * (1.0 - fx) + f32::from(b[n]) * fx;
            let below = f32::from(c[n]) * (1.0 - fx) + f32::from(d[n]) * fx;
            (above * (1.0 - fy) + below * fy).round() as u8
        })
    }
}

/// `px` at `share` of itself.
fn fade(px: Px, share: f32) -> Px {
    let share = (share.clamp(0.0, 1.0) * 256.0).round() as u32;
    px.map(|c| ((u32::from(c) * share) >> 8) as u8)
}

/// `px` with `share` of `light` laid over it.
fn lit(px: Px, light: Px, share: f32) -> Px {
    let (under, over) = (fade(px, 1.0 - share), fade(light, share));
    std::array::from_fn(|n| under[n].saturating_add(over[n]))
}

/// A number from 0 to 1 that is always the same for the same two.
fn chance(seed: u32, n: i32) -> f32 {
    let mut x = seed ^ (n as u32).wrapping_mul(2_654_435_769);
    x = (x ^ (x >> 16)).wrapping_mul(1_171_911_605);
    x = (x ^ (x >> 16)).wrapping_mul(1_171_911_605);
    ((x ^ (x >> 16)) & 65_535) as f32 / 65_535.0
}

/// Draws `entrance` at `step` from the finished picture `rgba`
/// (premultiplied, `width` × `height`) into `out`, at the same size.
/// `None` and `Random` ([`Entrance::picked`] says which it is) show the
/// picture as it is.
pub fn draw(
    entrance: Entrance,
    step: &Step,
    rgba: &[u8],
    (width, height): (u32, u32),
    out: &mut Vec<u8>,
) {
    out.clear();
    out.resize(rgba.len(), 0);
    let from = Picture {
        px: rgba.as_chunks::<4>().0,
        w: width as i32,
        h: height as i32,
    };
    let (w, h) = (width as f32, height as f32);
    if width == 0 || from.px.len() != (width * height) as usize {
        return;
    }
    let mut fill = |of: &dyn Fn(i32, i32) -> Px| {
        let rows = out.as_chunks_mut::<4>().0.chunks_exact_mut(width as usize);
        for (y, row) in rows.enumerate() {
            for (x, px) in row.iter_mut().enumerate() {
                *px = of(x as i32, y as i32);
            }
        }
    };
    // What only uncovers the picture can't go further than all of it.
    let open = step.open.clamp(0.0, 1.0);
    let dip = step.scale.max(0.5);
    let light = {
        let c = step.accent.to_color_u8();
        [c.red(), c.green(), c.blue(), 255]
    };
    match entrance {
        Entrance::None | Entrance::Random => fill(&|x, y| from.at(x, y)),
        Entrance::SlideLeft | Entrance::SlideRight | Entrance::SlideTop | Entrance::SlideBottom => {
            let away = 1.0 - step.open;
            let (dx, dy) = match entrance {
                Entrance::SlideLeft => (-away * w, 0.0),
                Entrance::SlideRight => (away * w, 0.0),
                Entrance::SlideTop => (0.0, -away * h),
                _ => (0.0, away * h),
            };
            let (dx, dy) = (dx.round() as i32, dy.round() as i32);
            fill(&|x, y| from.at(x - dx, y - dy));
        }
        Entrance::Grow => {
            let size = step.open.max(0.01);
            let (cx, cy) = ((w - 1.0) / 2.0, (h - 1.0) / 2.0);
            let shown = open * 3.0;
            fill(&|x, y| {
                let px = from.between((x as f32 - cx) / size + cx, (y as f32 - cy) / size + cy);
                fade(px, shown)
            });
        }
        Entrance::Appear => fill(&|x, y| fade(from.at(x, y), open)),
        Entrance::Checker => {
            let cell = 26.0 * dip;
            fill(&|x, y| {
                let (cx, cy) = (x as f32 / cell, y as f32 / cell);
                // The dark squares first, then the light ones, each from
                // its own middle.
                let second = (cx as i32 + cy as i32) % 2;
                let grown = open * 2.0 - second as f32;
                let off = |c: f32| (c.fract() - 0.5).abs() * 2.0;
                if off(cx).max(off(cy)) <= grown {
                    from.at(x, y)
                } else {
                    [0; 4]
                }
            });
        }
        Entrance::TvHorizontal | Entrance::TvVertical => {
            // The line draws itself out of the middle, then parts.
            let across = (open / 0.3).min(1.0);
            let parted = ((open - 0.3) / 0.7).max(0.0);
            let glow = 1.0 - ((parted - 0.8) / 0.2).max(0.0);
            let line = 1.5 * dip;
            fill(&|x, y| {
                let (along, off) = {
                    let fx = (x as f32 + 0.5 - w / 2.0).abs();
                    let fy = (y as f32 + 0.5 - h / 2.0).abs();
                    if entrance == Entrance::TvHorizontal {
                        ((fx, w / 2.0), (fy, h / 2.0))
                    } else {
                        ((fy, h / 2.0), (fx, w / 2.0))
                    }
                };
                if along.0 > across * along.1 {
                    return [0; 4];
                }
                let edge = parted * (off.1 - line);
                if off.0 > edge + line {
                    return [0; 4];
                }
                let px = from.at(x, y);
                let near = (1.0 - (off.0 - edge).abs() / (6.0 * dip)).max(0.0);
                let on_line = off.0 >= edge;
                let share = if on_line { 1.0 } else { near * 0.5 };
                lit(px, light, share * glow)
            });
        }
        Entrance::Glitch => {
            // Bands of it jump aside, anew every little while, less and
            // less, with the colours pulled apart.
            let beat = (step.time * 12.0) as i32;
            let away = 1.0 - open;
            let band = 9.0 * dip;
            let split = (away * 10.0 * dip).round() as i32;
            fill(&|x, y| {
                let n = (y as f32 / band) as i32 + beat * 997;
                if chance(step.seed, n) > open * 1.6 {
                    return [0; 4];
                }
                let to = (chance(step.seed ^ 42_405, n) - 0.5) * away * w * 0.5;
                let x = x - to.round() as i32;
                let (red, own, blue) =
                    (from.at(x - split, y), from.at(x, y), from.at(x + split, y));
                // Premultiplied: no colour is brighter than the alpha.
                let alpha = red[3].max(own[3]).max(blue[3]);
                [red[0], own[1], blue[2], alpha]
            });
        }
        Entrance::Hologram => {
            let away = 1.0 - open;
            let beat = (step.time * 24.0) as i32;
            let flicker = 1.0 - away * 0.7 * chance(step.seed, beat);
            let rows = (2.0 * dip).max(1.0);
            let sweep = open * (h + 40.0 * dip) - 20.0 * dip;
            fill(&|x, y| {
                let sway = (y as f32 / (14.0 * dip) + step.time * 20.0).sin();
                let px = from.at(x - (sway * away * 5.0 * dip).round() as i32, y);
                let gap = (y as f32 / rows) as i32 % 2 == 0;
                let shown = open.sqrt() * flicker * if gap { 1.0 - away * 0.8 } else { 1.0 };
                // Light of its own brightness, in the accent.
                let ghost = fade(light, f32::from(px[3]) / 255.0);
                let near = (1.0 - (y as f32 - sweep).abs() / (10.0 * dip)).max(0.0);
                let tint = (away * 0.7).max(near * 0.6);
                fade(lit(px, ghost, tint), shown)
            });
        }
        Entrance::Rain => {
            let column = 7.0 * dip;
            let trail = 36.0 * dip;
            fill(&|x, y| {
                // Each column starts when it likes in the first half.
                let late = chance(step.seed, (x as f32 / column) as i32) * 0.5;
                let fallen = ((open - late) / 0.5).clamp(0.0, 1.0);
                let head = fallen * (h + trail);
                let behind = head - y as f32;
                if behind < 0.0 || fallen == 0.0 {
                    return [0; 4];
                }
                let px = from.at(x, y);
                let glow = (1.0 - behind / trail).max(0.0);
                let ghost = fade(light, f32::from(px[3]) / 255.0);
                lit(px, ghost, glow * glow * 0.9)
            });
        }
        Entrance::Pixelate => {
            let block = ((1.0 - open) * 34.0 * dip).max(1.0);
            let shown = open * 2.5;
            if block == 1.0 {
                fill(&|x, y| fade(from.at(x, y), shown));
                return;
            }
            // Each block is the mean of what is under it.
            let cell = |v: i32| (v as f32 / block) as usize;
            let across = cell(from.w - 1) + 1;
            let mut sums = vec![[0_u32; 5]; across * (cell(from.h - 1) + 1)];
            for y in 0..from.h {
                for x in 0..from.w {
                    let sum = &mut sums[cell(y) * across + cell(x)];
                    for (part, c) in sum.iter_mut().zip(from.at(x, y)) {
                        *part += u32::from(c);
                    }
                    sum[4] += 1;
                }
            }
            fill(&|x, y| {
                let sum = sums[cell(y) * across + cell(x)];
                fade(
                    std::array::from_fn(|n| (sum[n] / sum[4].max(1)) as u8),
                    shown,
                )
            });
        }
        Entrance::Iris => {
            let ring = 3.0 * dip;
            let radius = open * (w.hypot(h) / 2.0 + ring);
            let glow = 1.0 - open.powi(4);
            fill(&|x, y| {
                let off = (x as f32 + 0.5 - w / 2.0).hypot(y as f32 + 0.5 - h / 2.0);
                let px = fade(from.at(x, y), radius - off + 0.5);
                let near = (1.0 - (radius - off).abs() / ring).max(0.0);
                let ghost = fade(light, f32::from(px[3]) / 255.0);
                lit(px, ghost, near * glow)
            });
        }
        Entrance::Blinds => {
            let slat = 24.0 * dip;
            fill(&|x, y| {
                if (y as f32 / slat).fract() < open {
                    from.at(x, y)
                } else {
                    [0; 4]
                }
            });
        }
        Entrance::Wipe => {
            let trail = 26.0 * dip;
            let edge = open * (w + trail);
            fill(&|x, y| {
                let behind = edge - x as f32;
                if behind < 0.0 {
                    return [0; 4];
                }
                let px = from.at(x, y);
                let glow = (1.0 - behind / trail).max(0.0);
                let ghost = fade(light, f32::from(px[3]) / 255.0);
                lit(px, ghost, glow * glow)
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: u32 = 90;
    const H: u32 = 60;

    /// A widget's picture: clear corners, a half-clear panel, some bright
    /// dots.
    fn picture() -> Vec<u8> {
        let mut rgba = Vec::with_capacity((W * H * 4) as usize);
        for y in 0..H {
            for x in 0..W {
                let corner = x.min(W - 1 - x) + y.min(H - 1 - y) < 6;
                rgba.extend(match (corner, (x / 5 + y / 7) % 3) {
                    (true, _) => [0, 0, 0, 0],
                    (_, 0) => [200, 240, 255, 255],
                    _ => [8, 14, 30, 217],
                });
            }
        }
        rgba
    }

    fn step(open: f32, time: f32) -> Step {
        Step {
            open,
            time,
            seed: 7,
            scale: 1.0,
            accent: tiny_skia::Color::from_rgba8(0, 229, 255, 255),
        }
    }

    fn frame(entrance: Entrance, open: f32, time: f32) -> Vec<u8> {
        let mut out = Vec::new();
        draw(entrance, &step(open, time), &picture(), (W, H), &mut out);
        out
    }

    fn playing() -> impl Iterator<Item = Entrance> {
        let still = [Entrance::None, Entrance::Random];
        Entrance::ALL
            .into_iter()
            .filter(move |e| !still.contains(e))
    }

    /// How much of the picture shows.
    fn shown(rgba: &[u8]) -> u64 {
        rgba.iter().skip(3).step_by(4).map(|&a| u64::from(a)).sum()
    }

    #[test]
    fn every_entrance_starts_from_nothing_and_ends_as_the_picture() {
        let whole = picture();
        for entrance in playing() {
            // A sliver may show in the very first frame, no more.
            let first = shown(&frame(entrance, 0.0, 0.0));
            assert!(first * 50 < shown(&whole), "{entrance:?} starts at {first}");
            assert_eq!(frame(entrance, 1.0, 1.0), whole, "{entrance:?}");
            let half = frame(entrance, 0.5, 0.5);
            assert!(half != whole && shown(&half) > 0, "{entrance:?}");
        }
        for still in [Entrance::None, Entrance::Random] {
            assert_eq!(frame(still, 0.3, 0.3), whole);
        }
    }

    #[test]
    fn no_colour_is_ever_brighter_than_its_alpha() {
        // Past the end too, where a spring takes it.
        for entrance in playing() {
            for open in [0.02, 0.2, 0.31, 0.5, 0.77, 0.95, 1.2] {
                let out = frame(entrance, open, open.min(1.0));
                assert_eq!(out.len(), (W * H * 4) as usize);
                let bad = out
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .find(|p| p[..3].iter().any(|c| *c > p[3]));
                assert_eq!(bad, None, "{entrance:?} at {open}");
            }
        }
    }

    #[test]
    fn a_slide_comes_from_the_side_it_is_named_after() {
        let row = |out: &[u8], x: u32, y: u32| out[((y * W + x) * 4 + 3) as usize];
        let (mid_x, mid_y) = (W / 2, H / 2);
        let left = frame(Entrance::SlideLeft, 0.3, 0.3);
        assert!(row(&left, 5, mid_y) > 0 && row(&left, W - 5, mid_y) == 0);
        let right = frame(Entrance::SlideRight, 0.3, 0.3);
        assert!(row(&right, 5, mid_y) == 0 && row(&right, W - 5, mid_y) > 0);
        let top = frame(Entrance::SlideTop, 0.3, 0.3);
        assert!(row(&top, mid_x, 5) > 0 && row(&top, mid_x, H - 5) == 0);
        let bottom = frame(Entrance::SlideBottom, 0.3, 0.3);
        assert!(row(&bottom, mid_x, 5) == 0 && row(&bottom, mid_x, H - 5) > 0);
    }

    #[test]
    fn an_old_tv_opens_from_a_line_in_the_middle() {
        let alpha = |out: &[u8], x: u32, y: u32| out[((y * W + x) * 4 + 3) as usize];
        let line = frame(Entrance::TvHorizontal, 0.3, 0.3);
        assert_eq!(alpha(&line, W / 2, H / 2), 255);
        assert_eq!(alpha(&line, W / 2, H / 4), 0);
        let upright = frame(Entrance::TvVertical, 0.3, 0.3);
        assert_eq!(alpha(&upright, W / 2, H / 4), 255);
        assert_eq!(alpha(&upright, W / 4, H / 2), 0);
    }

    #[test]
    fn a_picture_with_no_size_is_left_empty() {
        let mut out = vec![1; 8];
        draw(Entrance::Grow, &step(0.5, 0.5), &[], (0, 0), &mut out);
        assert!(out.is_empty());
    }
}
