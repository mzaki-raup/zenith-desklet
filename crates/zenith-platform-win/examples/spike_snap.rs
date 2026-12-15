//! Drag snapping (FEAT-0013, DESIGN §5.3): three widgets in one process, as
//! in the host; each drag goes through `zenith_core::snap` in `WM_MOVING`.
//!
//! `cargo run --release -p zenith-platform-win --example spike_snap -- --edge-gap 0`
//!
//! Flags: `--no-grid`, `--no-edges`, `--no-widgets` (all three = freeform),
//! `--grid N`, `--edge-gap N`, `--widget-gap N`, `--threshold N` (DIPs);
//! `--topmost` keeps the widgets above other windows, for testing over an app.
//! Hold Alt while dragging for a freeform drag. Right-click closes a widget;
//! the spike ends when the last one closes. Every snap is logged to stderr.

#[path = "spike_common/mod.rs"]
#[allow(dead_code, reason = "this spike parses its own arguments")]
mod spike_common;

use std::cell::RefCell;

use spike_common::{draw_gauge, rgba_to_bgra_premul};
use tiny_skia::Pixmap;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC,
    GetMonitorInfoW, HDC, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromRect, ReleaseDC,
    SelectObject,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_MENU};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, GetWindowRect,
    HTCAPTION, IDC_ARROW, LoadCursorW, MSG, PostQuitMessage, RegisterClassW, SW_SHOWNOACTIVATE,
    ShowWindow, TranslateMessage, ULW_ALPHA, UpdateLayeredWindow, WM_DESTROY, WM_MOVING,
    WM_NCHITTEST, WM_NCRBUTTONUP, WM_RBUTTONUP, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{Result, w};
use zenith_core::snap::{Rect, SnapSettings, snap};

const SIZE_PX: u32 = 180;

fn settings() -> (SnapSettings, bool) {
    let mut s = SnapSettings::default();
    let mut topmost = false;
    let mut it = std::env::args().skip(1);
    let num = |it: &mut std::iter::Skip<std::env::Args>, flag: &str| -> u32 {
        it.next()
            .and_then(|v| v.parse().ok())
            .unwrap_or_else(|| panic!("{flag} N"))
    };
    while let Some(flag) = it.next() {
        match flag.as_str() {
            "--topmost" => topmost = true,
            "--no-grid" => s.grid = false,
            "--no-edges" => s.edges = false,
            "--no-widgets" => s.widgets = false,
            "--grid" => s.grid_size = num(&mut it, "--grid"),
            "--edge-gap" => s.edge_gap = num(&mut it, "--edge-gap"),
            "--widget-gap" => s.widget_gap = num(&mut it, "--widget-gap"),
            "--threshold" => s.threshold = num(&mut it, "--threshold"),
            other => panic!("unknown spike argument {other}"),
        }
    }
    (s, topmost)
}

struct Widget {
    hwnd: HWND,
    dc: HDC,
}

struct State {
    settings: SnapSettings,
    widgets: Vec<Widget>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn to_rect(r: &RECT) -> Rect {
    Rect {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    }
}

/// Snaps the rectangle Windows proposes for `hwnd` during a drag, in place.
fn on_moving(hwnd: HWND, proposed: &mut RECT) {
    // A widget never has the keyboard focus, so its thread's key state
    // never sees Alt: read the key itself.
    // A widget never has the keyboard focus, so its thread's key state
    // never sees Alt: read the key itself.
    // SAFETY: a key-state query, no pointers.
    let alt = unsafe { GetAsyncKeyState(i32::from(VK_MENU.0)) } < 0;
    STATE.with_borrow(|s| {
        let Some(state) = s.as_ref() else { return };
        if alt {
            eprintln!("Alt held: freeform");
            return;
        }
        let mut others = Vec::with_capacity(state.widgets.len());
        for w in state.widgets.iter().filter(|w| w.hwnd != hwnd) {
            let mut r = RECT::default();
            // SAFETY: a window of this thread and a RECT to fill.
            if unsafe { GetWindowRect(w.hwnd, &mut r) }.is_ok() {
                others.push(to_rect(&r));
            }
        }
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: monitor lookups with valid pointers; the DPI of our window.
        let (work, dpi) = unsafe {
            let monitor = MonitorFromRect(proposed, MONITOR_DEFAULTTONEAREST);
            let _ = GetMonitorInfoW(monitor, &mut info);
            (to_rect(&info.rcWork), GetDpiForWindow(hwnd))
        };
        let from = to_rect(proposed);
        let to = snap(from, work, &others, &state.settings, f64::from(dpi) / 96.0);
        if to != from {
            eprintln!(
                "snapped ({}, {}) -> ({}, {})",
                from.left, from.top, to.left, to.top
            );
        }
        *proposed = RECT {
            left: to.left,
            top: to.top,
            right: to.right,
            bottom: to.bottom,
        };
    });
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_MOVING => {
            // SAFETY: lParam is the proposed window RECT for this message.
            on_moving(hwnd, unsafe { &mut *(lparam.0 as *mut RECT) });
            LRESULT(1)
        }
        WM_NCHITTEST => LRESULT(HTCAPTION as isize),
        WM_NCRBUTTONUP | WM_RBUTTONUP => {
            // SAFETY: our own window, from its own thread.
            let _ = unsafe { DestroyWindow(hwnd) };
            LRESULT(0)
        }
        WM_DESTROY => {
            let last = STATE.with_borrow_mut(|s| {
                let Some(state) = s.as_mut() else { return true };
                if let Some(i) = state.widgets.iter().position(|w| w.hwnd == hwnd) {
                    let w = state.widgets.swap_remove(i);
                    // SAFETY: the memory DC made for this window; its DIB
                    // section goes with the process.
                    let _ = unsafe { DeleteDC(w.dc) };
                }
                state.widgets.is_empty()
            });
            if last {
                // SAFETY: ends this thread's message loop.
                unsafe { PostQuitMessage(0) };
            }
            LRESULT(0)
        }
        // SAFETY: the default handler for everything else.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// Draws a gauge once into a DIB section and presents it on `hwnd`.
fn present_once(hwnd: HWND, ticks: u64) -> HDC {
    let mut pixmap = Pixmap::new(SIZE_PX, SIZE_PX).expect("a non-zero size");
    draw_gauge(&mut pixmap, ticks);
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: SIZE_PX as i32,
            biHeight: -(SIZE_PX as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    // SAFETY: a memory DC with a 32-bit top-down DIB section of SIZE_PX²
    // pixels selected into it, filled once and presented on our window.
    unsafe {
        let dc = CreateCompatibleDC(None);
        let bitmap = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
            .expect("a DIB section");
        SelectObject(dc, bitmap.into());
        let dst =
            std::slice::from_raw_parts_mut(bits.cast::<u8>(), (SIZE_PX * SIZE_PX * 4) as usize);
        rgba_to_bgra_premul(pixmap.data(), dst);
        let screen = GetDC(None);
        let sz = SIZE {
            cx: SIZE_PX as i32,
            cy: SIZE_PX as i32,
        };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let _ = UpdateLayeredWindow(
            hwnd,
            Some(screen),
            None,
            Some(&sz),
            Some(dc),
            Some(&POINT::default()),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        );
        ReleaseDC(None, screen);
        let _ = DeleteObject(bitmap.into());
        dc
    }
}

fn main() -> Result<()> {
    let (settings, topmost) = settings();
    eprintln!("{settings:?}");
    // SAFETY: process-wide setting made before any window exists.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let mut widgets = Vec::new();
    // SAFETY: this thread's widget windows, created, presented and driven here.
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            lpszClassName: w!("ZenithSpikeSnap"),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        };
        RegisterClassW(&class);
        for (i, x) in [300, 600, 900].into_iter().enumerate() {
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | if topmost {
                        WS_EX_TOPMOST
                    } else {
                        Default::default()
                    },
                w!("ZenithSpikeSnap"),
                w!("Zenith spike: snap"),
                WS_POPUP,
                x,
                300,
                SIZE_PX as i32,
                SIZE_PX as i32,
                None,
                None,
                Some(instance.into()),
                None,
            )?;
            let dc = present_once(hwnd, 15 * i as u64);
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            widgets.push(Widget { hwnd, dc });
        }
    }
    STATE.with_borrow_mut(|s| *s = Some(State { settings, widgets }));
    let mut msg = MSG::default();
    // SAFETY: the standard message loop on this thread.
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}
