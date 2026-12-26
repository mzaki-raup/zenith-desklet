//! Text onto the clipboard, for a click that copies.

use windows::Win32::Foundation::{GlobalFree, HANDLE, HWND};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::core::Result;

/// `CF_UNICODETEXT`.
const UNICODE_TEXT: u32 = 13;

/// Closes the clipboard again whatever happens.
struct Open;

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: open, by this thread.
        let _ = unsafe { CloseClipboard() };
    }
}

/// Replaces what is on the clipboard with `text`, for `owner`. Fails when
/// another program has it open.
pub(crate) fn set_text(owner: HWND, text: &str) -> Result<()> {
    let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
    // SAFETY: our own window; closed when `_open` goes.
    unsafe { OpenClipboard(Some(owner)) }?;
    let _open = Open;
    // SAFETY: the clipboard is open.
    unsafe { EmptyClipboard() }?;
    // SAFETY: a new movable block of that many bytes.
    let block = unsafe { GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2) }?;
    // SAFETY: the block just made; null when it can't be locked.
    let to = unsafe { GlobalLock(block) }.cast::<u16>();
    let given = if to.is_null() {
        Err(windows::core::Error::from_thread())
    } else {
        // SAFETY: the block holds `wide.len()` units and nothing else has it.
        unsafe {
            std::ptr::copy_nonoverlapping(wide.as_ptr(), to, wide.len());
            let _ = GlobalUnlock(block);
        }
        // SAFETY: an unlocked movable block; the clipboard owns it from now
        // on if this succeeds.
        unsafe { SetClipboardData(UNICODE_TEXT, Some(HANDLE(block.0))) }.map(drop)
    };
    if given.is_err() {
        // SAFETY: still ours.
        let _ = unsafe { GlobalFree(Some(block)) };
    }
    given
}
