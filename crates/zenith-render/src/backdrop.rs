//! The pictures a widget's panel can be made of (docs/specs/settings-app.md
//! §4.3, ADR-021): the wallpaper behind it as acrylic or Mica, and a
//! picture the user chose. Each is made once, off the UI thread, at the
//! widget's size in pixels, and drawn as the panel by
//! [`crate::Frame::picture`] into the cached static layer — never per frame.

use tiny_skia::{
    Color, FilterQuality, Paint, Pattern, Pixmap, PixmapRef, Rect, SpreadMode, Transform,
};
use zenith_core::value::ImageRef;

/// A material made from the wallpaper.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Material {
    /// Blurred, tinted with the panel colour, with a fine noise.
    Acrylic,
    /// Blurred more and tinted more lightly, without noise (ADR-021).
    Mica,
}

impl Material {
    /// The blur radius in DIPs.
    fn blur(self) -> f32 {
        match self {
            Self::Acrylic => 14.0,
            Self::Mica => 28.0,
        }
    }

    /// How much of the panel colour is laid over the blur: less over the
    /// user's own backdrop picture (`own`), which is there to be seen.
    fn tint(self, own: bool) -> f32 {
        match (self, own) {
            (Self::Acrylic, false) => 0.62,
            (Self::Mica, false) => 0.42,
            (Self::Acrylic, true) => 0.35,
            (Self::Mica, true) => 0.25,
        }
    }

    /// The brightest the panel may be on average (luma, 0–255): over a
    /// light wallpaper the tint grows until it is this dark, so light text
    /// stays readable. Mica may be a little lighter.
    fn ceiling(self) -> f32 {
        match self {
            Self::Acrylic => 48.0,
            Self::Mica => 60.0,
        }
    }
}

/// How much of the panel colour is laid over a user's picture, at least,
/// and the brightest it may be on average, as for the materials.
const PICTURE_TINT: f32 = 0.5;
const PICTURE_CEILING: f32 = 48.0;

/// The brightest a Solid panel may be with the wallpaper showing through
/// it: label text still has a contrast of 3 to 1 there.
const SOLID_CEILING: f32 = 60.0;

/// How bright the light parts of `rgba` are (luma, 0–255): a tenth of its
/// pixels are at least this bright. Not the average, as a Solid panel
/// doesn't blur what is behind it, and text may stand on the light part.
pub fn light_parts(rgba: &[u8]) -> f32 {
    let mut counts = [0usize; 256];
    let pixels = rgba.as_chunks::<4>().0;
    for p in pixels {
        counts[luma(p) as usize] += 1;
    }
    let mut brighter = 0;
    for (level, count) in counts.iter().enumerate().rev() {
        brighter += count;
        if brighter > 0 && brighter * 10 >= pixels.len() {
            return level as f32;
        }
    }
    0.0
}

/// A Solid panel's colour over a wallpaper whose light parts are `behind`
/// bright: as it is, or less see-through where those would shine through
/// too much for its text. A light panel stays as it is: its text is dark.
pub fn solid(panel: Color, behind: f32) -> Color {
    let own = luma(&[0, 1, 2, 3].map(|c| (panel_channel(panel, c) * 255.0) as u8));
    let mut panel = panel;
    if own < SOLID_CEILING && behind > SOLID_CEILING {
        let least = (behind - SOLID_CEILING) / (behind - own);
        panel.set_alpha(panel.alpha().max(least));
    }
    panel
}

/// Turns `rgba`, the wallpaper behind a `width` × `height` widget
/// (premultiplied, four bytes a pixel), into `material` at `scale`, tinted
/// with `panel`; `own`: it is the user's backdrop picture, not Windows'
/// wallpaper. The result is opaque.
pub fn material(
    rgba: &mut [u8],
    width: u32,
    height: u32,
    scale: f32,
    panel: Color,
    material: Material,
    own: bool,
) {
    let (w, h) = (width as usize, height as usize);
    if rgba.len() != w * h * 4 || w == 0 || h == 0 {
        return;
    }
    let radius = ((material.blur() * scale).round() as usize)
        .min(w.min(h) / 2)
        .max(1);
    blur(rgba, w, h, radius);
    tint(rgba, panel, material.tint(own));
    dim(rgba, material.ceiling());
    if material == Material::Acrylic {
        noise(rgba, w);
    }
}

/// `picture` cut to cover a `width` × `height` widget, centred, and tinted
/// with `panel`. `None` if either size is zero.
pub fn cover(picture: &ImageRef, width: u32, height: u32, panel: Color) -> Option<Vec<u8>> {
    let mut out = Pixmap::new(width, height)?;
    let source = PixmapRef::from_bytes(picture.rgba(), picture.width(), picture.height())?;
    let (iw, ih) = (picture.width() as f32, picture.height() as f32);
    let s = (width as f32 / iw).max(height as f32 / ih);
    let dx = (width as f32 - iw * s) / 2.0;
    let dy = (height as f32 - ih * s) / 2.0;
    let paint = Paint {
        shader: Pattern::new(
            source,
            SpreadMode::Pad,
            FilterQuality::Bicubic,
            1.0,
            Transform::from_row(s, 0.0, 0.0, s, dx, dy),
        ),
        anti_alias: false,
        ..Paint::default()
    };
    out.fill_rect(
        Rect::from_xywh(0.0, 0.0, width as f32, height as f32)?,
        &paint,
        Transform::identity(),
        None,
    );
    let mut rgba = out.take();
    // A picture with see-through parts gets the panel behind them.
    let behind = [0, 1, 2].map(|c| (panel_channel(panel, c) * 255.0) as u32);
    for p in rgba.as_chunks_mut::<4>().0 {
        let under = 255 - u32::from(p[3]);
        for (channel, behind) in p[..3].iter_mut().zip(behind) {
            *channel = (u32::from(*channel) + behind * under / 255).min(255) as u8;
        }
        p[3] = 255;
    }
    tint(&mut rgba, panel, PICTURE_TINT);
    dim(&mut rgba, PICTURE_CEILING);
    Some(rgba)
}

fn panel_channel(panel: Color, c: usize) -> f32 {
    match c {
        0 => panel.red(),
        1 => panel.green(),
        _ => panel.blue(),
    }
}

fn luma(p: &[u8; 4]) -> f32 {
    0.2126 * f32::from(p[0]) + 0.7152 * f32::from(p[1]) + 0.0722 * f32::from(p[2])
}

/// Darkens `rgba` until its average brightness (luma) is at most
/// `ceiling`, by scaling every pixel toward black: its colour is kept, so a
/// light wallpaper doesn't turn the panel's colour (Windows' acrylic has a
/// luminosity layer for the same reason).
fn dim(rgba: &mut [u8], ceiling: f32) {
    let pixels = rgba.as_chunks_mut::<4>().0;
    if pixels.is_empty() {
        return;
    }
    let mean = pixels.iter().map(luma).sum::<f32>() / pixels.len() as f32;
    if mean <= ceiling {
        return;
    }
    let keep = ceiling / mean;
    for p in pixels {
        for c in &mut p[..3] {
            *c = (f32::from(*c) * keep).round() as u8;
        }
    }
}

/// Lays `amount` of `panel`'s colour over every pixel, and makes it opaque.
fn tint(rgba: &mut [u8], panel: Color, amount: f32) {
    let keep = 1.0 - amount;
    let over = [0, 1, 2].map(|c| panel_channel(panel, c) * 255.0 * amount);
    for p in rgba.as_chunks_mut::<4>().0 {
        for c in 0..3 {
            p[c] = (f32::from(p[c]) * keep + over[c]).round().clamp(0.0, 255.0) as u8;
        }
        p[3] = 255;
    }
}

/// A fine, fixed grain of ±2 levels, the same for the same pixel every
/// time, so a rebuilt acrylic doesn't shimmer.
fn noise(rgba: &mut [u8], width: usize) {
    for (i, p) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = ((i % width) as u32, (i / width) as u32);
        let mut n = x.wrapping_mul(2_654_435_761) ^ y.wrapping_mul(2_246_822_519);
        n ^= n >> 15;
        n = n.wrapping_mul(739_982_445);
        n ^= n >> 12;
        let d = (n % 5) as i16 - 2;
        for c in &mut p[..3] {
            *c = (i16::from(*c) + d).clamp(0, 255) as u8;
        }
    }
}

/// Three box passes each way, which is close to a Gaussian blur.
fn blur(rgba: &mut [u8], w: usize, h: usize, radius: usize) {
    let mut tmp = vec![0u8; rgba.len()];
    for _ in 0..3 {
        box_pass(rgba, &mut tmp, w, h, radius, true);
        box_pass(&tmp, rgba, w, h, radius, false);
    }
}

/// One box pass along rows (`horizontal`) or columns, the edge pixels
/// repeated past the ends.
fn box_pass(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize, horizontal: bool) {
    let (lines, len) = if horizontal { (h, w) } else { (w, h) };
    let at = |line: usize, i: usize| {
        if horizontal {
            (line * w + i) * 4
        } else {
            (i * w + line) * 4
        }
    };
    let span = (2 * r + 1) as u32;
    for line in 0..lines {
        for c in 0..4 {
            let mut sum: u32 = (0..=2 * r)
                .map(|k| u32::from(src[at(line, k.saturating_sub(r).min(len - 1)) + c]))
                .sum();
            for i in 0..len {
                dst[at(line, i) + c] = (sum / span) as u8;
                let out = i.saturating_sub(r);
                let inn = (i + r + 1).min(len - 1);
                sum = sum + u32::from(src[at(line, inn) + c]) - u32::from(src[at(line, out) + c]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    fn panel() -> Color {
        Color::from_rgba8(10, 14, 24, 255)
    }

    /// Black and white stripes 8 pixels wide.
    fn stripes(w: u32, h: u32) -> Vec<u8> {
        let mut px = Vec::with_capacity((w * h * 4) as usize);
        for _ in 0..h {
            for x in 0..w {
                let v = if (x / 8) % 2 == 0 { 255 } else { 0 };
                px.extend_from_slice(&[v, v, v, 255]);
            }
        }
        px
    }

    /// The range of red in the middle third of the first row, away from
    /// the edges, where the blur repeats the edge pixel.
    fn spread(px: &[u8], width: usize) -> u8 {
        let row = &px.as_chunks::<4>().0[width / 3..2 * width / 3];
        let reds = row.iter().map(|p| p[0]);
        reds.clone().max().unwrap_or(0) - reds.min().unwrap_or(0)
    }

    fn mean(px: &[u8]) -> f32 {
        let (all, _) = px.as_chunks::<4>();
        all.iter().map(|p| f32::from(p[0])).sum::<f32>() / all.len() as f32
    }

    #[test]
    fn the_materials_blur_the_wallpaper_and_mica_is_softer_and_lighter() {
        let (w, h) = (320, 48);
        let mut acrylic = stripes(w, h);
        material(&mut acrylic, w, h, 1.0, panel(), Material::Acrylic, false);
        let mut mica = stripes(w, h);
        material(&mut mica, w, h, 1.0, panel(), Material::Mica, false);
        // Stripes 255 apart before; a few levels after.
        let (a, m) = (spread(&acrylic, w as usize), spread(&mica, w as usize));
        assert!(a < 12, "{a}");
        assert!(m <= a, "{m} > {a}");
        // The panel is dark: the lighter tint leaves Mica brighter.
        assert!(mean(&mica) > mean(&acrylic) + 10.0);
        assert!(acrylic.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
        // Made twice, the same: the noise is fixed, not random.
        let mut again = stripes(w, h);
        material(&mut again, w, h, 1.0, panel(), Material::Acrylic, false);
        assert_eq!(again, acrylic);
    }

    #[test]
    fn over_a_light_wallpaper_the_panel_is_darkened_to_its_ceiling() {
        let luma = |px: &[u8]| {
            let all = px.as_chunks::<4>().0;
            all.iter()
                .map(|p| {
                    0.2126 * f32::from(p[0]) + 0.7152 * f32::from(p[1]) + 0.0722 * f32::from(p[2])
                })
                .sum::<f32>()
                / all.len() as f32
        };
        let (w, h) = (64, 32);
        let white = || vec![240u8; (w * h * 4) as usize];
        for (kind, ceiling) in [(Material::Acrylic, 48.0), (Material::Mica, 60.0)] {
            let mut px = white();
            material(&mut px, w, h, 1.0, panel(), kind, false);
            let l = luma(&px);
            assert!(l <= ceiling + 3.0, "{kind:?}: {l}");
        }
        // A dark wallpaper keeps the lighter tint: Mica stays the lighter.
        let dark = |kind| {
            let mut px: Vec<u8> = (0..w * h).flat_map(|_| [40, 40, 60, 255]).collect();
            material(&mut px, w, h, 1.0, panel(), kind, false);
            luma(&px)
        };
        assert!(dark(Material::Mica) > dark(Material::Acrylic));
    }

    /// Mean luma, as `dim` measures it.
    fn luma(px: &[u8]) -> f32 {
        let all = px.as_chunks::<4>().0;
        all.iter()
            .map(|p| 0.2126 * f32::from(p[0]) + 0.7152 * f32::from(p[1]) + 0.0722 * f32::from(p[2]))
            .sum::<f32>()
            / all.len() as f32
    }

    /// CR-0014: labels keep a contrast of 3 to 1 on Solid over anything.
    #[test]
    fn a_solid_panel_over_a_light_wallpaper_shows_less_of_it() {
        let theme = crate::Theme::nova();
        let (bg, label) = (
            theme.color(crate::theme::Token::Bg),
            theme.color(crate::theme::Token::TextDim),
        );
        let bright = |c: [f32; 3]| {
            let [r, g, b] = c.map(|c| (c * 255.0).round() as u8);
            zenith_core::palette::luminance(zenith_core::config::Rgb(r, g, b))
        };
        let label = bright([label.red(), label.green(), label.blue()]);
        for behind in 0..=255u8 {
            let panel = solid(bg, f32::from(behind));
            let through = f32::from(behind) / 255.0 * (1.0 - panel.alpha());
            let seen = [0, 1, 2].map(|c| panel_channel(panel, c) * panel.alpha() + through);
            let contrast = (label + 0.05) / (bright(seen) + 0.05);
            assert!(contrast >= 3.0, "{contrast} over {behind}");
            // Over a dark one it is as see-through as ever.
            assert!(behind > 100 || panel == bg, "changed over {behind}");
        }
        assert!(solid(bg, 255.0).alpha() < 0.9);
        // More opaque than that already, or light itself: left alone.
        let mut full = bg;
        full.set_alpha(1.0);
        assert_eq!(solid(full, 255.0), full);
        let light = Color::from_rgba8(243, 246, 251, 100);
        assert_eq!(solid(light, 255.0), light);
    }

    #[test]
    fn the_light_parts_count_and_a_few_specks_do_not() {
        let picture = |light: usize| {
            let mut rgba = [0, 0, 0, 255].repeat(100 - light);
            rgba.extend([255, 255, 255, 255].repeat(light));
            light_parts(&rgba)
        };
        assert_eq!((picture(0), picture(5)), (0.0, 0.0));
        assert!(picture(10) > 253.0 && picture(100) > 253.0);
        assert_eq!(light_parts(&[]), 0.0);
    }

    #[test]
    fn a_bright_backdrop_is_darkened_but_keeps_its_colour() {
        // An orange wallpaper or picture: pulled toward the navy panel it
        // turned brown-grey, and every panel looked the same (FEAT-0038).
        let (w, h) = (64, 32);
        for own in [false, true] {
            let mut px: Vec<u8> = (0..w * h).flat_map(|_| [255, 140, 0, 255]).collect();
            material(&mut px, w, h, 1.0, panel(), Material::Acrylic, own);
            assert!(luma(&px) <= 48.0 + 3.0, "own {own}: {}", luma(&px));
            let p = &px[(16 * w as usize + 32) * 4..][..3];
            let (r, b) = (f32::from(p[0]), f32::from(p[2]));
            assert!(b / r < 0.2, "own {own}: {p:?} is no longer orange");
        }
    }

    #[test]
    fn the_users_own_picture_shows_through_more_than_windows_wallpaper() {
        let (w, h) = (64, 32);
        for kind in [Material::Acrylic, Material::Mica] {
            let blue = |own| {
                let mut px: Vec<u8> = (0..w * h).flat_map(|_| [20, 40, 140, 255]).collect();
                material(&mut px, w, h, 1.0, panel(), kind, own);
                px[(16 * w as usize + 32) * 4 + 2]
            };
            // About 30 levels more blue for acrylic, 20 for Mica.
            assert!(blue(true) > blue(false) + 15, "{kind:?}");
        }
    }

    #[test]
    fn a_picture_covers_the_widget_centred_and_tinted() {
        // A 4 × 2 picture, left half red and right half blue, onto a
        // square: the middle is kept, so both colours remain.
        let mut px = Vec::new();
        for _ in 0..2 {
            for x in 0..4 {
                px.extend_from_slice(if x < 2 {
                    &[255, 0, 0, 255]
                } else {
                    &[0, 0, 255, 255]
                });
            }
        }
        let picture = ImageRef::new(4, 2, Arc::from(px)).unwrap();
        let out = cover(&picture, 20, 20, panel()).unwrap();
        assert_eq!(out.len(), 20 * 20 * 4);
        let left = &out[(10 * 20 + 1) * 4..(10 * 20 + 2) * 4];
        let right = &out[(10 * 20 + 18) * 4..(10 * 20 + 19) * 4];
        assert!(left[0] > 100 && left[2] < 60, "{left:?}");
        assert!(right[2] > 100 && right[0] < 60, "{right:?}");
        // Tinted: not the picture's full red.
        assert!(left[0] < 200);
        assert!(cover(&picture, 0, 20, panel()).is_none());
    }
}
