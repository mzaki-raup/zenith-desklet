//! Handing a file or a folder to Windows to open (docs/specs/settings-app.md
//! §4.7): a crash report in the program Windows uses for `.txt`, the crash
//! folder in File Explorer, a Code Scroller's file.

use std::io;
use std::path::Path;

use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::UI::Shell::{AssocIsDangerous, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, PCWSTR, w};

/// Opens `path` as a double-click in File Explorer would. Only the verb
/// `open` is used, with no arguments: nothing is run that Windows wouldn't
/// run for that file itself. The caller says which paths may be opened.
pub fn open(path: &Path) -> io::Result<()> {
    execute(&HSTRING::from(path.as_os_str()), None)
}

/// Shows `path` in Windows' own Notepad, whatever it is.
pub fn open_in_notepad(path: &Path) -> io::Result<()> {
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let notepad = Path::new(&windows).join(r"System32\notepad.exe");
    // A path has no quote in it.
    let file = HSTRING::from(format!("\"{}\"", path.display()));
    execute(&HSTRING::from(notepad.as_os_str()), Some(&file))
}

/// Whether Windows calls opening a file of this one's kind unsafe: it may
/// run what is in it.
pub fn is_dangerous(path: &Path) -> bool {
    let Some(kind) = path.extension() else {
        return false;
    };
    let kind = HSTRING::from(format!(".{}", kind.to_string_lossy()));
    // SAFETY: a NUL-terminated string that lives through the call.
    in_com(|| unsafe { AssocIsDangerous(&kind) }.as_bool())
}

/// `call` with COM entered on this thread, for what the shell may load.
/// Without it, another thread that leaves COM last takes that away while
/// the shell uses it.
fn in_com<T>(call: impl FnOnce() -> T) -> T {
    // SAFETY: left again below when it was entered here; a thread that has
    // COM in its other mode already is as good.
    let entered = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
    let result = call();
    if entered {
        // SAFETY: pairs with the successful CoInitializeEx above.
        unsafe { CoUninitialize() };
    }
    result
}

fn execute(target: &HSTRING, arguments: Option<&HSTRING>) -> io::Result<()> {
    let arguments = arguments.map_or(PCWSTR::null(), |text| PCWSTR(text.as_ptr()));
    // SAFETY: every string is NUL-terminated or null and lives through the
    // call; no owner window or folder is given.
    let result = in_com(|| unsafe {
        ShellExecuteW(None, w!("open"), target, arguments, None, SW_SHOWNORMAL)
    });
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

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::*;

    /// Pictures are decoded on threads that enter and leave COM. When the
    /// last one leaves, Windows unloads what this call may be using on a
    /// thread that never entered, and the whole app ended (BUG-0003).
    #[test]
    fn a_kind_is_looked_up_while_other_threads_leave_com() {
        const ICON: &str = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/icon/png/zenithdesklet-32.png"
        );
        let done = AtomicBool::new(false);
        std::thread::scope(|scope| {
            for _ in 0..2 {
                scope.spawn(|| {
                    while !done.load(Ordering::Relaxed) {
                        crate::image::decode(Path::new(ICON)).unwrap();
                    }
                });
            }
            let asked: Vec<_> = (0..200)
                .map(|_| {
                    scope
                        .spawn(|| {
                            (
                                is_dangerous(Path::new("a.exe")),
                                is_dangerous(Path::new("a.rs")),
                            )
                        })
                        .join()
                })
                .collect();
            done.store(true, Ordering::Relaxed);
            assert!(asked.into_iter().all(|a| a.unwrap() == (true, false)));
        });
    }
}
