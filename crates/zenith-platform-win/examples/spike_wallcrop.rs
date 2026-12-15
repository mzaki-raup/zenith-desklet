//! Spike 2, fallback (FEAT-0006, DESIGN §5.2): "acrylic" drawn by us. A
//! layered widget (ADR-020) whose background is a blurred, tinted crop of the
//! wallpaper behind it, decoded once with WIC, cached, and re-cropped after a
//! drag. Handles the Stretch and Fill wallpaper styles on the primary monitor
//! only; that is enough to judge the look and the cost.
//!
//! `cargo run --release -p zenith-platform-win --example spike_wallcrop -- --x 1040 --y 330`
//! Drag it with the left button; right-click closes it.

#[path = "spike_common/mod.rs"]
mod spike_common;

use std::cell::RefCell;

use spike_common::{Options, draw_gauge, rgba_to_bgra_premul};
use tiny_skia::{
    FillRule, FilterQuality, Paint, PathBuilder, Pattern, Pixmap, PixmapPaint, SpreadMode,
    Transform,
};
use windows::Win32::Foundation::{
    COLORREF, GENERIC_READ, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, HBITMAP,
    HDC, HGDIOBJ, ReleaseDC, SelectObject,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPRGBA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
    WICDecodeMetadataCacheOnDemand, WICRect,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
    GetSystemMetrics, GetWindowRect, HTCAPTION, IDC_ARROW, KillTimer, LoadCursorW, MSG,
    PostQuitMessage, RegisterClassW, SM_CXSCREEN, SM_CYSCREEN, SPI_GETDESKWALLPAPER,
    SW_SHOWNOACTIVATE, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SetTimer, ShowWindow,
    SystemParametersInfoW, TranslateMessage, ULW_ALPHA, UpdateLayeredWindow, WM_DESTROY,
    WM_EXITSIZEMOVE, WM_NCHITTEST, WM_NCRBUTTONUP, WM_RBUTTONUP, WM_TIMER, WNDCLASSW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::{PCWSTR, Result, w};

const TICK: usize = 1;

struct Surface {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
}

impl Surface {
    fn new(size: u32) -> Self {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size as i32,
                biHeight: -(size as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        // SAFETY: a memory DC and a 32-bit top-down DIB section selected into
        // it; `bits` lives until DeleteObject in Drop.
        unsafe {
            let dc = CreateCompatibleDC(None);
            let bitmap = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
                .expect("a DIB section");
            let old = SelectObject(dc, bitmap.into());
            Self {
                dc,
                bitmap,
                old,
                bits: bits.cast(),
            }
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        // SAFETY: undoes exactly what `new` did, once.
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

struct State {
    options: Options,
    size: u32,
    surface: Surface,
    /// The blurred, tinted wallpaper crop, clipped to a rounded rectangle.
    background: Pixmap,
    gauge: Pixmap,
    frame: Pixmap,
    ticks: u64,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn size_for(hwnd: HWND) -> u32 {
    // SAFETY: `hwnd` is this thread's live window.
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    (180 * dpi).div_ceil(96)
}

/// The wallpaper, stretched to the primary monitor, cropped to `rect`
/// (screen pixels). Premultiplied RGBA, `w*h*4` bytes.
fn wallpaper_crop(x: i32, y: i32, w: u32, h: u32) -> Option<Vec<u8>> {
    let mut path = [0u16; 260];
    // SAFETY: SPI_GETDESKWALLPAPER writes at most `path.len()` UTF-16 units;
    // the WIC calls are COM calls on this STA thread with valid
    // out-parameters, and `out` holds exactly w*h*4 bytes.
    unsafe {
        SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            path.len() as u32,
            Some(path.as_mut_ptr().cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .ok()?;
        let sw = GetSystemMetrics(SM_CXSCREEN) as u32;
        let sh = GetSystemMetrics(SM_CYSCREEN) as u32;
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let decoder = factory
            .CreateDecoderFromFilename(
                PCWSTR(path.as_ptr()),
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnDemand,
            )
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let scaler = factory.CreateBitmapScaler().ok()?;
        scaler
            .Initialize(&frame, sw, sh, WICBitmapInterpolationModeFant)
            .ok()?;
        let converter = factory.CreateFormatConverter().ok()?;
        converter
            .Initialize(
                &scaler,
                &GUID_WICPixelFormat32bppPRGBA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;
        let rect = WICRect {
            X: x.clamp(0, sw as i32 - w as i32),
            Y: y.clamp(0, sh as i32 - h as i32),
            Width: w as i32,
            Height: h as i32,
        };
        let mut out = vec![0u8; (w * h * 4) as usize];
        converter.CopyPixels(&rect, w * 4, &mut out).ok()?;
        Some(out)
    }
}

/// Three box-blur passes each way approximate a Gaussian.
fn blur(px: &mut [u8], w: usize, h: usize, radius: usize) {
    let mut tmp = vec![0u8; px.len()];
    for _ in 0..3 {
        box_pass(px, &mut tmp, w, h, radius, true);
        box_pass(&tmp, px, w, h, radius, false);
    }
}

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
            let mut sum: u32 = 0;
            for k in 0..=2 * r {
                let i = k.saturating_sub(r).min(len - 1);
                sum += u32::from(src[at(line, i) + c]);
            }
            for i in 0..len {
                dst[at(line, i) + c] = (sum / span) as u8;
                let out = i.saturating_sub(r);
                let inn = (i + r + 1).min(len - 1);
                sum = sum + u32::from(src[at(line, inn) + c]) - u32::from(src[at(line, out) + c]);
            }
        }
    }
}

fn rounded_rect(size: f32, radius: f32) -> tiny_skia::Path {
    // Cubic approximation of quarter circles.
    let k = radius * 0.552_284_8;
    let mut p = PathBuilder::new();
    p.move_to(radius, 0.0);
    p.line_to(size - radius, 0.0);
    p.cubic_to(size - radius + k, 0.0, size, radius - k, size, radius);
    p.line_to(size, size - radius);
    p.cubic_to(
        size,
        size - radius + k,
        size - radius + k,
        size,
        size - radius,
        size,
    );
    p.line_to(radius, size);
    p.cubic_to(radius - k, size, 0.0, size - radius + k, 0.0, size - radius);
    p.line_to(0.0, radius);
    p.cubic_to(0.0, radius - k, radius - k, 0.0, radius, 0.0);
    p.close();
    p.finish().expect("a closed path")
}

/// Crops, blurs and tints the wallpaper behind the window into `background`.
fn rebuild_background(hwnd: HWND, state: &mut State) {
    let size = state.size;
    let started = std::time::Instant::now();
    let mut rect = Default::default();
    // SAFETY: our own window.
    let _ = unsafe { GetWindowRect(hwnd, &mut rect) };
    state.background.fill(tiny_skia::Color::TRANSPARENT);
    let Some(mut px) = wallpaper_crop(rect.left, rect.top, size, size) else {
        eprintln!("wallpaper crop failed; translucent solid instead");
        let mut paint = Paint::default();
        paint.set_color_rgba8(32, 34, 40, 200);
        paint.anti_alias = true;
        let path = rounded_rect(size as f32, size as f32 * 0.08);
        state.background.fill_path(
            &path,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
        return;
    };
    blur(&mut px, size as usize, size as usize, (size as usize) / 12);
    // Dark tint, as acrylic has: 55 % of a near-black over the blur.
    for p in px.as_chunks_mut::<4>().0 {
        for c in &mut p[..3] {
            *c = ((u32::from(*c) * 45 + 18 * 55) / 100) as u8;
        }
        p[3] = 255;
    }
    let crop = Pixmap::from_vec(
        px,
        tiny_skia::IntSize::from_wh(size, size).expect("a non-zero size"),
    )
    .expect("w*h*4 bytes");
    let paint = Paint {
        shader: Pattern::new(
            crop.as_ref(),
            SpreadMode::Pad,
            FilterQuality::Nearest,
            1.0,
            Transform::identity(),
        ),
        anti_alias: true,
        ..Paint::default()
    };
    let path = rounded_rect(size as f32, size as f32 * 0.08);
    state.background.fill_path(
        &path,
        &paint,
        FillRule::Winding,
        Transform::identity(),
        None,
    );
    eprintln!("background rebuilt in {:?}", started.elapsed());
}

fn present(hwnd: HWND, state: &mut State) {
    let size = state.size;
    draw_gauge(&mut state.gauge, state.ticks);
    state.frame.fill(tiny_skia::Color::TRANSPARENT);
    state.frame.draw_pixmap(
        0,
        0,
        state.background.as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        None,
    );
    state.frame.draw_pixmap(
        0,
        0,
        state.gauge.as_ref(),
        &PixmapPaint::default(),
        Transform::identity(),
        None,
    );
    let len = (size * size * 4) as usize;
    // SAFETY: the DIB section holds exactly size×size 32-bit pixels.
    let dst = unsafe { std::slice::from_raw_parts_mut(state.surface.bits, len) };
    rgba_to_bgra_premul(state.frame.data(), dst);
    let mut rect = Default::default();
    // SAFETY: plain Win32 calls on this thread's window and DCs; every
    // pointer is to a local that outlives the call.
    unsafe {
        let _ = GetWindowRect(hwnd, &mut rect);
        let screen = GetDC(None);
        let pos = POINT {
            x: rect.left,
            y: rect.top,
        };
        let sz = SIZE {
            cx: size as i32,
            cy: size as i32,
        };
        let src = POINT::default();
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let _ = UpdateLayeredWindow(
            hwnd,
            Some(screen),
            Some(&pos),
            Some(&sz),
            Some(state.surface.dc),
            Some(&src),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        );
        ReleaseDC(None, screen);
    }
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => {
            let done = STATE.with_borrow_mut(|s| {
                let Some(state) = s.as_mut() else {
                    return false;
                };
                state.ticks += 1;
                present(hwnd, state);
                state.options.seconds.is_some_and(|n| state.ticks >= n)
            });
            if done {
                // SAFETY: our own window, from its own thread.
                let _ = unsafe { DestroyWindow(hwnd) };
            }
            LRESULT(0)
        }
        // A drag ended: the wallpaper behind the widget changed.
        WM_EXITSIZEMOVE => {
            STATE.with_borrow_mut(|s| {
                if let Some(state) = s.as_mut() {
                    rebuild_background(hwnd, state);
                    present(hwnd, state);
                }
            });
            LRESULT(0)
        }
        WM_NCHITTEST => LRESULT(HTCAPTION as isize),
        WM_NCRBUTTONUP | WM_RBUTTONUP => {
            // SAFETY: our own window, from its own thread.
            let _ = unsafe { DestroyWindow(hwnd) };
            LRESULT(0)
        }
        WM_DESTROY => {
            // SAFETY: our timer on our window; then end the loop.
            unsafe {
                let _ = KillTimer(Some(hwnd), TICK);
                PostQuitMessage(0);
            }
            LRESULT(0)
        }
        // SAFETY: the default handler for everything else.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn main() -> Result<()> {
    let options = Options::from_args();
    // SAFETY: process-wide settings made before any window exists; the
    // remaining calls create and drive this thread's one window.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = GetModuleHandleW(None)?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            lpszClassName: w!("ZenithSpikeWallcrop"),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        };
        RegisterClassW(&class);
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("ZenithSpikeWallcrop"),
            w!("Zenith spike: wallpaper crop"),
            WS_POPUP,
            options.x,
            options.y,
            180,
            180,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        let size = size_for(hwnd);
        let pixmap = || Pixmap::new(size, size).expect("a non-zero size");
        let mut state = State {
            options,
            size,
            surface: Surface::new(size),
            background: pixmap(),
            gauge: pixmap(),
            frame: pixmap(),
            ticks: 0,
        };
        rebuild_background(hwnd, &mut state);
        present(hwnd, &mut state);
        STATE.with_borrow_mut(|s| *s = Some(state));
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        SetTimer(Some(hwnd), TICK, 1000, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}
