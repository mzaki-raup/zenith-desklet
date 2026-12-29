//! An icon carried off its dock (docs/specs/dock.md §4.10): a small window
//! under the pointer that every click goes through, and the puff it goes in.
//! All of it on the UI thread; nothing here waits.

use std::cell::RefCell;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos, HWND_TOPMOST, RegisterClassW,
    SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOSIZE, SetTimer, SetWindowPos, ShowWindow, WM_TIMER,
    WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::{PCWSTR, Result, w};

use crate::widget::show_layered;

const CLASS: PCWSTR = w!("ZenithCarried");
/// From one picture of the puff to the next.
const FRAME_MS: u32 = 20;

/// Premultiplied RGBA pictures of it, each `side` pixels square.
pub struct CarriedOff {
    pub side: u32,
    pub icon: Vec<u8>,
    /// How it goes when it is let go; none, and it is gone at once.
    pub puff: Vec<Vec<u8>>,
}

struct Shown {
    hwnd: HWND,
    side: u32,
    puff: std::vec::IntoIter<Vec<u8>>,
    /// It was let go, and is on its way out.
    going: bool,
}

impl Drop for Shown {
    fn drop(&mut self) {
        // SAFETY: our own window, from its own thread.
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}

thread_local! {
    static SHOWN: RefCell<Option<Shown>> = const { RefCell::new(None) };
}

/// Is under the pointer from now on, as `pictures` if they are given.
pub(crate) fn follow(pictures: Option<CarriedOff>) {
    if let Some(pictures) = pictures {
        let made = make(pictures);
        if let Err(e) = &made {
            tracing::warn!(target: "render", "an icon is carried unseen: {e}");
        }
        let before = SHOWN.replace(made.ok());
        drop(before);
    }
    SHOWN.with_borrow(|shown| {
        if let Some(shown) = shown.as_ref().filter(|shown| !shown.going) {
            to_pointer(shown);
        }
    });
}

/// It is let go: gone in a puff, or back on its bar.
pub(crate) fn end(puff: bool) {
    let hwnd = SHOWN.with_borrow_mut(|shown| {
        let shown = shown.as_mut().filter(|shown| puff && !shown.going)?;
        shown.going = true;
        Some(shown.hwnd)
    });
    if let Some(hwnd) = hwnd {
        // SAFETY: a timer on our own window.
        unsafe { SetTimer(Some(hwnd), 1, FRAME_MS, None) };
        return;
    }
    // One that is on its way out from before stays that.
    let back = SHOWN.with_borrow_mut(|shown| shown.take_if(|shown| !shown.going));
    drop(back);
}

fn make(pictures: CarriedOff) -> Result<Shown> {
    // SAFETY: the class is registered and the window made on this thread,
    // which drives and destroys it. A class that is there already is ours.
    let hwnd = unsafe {
        let instance = GetModuleHandleW(None)?;
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance.into(),
            lpszClassName: CLASS,
            ..Default::default()
        });
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
            CLASS,
            w!("Zenith Desklet icon"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(instance.into()),
            None,
        )?
    };
    let shown = Shown {
        hwnd,
        side: pictures.side,
        puff: pictures.puff.into_iter(),
        going: false,
    };
    show_layered(hwnd, pictures.side, pictures.side, &pictures.icon)?;
    to_pointer(&shown);
    // SAFETY: shows our own window without activating it.
    let _ = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
    Ok(shown)
}

fn to_pointer(shown: &Shown) {
    let mut at = POINT::default();
    let half = shown.side as i32 / 2;
    // SAFETY: a POINT to fill, and the place of our own window.
    unsafe {
        if GetCursorPos(&mut at).is_ok() {
            let _ = SetWindowPos(
                shown.hwnd,
                Some(HWND_TOPMOST),
                at.x - half,
                at.y - half,
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
}

extern "system" fn proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg != WM_TIMER {
        // SAFETY: the default handler.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let next = SHOWN.with_borrow_mut(|shown| {
        let shown = shown.as_mut().filter(|shown| shown.hwnd == hwnd)?;
        Some((shown.side, shown.puff.next()?))
    });
    let drawn = next.is_some_and(|(side, rgba)| show_layered(hwnd, side, side, &rgba).is_ok());
    if !drawn {
        // Taken out first: closing it calls back in here.
        let done = SHOWN.with_borrow_mut(|shown| shown.take_if(|shown| shown.hwnd == hwnd));
        drop(done);
    }
    LRESULT(0)
}
