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
    unsafe { AssocIsDangerous(&kind) }.as_bool()
}

fn execute(target: &HSTRING, arguments: Option<&HSTRING>) -> io::Result<()> {
    let arguments = arguments.map_or(PCWSTR::null(), |text| PCWSTR(text.as_ptr()));
    // SAFETY: COM for what the shell may load, left again when it was
    // entered here; every string is NUL-terminated or null and lives
    // through the call; no owner window or folder is given.
    let result = unsafe {
        let entered = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let result = ShellExecuteW(None, w!("open"), target, arguments, None, SW_SHOWNORMAL);
        if entered {
            CoUninitialize();
        }
        result
    };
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
