//! Spike 2 (FEAT-0006, DESIGN §5.1, §5.2): a DWM backdrop behind a small,
//! captionless, never-activated popup, with the widget drawn over it.
//!
//! `cargo run --release -p zenith-platform-win --example spike_backdrop -- --mode acrylic --x 200 --y 200`
//!
//! Modes: `acrylic` (DWMSBT_TRANSIENTWINDOW), `mica` (DWMSBT_MAINWINDOW),
//! `tabbed` (DWMSBT_TABBEDWINDOW), `accent` (the undocumented
//! `SetWindowCompositionAttribute` acrylic blur that Windows 10 has), `none`.
//! `--activate` creates the window activatable and brings it to the front, to
//! compare the active look; otherwise it never takes focus. `--framed` gives
//! the window a caption and sizing frame and then removes them with
//! `WM_NCCALCSIZE`, the usual custom-frame trick; `--no-tool` drops
//! `WS_EX_TOOLWINDOW`.
//! Drag it with the left button; right-click closes it.

#[path = "spike_common/mod.rs"]
#[allow(dead_code, reason = "this spike parses its own arguments")]
mod spike_common;

use std::cell::RefCell;
use std::ffi::c_void;

use spike_common::{draw_gauge, rgba_to_bgra_premul};
use tiny_skia::Pixmap;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWM_SYSTEMBACKDROP_TYPE, DWMSBT_MAINWINDOW, DWMSBT_NONE, DWMSBT_TABBEDWINDOW,
    DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmExtendFrameIntoClientArea,
    DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, EndPaint, InvalidateRect, PAINTSTRUCT, SRCCOPY,
    SelectObject,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, HTCAPTION,
    IDC_ARROW, KillTimer, LoadCursorW, MSG, PostQuitMessage, RegisterClassW, SW_SHOW,
    SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, SetForegroundWindow, SetTimer,
    SetWindowPos, ShowWindow, TranslateMessage, WINDOW_EX_STYLE, WM_DESTROY, WM_ERASEBKGND,
    WM_NCCALCSIZE, WM_NCHITTEST, WM_NCRBUTTONUP, WM_PAINT, WM_RBUTTONUP, WM_TIMER, WNDCLASSW,
    WS_CAPTION, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP, WS_THICKFRAME,
};
use windows::core::{BOOL, Result, s, w};

const TICK: usize = 1;

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Acrylic,
    Mica,
    Tabbed,
    Accent,
    None,
}

struct Args {
    mode: Mode,
    activate: bool,
    framed: bool,
    tool: bool,
    x: i32,
    y: i32,
}

fn args() -> Args {
    let mut a = Args {
        mode: Mode::Acrylic,
        activate: false,
        framed: false,
        tool: true,
        x: 200,
        y: 200,
    };
    let mut it = std::env::args().skip(1);
    while let Some(flag) = it.next() {
        match flag.as_str() {
            "--activate" => a.activate = true,
            "--framed" => a.framed = true,
            "--no-tool" => a.tool = false,
            "--mode" => {
                a.mode = match it.next().as_deref() {
                    Some("acrylic") => Mode::Acrylic,
                    Some("mica") => Mode::Mica,
                    Some("tabbed") => Mode::Tabbed,
                    Some("accent") => Mode::Accent,
                    Some("none") => Mode::None,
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

struct State {
    pixmap: Pixmap,
    staging: Vec<u8>,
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

/// The undocumented accent API Windows 10 1803+ uses for acrylic blur. Its
/// shape is widely reproduced; it is tried only to record whether it works.
#[repr(C)]
struct AccentPolicy {
    state: u32,
    flags: u32,
    gradient: u32,
    animation: u32,
}

#[repr(C)]
struct CompositionData {
    attribute: u32,
    data: *mut c_void,
    size: usize,
}

fn set_accent(hwnd: HWND) -> bool {
    const ACCENT_ENABLE_ACRYLICBLURBEHIND: u32 = 4;
    const WCA_ACCENT_POLICY: u32 = 19;
    type SetWca = unsafe extern "system" fn(HWND, *mut CompositionData) -> BOOL;
    let mut policy = AccentPolicy {
        state: ACCENT_ENABLE_ACRYLICBLURBEHIND,
        flags: 2,
        gradient: 0x4020_1810, // AABBGGRR tint
        animation: 0,
    };
    let mut data = CompositionData {
        attribute: WCA_ACCENT_POLICY,
        data: (&raw mut policy).cast(),
        size: size_of::<AccentPolicy>(),
    };
    // SAFETY: user32 is loaded in every GUI process; the function, if
    // present, takes the window and a pointer to `data`, which outlives the
    // call.
    unsafe {
        let Ok(user32) = GetModuleHandleW(w!("user32.dll")) else {
            return false;
        };
        let Some(f) = GetProcAddress(user32, s!("SetWindowCompositionAttribute")) else {
            return false;
        };
        let f: SetWca = std::mem::transmute(f);
        f(hwnd, &mut data).as_bool()
    }
}

fn apply_backdrop(hwnd: HWND, mode: Mode) {
    let dark: BOOL = true.into();
    let round = DWMWCP_ROUND;
    let margins = MARGINS {
        cxLeftWidth: -1,
        cxRightWidth: -1,
        cyTopHeight: -1,
        cyBottomHeight: -1,
    };
    // SAFETY: documented DWM attributes on our own window, each with a
    // pointer to a local of the documented size.
    unsafe {
        let r = DwmExtendFrameIntoClientArea(hwnd, &margins);
        eprintln!("DwmExtendFrameIntoClientArea: {r:?}");
        let r = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&raw const dark).cast(),
            size_of::<BOOL>() as u32,
        );
        eprintln!("dark mode: {r:?}");
        let r = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&raw const round).cast(),
            size_of_val(&round) as u32,
        );
        eprintln!("round corners: {r:?}");
        let backdrop: DWM_SYSTEMBACKDROP_TYPE = match mode {
            Mode::Acrylic => DWMSBT_TRANSIENTWINDOW,
            Mode::Mica => DWMSBT_MAINWINDOW,
            Mode::Tabbed => DWMSBT_TABBEDWINDOW,
            Mode::Accent | Mode::None => DWMSBT_NONE,
        };
        let r = DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            (&raw const backdrop).cast(),
            size_of_val(&backdrop) as u32,
        );
        eprintln!("system backdrop {}: {r:?}", backdrop.0);
    }
    if mode == Mode::Accent {
        eprintln!("accent: {}", set_accent(hwnd));
    }
}

fn paint(hwnd: HWND) {
    STATE.with_borrow_mut(|s| {
        let Some(state) = s.as_mut() else { return };
        let size = state.pixmap.width();
        draw_gauge(&mut state.pixmap, state.ticks);
        rgba_to_bgra_premul(state.pixmap.data(), &mut state.staging);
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
        let mut ps = PAINTSTRUCT::default();
        // SAFETY: a paint cycle on our own window; the DIB section receives
        // exactly size×size×4 bytes from `staging` and is freed before
        // EndPaint.
        unsafe {
            let hdc = BeginPaint(hwnd, &mut ps);
            let mem = CreateCompatibleDC(Some(hdc));
            let mut bits = std::ptr::null_mut();
            if let Ok(dib) = CreateDIBSection(Some(mem), &info, DIB_RGB_COLORS, &mut bits, None, 0)
            {
                std::ptr::copy_nonoverlapping(
                    state.staging.as_ptr(),
                    bits.cast::<u8>(),
                    state.staging.len(),
                );
                let old = SelectObject(mem, dib.into());
                let _ = BitBlt(
                    hdc,
                    0,
                    0,
                    size as i32,
                    size as i32,
                    Some(mem),
                    0,
                    0,
                    SRCCOPY,
                );
                SelectObject(mem, old);
                let _ = DeleteObject(dib.into());
            }
            let _ = DeleteDC(mem);
            let _ = EndPaint(hwnd, &ps);
        }
    });
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        // Framed variant: the whole window is client area, no visible frame.
        WM_NCCALCSIZE if wparam.0 != 0 => LRESULT(0),
        WM_PAINT => {
            paint(hwnd);
            LRESULT(0)
        }
        // The backdrop shows wherever nothing opaque is painted.
        WM_ERASEBKGND => LRESULT(1),
        WM_TIMER => {
            STATE.with_borrow_mut(|s| {
                if let Some(state) = s.as_mut() {
                    state.ticks += 1;
                }
            });
            // SAFETY: our own window.
            let _ = unsafe { InvalidateRect(Some(hwnd), None, false) };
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
    let a = args();
    let mut ex = WINDOW_EX_STYLE(0);
    if a.tool {
        ex |= WS_EX_TOOLWINDOW;
    }
    if !a.activate {
        ex |= WS_EX_NOACTIVATE;
    }
    let style = if a.framed {
        WS_POPUP | WS_CAPTION | WS_THICKFRAME
    } else {
        WS_POPUP
    };
    // SAFETY: process-wide setting made before any window exists; the
    // remaining calls create and drive this thread's one window.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = GetModuleHandleW(None)?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            lpszClassName: w!("ZenithSpikeBackdrop"),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        };
        RegisterClassW(&class);
        let hwnd = CreateWindowExW(
            ex,
            w!("ZenithSpikeBackdrop"),
            w!("Zenith spike: backdrop"),
            style,
            a.x,
            a.y,
            180,
            180,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        let size = size_for(hwnd);
        SetWindowPos(
            hwnd,
            None,
            0,
            0,
            size as i32,
            size as i32,
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
        )?;
        STATE.with_borrow_mut(|s| {
            *s = Some(State {
                pixmap: Pixmap::new(size, size).expect("a non-zero size"),
                staging: vec![0; (size * size * 4) as usize],
                ticks: 0,
            });
        });
        apply_backdrop(hwnd, a.mode);
        if a.activate {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
        } else {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        SetTimer(Some(hwnd), TICK, 1000, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}
