//! What a widget at an edge of the screen has there beside its own window
//! (docs/specs/dock.md §4.14, §4.15, ADR-051): a strip nobody sees that
//! says when the pointer touches the edge, while it hides itself, and the
//! space that is kept for it. No pointer is asked for its place: the strip
//! is a window like any other.

use std::cell::Cell;

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromRect,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent};
use windows::Win32::UI::Shell::ABN_POSCHANGED;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, HWND_TOPMOST, IDC_ARROW, LWA_ALPHA,
    LoadCursorW, RegisterClassW, SWP_NOACTIVATE, SWP_SHOWWINDOW, SetLayeredWindowAttributes,
    SetWindowPos, WM_MOUSEMOVE, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{PCWSTR, Result, w};

use super::{AppEvent, PxRect, Side, WIDGETS, Widget, WidgetKey, by_key, emit_app, px, redraw};
use crate::app_bar;

const CLASS: PCWSTR = w!("ZenithEdge");

/// How thick the strip is on the edge of the screen itself, where the
/// pointer stops, in pixels.
const AT_SCREEN: i32 = 2;
/// And beside a taskbar, which the pointer may pass on to, in DIPs.
const AT_BAR: i32 = 4;

/// What a widget has at its edge.
#[derive(Default)]
pub(super) struct AtEdge {
    /// The strip's window; 0 is none.
    strip: Cell<usize>,
    /// What the strip was last placed by.
    placed: Cell<Option<Placed>>,
    /// An app that is full screen is over the widget.
    pub(super) covered: Cell<bool>,
    reserved: Cell<Option<Reserved>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Placed {
    side: Side,
    out: bool,
    widget: PxRect,
    work: PxRect,
    full: PxRect,
}

/// Space kept for a widget.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Reserved {
    full: PxRect,
    side: Side,
    thick: i32,
    at: PxRect,
}

pub(super) fn register_class() -> Result<()> {
    // SAFETY: a class of this module, registered on the thread that makes
    // and drives its windows.
    unsafe {
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(strip_proc),
            hInstance: GetModuleHandleW(None)?.into(),
            lpszClassName: CLASS,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        });
    }
    Ok(())
}

/// The monitor `r` is on: its work area and all of it.
fn monitor_of(r: &RECT) -> (PxRect, PxRect) {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: monitor lookups with valid pointers.
    unsafe {
        let _ = GetMonitorInfoW(MonitorFromRect(r, MONITOR_DEFAULTTONEAREST), &mut info);
    }
    (px(info.rcWork), px(info.rcMonitor))
}

/// Where the strip is for `of`, `inward` pixels off the edge to leave
/// another's there. While the widget is out it goes as far as the widget, so
/// that the pointer on its way there never leaves both.
fn place(of: &Placed, dpi: i32, inward: i32) -> PxRect {
    let (work, full, own) = (of.work, of.full, of.widget);
    let (line, end, gap) = match of.side {
        Side::Above => (work.top, full.top, own.top - work.top),
        Side::Below => (work.bottom, full.bottom, work.bottom - own.bottom),
        Side::Left => (work.left, full.left, own.left - work.left),
        Side::Right => (work.right, full.right, work.right - own.right),
    };
    let least = if line == end {
        AT_SCREEN
    } else {
        AT_BAR * dpi / 96
    };
    let thick = if of.out { least.max(gap) } else { least };
    let mut at = own;
    match of.side {
        Side::Above => (at.top, at.bottom) = (line + inward, line + inward + thick),
        Side::Below => (at.top, at.bottom) = (line - inward - thick, line - inward),
        Side::Left => (at.left, at.right) = (line + inward, line + inward + thick),
        Side::Right => (at.left, at.right) = (line - inward - thick, line - inward),
    }
    at
}

/// Has the strip there while the widget's content wants one, where the
/// widget is now.
pub(super) fn follow(widget: &Widget) {
    let shown = widget.visible.get() && !widget.edge.covered.get();
    let wanted = shown.then(|| widget.inner.borrow().content.strip());
    let Some((side, out)) = wanted.flatten() else {
        drop_strip(widget);
        return;
    };
    let r = super::window_rect(widget.hwnd);
    let (work, full) = monitor_of(&r);
    let now = Placed {
        side,
        out,
        widget: px(r),
        work,
        full,
    };
    if widget.edge.placed.replace(Some(now)) == Some(now) {
        return;
    }
    let strip = match widget.edge.strip.get() {
        0 => match make() {
            Ok(strip) => {
                widget.edge.strip.set(strip.0 as usize);
                strip
            }
            Err(e) => {
                tracing::error!(target: "render", "a widget that hides can't be called back: {e}");
                return;
            }
        },
        strip => HWND(strip as *mut _),
    };
    // SAFETY: the DPI of our own window.
    let dpi = unsafe { GetDpiForWindow(widget.hwnd) }.max(96) as i32;
    // A taskbar that hides has its own strip on the very edge.
    let inward = if app_bar::hidden_bar(full, side) {
        AT_SCREEN + 1
    } else {
        0
    };
    let at = place(&now, dpi, inward);
    // SAFETY: places and shows our own window without activating it.
    let _ = unsafe {
        SetWindowPos(
            strip,
            Some(HWND_TOPMOST),
            at.left,
            at.top,
            at.right - at.left,
            at.bottom - at.top,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        )
    };
}

fn make() -> Result<HWND> {
    // SAFETY: a window on the thread that drives and destroys it; its class
    // is registered by `start`.
    unsafe {
        let strip = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
            CLASS,
            w!("Zenith Desklet edge"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(GetModuleHandleW(None)?.into()),
            None,
        )?;
        // As clear as a window can be that still has the pointer.
        SetLayeredWindowAttributes(strip, COLORREF(0), 1, LWA_ALPHA)?;
        Ok(strip)
    }
}

fn drop_strip(widget: &Widget) {
    widget.edge.placed.set(None);
    let strip = widget.edge.strip.replace(0);
    if strip != 0 {
        // SAFETY: our own window, from its own thread.
        let _ = unsafe { DestroyWindow(HWND(strip as *mut _)) };
        widget.inner.borrow_mut().content.touched(false);
    }
}

/// The widget's window is going: so does what it has at the edge.
pub(super) fn end(widget: &Widget) {
    drop_strip(widget);
    if widget.edge.reserved.take().is_some() {
        app_bar::register(widget.hwnd, false);
    }
}

extern "system" fn strip_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let on = match msg {
        WM_MOUSEMOVE => {
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            // SAFETY: a filled-in struct for our own window. Without a leave
            // the widget would stay for good.
            unsafe { TrackMouseEvent(&mut track) }.is_ok()
        }
        WM_MOUSELEAVE => false,
        // SAFETY: the default handler for everything else.
        _ => return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    };
    let of = |w: &std::rc::Rc<Widget>| w.edge.strip.get() == hwnd.0 as usize;
    let widget = WIDGETS.with_borrow(|all| all.iter().find(|w| of(w)).cloned());
    if let Some(widget) = widget {
        let changed = widget.inner.borrow_mut().content.touched(on);
        if changed {
            redraw(&widget, false);
        }
    }
    LRESULT(0)
}

/// Keeps `thick` pixels at a side of the monitor `full` for the widget
/// `key`, or none: where they are, which is beside any other bar there.
pub fn reserve(key: WidgetKey, want: Option<(PxRect, Side, i32)>) -> Option<PxRect> {
    let widget = by_key(key)?;
    let had = widget.edge.reserved.get();
    let Some((full, side, thick)) = want else {
        if had.is_some() {
            widget.edge.reserved.set(None);
            app_bar::register(widget.hwnd, false);
        }
        return None;
    };
    if let Some(had) = had.filter(|had| (had.full, had.side, had.thick) == (full, side, thick)) {
        return Some(had.at);
    }
    // Not to be answered for meanwhile: Windows tells every bar of this.
    widget.edge.reserved.set(None);
    if had.is_none() {
        app_bar::register(widget.hwnd, true);
    }
    let at = app_bar::space(widget.hwnd, full, side, thick, true);
    widget.edge.reserved.set(Some(Reserved {
        full,
        side,
        thick,
        at,
    }));
    Some(at)
}

/// Windows told the widget something as a bar: another one came or went.
pub(super) fn told(widget: &Widget, what: u32) {
    if what != ABN_POSCHANGED {
        return;
    }
    let Some(had) = widget.edge.reserved.get() else {
        return;
    };
    let space = |take| app_bar::space(widget.hwnd, had.full, had.side, had.thick, take);
    if space(false) == had.at {
        return;
    }
    widget.edge.reserved.set(None);
    let at = space(true);
    widget.edge.reserved.set(Some(Reserved { at, ..had }));
    emit_app(AppEvent::WorkAreaChanged);
}

/// Explorer started anew and knows no bars.
pub(super) fn again(widget: &Widget) {
    let Some(had) = widget.edge.reserved.take() else {
        return;
    };
    // The display may have changed instead, and then it still knows this one.
    app_bar::register(widget.hwnd, false);
    app_bar::register(widget.hwnd, true);
    let at = app_bar::space(widget.hwnd, had.full, had.side, had.thick, true);
    widget.edge.reserved.set(Some(Reserved { at, ..had }));
}

/// `work`, the work area the widget is in, with the space kept for itself.
pub(super) fn own_area(widget: &Widget, mut work: RECT) -> RECT {
    if let Some(Reserved { side, at, .. }) = widget.edge.reserved.get() {
        match side {
            Side::Above => work.top = work.top.min(at.top),
            Side::Below => work.bottom = work.bottom.max(at.bottom),
            Side::Left => work.left = work.left.min(at.left),
            Side::Right => work.right = work.right.max(at.right),
        }
    }
    work
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> PxRect {
        PxRect {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn the_strip_is_on_the_edge_and_reaches_the_widget_while_it_is_out() {
        let full = rect(0, 0, 1000, 800);
        let away = Placed {
            side: Side::Below,
            out: false,
            widget: rect(300, 700, 700, 794),
            work: full,
            full,
        };
        assert_eq!(place(&away, 96, 0), rect(300, 798, 700, 800));
        let out = Placed { out: true, ..away };
        assert_eq!(place(&out, 96, 0), rect(300, 794, 700, 800));
        // A hidden taskbar's own strip is left to it.
        assert_eq!(place(&away, 96, 3), rect(300, 795, 700, 797));
        // Over a taskbar it is thicker: the pointer doesn't stop there.
        let over = Placed {
            work: rect(0, 0, 1000, 760),
            widget: rect(300, 660, 700, 754),
            ..away
        };
        assert_eq!(place(&over, 192, 0), rect(300, 752, 700, 760));
        let left = Placed {
            side: Side::Left,
            widget: rect(6, 100, 90, 500),
            ..away
        };
        assert_eq!(place(&left, 96, 0), rect(0, 100, 2, 500));
    }
}
