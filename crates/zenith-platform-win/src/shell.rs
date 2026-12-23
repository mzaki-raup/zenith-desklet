//! Handing a file or a folder to Windows to open (docs/specs/settings-app.md
//! §4.7): a crash report in the program Windows uses for `.txt`, the crash
//! folder in File Explorer.

use std::io;
use std::path::Path;

use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, w};

/// Opens `path` as a double-click in File Explorer would. Only the verb
/// `open` is used, with no arguments: nothing is run that Windows wouldn't
/// run for that file itself. The caller says which paths may be opened.
pub fn open(path: &Path) -> io::Result<()> {
    let target = HSTRING::from(path.as_os_str());
    // SAFETY: both strings are NUL-terminated and live through the call; no
    // owner window, arguments or folder are given.
    let result = unsafe { ShellExecuteW(None, w!("open"), &target, None, None, SW_SHOWNORMAL) };
    // ShellExecute's result is a number in a handle's clothes: above 32 is
    // success, anything else an error code.
    let code = result.0 as usize;
    if code > 32 {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "Windows would not open it (ShellExecute said {code})"
        )))
    }
}
