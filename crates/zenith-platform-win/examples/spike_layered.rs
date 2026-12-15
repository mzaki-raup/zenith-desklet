//! Spike 1a (FEAT-0005, DESIGN §5.2): a 180×180 DIP widget with per-pixel
//! alpha, drawn by `tiny-skia` and presented with `WS_EX_LAYERED` +
//! `UpdateLayeredWindow`, redrawn once a second.
//!
//! `cargo run --release -p zenith-platform-win --example spike_layered -- --seconds 60 --x 200 --y 200`
//! Drag it with the left button; right-click closes it.

#[path = "spike_common/mod.rs"]
mod spike_common;

use std::cell::RefCell;

use spike_common::{Options, draw_gauge, rgba_to_bgra_premul};
use tiny_skia::Pixmap;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, HBITMAP,
    HDC, HGDIOBJ, ReleaseDC, SelectObject,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, GetWindowRect,
    HTCAPTION, IDC_ARROW, KillTimer, LoadCursorW, MSG, PostQuitMessage, RegisterClassW,
    SW_SHOWNOACTIVATE, SetTimer, ShowWindow, TranslateMessage, ULW_ALPHA, UpdateLayeredWindow,
    WM_DESTROY, WM_DPICHANGED, WM_NCHITTEST, WM_NCRBUTTONUP, WM_RBUTTONUP, WM_TIMER, WNDCLASSW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::{Result, w};

const TICK: usize = 1;

struct Surface {
    pixmap: Pixmap,
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
}

impl Surface {
    fn new(size: u32) -> Self {
        let pixmap = Pixmap::new(size, size).expect("a non-zero size");
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size as i32,
                biHeight: -(size as i32), // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        // SAFETY: a screen-compatible memory DC and a 32-bit top-down DIB
        // section selected into it; `bits` receives the section's memory,
        // which lives until DeleteObject in Drop.
        unsafe {
            let dc = CreateCompatibleDC(None);
            let bitmap = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
                .expect("a DIB section");
            let old = SelectObject(dc, bitmap.into());
            Self {
                pixmap,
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
    surface: Surface,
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

fn present(hwnd: HWND, state: &mut State) {
    let size = state.surface.pixmap.width();
    draw_gauge(&mut state.surface.pixmap, state.ticks);
    let len = (size * size * 4) as usize;
    // SAFETY: the DIB section holds exactly size×size 32-bit pixels.
    let dst = unsafe { std::slice::from_raw_parts_mut(state.surface.bits, len) };
    rgba_to_bgra_premul(state.surface.pixmap.data(), dst);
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
        WM_DPICHANGED => {
            STATE.with_borrow_mut(|s| {
                if let Some(state) = s.as_mut() {
                    state.surface = Surface::new(size_for(hwnd));
                    present(hwnd, state);
                }
            });
            LRESULT(0)
        }
        // Drag anywhere: the whole widget is a caption.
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
    // SAFETY: process-wide setting made before any window exists; the
    // remaining calls create and drive this thread's one window.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = GetModuleHandleW(None)?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            lpszClassName: w!("ZenithSpikeLayered"),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        };
        RegisterClassW(&class);
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("ZenithSpikeLayered"),
            w!("Zenith spike: layered"),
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
        STATE.with_borrow_mut(|s| {
            *s = Some(State {
                options,
                surface: Surface::new(size_for(hwnd)),
                ticks: 0,
            });
        });
        STATE.with_borrow_mut(|s| {
            if let Some(state) = s.as_mut() {
                present(hwnd, state);
            }
        });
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
