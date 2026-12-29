//! Draws another app's window on its way into its icon or out of it
//! (docs/specs/dock.md §4.8, ADR-045): Windows' own live picture of it, one
//! thumbnail a piece, in a clear window nothing can be clicked in. What is
//! where is the caller's to say. A window that comes back draws itself under
//! a still copy of that picture, held in memory for a moment. What a window
//! showed when it was minimised here is kept, in memory only, until it is
//! opened or closed (ADR-045).

use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, Once, PoisonError};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY, DWM_TNP_RECTDESTINATION, DWM_TNP_RECTSOURCE,
    DWM_TNP_VISIBLE, DWMWA_CLOAK, DWMWA_EXTENDED_FRAME_BOUNDS, DWMWA_TRANSITIONS_FORCEDISABLED,
    DwmFlush, DwmGetWindowAttribute, DwmQueryThumbnailSourceSize, DwmRegisterThumbnail,
    DwmSetWindowAttribute, DwmUnregisterThumbnail, DwmUpdateThumbnailProperties,
};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, BitBlt, CreateCompatibleDC,
    CreateDIBSection, CreateSolidBrush, DIB_RGB_COLORS, DeleteDC, DeleteObject, FillRect, GdiFlush,
    GetDC, GetMonitorInfoW, HBITMAP, HDC, HGDIOBJ, MONITOR_DEFAULTTONEAREST, MONITORINFO,
    MonitorFromRect, ReleaseDC, SRCCOPY, SelectObject,
};
use windows::Win32::Storage::Compression::{
    COMPRESS_ALGORITHM_XPRESS_HUFF, COMPRESSOR_HANDLE, CloseCompressor, CloseDecompressor,
    Compress, CreateCompressor, CreateDecompressor, DECOMPRESSOR_HANDLE, Decompress,
};
use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    GetDpiForMonitor, GetDpiForWindow, GetSystemMetricsForDpi, MDT_EFFECTIVE_DPI,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWL_STYLE, GWLP_USERDATA,
    GetClientRect, GetWindowLongPtrW, GetWindowPlacement, GetWindowRect, HWND_TOPMOST, IsIconic,
    IsWindow, LWA_ALPHA, MSG, PM_REMOVE, PW_RENDERFULLCONTENT, PeekMessageW, RegisterClassW,
    SM_CXPADDEDBORDER, SM_CXSIZEFRAME, SM_CYSIZEFRAME, SMTO_ABORTIFHUNG, SW_SHOWNOACTIVATE,
    SWP_NOACTIVATE, SWP_SHOWWINDOW, SendMessageTimeoutW, SetLayeredWindowAttributes,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, ULW_ALPHA, UpdateLayeredWindow, WINDOW_EX_STYLE,
    WINDOWPLACEMENT, WM_ERASEBKGND, WM_NULL, WNDCLASSW, WPF_RESTORETOMAXIMIZED, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP, WS_THICKFRAME,
};
use windows::core::{PCWSTR, w};

use crate::app_windows::{self, Shown};
use crate::image::Decoded;

const CLASS: PCWSTR = w!("ZenithWindowEffect");
/// How long a window that comes back is waited for before its picture goes.
const COMES_BACK: Duration = Duration::from_millis(400);

/// How long the still picture stays once the window is back, and how long it
/// takes to fade: browsers lay themselves out again first.
const HELD: Duration = Duration::from_millis(220);
const FADES: Duration = Duration::from_millis(140);
/// How much longer a window takes on its way in than out, where the still
/// picture comes after: at the same length it looks far quicker.
const LONGER: Duration = Duration::from_millis(200);

/// How long an app may take to say that it takes messages, in milliseconds.
const ANSWERS: u32 = 100;
/// Left of and over every screen.
const AWAY: i32 = -30_000;

/// How many windows' places are remembered.
const REMEMBERED: usize = 64;

/// How many of them have their picture kept.
const PICTURES: usize = 8;

/// The windows minimised here, the last one last.
static WERE: Mutex<Vec<Was>> = Mutex::new(Vec::new());

/// A window as it was when it was minimised here.
struct Was {
    window: isize,
    place: Place,
    unseen: Unseen,
    /// What it showed, for the way out: a browser may drop its page once it is
    /// minimised and is black until it has drawn it again. In memory only, and
    /// gone once the window is opened or closed.
    picture: Option<Picture>,
}

/// A place as `[x, y, width, height]`.
pub type Place = [f32; 4];

/// How wide and high the border is that a window has on its left and top but
/// nobody sees. Its picture is as large as what is seen, yet its parts are
/// counted from that border's corner.
type Unseen = (i32, i32);

/// One piece of the window: the part of it, with both its sides 1 long,
/// where on the screen, and how solid from 0 to 1.
#[derive(Clone, Copy, Debug)]
pub struct Piece {
    pub part: Place,
    pub at: Place,
    pub alpha: f32,
}

/// What is seen at one moment.
#[derive(Debug, Default)]
pub struct Seen {
    pub pieces: Vec<Piece>,
    /// A line of the colour given, over them.
    pub line: Option<Place>,
}

/// Does what [`app_windows::show_or_minimise`] does, and draws the way of a
/// window that is minimised or comes back. `seen` says what is where at a
/// moment from 0, the window where it is, to 1, in its icon; given the
/// window's place. The way out takes `length` and the way in a little
/// longer; either ends at once when `cut`. Waits, so
/// never on the UI thread. What can't be drawn is done without.
pub fn show_or_minimise(
    handle: isize,
    minimise: bool,
    length: Duration,
    line: [u8; 3],
    cut: &AtomicBool,
    seen: impl Fn(f32, Place) -> Seen,
) -> io::Result<Shown> {
    let hwnd = HWND(handle as *mut _);
    // SAFETY: a lookup on a window that may be gone.
    let small = unsafe { IsIconic(hwnd) }.as_bool();
    let plain = || app_windows::show_or_minimise(handle, minimise);
    if !app_windows::will_move(handle, minimise) {
        return plain();
    }
    let still = Still::new(hwnd);
    let drawn = still.as_ref().and_then(|_| Stage::new(hwnd, small, line));
    let Some(mut stage) = drawn else {
        drop(still);
        return plain();
    };
    let place = stage.window;
    let length = way_time(small, length);
    let unseen = stage.unseen;
    let picture = if small {
        take_picture(handle, stage.picture)
    } else {
        Bitmap::of_window(hwnd, stage.unseen, stage.picture)
    };
    // Off every screen, it is there to be shown in pieces.
    let instead = picture.as_ref().and_then(|p| Copy::show(p, AWAY, AWAY));
    if let Some(instead) = &instead {
        stage.show_instead(instead.0);
    }
    let started = if small {
        None
    } else {
        // Its picture covers the window before that goes.
        stage.draw(&seen(0.0, place));
        remember(handle, place, unseen);
        Some(plain()?)
    };
    let began = Instant::now();
    while !cut.load(Ordering::Relaxed) {
        let t = began.elapsed().as_secs_f32() / length.as_secs_f32().max(0.001);
        if t >= 1.0 {
            break;
        }
        stage.draw(&seen(if small { 1.0 - t } else { t }, place));
    }
    if let Some(done) = started {
        drop(stage);
        drop(instead);
        if let Some(picture) = picture.and_then(|p| p.packed()) {
            keep_picture(handle, picture);
        }
        return Ok(done);
    }
    stage.draw(&seen(0.0, place));
    let copy = Copy::of(place);
    if copy.is_some() {
        // The live one would show the app drawing itself, over the copy.
        stage.draw(&Seen::default());
    }
    let done = plain()?;
    let asked = Instant::now();
    // SAFETY: a lookup on a window that may be gone.
    while unsafe { IsIconic(hwnd) }.as_bool() && asked.elapsed() < COMES_BACK {
        next_frame();
    }
    if let Some(copy) = copy {
        std::thread::sleep(HELD);
        copy.fade();
    }
    Ok(done)
}

/// How long a window is on its way.
fn way_time(out: bool, length: Duration) -> Duration {
    if out { length } else { length + LONGER }
}

fn were() -> MutexGuard<'static, Vec<Was>> {
    WERE.lock().unwrap_or_else(PoisonError::into_inner)
}

fn remember(window: isize, place: Place, unseen: Unseen) {
    let mut were = were();
    were.retain(|was| was.window != window);
    if were.len() >= REMEMBERED {
        were.remove(0);
    }
    were.push(Was {
        window,
        place,
        unseen,
        picture: None,
    });
}

fn remembered(window: isize) -> Option<(Place, Unseen)> {
    let were = were();
    let was = were.iter().find(|was| was.window == window)?;
    Some((was.place, was.unseen))
}

/// Keeps what the window showed, and lets the oldest picture go if there are
/// too many.
fn keep_picture(window: isize, picture: Picture) {
    let mut were = were();
    let Some(was) = were.iter_mut().find(|was| was.window == window) else {
        return;
    };
    was.picture = Some(picture);
    let kept = were.iter().filter(|was| was.picture.is_some()).count();
    let old = were.iter_mut().filter(|was| was.picture.is_some());
    for was in old.take(kept.saturating_sub(PICTURES)) {
        was.picture = None;
    }
}

/// What the window showed, if it still is as large as `size`. It is no longer
/// kept.
fn take_picture(window: isize, size: (i32, i32)) -> Option<Bitmap> {
    let picture = were()
        .iter_mut()
        .find(|was| was.window == window)?
        .picture
        .take()?;
    (picture.size == size).then(|| picture.unpacked())?
}

/// What the window `window` shows now, or showed when it was minimised here,
/// no larger than `most` pixels; `None` if it doesn't let itself be drawn.
/// Kept nowhere. May wait for the app: call it from a worker thread.
pub fn small_picture(window: isize, most: (u32, u32)) -> Option<Decoded> {
    let hwnd = HWND(window as *mut _);
    // SAFETY: a lookup on a window that may be gone, which then only fails.
    let mut picture = if unsafe { IsIconic(hwnd) }.as_bool() {
        let were = were();
        let was = were.iter().find(|was| was.window == window);
        let kept = was.and_then(|was| was.picture.as_ref()?.unpacked());
        drop(were);
        match kept {
            Some(kept) => kept,
            None => as_windows_has_it(hwnd, most)?,
        }
    } else {
        let place = place_of(hwnd, false)?;
        let (across, down) = unseen(hwnd, false, &place, Place::default());
        // A window that does not know of scaling draws itself smaller.
        let own = own_scale(hwnd, &place);
        let scaled = |n: i32| (n as f32 * own).round() as i32;
        let size = (place.right - place.left, place.bottom - place.top);
        let size = (scaled(size.0), scaled(size.1));
        Bitmap::of_window(hwnd, (scaled(across), scaled(down)), size)?
    };
    let (w, h) = (picture.size.0 as u32, picture.size.1 as u32);
    Some(shrunk(picture.pixels(), (w, h), most))
}

/// The last picture Windows has of the window `hwnd`, which is minimised and
/// can't draw itself: the one the taskbar shows. It is drawn in a window of
/// ours off the screen, and taken from there. `None` if Windows has none.
fn as_windows_has_it(hwnd: HWND, most: (u32, u32)) -> Option<Bitmap> {
    let place = place_of(hwnd, true)?;
    let at = RECT {
        left: AWAY,
        top: AWAY,
        right: AWAY + most.0 as i32,
        bottom: AWAY + most.1 as i32,
    };
    let on = window(WINDOW_EX_STYLE(0), &at)?;
    // SAFETY: a window and a thumbnail of our own, both gone at the end, on
    // the thread that made them. The window shown may be gone, which fails.
    unsafe {
        let mut taken = None;
        if let Ok(thumbnail) = DwmRegisterThumbnail(on, hwnd) {
            let size = DwmQueryThumbnailSourceSize(thumbnail).unwrap_or_default();
            // Not the small stand-in for one that was never drawn.
            if pictured(&place, (size.cx, size.cy)).is_some() {
                let by = (most.0 as f32 / size.cx as f32).min(most.1 as f32 / size.cy as f32);
                let side = |n: i32| ((n as f32 * by.min(1.0)) as i32).max(1);
                let (w, h) = (side(size.cx), side(size.cy));
                let shown = DWM_THUMBNAIL_PROPERTIES {
                    dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION | DWM_TNP_OPACITY,
                    rcDestination: RECT {
                        left: 0,
                        top: 0,
                        right: w,
                        bottom: h,
                    },
                    opacity: 255,
                    fVisible: true.into(),
                    ..Default::default()
                };
                let _ = SetWindowPos(on, None, AWAY, AWAY, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
                if DwmUpdateThumbnailProperties(thumbnail, &shown).is_ok() {
                    next_frame();
                    next_frame();
                    taken = Bitmap::of_window(on, (0, 0), (w, h));
                }
            }
            let _ = DwmUnregisterThumbnail(thumbnail);
        }
        let _ = DestroyWindow(on);
        taken
    }
}

/// How large the window draws itself, against what is seen of it.
fn own_scale(hwnd: HWND, place: &RECT) -> f32 {
    let (mut dpi, mut same) = (0, 0);
    // SAFETY: lookups; both numbers live through the call.
    let (window, known) = unsafe {
        let on = MonitorFromRect(place, MONITOR_DEFAULTTONEAREST);
        let known = GetDpiForMonitor(on, MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
        (GetDpiForWindow(hwnd), known.is_ok())
    };
    if !known || window == 0 || dpi == 0 {
        return 1.0;
    }
    (window as f32 / dpi as f32).min(1.0)
}

/// The blue, green, red `pixels` as a solid picture that goes into `most`:
/// each of its pixels is the middle of those it stands for.
fn shrunk(pixels: &[u8], (w, h): (u32, u32), most: (u32, u32)) -> Decoded {
    let by = (most.0 as f32 / w as f32).min(most.1 as f32 / h as f32);
    let side = |n: u32| ((n as f32 * by.min(1.0)) as u32).clamp(1, n);
    let (width, height) = (side(w), side(h));
    let (pixels, _) = pixels.as_chunks::<4>();
    let mut rgba = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height {
        let rows = y * h / height..(y + 1) * h / height;
        for x in 0..width {
            let columns = x * w / width..(x + 1) * w / width;
            let mut sum = [0u32; 3];
            for row in rows.clone() {
                let from = (row * w) as usize;
                for pixel in &pixels[from + columns.start as usize..from + columns.end as usize] {
                    for (sum, c) in sum.iter_mut().zip(pixel) {
                        *sum += u32::from(*c);
                    }
                }
            }
            let count = (rows.len() * columns.len()) as u32;
            let [b, g, r] = sum.map(|c| (c / count) as u8);
            rgba.extend([r, g, b, 255]);
        }
    }
    Decoded {
        width,
        height,
        rgba,
    }
}

/// Lets go of the picture of the window `window`, which came back.
pub fn forget_picture(window: isize) {
    if let Some(was) = were().iter_mut().find(|was| was.window == window) {
        was.picture = None;
    }
}

/// Lets go of what is known of windows that are gone.
pub fn forget_closed() {
    // SAFETY: a lookup on a window that may be gone, which is the question.
    were().retain(|was| unsafe { IsWindow(Some(HWND(was.window as *mut _))) }.as_bool());
}

/// Lets go of every picture: no dock is shown any more.
pub fn forget_pictures() {
    for was in were().iter_mut() {
        was.picture = None;
    }
}

/// Whether the picture is one of a window at `place`, give or take borders
/// nobody sees.
fn fits(place: &RECT, picture: (i32, i32)) -> bool {
    let borders = 0..=40;
    borders.contains(&(place.right - place.left - picture.0))
        && borders.contains(&(place.bottom - place.top - picture.1))
}

fn is_as_large([_, _, w, h]: Place, picture: (i32, i32)) -> bool {
    (w - picture.0 as f32).abs() < 1.0 && (h - picture.1 as f32).abs() < 1.0
}

/// Waits until the screen has taken what was drawn.
fn next_frame() {
    // SAFETY: no arguments; it only waits.
    if unsafe { DwmFlush() }.is_err() {
        std::thread::sleep(Duration::from_millis(15));
    }
}

/// The pixels of a window, packed: a full screen is 8 MB otherwise.
struct Picture {
    size: (i32, i32),
    packed: Vec<u8>,
}

impl Picture {
    fn unpacked(&self) -> Option<Bitmap> {
        let mut bitmap = Bitmap::new(self.size.0, self.size.1)?;
        let mut tool = DECOMPRESSOR_HANDLE::default();
        let pixels = bitmap.pixels();
        // SAFETY: both buffers live through the call with their lengths, and
        // the tool is closed after it.
        let done = unsafe {
            CreateDecompressor(COMPRESS_ALGORITHM_XPRESS_HUFF, None, &mut tool).ok()?;
            let done = Decompress(
                tool,
                Some(self.packed.as_ptr().cast()),
                self.packed.len(),
                Some(pixels.as_mut_ptr().cast()),
                pixels.len(),
                None,
            );
            let _ = CloseDecompressor(tool);
            done
        };
        done.is_ok().then_some(bitmap)
    }
}

/// Pixels in memory that can be drawn in and shown.
struct Bitmap {
    dc: HDC,
    bitmap: HBITMAP,
    before: HGDIOBJ,
    bits: *mut u8,
    size: (i32, i32),
}

impl Bitmap {
    fn new(w: i32, h: i32) -> Option<Self> {
        if w <= 0 || h <= 0 {
            return None;
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        // SAFETY: `info` describes the bitmap and lives through the call; what
        // is made is deleted in `drop`.
        unsafe {
            let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
            let dc = CreateCompatibleDC(None);
            let before = SelectObject(dc, bitmap.into());
            Some(Self {
                dc,
                bitmap,
                before,
                bits: bits.cast(),
                size: (w, h),
            })
        }
    }

    fn pixels(&mut self) -> &mut [u8] {
        let len = self.size.0 as usize * self.size.1 as usize * 4;
        // SAFETY: the section has that many bytes for as long as it lives, and
        // Windows is done drawing in it once told to be.
        unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts_mut(self.bits, len)
        }
    }

    /// What the screen shows at `at`.
    fn of_screen(at: &RECT) -> Option<Self> {
        let bitmap = Self::new(at.right - at.left, at.bottom - at.top)?;
        let (w, h) = bitmap.size;
        // SAFETY: the screen's context is given back.
        unsafe {
            let screen = GetDC(None);
            let copied = BitBlt(
                bitmap.dc,
                0,
                0,
                w,
                h,
                Some(screen),
                at.left,
                at.top,
                SRCCOPY,
            );
            ReleaseDC(None, screen);
            copied.ok()?;
        }
        Some(bitmap)
    }

    /// What the window `hwnd` shows, without what lies over it and without the
    /// border nobody sees. `None` if its app doesn't answer or shows nothing.
    fn of_window(hwnd: HWND, unseen: Unseen, (w, h): (i32, i32)) -> Option<Self> {
        let whole = Self::new(w + unseen.0, h + unseen.1)?;
        // SAFETY: the app is asked first, for a moment only, whether it takes
        // messages, then draws in a context of ours.
        unsafe {
            let answers = SendMessageTimeoutW(
                hwnd,
                WM_NULL,
                WPARAM(0),
                LPARAM(0),
                SMTO_ABORTIFHUNG,
                ANSWERS,
                None,
            );
            if answers.0 == 0 {
                return None;
            }
            PrintWindow(hwnd, whole.dc, PRINT_WINDOW_FLAGS(PW_RENDERFULLCONTENT))
                .ok()
                .ok()?;
        }
        let mut seen = Self::new(w, h)?;
        // SAFETY: both contexts are ours.
        unsafe {
            BitBlt(
                seen.dc,
                0,
                0,
                w,
                h,
                Some(whole.dc),
                unseen.0,
                unseen.1,
                SRCCOPY,
            )
        }
        .ok()?;
        // Protected video, for one, is not drawn: the live picture is better.
        let (pixels, _) = seen.pixels().as_chunks::<4>();
        let blank = pixels
            .iter()
            .step_by(97)
            .all(|pixel| pixel[..3] == [0, 0, 0]);
        (!blank).then_some(seen)
    }

    fn packed(mut self) -> Option<Picture> {
        let size = self.size;
        let pixels = self.pixels();
        // What hardly packs, or is tiny, comes out a little larger.
        let mut packed = vec![0; pixels.len() + 4096];
        let mut tool = COMPRESSOR_HANDLE::default();
        let mut len = 0;
        // SAFETY: both buffers live through the call with their lengths, and
        // the tool is closed after it.
        let done = unsafe {
            CreateCompressor(COMPRESS_ALGORITHM_XPRESS_HUFF, None, &mut tool).ok()?;
            let done = Compress(
                tool,
                Some(pixels.as_ptr().cast()),
                pixels.len(),
                Some(packed.as_mut_ptr().cast()),
                packed.len(),
                &mut len,
            );
            let _ = CloseCompressor(tool);
            done
        };
        done.ok()?;
        packed.truncate(len);
        packed.shrink_to_fit();
        Some(Picture { size, packed })
    }
}

impl Drop for Bitmap {
    fn drop(&mut self) {
        // SAFETY: made in `new`, and nothing else holds them.
        unsafe {
            SelectObject(self.dc, self.before);
            let _ = DeleteDC(self.dc);
            let _ = DeleteObject(self.bitmap.into());
        }
    }
}

/// A still picture in a window of its own, until it is dropped.
struct Copy(HWND);

impl Copy {
    /// What the screen shows at a place, over everything.
    fn of(place: Place) -> Option<Self> {
        let at = rect(place, (1.0, 1.0), (0, 0));
        Self::show(&Bitmap::of_screen(&at)?, at.left, at.top)
    }

    fn show(picture: &Bitmap, x: i32, y: i32) -> Option<Self> {
        let size = SIZE {
            cx: picture.size.0,
            cy: picture.size.1,
        };
        let at = RECT {
            left: x,
            top: y,
            right: x + size.cx,
            bottom: y + size.cy,
        };
        let copy = Self(window(WS_EX_LAYERED | WS_EX_TRANSPARENT, &at)?);
        // SAFETY: our own window takes what the bitmap holds, and is shown
        // without getting the focus.
        unsafe {
            UpdateLayeredWindow(
                copy.0,
                None,
                None,
                Some(&size),
                Some(picture.dc),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&solid(255)),
                ULW_ALPHA,
            )
            .ok()?;
            let _ = ShowWindow(copy.0, SW_SHOWNOACTIVATE);
        }
        next_frame();
        Some(copy)
    }

    fn fade(self) {
        let began = Instant::now();
        while began.elapsed() < FADES {
            let left = 1.0 - began.elapsed().as_secs_f32() / FADES.as_secs_f32();
            let blend = solid((left.clamp(0.0, 1.0) * 255.0) as u8);
            // SAFETY: only how solid our own window is changes.
            let _ = unsafe {
                UpdateLayeredWindow(
                    self.0,
                    None,
                    None,
                    None,
                    None,
                    None,
                    COLORREF(0),
                    Some(&blend),
                    ULW_ALPHA,
                )
            };
            next_frame();
        }
    }
}

impl Drop for Copy {
    fn drop(&mut self) {
        // SAFETY: our own window, on the thread that made it.
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

/// The whole window as solid as `alpha`; what a screen gives has no alpha of
/// its own.
fn solid(alpha: u8) -> BLENDFUNCTION {
    BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        SourceConstantAlpha: alpha,
        ..Default::default()
    }
}

/// Windows' own animation of a window is off until this is dropped.
struct Still(HWND);

impl Still {
    fn new(hwnd: HWND) -> Option<Self> {
        set_still(hwnd, true).then_some(Self(hwnd))
    }
}

impl Drop for Still {
    fn drop(&mut self) {
        set_still(self.0, false);
    }
}

fn set_still(hwnd: HWND, still: bool) -> bool {
    let value = i32::from(still);
    // SAFETY: the BOOL this attribute takes, with its size.
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_TRANSITIONS_FORCEDISABLED,
            (&raw const value).cast(),
            size_of::<i32>() as u32,
        )
    }
    .is_ok()
}

/// Two clear windows over every other, one of them seen: the pieces are put
/// in place one after the other in the other one, which then takes over. Moved
/// where they are seen, some are a frame behind and leave gaps.
struct Stage {
    over: [HWND; 2],
    /// Which of the two is seen.
    front: usize,
    /// Its left and top edge on the screen.
    from: (i32, i32),
    /// What the pieces show.
    source: HWND,
    /// The app window's place, and its picture's size.
    window: Place,
    picture: (i32, i32),
    unseen: Unseen,
    thumbnails: [Vec<isize>; 2],
    /// The line's window, once there is a line.
    line: Option<HWND>,
    colour: [u8; 3],
}

impl Stage {
    fn new(app: HWND, small: bool, colour: [u8; 3]) -> Option<Self> {
        let place = place_of(app, small)?;
        let screen = monitor(&place)?.rcMonitor;
        let clear = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOREDIRECTIONBITMAP;
        let first = window(clear, &screen)?;
        let mut stage = Self {
            over: [first, HWND::default()],
            front: 0,
            from: (screen.left, screen.top),
            source: app,
            window: Place::default(),
            picture: (0, 0),
            unseen: (0, 0),
            thumbnails: [Vec::new(), Vec::new()],
            line: None,
            colour,
        };
        stage.over[1] = window(clear, &screen)?;
        stage.grow(0, 1);
        // SAFETY: a thumbnail of our own.
        let size = unsafe { DwmQueryThumbnailSourceSize(*stage.thumbnails[0].first()?) }.ok()?;
        stage.picture = (size.cx, size.cy);
        stage.window = pictured(&place, stage.picture)?;
        stage.unseen = unseen(app, small, &place, stage.window);
        if let Some((was, unseen)) = remembered(app.0 as isize)
            && small
            && is_as_large(was, stage.picture)
        {
            stage.unseen = unseen;
            // Windows says where a snapped window was before that, not where
            // it comes back to.
            if !fits(&place, stage.picture) {
                stage.window = was;
            }
        }
        for over in stage.over {
            cloak(over, over != stage.over[stage.front]);
            // SAFETY: shows our own window without giving it the focus.
            unsafe {
                SetLayeredWindowAttributes(over, COLORREF(0), 255, LWA_ALPHA).ok()?;
                let _ = ShowWindow(over, SW_SHOWNOACTIVATE);
            }
        }
        Some(stage)
    }

    /// Shows what the window `source` does, as large as the app's window is
    /// seen, in place of that.
    fn show_instead(&mut self, source: HWND) {
        for thumbnail in self.thumbnails.iter_mut().flat_map(|all| all.drain(..)) {
            // SAFETY: a thumbnail of our own.
            let _ = unsafe { DwmUnregisterThumbnail(thumbnail) };
        }
        self.source = source;
        self.unseen = (0, 0);
    }

    /// The window `on` has at least `n` thumbnails, if Windows gives them.
    fn grow(&mut self, on: usize, n: usize) {
        while self.thumbnails[on].len() < n {
            // SAFETY: our own window, and one that may be gone, which fails.
            match unsafe { DwmRegisterThumbnail(self.over[on], self.source) } {
                Ok(thumbnail) => self.thumbnails[on].push(thumbnail),
                Err(_) => break,
            }
        }
    }

    /// Draws one frame and waits for the screen to take it.
    fn draw(&mut self, seen: &Seen) {
        let back = 1 - self.front;
        self.grow(back, seen.pieces.len());
        let picture = (self.picture.0 as f32, self.picture.1 as f32);
        let corner = (-self.unseen.0, -self.unseen.1);
        for (n, thumbnail) in self.thumbnails[back].iter().enumerate() {
            let mut shown = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_VISIBLE,
                ..Default::default()
            };
            if let Some(piece) = seen.pieces.get(n) {
                let to = rect(piece.at, (1.0, 1.0), self.from);
                let visible = to.right > to.left && to.bottom > to.top && piece.alpha > 0.0;
                if visible {
                    shown.dwFlags |= DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_OPACITY;
                    shown.rcDestination = to;
                    shown.rcSource = at_least_a_pixel(rect(piece.part, picture, corner));
                    shown.opacity = (piece.alpha.clamp(0.0, 1.0) * 255.0) as u8;
                    shown.fVisible = true.into();
                }
            }
            // SAFETY: our own thumbnail. One of a window just closed fails.
            let _ = unsafe { DwmUpdateThumbnailProperties(*thumbnail, &shown) };
        }
        cloak(self.over[back], false);
        cloak(self.over[self.front], true);
        self.front = back;
        if let Some(line) = seen.line {
            self.draw_line(&rect(line, (1.0, 1.0), (0, 0)));
        }
        let mut msg = MSG::default();
        // SAFETY: this thread's own messages.
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&msg);
            }
        }
        next_frame();
    }

    fn draw_line(&mut self, at: &RECT) {
        if self.line.is_none() {
            self.line = window(WS_EX_LAYERED | WS_EX_TRANSPARENT, at);
            if let Some(line) = self.line {
                let [r, g, b] = self.colour.map(isize::from);
                // SAFETY: our own window, which keeps its colour itself.
                unsafe {
                    SetWindowLongPtrW(line, GWLP_USERDATA, r | g << 8 | b << 16);
                    let _ = SetLayeredWindowAttributes(line, COLORREF(0), 255, LWA_ALPHA);
                }
            }
        }
        let Some(line) = self.line else {
            return;
        };
        let (wide, high) = (at.right - at.left, at.bottom - at.top);
        // SAFETY: moves and shows our own window.
        let _ = unsafe {
            SetWindowPos(
                line,
                Some(HWND_TOPMOST),
                at.left,
                at.top,
                wide.max(1),
                high.max(1),
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
        };
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        // SAFETY: our own thumbnails and windows, on the thread that made
        // them.
        unsafe {
            for thumbnail in self.thumbnails.iter().flatten() {
                let _ = DwmUnregisterThumbnail(*thumbnail);
            }
            for window in self.over.into_iter().chain(self.line) {
                let _ = DestroyWindow(window);
            }
        }
    }
}

/// Whether the screen leaves out our own window `hwnd`, which is drawn in all
/// the same.
fn cloak(hwnd: HWND, out: bool) {
    let value = i32::from(out);
    // SAFETY: the BOOL this attribute takes, with its size.
    let _ = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_CLOAK,
            (&raw const value).cast(),
            size_of::<i32>() as u32,
        )
    };
}

/// One of this module's windows at `at`, not shown yet.
fn window(style: WINDOW_EX_STYLE, at: &RECT) -> Option<HWND> {
    static CLASS_MADE: Once = Once::new();
    // SAFETY: the class's name and procedure are static; the window belongs
    // to this thread, which destroys it.
    unsafe {
        let module = GetModuleHandleW(None).ok()?;
        CLASS_MADE.call_once(|| {
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(procedure),
                hInstance: module.into(),
                lpszClassName: CLASS,
                ..Default::default()
            });
        });
        CreateWindowExW(
            style | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            CLASS,
            w!("Zenith Desklet window effect"),
            WS_POPUP,
            at.left,
            at.top,
            at.right - at.left,
            at.bottom - at.top,
            None,
            None,
            Some(module.into()),
            None,
        )
        .ok()
    }
}

extern "system" fn procedure(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: called by Windows for a window of this module; the brush is
    // deleted once the background is filled with it.
    unsafe {
        if msg != WM_ERASEBKGND {
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        let mut all = RECT::default();
        let _ = GetClientRect(hwnd, &mut all);
        let brush = CreateSolidBrush(COLORREF(GetWindowLongPtrW(hwnd, GWLP_USERDATA) as u32));
        FillRect(HDC(wp.0 as *mut _), &all, brush);
        let _ = DeleteObject(brush.into());
        LRESULT(1)
    }
}

fn monitor(near: &RECT) -> Option<MONITORINFO> {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: lookups; `info` has its size and lives through the call.
    unsafe { GetMonitorInfoW(MonitorFromRect(near, MONITOR_DEFAULTTONEAREST), &mut info) }
        .as_bool()
        .then_some(info)
}

/// Where the window is, or where it will be once it is no longer `small`.
fn place_of(hwnd: HWND, small: bool) -> Option<RECT> {
    let mut at = RECT::default();
    if !small {
        // SAFETY: the RECT this attribute gives, with its size.
        unsafe {
            DwmGetWindowAttribute(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                (&raw mut at).cast(),
                size_of::<RECT>() as u32,
            )
        }
        .ok()?;
        return Some(at);
    }
    let mut placed = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    // SAFETY: a lookup; `placed` has its size and lives through the call.
    unsafe { GetWindowPlacement(hwnd, &mut placed) }.ok()?;
    let normal = placed.rcNormalPosition;
    let info = monitor(&normal)?;
    let work = info.rcWork;
    if placed.flags.contains(WPF_RESTORETOMAXIMIZED) {
        return Some(work);
    }
    // It counts from the work area, not from the monitor.
    let by = (
        work.left - info.rcMonitor.left,
        work.top - info.rcMonitor.top,
    );
    Some(RECT {
        left: normal.left + by.0,
        top: normal.top + by.1,
        right: normal.right + by.0,
        bottom: normal.bottom + by.1,
    })
}

/// The border of `hwnd` nobody sees, `seen` being what is seen of it at
/// `place`.
fn unseen(hwnd: HWND, small: bool, place: &RECT, seen: Place) -> Unseen {
    let mut whole = RECT::default();
    let mut placed = WINDOWPLACEMENT {
        length: size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    // SAFETY: lookups on a window that may be gone, which then only fail.
    unsafe {
        if !small {
            return match GetWindowRect(hwnd, &mut whole) {
                Ok(()) => (place.left - whole.left, place.top - whole.top),
                Err(_) => (0, 0),
            };
        }
        let _ = GetWindowPlacement(hwnd, &mut placed);
        if !placed.flags.contains(WPF_RESTORETOMAXIMIZED) {
            return (seen[0] as i32 - place.left, 0);
        }
        // Maximised, its frame is outside the screen.
        if GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & WS_THICKFRAME.0 == 0 {
            return (0, 0);
        }
        let dpi = GetDpiForWindow(hwnd);
        let padded = GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
        (
            GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi) + padded,
            GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + padded,
        )
    }
}

/// Where in the window at `place` its picture is, which leaves out borders
/// nobody sees. `None` for the small stand-in Windows has for a window that
/// was never drawn.
fn pictured(place: &RECT, picture: (i32, i32)) -> Option<Place> {
    let (wide, high) = (place.right - place.left, place.bottom - place.top);
    if wide <= 0 || high <= 0 || picture.0 <= 0 || picture.1 <= 0 {
        return None;
    }
    let is = |n: i32| n as f32;
    let shape = (is(picture.0) / is(picture.1)) / (is(wide) / is(high));
    // A window that does not know of scaling has a smaller picture.
    if !(0.85..1.18).contains(&shape) || picture.0 * 4 < wide {
        return None;
    }
    let (w, h) = if fits(place, picture) {
        picture
    } else {
        (wide, high)
    };
    let x = is(place.left) + is(wide - w) / 2.0;
    Some([x, is(place.top), is(w), is(h)])
}

/// `place` in whole pixels, `scale` times as large and seen from `from`.
/// Two that touch still do.
fn rect([x, y, w, h]: Place, scale: (f32, f32), from: (i32, i32)) -> RECT {
    RECT {
        left: (x * scale.0).round() as i32 - from.0,
        top: (y * scale.1).round() as i32 - from.1,
        right: ((x + w) * scale.0).round() as i32 - from.0,
        bottom: ((y + h) * scale.1).round() as i32 - from.1,
    }
}

/// A part of a picture less than a pixel wide or high shows nothing.
fn at_least_a_pixel(mut part: RECT) -> RECT {
    part.right = part.right.max(part.left + 1);
    part.bottom = part.bottom.max(part.top + 1);
    part
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLACE: RECT = RECT {
        left: 100,
        top: 50,
        right: 1000,
        bottom: 750,
    };

    #[test]
    fn a_small_picture_has_the_shape_and_colours_of_the_window() {
        // 40 x 20, the left half red and the right blue, as Windows has them.
        let row = [[0u8, 0, 200, 0]; 20]
            .into_iter()
            .chain([[200, 0, 0, 0]; 20]);
        let pixels: Vec<u8> = row.cycle().take(800).flatten().collect();
        let small = shrunk(&pixels, (40, 20), (10, 10));
        assert_eq!((small.width, small.height), (10, 5));
        assert_eq!(small.rgba.len(), 200);
        assert_eq!(small.rgba[..4], [200, 0, 0, 255]);
        assert_eq!(small.rgba[36..40], [0, 0, 200, 255]);
        // One that fits stays as large as it is.
        let same = shrunk(&pixels, (40, 20), (400, 400));
        assert_eq!((same.width, same.height), (40, 20));
    }

    #[test]
    fn a_window_that_is_gone_has_no_picture() {
        assert!(small_picture(0, (100, 100)).is_none());
    }

    #[test]
    fn a_picture_leaves_out_the_borders_nobody_sees() {
        let seen = pictured(&PLACE, (886, 693));
        assert_eq!(seen, Some([107.0, 50.0, 886.0, 693.0]));
        assert_eq!(
            pictured(&PLACE, (900, 700)),
            Some([100.0, 50.0, 900.0, 700.0])
        );
        // Scaled up by Windows: the whole of it.
        assert_eq!(
            pictured(&PLACE, (450, 350)),
            Some([100.0, 50.0, 900.0, 700.0])
        );
    }

    #[test]
    fn a_window_at_its_normal_size_has_its_border_beside_it() {
        let seen = pictured(&PLACE, (886, 693)).unwrap();
        assert_eq!(unseen(HWND::default(), true, &PLACE, seen), (7, 0));
        let bare = pictured(&PLACE, (900, 700)).unwrap();
        assert_eq!(unseen(HWND::default(), true, &PLACE, bare), (0, 0));
    }

    #[test]
    fn a_window_that_was_never_drawn_has_no_picture() {
        assert_eq!(pictured(&PLACE, (200, 103)), None);
        let wide = RECT {
            right: 1500,
            ..PLACE
        };
        assert_eq!(pictured(&wide, (200, 103)), None);
        assert_eq!(pictured(&PLACE, (0, 0)), None);
        assert_eq!(pictured(&RECT::default(), (200, 103)), None);
    }

    #[test]
    fn a_window_minimised_here_is_remembered_with_its_last_place() {
        let half = [0.0, 0.0, 960.0, 984.0];
        assert_eq!(remembered(-7), None);
        remember(-7, [1.0, 2.0, 3.0, 4.0], (0, 0));
        remember(-7, half, (7, 0));
        assert_eq!(remembered(-7), Some((half, (7, 0))));
        // Snapped to half the screen: not where its placement says.
        assert!(!fits(&PLACE, (960, 984)) && is_as_large(half, (960, 984)));
        assert!(fits(&PLACE, (886, 693)));
        keep_picture(-7, Bitmap::new(4, 3).unwrap().packed().unwrap());
        assert!(take_picture(-7, (4, 4)).is_none(), "of another size");
        keep_picture(-7, Bitmap::new(4, 3).unwrap().packed().unwrap());
        assert!(take_picture(-7, (4, 3)).is_some());
        assert!(take_picture(-7, (4, 3)).is_none(), "kept once only");
        keep_picture(-7, Bitmap::new(4, 3).unwrap().packed().unwrap());
        for other in 0..PICTURES as isize {
            remember(-50 - other, half, (0, 0));
            keep_picture(-50 - other, Bitmap::new(4, 3).unwrap().packed().unwrap());
        }
        assert!(take_picture(-7, (4, 3)).is_none(), "too many since");
        forget_picture(-50);
        assert!(take_picture(-50, (4, 3)).is_none());
        forget_pictures();
        assert!(take_picture(-51, (4, 3)).is_none());
        for other in 0..REMEMBERED as isize {
            remember(-100 - other, half, (0, 0));
        }
        assert_eq!(remembered(-7), None);
        // None of them is a window.
        forget_closed();
        assert_eq!(remembered(-101), None);
    }

    #[test]
    fn a_picture_comes_back_as_it_was_and_is_small_meanwhile() {
        let mut bitmap = Bitmap::new(300, 200).unwrap();
        let shown = |n: usize| (n / 4 / 300 * 3 % 251) as u8;
        for (n, byte) in bitmap.pixels().iter_mut().enumerate() {
            *byte = shown(n);
        }
        let packed = bitmap.packed().unwrap();
        assert!(packed.packed.len() < 300 * 200 * 4 / 8);
        let mut again = packed.unpacked().unwrap();
        assert_eq!(again.size, (300, 200));
        assert!(
            again
                .pixels()
                .iter()
                .enumerate()
                .all(|(n, byte)| *byte == shown(n))
        );
    }

    #[test]
    fn going_in_takes_longer_than_coming_out_but_not_than_settling_too() {
        let length = Duration::from_millis(450);
        assert_eq!(way_time(true, length), length);
        assert!(way_time(false, length) > length);
        assert!(way_time(false, length) < length + HELD + FADES);
    }

    #[test]
    fn pieces_that_touch_still_do_in_whole_pixels() {
        let above = rect([10.4, 0.0, 5.0, 7.5], (1.0, 1.0), (0, 0));
        let below = rect([10.4, 7.5, 5.0, 7.5], (1.0, 1.0), (0, 0));
        assert_eq!(above.bottom, below.top);
        let part = rect([0.0, 0.25, 1.0, 0.25], (800.0, 600.0), (0, 0));
        assert_eq!((part.top, part.right, part.bottom), (150, 800, 300));
        // A picture's parts count from the border nobody sees.
        let part = rect([0.0, 0.25, 1.0, 0.25], (800.0, 600.0), (-7, 0));
        assert_eq!((part.left, part.top, part.right), (7, 150, 807));
    }

    #[test]
    fn a_thin_part_still_shows_a_line_of_the_picture() {
        let thin = rect([0.0, 0.5, 1.0, 0.0005], (800.0, 600.0), (0, 0));
        assert_eq!(thin.top, thin.bottom);
        let part = at_least_a_pixel(thin);
        assert_eq!((part.top, part.bottom, part.right), (300, 301, 800));
    }

    #[test]
    fn a_window_that_is_gone_is_an_error() {
        let cut = AtomicBool::new(false);
        let length = Duration::from_millis(10);
        let gone = show_or_minimise(0, true, length, [0; 3], &cut, |_, _| Seen::default());
        assert!(gone.is_err());
    }
}
