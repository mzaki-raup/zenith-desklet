//! Console output for a GUI-subsystem exe, and the one dialog a refused
//! start shows.

use windows::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Console::{
    ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_ERROR_HANDLE, STD_HANDLE,
    STD_OUTPUT_HANDLE, SetStdHandle,
};
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
use windows::core::{HSTRING, w};

/// Makes `println!` reach the terminal that started a release (GUI-subsystem)
/// exe, for `--version`, `--help` and `--self-test`.
///
/// Output that is already going somewhere (a pipe, a file, or the console of
/// a debug build) is left alone: re-pointing it at the console would hide it
/// from whatever captured it, such as the CI smoke test.
pub fn attach_parent_console() {
    if has_handle(STD_OUTPUT_HANDLE) && has_handle(STD_ERROR_HANDLE) {
        return;
    }
    // SAFETY: no pointers are passed; a failure (no parent console, or one
    // already attached) is reported by the Result and changes nothing.
    if unsafe { AttachConsole(ATTACH_PARENT_PROCESS) }.is_err() {
        return;
    }
    for which in [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        if has_handle(which) {
            continue;
        }
        // SAFETY: the file name is a valid, NUL-terminated wide string from
        // `w!`, and every other argument is a plain flag or None.
        let console = unsafe {
            CreateFileW(
                w!("CONOUT$"),
                (GENERIC_READ | GENERIC_WRITE).0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            )
        };
        if let Ok(console) = console {
            // SAFETY: `console` is a handle CreateFileW just opened; the
            // process keeps it for its whole life as a standard handle.
            let _ = unsafe { SetStdHandle(which, console) };
        }
    }
}

fn has_handle(which: STD_HANDLE) -> bool {
    // SAFETY: GetStdHandle only reads the process's standard handle table.
    match unsafe { GetStdHandle(which) } {
        Ok(h) => h != HANDLE::default() && !h.is_invalid(),
        Err(_) => false,
    }
}

/// Shows an error dialog and waits for OK. Only for a normal start that has
/// no console to print to; never from `--self-test`, which may run where no
/// one can click.
pub fn show_error(title: &str, text: &str) {
    // SAFETY: both strings are valid HSTRINGs that outlive the call; there is
    // no owner window.
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(text),
            &HSTRING::from(title),
            MB_OK | MB_ICONERROR,
        );
    }
}
