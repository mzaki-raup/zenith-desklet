//! Icons in another look, made from an app's own icon (docs/specs/dock.md
//! §4.9). Plain arithmetic on pixels, and too slow for a frame: made once,
//! off the UI thread, and kept.

use tiny_skia::{Color, Pixmap, Transform};
use zenith_core::fonts::{FontId, Role};

use crate::element::{rounded_rect, solid};
use crate::text::Fonts;
use crate::theme::{Theme, pigment};

/// The side everything is worked out at. Lengths below are in its pixels.
const N: usize = 192;
const ALL: usize = N * N;
/// An icon that fills less of its picture than this is made larger.
const SMALL: f32 = 0.6;

/// How an icon is drawn again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Look {
    Wireframe,
    Shaded,
    Hatched,
    Neon,
    Blueprint,
    Hologram,
    Duotone,
    Halftone,
    Glass,
    Metal,
    Pixel,
    Mono,
}

impl Look {
    pub const ALL: [(&'static str, Self); 12] = [
        ("wireframe", Self::Wireframe),
        ("shaded", Self::Shaded),
        ("hatched", Self::Hatched),
        ("neon", Self::Neon),
        ("blueprint", Self::Blueprint),
        ("hologram", Self::Hologram),
        ("duotone", Self::Duotone),
        ("halftone", Self::Halftone),
        ("glass", Self::Glass),
        ("metal", Self::Metal),
        ("pixel", Self::Pixel),
        ("mono", Self::Mono),
    ];

    pub fn parse(text: &str) -> Option<Self> {
        let known = Self::ALL.iter().find(|(name, _)| *name == text)?;
        Some(known.1)
    }
}

/// What a look is drawn with. A colour it does not use is all zero, so that
/// another one is no reason to draw it again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Inks {
    pub accent: [u8; 3],
    pub second: [u8; 3],
    /// Monochrome's one colour.
    pub flat: [u8; 3],
}

impl Inks {
    /// Only what `look` uses.
    pub fn of(self, look: Look) -> Self {
        let none = [0; 3];
        let (accent, second, flat) = match look {
            Look::Hologram | Look::Duotone => (self.accent, self.second, none),
            Look::Neon | Look::Blueprint | Look::Metal | Look::Pixel => (none, none, none),
            Look::Mono => (none, none, self.flat),
            _ => (self.accent, none, none),
        };
        Self {
            accent,
            second,
            flat,
        }
    }
}

type Rgb = [f32; 3];

/// One number a pixel.
#[derive(Clone)]
struct Field(Vec<f32>);

impl Field {
    fn new(at: impl Fn(usize) -> f32) -> Self {
        Self((0..ALL).map(at).collect())
    }

    /// The nearest one to a place that may be outside.
    fn near(&self, x: isize, y: isize) -> f32 {
        let last = N as isize - 1;
        self.0[y.clamp(0, last) as usize * N + x.clamp(0, last) as usize]
    }

    /// Between the pixels around (`x`, `y`).
    fn between(&self, x: f32, y: f32) -> f32 {
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let (x0, y0) = (x0 as isize, y0 as isize);
        let row = |y| self.near(x0, y) * (1.0 - fx) + self.near(x0 + 1, y) * fx;
        row(y0) * (1.0 - fy) + row(y0 + 1) * fy
    }

    /// A Gaussian blur.
    fn blurred(&self, sigma: f32) -> Self {
        let reach = (3.0 * sigma).ceil() as isize;
        let weights: Vec<f32> = (-reach..=reach)
            .map(|d| (-0.5 * (d as f32 / sigma).powi(2)).exp())
            .collect();
        let sum: f32 = weights.iter().sum();
        let pass = |from: &Self, dx: isize, dy: isize| {
            Self::new(|i| {
                let (x, y) = ((i % N) as isize, (i / N) as isize);
                let all = weights.iter().zip(-reach..=reach);
                let of = |(w, d): (&f32, isize)| w * from.near(x + d * dx, y + d * dy);
                all.map(of).sum::<f32>() / sum
            })
        };
        pass(&pass(self, 1, 0), 0, 1)
    }

    /// How steep it is at each pixel, across and down (Sobel).
    fn slope(&self) -> (Self, Self) {
        let along = |dx: isize, dy: isize| {
            Self::new(|i| {
                let (x, y) = ((i % N) as isize, (i / N) as isize);
                let side = |s: isize, w: f32| {
                    let to = |o: isize| self.near(x + o * dx + s * dy, y + o * dy + s * dx);
                    w * (to(1) - to(-1))
                };
                side(-1, 1.0) + side(0, 2.0) + side(1, 1.0)
            })
        };
        (along(1, 0), along(0, 1))
    }
}

/// An icon as it is worked on: premultiplied, 0 to 1.
struct Picture {
    parts: [Field; 4],
}

impl Picture {
    /// `rgba` with its content as large as it can be, then `size` of that.
    fn new(rgba: &[u8], width: u32, height: u32, size: f32) -> Option<Self> {
        let (w, h) = (width as usize, height as usize);
        if w == 0 || h == 0 || rgba.len() != w * h * 4 {
            return None;
        }
        let (mid, side) = content(rgba, w, h);
        let pixels = gathered(whole(rgba), (w, h), mid, side / size, N);
        let parts = std::array::from_fn(|n| Field(pixels.iter().map(|p| p[n]).collect()));
        Some(Self { parts })
    }

    fn alpha(&self) -> &Field {
        &self.parts[3]
    }

    /// How light each pixel is, from the icon's darkest to its lightest.
    fn light(&self) -> Field {
        let [r, g, b, a] = &self.parts;
        let grey = Field::new(|i| 0.3 * r.0[i] + 0.59 * g.0[i] + 0.11 * b.0[i]).blurred(1.2);
        let whole = a.blurred(1.2);
        let light = Field::new(|i| grey.0[i] / whole.0[i].max(0.05));
        let inside = (0..ALL).filter(|i| a.0[*i] > 0.5).map(|i| light.0[i]);
        let mut seen: Vec<f32> = inside.collect();
        if seen.is_empty() {
            return light;
        }
        seen.sort_unstable_by(f32::total_cmp);
        let at = |part: f32| seen[((seen.len() - 1) as f32 * part) as usize];
        let (low, high) = (at(0.05), at(0.95));
        let range = (high - low).max(0.15);
        Field::new(|i| ((light.0[i] - low) / range).clamp(0.0, 1.0))
    }

    /// The outlines, as thin soft lines: where a colour or the shape ends
    /// (Canny's way), without the specks.
    fn lines(&self) -> Field {
        let mut steep = Field(vec![0.0; ALL]);
        let (mut across, mut down) = (steep.clone(), steep.clone());
        for (part, weight) in self.parts.iter().zip([1.0, 1.0, 0.8, 1.6]) {
            let (x, y) = part.blurred(1.6).slope();
            for i in 0..ALL {
                let (x, y) = (x.0[i] * weight / 4.0, y.0[i] * weight / 4.0);
                let much = x.hypot(y);
                if much > steep.0[i] {
                    (steep.0[i], across.0[i], down.0[i]) = (much, x, y);
                }
            }
        }
        // Only the ridge of each slope is a line.
        let top = |i: usize| {
            let much = steep.0[i];
            if much <= WEAK {
                return false;
            }
            let (dx, dy) = (across.0[i] / much, down.0[i] / much);
            let (x, y) = ((i % N) as f32, (i / N) as f32);
            much >= steep.between(x + dx, y + dy) && much >= steep.between(x - dx, y - dy)
        };
        let ridge: Vec<bool> = (0..ALL).map(top).collect();
        let mut line = Field(vec![0.0; ALL]);
        let mut seen = vec![false; ALL];
        let mut piece = Vec::new();
        for start in 0..ALL {
            if !ridge[start] || seen[start] {
                continue;
            }
            piece.clear();
            piece.push(start);
            seen[start] = true;
            let mut next = 0;
            while next < piece.len() {
                for beside in around(piece[next]) {
                    if ridge[beside] && !seen[beside] {
                        seen[beside] = true;
                        piece.push(beside);
                    }
                }
                next += 1;
            }
            if piece.len() > SPECK && piece.iter().any(|i| steep.0[*i] > STRONG) {
                for i in &piece {
                    line.0[*i] = 1.0;
                    let (x, y) = (i % N, i / N);
                    // One pixel wider to each side.
                    if x > 0 {
                        line.0[i - 1] = 1.0;
                    }
                    if x + 1 < N {
                        line.0[i + 1] = 1.0;
                    }
                    if y > 0 {
                        line.0[i - N] = 1.0;
                    }
                    if y + 1 < N {
                        line.0[i + N] = 1.0;
                    }
                }
            }
        }
        line.blurred(0.8)
    }
}

/// A slope this steep is a line's, and one as steep as the first goes on
/// with it.
const STRONG: f32 = 0.045;
const WEAK: f32 = 0.018;
/// A line this short is a speck.
const SPECK: usize = 14;

/// The pixels around the one numbered `i`.
fn around(i: usize) -> impl Iterator<Item = usize> {
    let (x, y) = (i % N, i / N);
    let rows = y.saturating_sub(1)..=(y + 1).min(N - 1);
    rows.flat_map(move |y| (x.saturating_sub(1)..=(x + 1).min(N - 1)).map(move |x| y * N + x))
}

/// The middle and the side of the square that is worked on: the whole
/// picture, or only what is in it when Windows gave a small icon in the
/// corner of a large one.
fn content(rgba: &[u8], w: usize, h: usize) -> ((f32, f32), f32) {
    let widest = w.max(h) as f32;
    let (mut left, mut top, mut right, mut bottom) = (w, h, 0, 0);
    for (i, pixel) in rgba.as_chunks::<4>().0.iter().enumerate() {
        if pixel[3] > 24 {
            let (x, y) = (i % w, i / w);
            (left, top) = (left.min(x), top.min(y));
            (right, bottom) = (right.max(x + 1), bottom.max(y + 1));
        }
    }
    let side = right.saturating_sub(left).max(bottom.saturating_sub(top)) as f32;
    if side == 0.0 || side >= widest * SMALL {
        return ((w as f32 / 2.0, h as f32 / 2.0), widest);
    }
    let mid = ((left + right) as f32 / 2.0, (top + bottom) as f32 / 2.0);
    (mid, side * 1.08)
}

/// `from` seen through: 0 below `low`, 1 above `high`, smooth between.
fn step(from: f32, low: f32, high: f32) -> f32 {
    let t = ((from - low) / (high - low)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mix(from: Rgb, to: Rgb, much: f32) -> Rgb {
    std::array::from_fn(|n| from[n] + (to[n] - from[n]) * much)
}

/// All of them shown over each other.
fn over(parts: &[f32]) -> f32 {
    1.0 - parts
        .iter()
        .map(|p| 1.0 - p.clamp(0.0, 1.0))
        .product::<f32>()
}

/// How much of the pixel numbered `i` is in a rounded square, `inset` from
/// the edge of the picture, and how far inside its border.
fn tile(i: usize, inset: f32, radius: f32) -> (f32, f32) {
    let flat = N as f32 / 2.0 - inset - radius;
    let away = |n: usize| ((n as f32 + 0.5 - N as f32 / 2.0).abs() - flat).max(0.0);
    let inside = radius - away(i % N).hypot(away(i / N));
    ((inside + 0.5).clamp(0.0, 1.0), inside)
}

/// The icon `rgba`, `width` by `height` and premultiplied, in `look`:
/// `side` pixels square, premultiplied. `None` if it is no picture.
pub fn draw(
    rgba: &[u8],
    (width, height): (u32, u32),
    look: Look,
    inks: &Inks,
    side: u32,
) -> Option<Vec<u8>> {
    // Those with a plate of their own leave room on it.
    let size = match look {
        Look::Blueprint => 0.78,
        Look::Glass => 0.64,
        _ => 1.0,
    };
    let picture = Picture::new(rgba, width, height, size)?;
    let ink = |c: [u8; 3]| c.map(|n| f32::from(n) / 255.0);
    let (accent, second, flat) = (ink(inks.accent), ink(inks.second), ink(inks.flat));
    let drawn = match look {
        Look::Wireframe | Look::Shaded | Look::Hatched => lined(&picture, look, accent),
        Look::Neon => neon(&picture),
        Look::Blueprint => blueprint(&picture),
        Look::Hologram => hologram(&picture, accent, second),
        Look::Duotone => duotone(&picture, accent, second),
        Look::Halftone => halftone(&picture, accent),
        Look::Glass => glass(&picture, accent),
        Look::Metal => metal(&picture),
        Look::Pixel => pixel(&picture),
        Look::Mono => mono(&picture, flat),
    };
    Some(sized(&drawn, side.max(1) as usize))
}

/// What a look gives: a colour and how much of it shows, a pixel each.
type Drawn = Vec<(Rgb, f32)>;

fn each(at: impl Fn(usize, usize, usize) -> (Rgb, f32)) -> Drawn {
    (0..ALL).map(|i| at(i, i % N, i / N)).collect()
}

/// The lines are the accent itself, as a widget's brackets are, and as
/// strong: thin ones would be dim at a dock's size.
fn lined(p: &Picture, look: Look, accent: Rgb) -> Drawn {
    let (line, light) = (p.lines(), p.light());
    let glow = line.blurred(5.0);
    each(|i, x, y| {
        let (l, inside) = (light.0[i], step(p.alpha().0[i], 0.3, 0.7));
        let stripe = |at: usize| 1.0 - step(((at % 9) as f32 - 4.0).abs(), 0.6, 1.8);
        let fill = match look {
            Look::Shaded => 0.08 + 0.42 * (l * 4.0).round() / 4.0,
            Look::Hatched => {
                let one = stripe(x + y) * step(l, 0.25, 0.35);
                let other = stripe(x + 9 * N - y) * step(l, 0.63, 0.73);
                0.07 + 0.45 * one.max(other)
            }
            _ => 0.06,
        };
        let line = (line.0[i] * 1.8).min(1.0);
        (accent, over(&[line, inside * fill, glow.0[i] * 0.6]))
    })
}

fn neon(p: &Picture) -> Drawn {
    let line = p.lines();
    let (near, far) = (line.blurred(3.0), line.blurred(7.0));
    let own: [Field; 3] = std::array::from_fn(|n| p.parts[n].blurred(4.0));
    each(|i, _, _| {
        // Its own colour, as bright and as pure as a tube's.
        let c = [own[0].0[i], own[1].0[i], own[2].0[i]];
        let most = c.iter().copied().fold(0.0, f32::max);
        let c = if most < 0.02 {
            pigment::LIGHT
        } else {
            c.map(|n| n / most)
        };
        let grey = c.iter().copied().fold(1.0, f32::min) * 0.7;
        let c = c.map(|n| (n - grey) / (1.0 - grey).max(0.1));
        let glow = (far.0[i] * 1.1 + near.0[i] * 0.5).min(0.8);
        let line = line.0[i];
        (mix(c, pigment::LIGHT, line * 0.55), over(&[line, glow]))
    })
}

fn blueprint(p: &Picture) -> Drawn {
    let line = p.lines();
    each(|i, x, y| {
        let rule = |every: usize| {
            let on = x % every == every / 2 || y % every == every / 2;
            if on { 0.16 } else { 0.0 }
        };
        let white = (line.0[i] + rule(16) + rule(64) + p.alpha().0[i] * 0.08).min(1.0);
        let color = mix(pigment::BLUEPRINT, pigment::CHALK, white);
        (color, tile(i, 2.0, 22.0).0)
    })
}

fn hologram(p: &Picture, accent: Rgb, second: Rgb) -> Drawn {
    let (line, light) = (p.lines(), p.light());
    let glow = line.blurred(6.0);
    each(|i, x, y| {
        let scan = if y % 5 < 3 { 1.0 } else { 0.55 };
        let ghost = line.near(x as isize - 4, y as isize) * 0.45;
        let body = p.alpha().0[i] * (0.12 + 0.5 * light.0[i]) * scan;
        let line = line.0[i];
        let color = mix(accent, second, y as f32 / N as f32);
        let shown = over(&[body, line * 0.95, ghost, glow.0[i] * 0.5]);
        (mix(color, pigment::LIGHT, line * 0.5), shown)
    })
}

fn duotone(p: &Picture, accent: Rgb, second: Rgb) -> Drawn {
    let light = p.light();
    let dark = mix(second, pigment::DARK, 0.8);
    each(|i, _, _| {
        let l = light.0[i];
        let color = if l < 0.5 {
            mix(dark, second, l * 2.0)
        } else {
            mix(second, accent, l * 2.0 - 1.0)
        };
        (color, p.alpha().0[i])
    })
}

fn halftone(p: &Picture, accent: Rgb) -> Drawn {
    const DOT: usize = 8;
    let (line, light) = (p.lines(), p.light());
    let soft = light.blurred(DOT as f32 / 3.0);
    each(|i, x, y| {
        let mid = |n: usize| n / DOT * DOT + DOT / 2;
        let radius = 1.0 + 3.6 * soft.0[mid(y) * N + mid(x)];
        let away = |n: usize| n as f32 + 0.5 - mid(n) as f32;
        let dot = (radius - away(x).hypot(away(y)) + 0.5).clamp(0.0, 1.0);
        let body = p.alpha().0[i] * (0.1 + 0.85 * dot);
        (accent, over(&[body, line.0[i] * 0.75]))
    })
}

fn glass(p: &Picture, accent: Rgb) -> Drawn {
    let light = p.light();
    let symbol = marked(p, &light);
    let tint = mix(accent, pigment::LIGHT, 0.45);
    each(|i, x, y| {
        let (plate, inside) = tile(i, 2.0, 40.0);
        let down = (x + y) as f32 / (2 * N) as f32;
        let rim = 1.0 - step(inside, 1.5, 3.5);
        let shine = 1.0 - step(y as f32 + 0.25 * x as f32, 76.0, 80.0);
        let back = plate * (0.30 - 0.20 * down + rim * (0.6 - 0.45 * down) + shine * 0.07);
        let top = symbol.0[i] * 0.95;
        let shown = top + back * (1.0 - top);
        let white = if shown > 0.0 { top / shown } else { 0.0 };
        (mix(tint, pigment::LIGHT, white), shown)
    })
}

fn metal(p: &Picture) -> Drawn {
    let (alpha, light) = (p.alpha(), p.light());
    let height = Field::new(|i| alpha.0[i] * (2.2 + 1.2 * light.0[i])).blurred(2.4);
    let (across, down) = height.slope();
    // A thin line is all edge: lit less, or it is only glitter.
    let thick = alpha.blurred(5.0);
    each(|i, x, y| {
        let steep = (across.0[i] + down.0[i]) * (0.12 + 0.43 * step(thick.0[i], 0.35, 0.95));
        let sheen = 0.10 * ((x + y) as f32 / 26.0).sin();
        let lit = (0.56 - steep + sheen + 0.12 * (light.0[i] - 0.5)).clamp(0.0, 1.0);
        (mix(pigment::IRON, pigment::STEEL, lit), alpha.0[i])
    })
}

fn pixel(p: &Picture) -> Drawn {
    const BLOCK: usize = 8;
    let blocks = N / BLOCK;
    let mean = |part: &Field, block: usize| {
        let (left, top) = (block % blocks * BLOCK, block / blocks * BLOCK);
        let rows = (top..top + BLOCK).map(|y| &part.0[y * N + left..][..BLOCK]);
        rows.flatten().sum::<f32>() / (BLOCK * BLOCK) as f32
    };
    let made: Vec<(Rgb, f32)> = (0..blocks * blocks)
        .map(|block| {
            let whole = mean(p.alpha(), block);
            let color = std::array::from_fn(|n| {
                let c = mean(&p.parts[n], block) / whole.max(0.05);
                (c.min(1.0) * 5.0).round() / 5.0
            });
            // A line thinner than a block still leaves its blocks.
            (color, step(whole, 0.08, 0.38))
        })
        .collect();
    each(|_, x, y| {
        let (color, shown) = made[y / BLOCK * blocks + x / BLOCK];
        let edge = x % BLOCK == BLOCK - 1 || y % BLOCK == BLOCK - 1;
        let dark = if edge { 0.72 } else { 1.0 };
        (color.map(|c| c * dark), shown)
    })
}

/// How much each pixel is part of the icon's symbol, not of the ground the
/// symbol is on. An icon that is no plate is a symbol all over.
fn marked(p: &Picture, light: &Field) -> Field {
    let alpha = p.alpha();
    let whole = (0..ALL).filter(|i| alpha.0[*i] > 0.5).count();
    let inner = alpha.blurred(4.0);
    // A little way in: many plates have an edge in another colour.
    let rim = |i: &usize| alpha.0[*i] > 0.5 && (0.9..0.995).contains(&inner.0[*i]);
    let mut border: Vec<f32> = (0..ALL).filter(rim).map(|i| light.0[i]).collect();
    // How much of its box it fills says whether it is a plate.
    let (mut left, mut top, mut right, mut bottom) = (N, N, 0, 0);
    for i in (0..ALL).filter(|i| alpha.0[*i] > 0.5) {
        let (x, y) = (i % N, i / N);
        (left, top) = (left.min(x), top.min(y));
        (right, bottom) = (right.max(x + 1), bottom.max(y + 1));
    }
    let area = right.saturating_sub(left) * bottom.saturating_sub(top);
    let soft = light.blurred(0.8);
    if border.is_empty() || (whole as f32) < 0.7 * area as f32 {
        return Field::new(|i| alpha.0[i] * (0.62 + 0.38 * step(soft.0[i], 0.1, 0.9)));
    }
    border.sort_unstable_by(f32::total_cmp);
    let ground = border[border.len() / 2];
    let mark = Field::new(|i| {
        // At the very edge the light says nothing.
        step((soft.0[i] - ground).abs(), 0.12, 0.6) * step(inner.0[i], 0.5, 0.8)
    });
    // Not those around a hole, where the colour is rough.
    let marks = (0..ALL)
        .filter(|i| mark.0[*i] > 0.5 && inner.0[*i] > 0.97)
        .count();
    if (marks as f32) < 0.03 * whole as f32 {
        // One flat shape, its symbol cut out of it if it has one.
        return alpha.clone();
    }
    Field::new(|i| alpha.0[i] * (0.24 + 0.76 * mark.0[i]))
}

fn mono(p: &Picture, flat: Rgb) -> Drawn {
    let shown = marked(p, &p.light());
    each(|i, _, _| (flat, shown.0[i]))
}

/// Premultiplied pixels as numbers from 0 to 1.
fn whole(rgba: &[u8]) -> impl Fn(usize) -> [f32; 4] {
    let pixels = rgba.as_chunks::<4>().0;
    move |i| pixels[i].map(|n| f32::from(n) / 255.0)
}

/// The square of `span` pixels around `mid` of a `w` by `h` picture, at
/// `side` pixels. Every pixel gathers all that falls on it, so thin lines
/// stay whole when it gets small; beside the picture there is nothing.
fn gathered(
    from: impl Fn(usize) -> [f32; 4],
    (w, h): (usize, usize),
    mid: (f32, f32),
    span: f32,
    side: usize,
) -> Vec<[f32; 4]> {
    let step = span / side as f32;
    let reach = step.max(1.0);
    let weights = |n: usize, mid: f32, len: usize| -> Vec<(usize, f32)> {
        let at = mid + (n as f32 + 0.5 - side as f32 / 2.0) * step - 0.5;
        let much = |i: isize| (1.0 - (i as f32 - at).abs() / reach).max(0.0);
        let all = (at - reach).ceil() as isize..=(at + reach).floor() as isize;
        // Those beside the picture count too: there it fades to nothing.
        let sum: f32 = all.clone().map(much).sum();
        all.filter(|i| (0..len as isize).contains(i))
            .map(|i| (i as usize, much(i) / sum))
            .collect()
    };
    let add = |to: &mut [f32; 4], pixel: [f32; 4], weight: f32| {
        for (to, from) in to.iter_mut().zip(pixel) {
            *to += from * weight;
        }
    };
    let across: Vec<_> = (0..side).map(|x| weights(x, mid.0, w)).collect();
    let mut lines = vec![[0.0; 4]; h * side];
    for (y, line) in lines.chunks_exact_mut(side).enumerate() {
        for (to, all) in line.iter_mut().zip(&across) {
            for (x, weight) in all {
                add(to, from(y * w + x), *weight);
            }
        }
    }
    let mut out = vec![[0.0; 4]; side * side];
    for (y, row) in out.chunks_exact_mut(side).enumerate() {
        for (line, weight) in weights(y, mid.1, h) {
            for (to, pixel) in row.iter_mut().zip(&lines[line * side..]) {
                add(to, *pixel, weight);
            }
        }
    }
    out
}

fn bytes(pixels: &[[f32; 4]]) -> Vec<u8> {
    let part = |n: f32| (n * 255.0).round().clamp(0.0, 255.0) as u8;
    let mut out = Vec::with_capacity(pixels.len() * 4);
    for [r, g, b, a] in pixels {
        let a = part(*a);
        // Never more of a colour than there is of the pixel.
        out.extend([part(*r).min(a), part(*g).min(a), part(*b).min(a), a]);
    }
    out
}

/// `drawn` at `side` pixels, premultiplied.
fn sized(drawn: &Drawn, side: usize) -> Vec<u8> {
    let pixel = |i: usize| {
        let ([r, g, b], a) = drawn[i];
        let part = |c: f32| c.clamp(0.0, 1.0) * a;
        [part(r), part(g), part(b), a]
    };
    let mid = N as f32 / 2.0;
    bytes(&gathered(pixel, (N, N), (mid, mid), N as f32, side))
}

/// The picture `rgba`, premultiplied, whole in the middle of a square of
/// `side` pixels. `None` if it is no picture.
pub fn fitted(rgba: &[u8], (width, height): (u32, u32), side: u32) -> Option<Vec<u8>> {
    let (w, h) = (width as usize, height as usize);
    if w == 0 || h == 0 || side == 0 || rgba.len() != w * h * 4 {
        return None;
    }
    let mid = (w as f32 / 2.0, h as f32 / 2.0);
    let span = w.max(h) as f32;
    Some(bytes(&gathered(
        whole(rgba),
        (w, h),
        mid,
        span,
        side as usize,
    )))
}

/// An icon for what has none: `letter` on a plate, in the accent. `side`
/// pixels square and premultiplied.
pub fn letter(fonts: &mut Fonts, letter: char, theme: &Theme, side: u32) -> Option<Vec<u8>> {
    let mut pixmap = Pixmap::new(side, side)?;
    let s = side as f32;
    let plate = rounded_rect(s * 0.06, s * 0.06, s * 0.88, s * 0.88, s * 0.2)?;
    let dark = mix(rgb(theme.accent), pigment::DARK, 0.55);
    let fill = Color::from_rgba(dark[0], dark[1], dark[2], 1.0)?;
    pixmap.fill_path(
        &plate,
        &solid(fill),
        tiny_skia::FillRule::Winding,
        Transform::identity(),
        None,
    );
    let face = fonts.face(&FontId::Default, Role::DockLabels);
    let letter: String = letter.to_uppercase().collect();
    let mut line = fonts.line(&face, &letter, s * 0.56, false);
    let (w, h) = fonts.measure(&mut line);
    let at = |size: f32| ((s - size) / 2.0).round() as i32;
    let all = (0, 0, side as i32, side as i32);
    let [r, g, b] = pigment::LIGHT;
    let ink = Color::from_rgba(r, g, b, 1.0)?;
    fonts.draw_within(&mut line, &mut pixmap, at(w), at(h), &ink.into(), all);
    Some(pixmap.take())
}

fn rgb(color: Color) -> Rgb {
    [color.red(), color.green(), color.blue()]
}

#[cfg(test)]
mod tests {
    use super::*;

    const INKS: Inks = Inks {
        accent: [0, 200, 255],
        second: [180, 80, 255],
        flat: [240, 246, 252],
    };

    /// A picture 64 pixels square, each pixel as `at` says.
    fn picture(at: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
        (0..64 * 64).flat_map(|i| at(i % 64, i / 64)).collect()
    }

    fn alpha(icon: &[u8], x: usize, y: usize) -> u8 {
        icon[(y * 64 + x) * 4 + 3]
    }

    fn drawn(icon: &[u8], look: Look) -> Vec<u8> {
        draw(icon, (64, 64), look, &INKS, 64).unwrap()
    }

    #[test]
    fn a_known_shape_gives_its_outline() {
        let square = picture(|x, y| {
            let inside = (12..52).contains(&x) && (12..52).contains(&y);
            if inside { [40, 90, 200, 255] } else { [0; 4] }
        });
        let icon = drawn(&square, Look::Wireframe);
        for (x, y) in [(12, 32), (51, 32), (32, 12), (32, 51)] {
            assert!(alpha(&icon, x, y) > 150, "{x} {y}: {}", alpha(&icon, x, y));
        }
        assert!(alpha(&icon, 32, 32) < 60);
        assert!(alpha(&icon, 2, 2) < 20);
    }

    /// As bright as a widget's brackets, which are the plain accent.
    #[test]
    fn an_outline_is_the_accent_itself() {
        let square = picture(|x, y| {
            let inside = (12..52).contains(&x) && (12..52).contains(&y);
            if inside { [40, 90, 200, 255] } else { [0; 4] }
        });
        for look in [Look::Wireframe, Look::Shaded, Look::Hatched] {
            let icon = drawn(&square, look);
            let edge = &icon[(32 * 64 + 12) * 4..][..4];
            assert!(edge[3] > 200, "{look:?} {edge:?}");
            for (c, accent) in edge.iter().zip(INKS.accent) {
                let wanted = u32::from(accent) * u32::from(edge[3]) / 255;
                assert!(u32::from(*c).abs_diff(wanted) <= 2, "{look:?} {edge:?}");
            }
        }
    }

    #[test]
    fn every_look_draws_something_and_no_two_the_same() {
        let icon = picture(|x, y| {
            let away = (x as f32 - 31.5).hypot(y as f32 - 31.5);
            match away {
                0.0..12.0 => [250, 250, 250, 255],
                12.0..30.0 => [200, 60, (x * 4) as u8, 255],
                _ => [0; 4],
            }
        });
        let all = Look::ALL.map(|(name, look)| {
            let made = drawn(&icon, look);
            assert_eq!(made.len(), 64 * 64 * 4, "{name}");
            assert!(made.as_chunks::<4>().0.iter().any(|p| p[3] > 150), "{name}");
            // Premultiplied: never more of a colour than of the pixel.
            let whole = |p: &[u8; 4]| p[..3].iter().all(|c| *c <= p[3]);
            assert!(made.as_chunks::<4>().0.iter().all(whole), "{name}");
            made
        });
        for (n, one) in all.iter().enumerate() {
            assert!(all[n + 1..].iter().all(|other| other != one), "{n}");
        }
    }

    #[test]
    fn an_empty_icon_and_a_noisy_one_do_no_harm() {
        let empty = vec![0; 64 * 64 * 4];
        let noise = picture(|x, y| {
            let n = x.wrapping_mul(7919) ^ y.wrapping_mul(104_729);
            [(n % 251) as u8, (n % 241) as u8, (n % 239) as u8, 255]
        });
        for (name, look) in Look::ALL {
            assert_eq!(drawn(&empty, look).len(), 64 * 64 * 4, "{name}");
            assert_eq!(drawn(&noise, look).len(), 64 * 64 * 4, "{name}");
            assert!(draw(&[1, 2, 3], (64, 64), look, &INKS, 64).is_none());
            assert!(draw(&[], (0, 0), look, &INKS, 64).is_none());
        }
    }

    #[test]
    fn monochrome_is_in_one_colour_and_keeps_the_symbol() {
        // A light sign on a dark plate.
        let icon = picture(|x, y| {
            let sign = (24..40).contains(&x) && (24..40).contains(&y);
            if sign {
                [250, 250, 250, 255]
            } else {
                [20, 40, 120, 255]
            }
        });
        let icon = drawn(&icon, Look::Mono);
        assert!(alpha(&icon, 32, 32) > 220);
        assert!(alpha(&icon, 10, 32) < 110);
        for [r, g, b, a] in icon.as_chunks::<4>().0.iter().filter(|p| p[3] > 100) {
            let part = |c: u8| f32::from(c) / f32::from(*a) * 255.0;
            for (c, flat) in [r, g, b].into_iter().zip(INKS.flat) {
                assert!((part(*c) - f32::from(flat)).abs() < 3.0);
            }
        }
    }

    #[test]
    fn a_flat_shape_with_its_sign_cut_out_is_in_full_colour() {
        let icon = picture(|x, y| {
            let sign = (24..40).contains(&x) && (24..40).contains(&y);
            if sign { [0; 4] } else { [220, 80, 40, 255] }
        });
        let icon = drawn(&icon, Look::Mono);
        assert!(alpha(&icon, 10, 32) > 240 && alpha(&icon, 32, 32) < 20);
    }

    #[test]
    fn a_small_icon_in_a_large_picture_is_made_larger() {
        let corner = picture(|x, y| {
            if x < 16 && y < 16 {
                [200, 60, 60, 255]
            } else {
                [0; 4]
            }
        });
        let icon = drawn(&corner, Look::Duotone);
        assert!(alpha(&icon, 32, 32) > 200 && alpha(&icon, 55, 55) > 200);
    }

    #[test]
    fn a_picture_of_any_shape_is_whole_in_its_square() {
        let wide = [10u8, 20, 30, 255].repeat(40 * 10);
        let icon = fitted(&wide, (40, 10), 64).unwrap();
        assert_eq!(alpha(&icon, 32, 32), 255);
        assert!(alpha(&icon, 1, 32) > 200 && alpha(&icon, 32, 4) == 0);
        assert!(fitted(&wide, (40, 40), 64).is_none());
        // Whatever the size, one that is opaque stays so.
        let whole = [10u8, 20, 30, 255].repeat(100 * 100);
        for side in [31, 32, 72, 99, 256] {
            let icon = fitted(&whole, (100, 100), side).unwrap();
            let middle = (side / 2 * side + side / 2) as usize * 4;
            assert_eq!(icon[middle..][..4], [10, 20, 30, 255], "{side}");
        }
    }

    #[test]
    fn a_letter_is_drawn_on_a_plate() {
        let mut fonts = Fonts::bundled();
        let theme = Theme::nova();
        let g = letter(&mut fonts, 'g', &theme, 64).unwrap();
        assert!(alpha(&g, 32, 8) > 200 && alpha(&g, 0, 0) == 0);
        assert_ne!(g, letter(&mut fonts, 'w', &theme, 64).unwrap());
    }
}
