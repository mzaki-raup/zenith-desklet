//! Spike 3 (FEAT-0007, DESIGN §5.2): which z-order keeps a widget "on the
//! desktop": below every app window, visible after Win+D and Win+M, alive
//! after Explorer restarts, and on every virtual desktop.
//!
//! `cargo run --release -p zenith-platform-win --example spike_zorder -- --mode bottom --x 200 --y 200`
//!
//! Modes:
//! - `bottom`: top-level, kept at `HWND_BOTTOM` through `WM_WINDOWPOSCHANGING`.
//! - `owned`: top-level, owned by `Progman`, kept at the bottom the same way.
//! - `progman`: a child of `Progman` (above the desktop icons).
//! - `workerw`: a child of the wallpaper `WorkerW` (behind the icons).
//! - `normal`, `topmost`: for reference.
//! - `--cover`: instead of a widget, a borderless window covering the primary
//!   monitor, standing in for a full-screen app.
//!
//! Every window logs what happens to it to stderr. Drag it with the left
//! button; right-click closes it.

#[path = "spike_common/mod.rs"]
#[allow(dead_code, reason = "this spike parses its own arguments")]
mod spike_common;

use std::cell::RefCell;

use spike_common::{draw_gauge, rgba_to_bgra_premul};
use tiny_skia::Pixmap;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, COLOR_WINDOW,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, HBITMAP,
    HBRUSH, HDC, HGDIOBJ, ReleaseDC, SelectObject,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::{GetVersionExW, OSVERSIONINFOW};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, EnumWindows, FindWindowExW,
    FindWindowW, GWL_STYLE, GWLP_HWNDPARENT, GetMessageW, GetSystemMetrics, GetWindowLongPtrW,
    HTCAPTION, HWND_BOTTOM, HWND_TOPMOST, IDC_ARROW, KillTimer, LoadCursorW, MSG, PostQuitMessage,
    RegisterClassW, RegisterWindowMessageW, SC_MINIMIZE, SM_CXSCREEN, SM_CYSCREEN, SMTO_NORMAL,
    SW_SHOW, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SendMessageTimeoutW, SetParent, SetTimer, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    TranslateMessage, ULW_ALPHA, UpdateLayeredWindow, WINDOWPOS, WM_DESTROY, WM_NCHITTEST,
    WM_NCRBUTTONUP, WM_RBUTTONUP, WM_SHOWWINDOW, WM_SIZE, WM_SYSCOMMAND, WM_TIMER,
    WM_WINDOWPOSCHANGING, WNDCLASSW, WS_CHILD, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_POPUP,
};
use windows::core::{BOOL, Result, w};

const TICK: usize = 1;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    Bottom,
    Owned,
    Progman,
    WorkerW,
    Normal,
    Topmost,
}

struct Args {
    mode: Mode,
    cover: bool,
    x: i32,
    y: i32,
}

fn args() -> Args {
    let mut a = Args {
        mode: Mode::Bottom,
        cover: false,
        x: 200,
        y: 200,
    };
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        match flag.as_str() {
            "--cover" => a.cover = true,
            "--mode" => {
                a.mode = match it.next().as_deref() {
                    Some("bottom") => Mode::Bottom,
                    Some("owned") => Mode::Owned,
                    Some("progman") => Mode::Progman,
                    Some("workerw") => Mode::WorkerW,
                    Some("normal") => Mode::Normal,
                    Some("topmost") => Mode::Topmost,
                    other => panic!("unknown mode {other:?}"),
                }
            }
            "--x" => a.x = it.next().and_then(|v| v.parse().ok()).expect("--x N"),
            "--y" => a.y = it.next().and_then(|v| v.parse().ok()).expect("--y N"),
            other => panic!("unknown spike argument {other}"),
        }
    }
    a
}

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
    mode: Mode,
    surface: Surface,
    pixmap: Pixmap,
    ticks: u64,
    taskbar_created: u32,
    pinned: u64,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

const SIZE_PX: u32 = 180;

/// One line to stderr, stamped with the seconds since the spike started.
fn log(msg: &str) {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let t = START.get_or_init(std::time::Instant::now).elapsed();
    eprintln!("{:8.1}s {msg}", t.as_secs_f64());
}

/// The wallpaper `WorkerW`: a child of `Progman` on Windows 11 24H2 and
/// later, the top-level window after the one holding `SHELLDLL_DefView`
/// before that.
fn wallpaper_workerw(progman: HWND) -> Option<HWND> {
    // SAFETY: window lookups with literal class names.
    unsafe {
        if let Ok(w) = FindWindowExW(Some(progman), None, w!("WorkerW"), None) {
            log("workerw: found as a child of Progman (24H2 layout)");
            return Some(w);
        }
        let mut found = HWND::default();
        extern "system" fn each(top: HWND, out: LPARAM) -> BOOL {
            // SAFETY: `out` points at `found` for the duration of EnumWindows.
            unsafe {
                if FindWindowExW(Some(top), None, w!("SHELLDLL_DefView"), None).is_ok()
                    && let Ok(w) = FindWindowExW(None, Some(top), w!("WorkerW"), None)
                {
                    *(out.0 as *mut HWND) = w;
                }
            }
            true.into()
        }
        let _ = EnumWindows(Some(each), LPARAM((&raw mut found) as isize));
        if found.is_invalid() {
            None
        } else {
            log("workerw: found as a top-level window (pre-24H2 layout)");
            Some(found)
        }
    }
}

/// Asks Explorer to create the wallpaper `WorkerW`, as wallpaper apps do.
/// Only the child modes send it, so the top-level modes see Explorer as the
/// product will.
fn spawn_workerw(progman: HWND) {
    let mut result = 0usize;
    // SAFETY: a message with plain integer arguments to a shell window, with
    // a timeout.
    let r = unsafe {
        SendMessageTimeoutW(
            progman,
            0x052C,
            WPARAM(0xD),
            LPARAM(1),
            SMTO_NORMAL,
            1000,
            Some(&raw mut result),
        )
    };
    log(&format!("0x052C to Progman returned {}", r.0));
}

/// Turns the popup into a child window before it is reparented.
fn make_child(hwnd: HWND) {
    // SAFETY: our own window; swaps WS_POPUP for WS_CHILD.
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        let style = (style & !WS_POPUP.0) | WS_CHILD.0;
        SetWindowLongPtrW(hwnd, GWL_STYLE, style as isize);
    }
    log("style set to WS_CHILD");
}

/// The version Windows reports to this exe: 6.2 means the manifest was not
/// loaded, 10.0 means it was.
fn log_reported_version() {
    let mut info = OSVERSIONINFOW {
        dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    // SAFETY: a correctly sized OSVERSIONINFOW.
    #[allow(deprecated, reason = "the manifest-dependent answer is the point")]
    let ok = unsafe { GetVersionExW(&mut info) }.is_ok();
    log(&format!(
        "GetVersionExW ok={ok}: {}.{} build {}",
        info.dwMajorVersion, info.dwMinorVersion, info.dwBuildNumber
    ));
}

fn present(hwnd: HWND, state: &mut State) {
    draw_gauge(&mut state.pixmap, state.ticks);
    let len = (SIZE_PX * SIZE_PX * 4) as usize;
    // SAFETY: the DIB section holds exactly SIZE_PX² 32-bit pixels.
    let dst = unsafe { std::slice::from_raw_parts_mut(state.surface.bits, len) };
    rgba_to_bgra_premul(state.pixmap.data(), dst);
    // SAFETY: Win32 calls on this thread's window and DCs. No destination
    // point: the window keeps its position, which for a child window is in
    // its parent's coordinates.
    unsafe {
        let screen = GetDC(None);
        let sz = SIZE {
            cx: SIZE_PX as i32,
            cy: SIZE_PX as i32,
        };
        let src = POINT::default();
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        if let Err(e) = UpdateLayeredWindow(
            hwnd,
            Some(screen),
            None,
            Some(&sz),
            Some(state.surface.dc),
            Some(&src),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        ) && state.ticks <= 1
        {
            log(&format!("UpdateLayeredWindow failed: {e}"));
        }
        ReleaseDC(None, screen);
    }
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let mode = STATE.with_borrow(|s| s.as_ref().map(|s| (s.mode, s.taskbar_created)));
    if let Some((mode, tc)) = mode
        && msg == tc
    {
        log("TaskbarCreated: Explorer restarted");
        // SAFETY: our own window; the new Progman is only looked up.
        unsafe {
            if mode == Mode::Owned {
                let progman = FindWindowW(w!("Progman"), None).ok();
                if let Some(p) = progman {
                    SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, p.0 as isize);
                }
                log(&format!(
                    "owner set to the new Progman: {}",
                    progman.is_some()
                ));
            }
            if matches!(mode, Mode::Bottom | Mode::Owned) {
                let _ = SetWindowPos(
                    hwnd,
                    Some(HWND_BOTTOM),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            }
        }
    }
    match msg {
        WM_TIMER => {
            STATE.with_borrow_mut(|s| {
                if let Some(state) = s.as_mut() {
                    state.ticks += 1;
                    present(hwnd, state);
                    if state.ticks % 30 == 0 {
                        log(&format!(
                            "alive, tick {}, z-order kept at the bottom {} times",
                            state.ticks, state.pinned
                        ));
                    }
                }
            });
            LRESULT(0)
        }
        WM_WINDOWPOSCHANGING => {
            STATE.with_borrow_mut(|s| {
                if let Some(state) = s.as_mut()
                    && matches!(state.mode, Mode::Bottom | Mode::Owned)
                {
                    // SAFETY: lParam is a WINDOWPOS for this message.
                    let pos = unsafe { &mut *(lparam.0 as *mut WINDOWPOS) };
                    if !pos.flags.contains(SWP_NOZORDER) && pos.hwndInsertAfter != HWND_BOTTOM {
                        pos.hwndInsertAfter = HWND_BOTTOM;
                        state.pinned += 1;
                    }
                }
            });
            // SAFETY: the default handler, with the WINDOWPOS as adjusted.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_SHOWWINDOW => {
            log(&format!(
                "WM_SHOWWINDOW show={} status={}",
                wparam.0, lparam.0
            ));
            // SAFETY: the default handler.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_SIZE => {
            if wparam.0 == 1 {
                log("WM_SIZE: minimized");
            }
            LRESULT(0)
        }
        WM_SYSCOMMAND if (wparam.0 & 0xFFF0) == SC_MINIMIZE as usize => {
            log("SC_MINIMIZE refused");
            LRESULT(0)
        }
        WM_NCHITTEST => LRESULT(HTCAPTION as isize),
        WM_NCRBUTTONUP | WM_RBUTTONUP => {
            // SAFETY: our own window, from its own thread.
            let _ = unsafe { DestroyWindow(hwnd) };
            LRESULT(0)
        }
        WM_DESTROY => {
            log("WM_DESTROY");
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

extern "system" fn cover_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_NCRBUTTONUP | WM_RBUTTONUP => {
            // SAFETY: our own window, from its own thread.
            let _ = unsafe { DestroyWindow(hwnd) };
            LRESULT(0)
        }
        WM_DESTROY => {
            // SAFETY: end the loop.
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        // SAFETY: the default handler for everything else.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn run_loop() {
    let mut msg = MSG::default();
    // SAFETY: the standard message loop on this thread.
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

fn cover() -> Result<()> {
    // SAFETY: one ordinary window covering the primary monitor.
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(cover_proc),
            hInstance: instance.into(),
            lpszClassName: w!("ZenithSpikeCover"),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hbrBackground: HBRUSH((COLOR_WINDOW.0 + 1) as isize as *mut _),
            ..Default::default()
        };
        RegisterClassW(&class);
        let hwnd = CreateWindowExW(
            Default::default(),
            w!("ZenithSpikeCover"),
            w!("Zenith spike: full-screen app"),
            WS_POPUP,
            0,
            0,
            GetSystemMetrics(SM_CXSCREEN),
            GetSystemMetrics(SM_CYSCREEN),
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        let _ = ShowWindow(hwnd, SW_SHOW);
    }
    run_loop();
    Ok(())
}

fn main() -> Result<()> {
    let a = args();
    // SAFETY: process-wide setting made before any window exists.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    if a.cover {
        return cover();
    }
    log(&format!("mode {:?}", a.mode));
    log_reported_version();
    // SAFETY: this thread's one widget window, created, placed and driven
    // here; the shell windows are only looked up and messaged.
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            lpszClassName: w!("ZenithSpikeZorder"),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        };
        RegisterClassW(&class);
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("ZenithSpikeZorder"),
            w!("Zenith spike: z-order"),
            WS_POPUP,
            a.x,
            a.y,
            SIZE_PX as i32,
            SIZE_PX as i32,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        let progman = FindWindowW(w!("Progman"), None).ok();
        log(&format!("Progman found: {}", progman.is_some()));
        match (a.mode, progman) {
            (Mode::Owned, Some(p)) => {
                SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, p.0 as isize);
                log("owner set to Progman");
            }
            (Mode::Progman, Some(p)) => {
                spawn_workerw(p);
                make_child(hwnd);
                let r = SetParent(hwnd, Some(p));
                log(&format!("SetParent(Progman): {}", r.is_ok()));
            }
            (Mode::WorkerW, Some(p)) => {
                spawn_workerw(p);
                match wallpaper_workerw(p) {
                    Some(ww) => {
                        make_child(hwnd);
                        let r = SetParent(hwnd, Some(ww));
                        log(&format!("SetParent(WorkerW): {}", r.is_ok()));
                    }
                    None => log("no wallpaper WorkerW found"),
                }
            }
            _ => {}
        }
        STATE.with_borrow_mut(|s| {
            *s = Some(State {
                mode: a.mode,
                surface: Surface::new(SIZE_PX),
                pixmap: Pixmap::new(SIZE_PX, SIZE_PX).expect("a non-zero size"),
                ticks: 0,
                taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
                pinned: 0,
            });
        });
        STATE.with_borrow_mut(|s| {
            if let Some(state) = s.as_mut() {
                present(hwnd, state);
            }
        });
        let after = match a.mode {
            Mode::Topmost => Some(HWND_TOPMOST),
            Mode::Bottom | Mode::Owned => Some(HWND_BOTTOM),
            _ => None,
        };
        if let Some(after) = after {
            let _ = SetWindowPos(
                hwnd,
                Some(after),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        SetTimer(Some(hwnd), TICK, 1000, None);
    }
    run_loop();
    Ok(())
}
