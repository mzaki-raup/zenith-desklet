//! Handing a file or a folder to Windows to open (docs/specs/settings-app.md
//! §4.7): a crash report in the program Windows uses for `.txt`, the crash
//! folder in File Explorer, a Code Scroller's file.

use std::cmp::Ordering;
use std::io;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use windows::Win32::Foundation::{ERROR_CANCELLED, MAX_PATH};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize, IPersistFile, STGM_READ,
};
use windows::Win32::System::Power::SetSuspendState;
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::UI::Shell::{
    AssocIsDangerous, IShellItem, IShellLinkW, SEE_MASK_FLAG_NO_UI, SEE_MASK_IDLIST,
    SEE_MASK_NOASYNC, SHCreateItemFromParsingName, SHELLEXECUTEINFOW, SHGetIDListFromObject,
    ShellExecuteExW, ShellExecuteW, ShellLink, StrCmpLogicalW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, Interface, PCWSTR, w};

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

/// Whether `link` is a web page's address and nothing else: `http://` or
/// `https://`, one word.
fn is_web(link: &str) -> bool {
    let start = link.get(..8).unwrap_or(link).to_ascii_lowercase();
    (start.starts_with("https://") || start.starts_with("http://"))
        && !link.contains(|c: char| c.is_control() || c.is_whitespace() || c == '"')
}

/// Opens a web page in the user's browser. Anything that is not a web
/// address is refused, whatever the caller checked: a file, a program or a
/// `javascript:` line never reaches Windows from here.
pub fn open_link(link: &str) -> io::Result<()> {
    if !is_web(link) {
        return Err(io::Error::other("that is not a web address"));
    }
    execute(&HSTRING::from(link), None)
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
pub(crate) fn in_com<T>(call: impl FnOnce() -> T) -> T {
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

/// What a dock's item opens, and how.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Launch {
    /// A path, a web address or a `shell:` name.
    pub target: String,
    pub args: String,
    /// The folder it starts in; empty is Windows' choice.
    pub folder: String,
    /// Ask Windows to run it as administrator, which asks the user.
    pub admin: bool,
}

/// How [`launch`] went when it did not fail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Launched {
    Started,
    /// The user said no to Windows' administrator question.
    Cancelled,
}

/// Opens `what` as File Explorer would. It may wait on a slow disk: call it
/// from a worker thread. The caller says what may be opened.
pub fn launch(what: &Launch) -> io::Result<Launched> {
    let target = HSTRING::from(what.target.as_str());
    let args = HSTRING::from(what.args.as_str());
    let folder = HSTRING::from(what.folder.as_str());
    let or_null = |text: &HSTRING| {
        if text.is_empty() {
            PCWSTR::null()
        } else {
            PCWSTR(text.as_ptr())
        }
    };
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        // Finished before this thread leaves COM; an error is ours to show.
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: if what.admin { w!("runas") } else { w!("open") },
        lpFile: PCWSTR(target.as_ptr()),
        lpParameters: or_null(&args),
        lpDirectory: or_null(&folder),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    let started = in_com(|| {
        // An app of the Apps folder is started as Start does it, by the
        // item itself: its name may have what a command line would split.
        let app = what.target.starts_with(crate::apps::FOLDER);
        // SAFETY: COM is entered on this thread and the name is
        // NUL-terminated; the list is freed below.
        let list = app
            .then(|| unsafe {
                let item: IShellItem = SHCreateItemFromParsingName(&target, None).ok()?;
                SHGetIDListFromObject(&item).ok()
            })
            .flatten();
        if let Some(list) = list {
            info.fMask |= SEE_MASK_IDLIST;
            info.lpIDList = list.cast();
        }
        // SAFETY: the struct has its size set, and every string in it is
        // NUL-terminated or null and lives through the call, as the list
        // does, which is freed once after it.
        unsafe {
            let started = ShellExecuteExW(&mut info);
            CoTaskMemFree(list.map(|list| list.cast_const().cast()));
            started
        }
    });
    match started {
        Ok(()) => Ok(Launched::Started),
        Err(e) if e.code() == ERROR_CANCELLED.to_hresult() => Ok(Launched::Cancelled),
        Err(e) => Err(io::Error::other(e)),
    }
}

/// Shows `path` selected in its folder in File Explorer.
pub fn show_in_folder(path: &Path) -> io::Result<()> {
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let explorer = Path::new(&windows).join("explorer.exe");
    // A path has no quote in it.
    let select = HSTRING::from(format!("/select,\"{}\"", path.display()));
    execute(&HSTRING::from(explorer.as_os_str()), Some(&select))
}

/// Locks this PC, as Win+L does.
pub fn lock() -> io::Result<()> {
    // SAFETY: no arguments.
    unsafe { LockWorkStation() }.map_err(io::Error::other)
}

/// Puts this PC to sleep. Returns once it is awake again.
pub fn sleep() -> io::Result<()> {
    // SAFETY: three flags: sleep rather than hibernate, not forced, and what
    // may wake the PC still may.
    if unsafe { SetSuspendState(0, 0, 0) } != 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// What the shortcut at `path` opens. `None` if it names no file, as one
/// to a Store app does not.
pub fn shortcut(path: &Path) -> Option<Launch> {
    in_com(|| {
        // SAFETY: COM is entered on this thread; every buffer is given with
        // its length and every string is NUL-terminated.
        unsafe {
            let link: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
            let file: IPersistFile = link.cast().ok()?;
            file.Load(&HSTRING::from(path.as_os_str()), STGM_READ)
                .ok()?;
            let text = |buffer: &[u16]| {
                let end = buffer.iter().position(|c| *c == 0).unwrap_or(buffer.len());
                String::from_utf16_lossy(&buffer[..end])
            };
            let mut target = [0u16; MAX_PATH as usize];
            link.GetPath(&mut target, std::ptr::null_mut(), 0).ok()?;
            let target = text(&target);
            // Arguments and folder are extra: without them it still opens.
            let mut args = [0u16; 1024];
            let args = link
                .GetArguments(&mut args)
                .map_or(String::new(), |()| text(&args));
            let mut folder = [0u16; MAX_PATH as usize];
            let folder = link
                .GetWorkingDirectory(&mut folder)
                .map_or(String::new(), |()| text(&folder));
            (!target.is_empty()).then_some(Launch {
                target,
                args,
                folder,
                admin: false,
            })
        }
    })
}

/// The shortcuts of the apps pinned to the taskbar, by name. Only read:
/// nothing is ever written there.
pub fn taskbar_pins() -> Vec<PathBuf> {
    let Some(roaming) = std::env::var_os("APPDATA") else {
        return Vec::new();
    };
    let pinned =
        Path::new(&roaming).join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar");
    let mut pins: Vec<PathBuf> = std::fs::read_dir(pinned)
        .into_iter()
        .flatten()
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| {
            path.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
        })
        .collect();
    pins.sort_by_key(|path| path.file_name().map(|n| n.to_ascii_lowercase()));
    pins
}

/// One thing in a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderEntry {
    /// Its file name.
    pub name: String,
    pub path: PathBuf,
    pub folder: bool,
    /// It is only in the cloud, or on something as slow: to read it fetches it.
    pub away: bool,
    pub modified: Option<SystemTime>,
}

/// What is in `folder` but for what File Explorer hides, in no order, and
/// whether there was more than the first `most` that were looked at.
pub fn list(folder: &Path, most: usize) -> io::Result<(Vec<FolderEntry>, bool)> {
    const HIDDEN_OR_SYSTEM: u32 = 0x2 | 0x4;
    // Offline, recalled when it is opened, and when it is read.
    const AWAY: u32 = 0x1000 | 0x4_0000 | 0x40_0000;
    let mut names = std::fs::read_dir(folder)?;
    let mut all = Vec::new();
    for entry in names.by_ref().take(most) {
        // Windows gives both with the name: no file is opened for them.
        let entry = entry?;
        let Ok(about) = entry.metadata() else {
            continue;
        };
        if about.file_attributes() & HIDDEN_OR_SYSTEM != 0 {
            continue;
        }
        all.push(FolderEntry {
            name: entry.file_name().to_string_lossy().into_owned(),
            path: entry.path(),
            // A link to a folder is not one here, and opens as one.
            folder: about.is_dir(),
            away: about.file_attributes() & AWAY != 0,
            modified: about.modified().ok(),
        });
    }
    Ok((all, names.next().is_some()))
}

/// The order File Explorer has names in: "2" before "10".
pub fn compare_names(a: &str, b: &str) -> Ordering {
    let (a, b) = (HSTRING::from(a), HSTRING::from(b));
    // SAFETY: two NUL-terminated strings that live through the call.
    unsafe { StrCmpLogicalW(&a, &b) }.cmp(&0)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::*;

    #[test]
    fn only_a_web_address_is_a_link() {
        assert!(is_web("https://news.example/a?b=c"));
        assert!(is_web("HTTP://news.example/"));
        for not in [
            "javascript:alert(1)",
            "file:///C:/Windows/notepad.exe",
            r"C:\Windows\notepad.exe",
            "ms-settings:privacy",
            "shell:startup",
            "https://news.example/ calc.exe",
            "https://news.example/\" calc.exe",
            "",
        ] {
            assert!(!is_web(not), "{not}");
            // Refused before Windows hears of it.
            assert!(open_link(not).is_err(), "{not}");
        }
    }

    #[test]
    fn what_is_not_there_does_not_launch_and_is_no_shortcut() {
        let nothing = r"C:\no such folder\nothing.exe";
        let what = Launch {
            target: nothing.into(),
            ..Launch::default()
        };
        assert!(launch(&what).is_err());
        assert_eq!(shortcut(Path::new(nothing)), None);
    }

    #[test]
    fn a_folder_is_listed_without_what_is_hidden_and_up_to_a_limit() {
        let windows = PathBuf::from(std::env::var("SystemRoot").unwrap());
        let (all, more) = list(&windows, 10_000).unwrap();
        assert!(!more);
        let named = |name: &str| all.iter().find(|e| e.name.eq_ignore_ascii_case(name));
        assert!(named("System32").is_some_and(|e| e.folder));
        assert!(named("explorer.exe").is_some_and(|e| !e.folder && e.modified.is_some()));
        // Windows' own folder of installers is hidden and a system one.
        assert!(windows.join("Installer").exists());
        assert!(named("Installer").is_none());
        let (some, more) = list(&windows, 3).unwrap();
        assert!(some.len() <= 3 && more);
        assert!(list(Path::new(r"C:\no such folder"), 3).is_err());
    }

    #[test]
    fn names_are_in_file_explorers_order() {
        let mut names = ["b", "File 10", "file 2", "A"];
        names.sort_by(|a, b| compare_names(a, b));
        assert_eq!(names, ["A", "b", "file 2", "File 10"]);
    }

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
