//! Which part of the wallpaper picture lies under a rectangle of the
//! desktop, for each way Windows can show it (docs/specs/settings-app.md
//! §4.3, ADR-021). Arithmetic only: the platform layer reads the picture
//! and the monitors, and decodes just the parts this names.

use crate::snap::Rect;

/// How Windows places the wallpaper picture on a monitor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    /// Scaled to cover the monitor, centred; the overflow is cut off.
    Fill,
    /// Scaled to fit inside the monitor, centred; the rest is the
    /// background colour.
    Fit,
    /// Scaled to the monitor's shape exactly.
    Stretch,
    /// At its own size, repeated from the monitor's top-left corner.
    Tile,
    /// At its own size, centred.
    Center,
    /// One picture across all the monitors, filling the rectangle around
    /// them; the caller passes that rectangle as the area.
    Span,
}

/// One part of the picture under the crop: `src` in the picture's pixels
/// (x, y, width, height; fractional when scaled), drawn into `dst`, in
/// pixels from the crop's top-left corner. What no piece covers is the
/// background colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    pub src: (f64, f64, f64, f64),
    pub dst: Rect,
}

/// The most pieces a tiled wallpaper is cut into; a tinier tile than that
/// allows is left as the background colour.
pub const MAX_TILES: usize = 65_536;

/// The parts of a `picture`-sized wallpaper shown in `style` on `area` (the
/// monitor, or for [`Style::Span`] the rectangle around every monitor) that
/// lie under `crop`. All rectangles in physical pixels on the desktop.
pub fn pieces(style: Style, picture: (u32, u32), area: Rect, crop: Rect) -> Vec<Piece> {
    let (iw, ih) = (f64::from(picture.0), f64::from(picture.1));
    let (aw, ah) = (f64::from(area.width()), f64::from(area.height()));
    if iw <= 0.0 || ih <= 0.0 || aw <= 0.0 || ah <= 0.0 {
        return Vec::new();
    }
    if style == Style::Tile {
        return tiles(picture, area, crop);
    }
    let (sx, sy) = match style {
        Style::Stretch => (aw / iw, ah / ih),
        Style::Fill | Style::Span => {
            let s = (aw / iw).max(ah / ih);
            (s, s)
        }
        Style::Fit => {
            let s = (aw / iw).min(ah / ih);
            (s, s)
        }
        Style::Center | Style::Tile => (1.0, 1.0),
    };
    // Where the whole picture would be, centred on the area.
    let (pw, ph) = (iw * sx, ih * sy);
    let px = f64::from(area.left) + (aw - pw) / 2.0;
    let py = f64::from(area.top) + (ah - ph) / 2.0;
    let placed = Rect {
        left: px.round() as i32,
        top: py.round() as i32,
        right: (px + pw).round() as i32,
        bottom: (py + ph).round() as i32,
    };
    let Some(shown) = intersect(placed, area).and_then(|r| intersect(r, crop)) else {
        return Vec::new();
    };
    let src = (
        (f64::from(shown.left) - px) / sx,
        (f64::from(shown.top) - py) / sy,
        f64::from(shown.width()) / sx,
        f64::from(shown.height()) / sy,
    );
    vec![Piece {
        src: clamp_src(src, iw, ih),
        dst: relative(shown, crop),
    }]
}

/// The tiles under `crop`, each whole picture or the part of it inside.
fn tiles(picture: (u32, u32), area: Rect, crop: Rect) -> Vec<Piece> {
    let Some(under) = intersect(area, crop) else {
        return Vec::new();
    };
    let (tw, th) = (picture.0 as i32, picture.1 as i32);
    let first_col = (under.left - area.left) / tw;
    let first_row = (under.top - area.top) / th;
    let last_col = (under.right - 1 - area.left) / tw;
    let last_row = (under.bottom - 1 - area.top) / th;
    let count = (last_col - first_col + 1) as usize * (last_row - first_row + 1) as usize;
    if count > MAX_TILES {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(count);
    for row in first_row..=last_row {
        for col in first_col..=last_col {
            let tile = Rect {
                left: area.left + col * tw,
                top: area.top + row * th,
                right: area.left + (col + 1) * tw,
                bottom: area.top + (row + 1) * th,
            };
            if let Some(shown) = intersect(tile, under) {
                out.push(Piece {
                    src: (
                        f64::from(shown.left - tile.left),
                        f64::from(shown.top - tile.top),
                        f64::from(shown.width()),
                        f64::from(shown.height()),
                    ),
                    dst: relative(shown, crop),
                });
            }
        }
    }
    out
}

fn intersect(a: Rect, b: Rect) -> Option<Rect> {
    let r = Rect {
        left: a.left.max(b.left),
        top: a.top.max(b.top),
        right: a.right.min(b.right),
        bottom: a.bottom.min(b.bottom),
    };
    (r.left < r.right && r.top < r.bottom).then_some(r)
}

fn relative(r: Rect, to: Rect) -> Rect {
    Rect {
        left: r.left - to.left,
        top: r.top - to.top,
        right: r.right - to.left,
        bottom: r.bottom - to.top,
    }
}

/// Keeps a source rectangle inside the picture, as rounding the placed
/// rectangle can push it a fraction of a pixel out.
fn clamp_src((x, y, w, h): (f64, f64, f64, f64), iw: f64, ih: f64) -> (f64, f64, f64, f64) {
    let x = x.clamp(0.0, iw);
    let y = y.clamp(0.0, ih);
    (x, y, w.min(iw - x), h.min(ih - y))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect {
            left,
            top,
            right,
            bottom,
        }
    }

    /// A 1920 × 1080 monitor, and a 1280 × 1024 one at its left starting
    /// lower: the second has negative coordinates.
    const PRIMARY: Rect = Rect {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
    };
    const LEFT: Rect = Rect {
        left: -1280,
        top: 200,
        right: 0,
        bottom: 1224,
    };

    fn near(a: (f64, f64, f64, f64), b: (f64, f64, f64, f64)) -> bool {
        (a.0 - b.0).abs() < 0.01
            && (a.1 - b.1).abs() < 0.01
            && (a.2 - b.2).abs() < 0.01
            && (a.3 - b.3).abs() < 0.01
    }

    fn one(style: Style, picture: (u32, u32), area: Rect, crop: Rect) -> Piece {
        let got = pieces(style, picture, area, crop);
        assert_eq!(got.len(), 1, "{got:?}");
        got[0]
    }

    #[test]
    fn stretch_maps_the_monitor_onto_the_whole_picture() {
        // 3840 × 1080 onto 1920 × 1080: twice as wide.
        let p = one(
            Style::Stretch,
            (3840, 1080),
            PRIMARY,
            rect(100, 50, 400, 150),
        );
        assert_eq!(p.dst, rect(0, 0, 300, 100));
        assert!(near(p.src, (200.0, 50.0, 600.0, 100.0)), "{p:?}");
        // On the second monitor, at its own coordinates.
        let p = one(
            Style::Stretch,
            (1280, 1024),
            LEFT,
            rect(-1280, 200, -1180, 300),
        );
        assert!(near(p.src, (0.0, 0.0, 100.0, 100.0)), "{p:?}");
    }

    #[test]
    fn fill_covers_the_monitor_and_cuts_the_overflow_evenly() {
        // A square picture on a wide monitor: scaled to 1920 × 1920, 420
        // cut off above and below.
        let p = one(Style::Fill, (960, 960), PRIMARY, rect(0, 0, 192, 108));
        assert_eq!(p.dst, rect(0, 0, 192, 108));
        assert!(near(p.src, (0.0, 210.0, 96.0, 54.0)), "{p:?}");
        // The same picture on the monitor at the left: 1280 × 1280, 128 cut.
        let p = one(Style::Fill, (960, 960), LEFT, rect(-1280, 200, -1152, 328));
        assert!(near(p.src, (0.0, 96.0, 96.0, 96.0)), "{p:?}");
    }

    #[test]
    fn fill_on_a_work_area_keeps_clear_of_a_reserved_taskbar() {
        // A 1920 × 986 picture on the work area a 94 px taskbar leaves:
        // all of it shows, none cut, and nothing is drawn under the taskbar.
        let work = rect(0, 0, 1920, 986);
        let p = one(Style::Fill, (1920, 986), work, work);
        assert_eq!(p.dst, rect(0, 0, 1920, 986));
        assert!(near(p.src, (0.0, 0.0, 1920.0, 986.0)), "{p:?}");
        let under = pieces(Style::Fill, (1920, 986), work, rect(0, 986, 1920, 1080));
        assert!(under.is_empty(), "{under:?}");
        // On the whole monitor the same picture would lose its sides.
        let p = one(Style::Fill, (1920, 986), PRIMARY, PRIMARY);
        assert!(p.src.0 > 5.0, "{p:?}");
    }

    #[test]
    fn fit_leaves_bars_of_the_background_colour() {
        // A square picture fits as 1080 × 1080 with 420 px bars at the sides.
        let bar = pieces(Style::Fit, (540, 540), PRIMARY, rect(0, 0, 400, 100));
        assert!(bar.is_empty(), "{bar:?}");
        let half = one(Style::Fit, (540, 540), PRIMARY, rect(400, 0, 500, 100));
        assert_eq!(half.dst, rect(20, 0, 100, 100));
        assert!(near(half.src, (0.0, 0.0, 40.0, 50.0)), "{half:?}");
    }

    #[test]
    fn center_keeps_the_pictures_size_and_crops_what_doesnt_fit() {
        let p = one(Style::Center, (2000, 1000), PRIMARY, rect(0, 0, 100, 100));
        // 40 px cut at the left; 40 px of colour above.
        assert_eq!(p.dst, rect(0, 40, 100, 100));
        assert!(near(p.src, (40.0, 0.0, 100.0, 60.0)), "{p:?}");
    }

    #[test]
    fn tile_repeats_from_the_monitors_corner() {
        // 100 × 100 tiles; a crop across four of them on the left monitor.
        let got = pieces(Style::Tile, (100, 100), LEFT, rect(-1230, 250, -1130, 350));
        assert_eq!(got.len(), 4, "{got:?}");
        assert_eq!(got[0].dst, rect(0, 0, 50, 50));
        assert!(near(got[0].src, (50.0, 50.0, 50.0, 50.0)));
        assert_eq!(got[3].dst, rect(50, 50, 100, 100));
        assert!(near(got[3].src, (0.0, 0.0, 50.0, 50.0)));
        // A one-pixel tile under a large widget would be too many pieces.
        assert!(pieces(Style::Tile, (1, 1), PRIMARY, rect(0, 0, 300, 300)).is_empty());
    }

    #[test]
    fn span_fills_the_rectangle_around_every_monitor() {
        // Around both: 3200 × 1224 from (-1280, 0).
        let around = rect(-1280, 0, 1920, 1224);
        let p = one(
            Style::Span,
            (3200, 1224),
            around,
            rect(-1280, 200, -1180, 300),
        );
        assert!(near(p.src, (0.0, 200.0, 100.0, 100.0)), "{p:?}");
        let p = one(Style::Span, (3200, 1224), around, rect(0, 0, 100, 100));
        assert!(near(p.src, (1280.0, 0.0, 100.0, 100.0)), "{p:?}");
    }

    #[test]
    fn a_crop_off_the_area_or_an_empty_picture_has_no_pieces() {
        assert!(pieces(Style::Fill, (100, 100), PRIMARY, rect(-50, 0, 0, 50)).is_empty());
        assert!(pieces(Style::Fill, (0, 100), PRIMARY, rect(0, 0, 50, 50)).is_empty());
        // Half off the monitor: only the half on it.
        let p = one(Style::Stretch, (1920, 1080), PRIMARY, rect(-50, 0, 50, 50));
        assert_eq!(p.dst, rect(50, 0, 100, 50));
    }
}
