//! Space at an edge of a monitor that maximised windows leave free
//! (docs/specs/dock.md §4.15, ADR-051): the one Windows keeps for its
//! taskbar, asked for as Explorer has other bars ask for theirs.
//!
//! These calls send messages to this thread's windows before they return:
//! nothing may be borrowed meanwhile.

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::Shell::{
    ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_GETAUTOHIDEBAREX, ABM_NEW, ABM_QUERYPOS,
    ABM_REMOVE, ABM_SETPOS, APPBARDATA, SHAppBarMessage,
};

use crate::widget::{PxRect, Side, WM_APP_BAR};

fn data(hwnd: HWND) -> APPBARDATA {
    APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        hWnd: hwnd,
        uCallbackMessage: WM_APP_BAR,
        ..Default::default()
    }
}

/// `hwnd` is told what bars are told, or no longer; that gives up its space
/// too.
pub(crate) fn register(hwnd: HWND, on: bool) {
    let mut bar = data(hwnd);
    let message = if on { ABM_NEW } else { ABM_REMOVE };
    // SAFETY: a filled-in struct for our own window.
    unsafe { SHAppBarMessage(message, &mut bar) };
}

fn edge(side: Side) -> u32 {
    match side {
        Side::Above => ABE_TOP,
        Side::Below => ABE_BOTTOM,
        Side::Left => ABE_LEFT,
        Side::Right => ABE_RIGHT,
    }
}

/// `thick` pixels of `all` at `side`.
fn strip(all: PxRect, side: Side, thick: i32) -> PxRect {
    let mut strip = all;
    match side {
        Side::Above => strip.bottom = all.top + thick,
        Side::Below => strip.top = all.bottom - thick,
        Side::Left => strip.right = all.left + thick,
        Side::Right => strip.left = all.right - thick,
    }
    strip
}

/// Where `thick` pixels at `side` of the monitor `full` may be, beside the
/// bars there are; with `take` they are `hwnd`'s from now on. It is
/// registered already.
pub(crate) fn space(hwnd: HWND, full: PxRect, side: Side, thick: i32, take: bool) -> PxRect {
    let mut bar = data(hwnd);
    bar.uEdge = edge(side);
    let wanted = strip(full, side, thick);
    let set = |bar: &mut APPBARDATA, r: PxRect| {
        bar.rc = RECT {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        };
    };
    let got = |bar: &APPBARDATA| PxRect {
        left: bar.rc.left,
        top: bar.rc.top,
        right: bar.rc.right,
        bottom: bar.rc.bottom,
    };
    set(&mut bar, wanted);
    // SAFETY: as above.
    unsafe { SHAppBarMessage(ABM_QUERYPOS, &mut bar) };
    // It only moves the edges that are in the way.
    let place = strip(got(&bar), side, thick);
    if !take {
        return place;
    }
    set(&mut bar, place);
    // SAFETY: as above.
    unsafe { SHAppBarMessage(ABM_SETPOS, &mut bar) };
    strip(got(&bar), side, thick)
}

/// A bar that hides itself is at `side` of the monitor `full`.
pub(crate) fn hidden_bar(full: PxRect, side: Side) -> bool {
    let mut bar = APPBARDATA {
        cbSize: size_of::<APPBARDATA>() as u32,
        uEdge: edge(side),
        rc: RECT {
            left: full.left,
            top: full.top,
            right: full.right,
            bottom: full.bottom,
        },
        ..Default::default()
    };
    // SAFETY: a filled-in struct; the answer is a window or none.
    unsafe { SHAppBarMessage(ABM_GETAUTOHIDEBAREX, &mut bar) != 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_strip_is_at_its_side_and_as_thick_as_asked() {
        let all = PxRect {
            left: -100,
            top: 0,
            right: 900,
            bottom: 600,
        };
        let of = |side| {
            let r = strip(all, side, 10);
            (r.left, r.top, r.right, r.bottom)
        };
        assert_eq!(of(Side::Below), (-100, 590, 900, 600));
        assert_eq!(of(Side::Above), (-100, 0, 900, 10));
        assert_eq!(of(Side::Left), (-100, 0, -90, 600));
        assert_eq!(of(Side::Right), (890, 0, 900, 600));
    }
}
