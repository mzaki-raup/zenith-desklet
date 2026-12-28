//! The wallpaper behind a rectangle of the desktop, as Windows shows it
//! there (ADR-021, docs/specs/settings-app.md §4.3): the monitor's own
//! picture from `IDesktopWallpaper`, placed by its style
//! (`zenith_core::wallpaper`), with only the part under the rectangle
//! decoded through WIC. The user's own backdrop picture (FEAT-0038) goes the
//! same way, filling each monitor. It blocks: call it from a worker thread,
//! never the UI thread.

use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows::Win32::Foundation::{GENERIC_READ, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromRect,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPRGBA, IWICBitmapSource, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
    WICDecodeMetadataCacheOnDemand, WICRect,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree,
};
use windows::Win32::UI::Shell::{
    DWPOS_CENTER, DWPOS_FILL, DWPOS_FIT, DWPOS_SPAN, DWPOS_STRETCH, DWPOS_TILE, DesktopWallpaper,
    IDesktopWallpaper,
};
use windows::core::{Interface, PCWSTR, PWSTR};
use zenith_core::config::BackdropArea;
use zenith_core::snap::Rect;
use zenith_core::wallpaper::{self, Style};

use crate::image::{Com, MAX_FILE_BYTES, MAX_PIXELS};
use crate::widget::PxRect;

/// The wallpaper under a rectangle: opaque premultiplied RGBA, four bytes
/// a pixel, rows from the top, the rectangle's size.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Crop {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Debug, thiserror::Error)]
pub enum WallpaperError {
    #[error("the rectangle is empty")]
    Empty,
    #[error("Windows names no monitor under the widget")]
    NoMonitor,
    #[error("the wallpaper picture is too large to tile ({width} x {height})")]
    TooLarge { width: u32, height: u32 },
    #[error("the picture has more than 4096 × 4096 pixels ({width} x {height})")]
    TooManyPixels { width: u32, height: u32 },
    #[error("the picture could not be read: {0}")]
    Read(#[from] std::io::Error),
    #[error("the picture is {bytes} bytes; the limit is 20 MB")]
    FileTooLarge { bytes: u64 },
    #[error("Windows could not give or decode the wallpaper: {0}")]
    Windows(#[from] windows::core::Error),
}

/// The wallpaper behind `rect` (physical pixels on the desktop): Windows'
/// own, or `picture` filling its [`BackdropArea`] of the monitor `rect` is
/// mostly on — the work area, clear of a taskbar or another bar that
/// reserves its space and black under it, or the whole monitor — which
/// leaves Windows' wallpaper alone.
pub fn behind(
    rect: PxRect,
    picture: Option<(&Path, BackdropArea)>,
) -> Result<Crop, WallpaperError> {
    let crop = Rect {
        left: rect.left,
        top: rect.top,
        right: rect.right,
        bottom: rect.bottom,
    };
    if crop.width() <= 0 || crop.height() <= 0 {
        return Err(WallpaperError::Empty);
    }
    let _com = Com::enter().map_err(|e| match e {
        crate::image::ImageError::Decode(e) => WallpaperError::Windows(e),
        // `enter` fails only with a Windows error.
        _ => WallpaperError::NoMonitor,
    })?;
    // SAFETY: COM is initialised on this thread while `_com` lives; every
    // string Windows returns is freed once, after its last use.
    unsafe {
        let desktop: IDesktopWallpaper = CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)?;
        let (id, monitor, around) = monitor_under(&desktop, crop)?;
        let (w, h) = (crop.width() as u32, crop.height() as u32);
        if let Some((picture, area)) = picture {
            let area = match area {
                BackdropArea::Work => work_area(monitor),
                BackdropArea::Screen => monitor,
            };
            // Checked when it was copied in; checked again, as the file is
            // the user's to replace.
            let bytes = std::fs::metadata(picture)?.len();
            if bytes > MAX_FILE_BYTES {
                return Err(WallpaperError::FileTooLarge { bytes });
            }
            let path: Vec<u16> = picture.as_os_str().encode_wide().chain(Some(0)).collect();
            let mut rgba = Vec::with_capacity(w as usize * h as usize * 4);
            for _ in 0..w * h {
                rgba.extend_from_slice(&[0, 0, 0, 255]);
            }
            draw(&path, Style::Fill, area, crop, w, &mut rgba, MAX_PIXELS)?;
            // Over black: a premultiplied pixel keeps its colour and turns
            // opaque, so a picture's transparent parts leave no hole.
            for pixel in rgba.as_chunks_mut::<4>().0 {
                pixel[3] = 255;
            }
            return Ok(Crop {
                width: w,
                height: h,
                rgba,
            });
        }
        let position = desktop.GetPosition()?;
        let colour = desktop.GetBackgroundColor()?.0;
        let path = desktop.GetWallpaper(PCWSTR(id.as_ptr()));
        // The background colour first: what no piece of the picture covers.
        let fill = [colour & 0xFF, (colour >> 8) & 0xFF, (colour >> 16) & 0xFF].map(|c| c as u8);
        let mut rgba = Vec::with_capacity(w as usize * h as usize * 4);
        for _ in 0..w * h {
            rgba.extend_from_slice(&[fill[0], fill[1], fill[2], 255]);
        }
        let path = match path {
            Ok(p) => take_string(p),
            // A slideshow or a solid colour can have no picture to name.
            Err(_) => String::new(),
        };
        if path.is_empty() {
            return Ok(Crop {
                width: w,
                height: h,
                rgba,
            });
        }
        let style = match position {
            DWPOS_FILL => Style::Fill,
            DWPOS_FIT => Style::Fit,
            DWPOS_STRETCH => Style::Stretch,
            DWPOS_TILE => Style::Tile,
            DWPOS_CENTER => Style::Center,
            DWPOS_SPAN => Style::Span,
            _ => Style::Fill,
        };
        let area = if style == Style::Span {
            around
        } else {
            monitor
        };
        let path: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
        // Windows shows its own wallpaper whatever its size.
        draw(&path, style, area, crop, w, &mut rgba, u64::MAX)?;
        Ok(Crop {
            width: w,
            height: h,
            rgba,
        })
    }
}

/// The side of what [`sample`] gives, in pixels.
const SAMPLE_SIDE: u32 = 128;

/// All of `picture`, or of Windows' wallpaper on the main monitor, squeezed
/// into a small square: enough to see its colours by. A wallpaper with no
/// picture is Windows' background colour. Premultiplied RGBA; blocks, so
/// call it from a worker thread.
pub fn sample(picture: Option<&Path>) -> Result<Vec<u8>, WallpaperError> {
    let _com = Com::enter().map_err(|e| match e {
        crate::image::ImageError::Decode(e) => WallpaperError::Windows(e),
        _ => WallpaperError::NoMonitor,
    })?;
    let side = SAMPLE_SIDE;
    let all = Rect {
        left: 0,
        top: 0,
        right: side as i32,
        bottom: side as i32,
    };
    let filled = |[r, g, b]: [u8; 3]| [r, g, b, 255].repeat((side * side) as usize);
    // SAFETY: COM is initialised on this thread while `_com` lives; every
    // string Windows returns is freed once, after its last use, and both
    // paths end with a NUL.
    unsafe {
        if let Some(picture) = picture {
            let bytes = std::fs::metadata(picture)?.len();
            if bytes > MAX_FILE_BYTES {
                return Err(WallpaperError::FileTooLarge { bytes });
            }
            let path: Vec<u16> = picture.as_os_str().encode_wide().chain(Some(0)).collect();
            let mut rgba = filled([0; 3]);
            draw(&path, Style::Stretch, all, all, side, &mut rgba, MAX_PIXELS)?;
            return Ok(rgba);
        }
        let desktop: IDesktopWallpaper = CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)?;
        // The main monitor has the desktop's corner.
        let corner = Rect {
            left: 0,
            top: 0,
            right: 1,
            bottom: 1,
        };
        let (id, ..) = monitor_under(&desktop, corner)?;
        let colour = desktop.GetBackgroundColor()?.0;
        let mut rgba =
            filled([colour & 0xFF, (colour >> 8) & 0xFF, (colour >> 16) & 0xFF].map(|c| c as u8));
        let path = desktop
            .GetWallpaper(PCWSTR(id.as_ptr()))
            .map(|p| take_string(p));
        // A slideshow or a solid colour can have no picture to name.
        let path = path.unwrap_or_default();
        if !path.is_empty() {
            let path: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
            draw(&path, Style::Stretch, all, all, side, &mut rgba, u64::MAX)?;
        }
        Ok(rgba)
    }
}

/// Draws the picture at `path` (NUL-terminated), placed on `area` by
/// `style`, into `rgba`: the crop `crop`, `width` pixels a row. A picture of
/// more than `most` pixels is refused before any is decoded.
///
/// # Safety
/// COM must be initialised on this thread.
unsafe fn draw(
    path: &[u16],
    style: Style,
    area: Rect,
    crop: Rect,
    w: u32,
    rgba: &mut [u8],
    most: u64,
) -> Result<(), WallpaperError> {
    // SAFETY: as the caller promises; `path` ends with a NUL.
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let decoder = factory.CreateDecoderFromFilename(
            PCWSTR(path.as_ptr()),
            None,
            GENERIC_READ,
            WICDecodeMetadataCacheOnDemand,
        )?;
        let frame = decoder.GetFrame(0)?;
        let (mut iw, mut ih) = (0u32, 0u32);
        frame.GetSize(&mut iw, &mut ih)?;
        if u64::from(iw) * u64::from(ih) > most {
            return Err(WallpaperError::TooManyPixels {
                width: iw,
                height: ih,
            });
        }
        let pieces = wallpaper::pieces(style, (iw, ih), area, crop);
        if style == Style::Tile {
            tile(&factory, &frame.cast()?, (iw, ih), &pieces, w, rgba)?;
        } else {
            for piece in &pieces {
                draw_piece(&factory, &frame.cast()?, (iw, ih), piece, w, rgba)?;
            }
        }
        Ok(())
    }
}

/// The monitor `crop` is mostly on: its id (NUL-terminated), its
/// rectangle, and the rectangle around every monitor.
///
/// # Safety
/// COM must be initialised on this thread.
unsafe fn monitor_under(
    desktop: &IDesktopWallpaper,
    crop: Rect,
) -> Result<(Vec<u16>, Rect, Rect), WallpaperError> {
    let mut best: Option<(i64, Vec<u16>, Rect)> = None;
    let mut around: Option<Rect> = None;
    // SAFETY: as the caller promises; each id is copied, then freed.
    unsafe {
        for i in 0..desktop.GetMonitorDevicePathCount()? {
            let Ok(id) = desktop.GetMonitorDevicePathAt(i) else {
                continue;
            };
            let wide: Vec<u16> = id.as_wide().iter().copied().chain(Some(0)).collect();
            CoTaskMemFree(Some(id.0 as *const _));
            // A monitor that is attached but off has no rectangle.
            let Ok(r) = desktop.GetMonitorRECT(PCWSTR(wide.as_ptr())) else {
                continue;
            };
            let r = rect(r);
            around = Some(around.map_or(r, |a| Rect {
                left: a.left.min(r.left),
                top: a.top.min(r.top),
                right: a.right.max(r.right),
                bottom: a.bottom.max(r.bottom),
            }));
            let w = (crop.right.min(r.right) - crop.left.max(r.left)).max(0);
            let h = (crop.bottom.min(r.bottom) - crop.top.max(r.top)).max(0);
            let overlap = i64::from(w) * i64::from(h);
            if best.as_ref().is_none_or(|(o, _, _)| overlap > *o) {
                best = Some((overlap, wide, r));
            }
        }
    }
    match (best, around) {
        (Some((_, id, r)), Some(around)) => Ok((id, r, around)),
        _ => Err(WallpaperError::NoMonitor),
    }
}

/// The part of the monitor at `monitor` that no taskbar or other app bar
/// reserves; `monitor` itself if Windows doesn't say.
fn work_area(monitor: Rect) -> Rect {
    let at = RECT {
        left: monitor.left,
        top: monitor.top,
        right: monitor.right,
        bottom: monitor.bottom,
    };
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `at` and `info` are locals that outlive the calls, and
    // `cbSize` is set as GetMonitorInfoW requires.
    let known = unsafe {
        GetMonitorInfoW(MonitorFromRect(&at, MONITOR_DEFAULTTONEAREST), &mut info).as_bool()
    };
    if known { rect(info.rcWork) } else { monitor }
}

fn rect(r: RECT) -> Rect {
    Rect {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    }
}

/// The string Windows allocated, freed.
///
/// # Safety
/// `text` came from a COM call and is freed nowhere else.
unsafe fn take_string(text: PWSTR) -> String {
    // SAFETY: as the caller promises.
    unsafe {
        let out = text.to_string().unwrap_or_default();
        CoTaskMemFree(Some(text.0 as *const _));
        out
    }
}

/// Decodes the part of `source` one piece names, scaled to the piece's
/// size, into `out` (`width` pixels a row).
///
/// # Safety
/// COM must be initialised on this thread.
unsafe fn draw_piece(
    factory: &IWICImagingFactory,
    source: &IWICBitmapSource,
    (iw, ih): (u32, u32),
    piece: &wallpaper::Piece,
    width: u32,
    out: &mut [u8],
) -> Result<(), WallpaperError> {
    let (dw, dh) = (piece.dst.width(), piece.dst.height());
    let (x, y, sw, sh) = piece.src;
    if dw <= 0 || dh <= 0 || sw <= 0.0 || sh <= 0.0 {
        return Ok(());
    }
    // The whole picture at the piece's scale; only the piece is copied out.
    let (sx, sy) = (f64::from(dw) / sw, f64::from(dh) / sh);
    let scaled = (
        ((f64::from(iw) * sx).round() as u32).max(1),
        ((f64::from(ih) * sy).round() as u32).max(1),
    );
    let at = WICRect {
        X: ((x * sx).round() as i32).clamp(0, scaled.0 as i32 - 1),
        Y: ((y * sy).round() as i32).clamp(0, scaled.1 as i32 - 1),
        Width: dw,
        Height: dh,
    };
    let at = WICRect {
        Width: at.Width.min(scaled.0 as i32 - at.X),
        Height: at.Height.min(scaled.1 as i32 - at.Y),
        ..at
    };
    let mut part = vec![0u8; at.Width as usize * at.Height as usize * 4];
    // SAFETY: as the caller promises; `part` is exactly stride × height.
    unsafe {
        let converter = factory.CreateFormatConverter()?;
        if scaled == (iw, ih) {
            converter.Initialize(
                source,
                &GUID_WICPixelFormat32bppPRGBA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )?;
        } else {
            let scaler = factory.CreateBitmapScaler()?;
            scaler.Initialize(source, scaled.0, scaled.1, WICBitmapInterpolationModeFant)?;
            converter.Initialize(
                &scaler,
                &GUID_WICPixelFormat32bppPRGBA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )?;
        }
        converter.CopyPixels(&at, at.Width as u32 * 4, &mut part)?;
    }
    blit(
        &part,
        at.Width as usize,
        piece.dst.left,
        piece.dst.top,
        width,
        out,
    );
    Ok(())
}

/// Decodes a tiled picture once, at its own size, and copies each tile's
/// part into `out`.
///
/// # Safety
/// COM must be initialised on this thread.
unsafe fn tile(
    factory: &IWICImagingFactory,
    source: &IWICBitmapSource,
    (iw, ih): (u32, u32),
    pieces: &[wallpaper::Piece],
    width: u32,
    out: &mut [u8],
) -> Result<(), WallpaperError> {
    if u64::from(iw) * u64::from(ih) > MAX_PIXELS {
        return Err(WallpaperError::TooLarge {
            width: iw,
            height: ih,
        });
    }
    let mut whole = vec![0u8; iw as usize * ih as usize * 4];
    // SAFETY: as the caller promises; `whole` is exactly stride × height.
    unsafe {
        let converter = factory.CreateFormatConverter()?;
        converter.Initialize(
            source,
            &GUID_WICPixelFormat32bppPRGBA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        converter.CopyPixels(std::ptr::null(), iw * 4, &mut whole)?;
    }
    for piece in pieces {
        let (x, y, w, h) = (
            piece.src.0 as usize,
            piece.src.1 as usize,
            piece.src.2 as usize,
            piece.src.3 as usize,
        );
        let mut part = Vec::with_capacity(w * h * 4);
        for row in y..y + h {
            let start = (row * iw as usize + x) * 4;
            part.extend_from_slice(&whole[start..start + w * 4]);
        }
        blit(&part, w, piece.dst.left, piece.dst.top, width, out);
    }
    Ok(())
}

/// Copies `part` (`part_width` pixels a row) into `out` (`width` pixels a
/// row) with its top-left corner at (`left`, `top`), cut to `out`.
fn blit(part: &[u8], part_width: usize, left: i32, top: i32, width: u32, out: &mut [u8]) {
    let width = width as usize;
    let rows = out.len() / (width * 4);
    if part_width == 0 || left < 0 || top < 0 {
        return;
    }
    let (left, top) = (left as usize, top as usize);
    for (i, row) in part.chunks_exact(part_width * 4).enumerate() {
        let y = top + i;
        if y >= rows || left >= width {
            break;
        }
        let n = part_width.min(width - left) * 4;
        let start = (y * width + left) * 4;
        out[start..start + n].copy_from_slice(&row[..n]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_lands_where_it_is_placed_and_is_cut_to_the_crop() {
        // A 4 × 2 crop, and a 3 × 2 part placed at x 2: one column cut.
        let mut out = vec![0u8; 4 * 2 * 4];
        let part: Vec<u8> = (1..=6).flat_map(|n| [n, n, n, 255]).collect();
        blit(&part, 3, 2, 0, 4, &mut out);
        let reds: Vec<u8> = out.chunks(4).map(|p| p[0]).collect();
        assert_eq!(reds, [0, 0, 1, 2, 0, 0, 4, 5]);
    }

    /// Reads this machine's real wallpaper: it is what the widgets show.
    /// Whatever the wallpaper is, a picture or a colour, the crop has the
    /// size asked for and is opaque.
    #[test]
    fn the_crop_has_the_size_asked_for_and_no_hole() {
        let r = PxRect {
            left: 10,
            top: 10,
            right: 130,
            bottom: 70,
        };
        // Windows' own wallpaper, then a picture of the user's in its place.
        let picture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets/icon/png/zenithdesklet-64.png");
        for chosen in [
            None,
            Some((picture.as_path(), BackdropArea::Work)),
            Some((picture.as_path(), BackdropArea::Screen)),
        ] {
            match behind(r, chosen) {
                Ok(crop) => {
                    assert_eq!((crop.width, crop.height), (120, 60));
                    assert_eq!(crop.rgba.len(), 120 * 60 * 4);
                    assert!(crop.rgba.chunks(4).all(|p| p[3] == 255));
                }
                // A session with no desktop (a service) has no monitor to
                // place it on; that is an error, never a panic.
                Err(e) => eprintln!("no wallpaper here: {e}"),
            }
        }
        assert!(matches!(
            behind(
                PxRect {
                    left: 5,
                    top: 5,
                    right: 5,
                    bottom: 9
                },
                None
            ),
            Err(WallpaperError::Empty)
        ));
    }
}
