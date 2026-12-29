//! The windows of the user's apps, as the taskbar would show them
//! (docs/specs/dock.md §4.6): which there are, told by Windows' own events
//! and never polled for, bringing one to the front, and closing an app.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::io;
use std::sync::mpsc::sync_channel;
use std::thread::JoinHandle;
use std::time::Duration;

use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute,
};
use windows::Win32::Storage::EnhancedStorage::PKEY_AppUserModel_ID;
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Com::StructuredStorage::{PropVariantClear, PropVariantToString};
use windows::Win32::System::ProcessStatus::EnumProcesses;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{
    GetCurrentThreadId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_TERMINATE, QueryFullProcessImageNameW, TerminateProcess,
};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::WindowsAndMessaging::{
    CHILDID_SELF, DispatchMessageW, EVENT_OBJECT_CLOAKED, EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE,
    EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_UNCLOAKED, EVENT_SYSTEM_MINIMIZEEND, EnumWindows,
    GA_ROOT, GW_OWNER, GWL_EXSTYLE, GetAncestor, GetClassNameW, GetForegroundWindow,
    GetLastActivePopup, GetMessageW, GetWindow, GetWindowLongPtrW, GetWindowRect, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, KillTimer, MSG, OBJID_WINDOW,
    PM_NOREMOVE, PeekMessageW, PostMessageW, PostThreadMessageW, SW_MINIMIZE, SW_RESTORE,
    SetForegroundWindow, SetTimer, ShowWindowAsync, SwitchToThisWindow, WINEVENT_OUTOFCONTEXT,
    WINEVENT_SKIPOWNPROCESS, WM_CLOSE, WM_QUIT, WM_TIMER, WS_EX_APPWINDOW, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW,
};
use windows::core::{BOOL, PWSTR};

use crate::shell::in_com;
use crate::widget::PxRect;
use crate::window_effect;

/// How long a burst of events is waited out before the windows are listed.
const SETTLE_MS: u32 = 60;
/// The longest path or name asked for.
const LONGEST: usize = 1024;
/// How often it is looked whether an app that was ended is gone, and how
/// long between.
const LOOKS: usize = 20;
const LOOK_AGAIN: Duration = Duration::from_millis(100);

/// One window the taskbar would show. Its `Debug` has neither a program
/// nor a name: those never reach a log.
#[derive(Clone, PartialEq, Eq)]
pub struct AppWindow {
    pub handle: isize,
    /// The whole path of its program; empty if Windows does not say.
    pub program: String,
    /// Its AppUserModelID; empty if it has none.
    pub app_id: String,
    /// Where it is on the screen, while that is followed; not of one that
    /// is minimised.
    pub area: Option<PxRect>,
}

impl std::fmt::Debug for AppWindow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "window {:#x}", self.handle)
    }
}

/// How [`show_or_minimise`] went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    InFront,
    Minimised,
}

/// Tells about the windows until it is dropped.
pub struct Watcher {
    thread: u32,
    /// Kept, so the id stays the thread's own.
    _handle: JoinHandle<()>,
}

impl Watcher {
    /// Calls `changed` with every window there is, at once and whenever one
    /// came or went, on a thread of its own; with `places` also when one
    /// is somewhere else.
    pub fn start(
        places: bool,
        changed: impl Fn(Vec<AppWindow>) + Send + 'static,
    ) -> io::Result<Self> {
        let (tx, rx) = sync_channel(1);
        let handle = std::thread::Builder::new()
            .name("app-windows".into())
            .spawn(move || {
                let mut msg = MSG::default();
                // SAFETY: makes this thread's message queue, so a WM_QUIT
                // sent as soon as its id is known is not lost.
                let id = unsafe {
                    let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
                    GetCurrentThreadId()
                };
                let _ = tx.send(id);
                in_com(|| watch(places, &changed));
            })?;
        let thread = rx.recv().map_err(io::Error::other)?;
        Ok(Self {
            thread,
            _handle: handle,
        })
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        // Not waited for: this is the UI thread.
        // SAFETY: a message for a thread whose handle is still open.
        let _ = unsafe { PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0)) };
    }
}

thread_local! {
    /// The timer that waits a burst out, 0 when none does.
    static WAITING: Cell<usize> = const { Cell::new(0) };
    /// The windows last told of: one that is gone can't be asked what it was.
    static KNOWN: RefCell<Vec<isize>> = const { RefCell::new(Vec::new()) };
}

fn watch(places: bool, changed: &dyn Fn(Vec<AppWindow>)) {
    let hook = |from, to| {
        // SAFETY: the callback is a function of this module; it is called on
        // this thread while it takes messages, and unhooked below.
        unsafe {
            SetWinEventHook(
                from,
                to,
                None,
                Some(happened),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            )
        }
    };
    // Destroyed, shown and hidden are in a row.
    let mut hooks = vec![
        hook(EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE),
        hook(EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
        hook(EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZEEND),
    ];
    if places {
        hooks.push(hook(
            EVENT_OBJECT_LOCATIONCHANGE,
            EVENT_OBJECT_LOCATIONCHANGE,
        ));
    }
    if hooks.iter().any(HWINEVENTHOOK::is_invalid) {
        tracing::error!(target: "error", "Windows does not say which windows come and go: the dock's marks may be wrong");
    }
    let mut about = HashMap::new();
    let mut last = list(places, &mut about);
    let remember = |all: &[AppWindow]| {
        KNOWN.with_borrow_mut(|known| {
            known.clear();
            known.extend(all.iter().map(|w| w.handle));
        });
    };
    remember(&last);
    changed(last.clone());
    let mut msg = MSG::default();
    // SAFETY: an ordinary message loop; `msg` lives through every call.
    while unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 {
        if msg.message == WM_TIMER && msg.wParam.0 == WAITING.get() {
            // SAFETY: this thread's own timer.
            let _ = unsafe { KillTimer(None, WAITING.replace(0)) };
            let now = list(places, &mut about);
            if now != last {
                remember(&now);
                window_effect::forget_closed();
                last = now;
                changed(last.clone());
            }
            continue;
        }
        // SAFETY: a message just taken.
        unsafe { DispatchMessageW(&msg) };
    }
    window_effect::forget_pictures();
    for hook in hooks {
        // SAFETY: hooked above on this thread.
        let _ = unsafe { UnhookWinEvent(hook) };
    }
}

/// Something of some window came or went: the windows are listed soon, if it
/// may be one of an app's.
extern "system" fn happened(
    _: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    object: i32,
    child: i32,
    _: u32,
    _: u32,
) {
    if event == EVENT_SYSTEM_MINIMIZEEND {
        window_effect::forget_picture(hwnd.0 as isize);
        return;
    }
    if object != OBJID_WINDOW.0 || child != CHILDID_SELF as i32 || WAITING.get() != 0 {
        return;
    }
    let handle = hwnd.0 as isize;
    let of_known = [
        EVENT_OBJECT_DESTROY,
        EVENT_OBJECT_HIDE,
        EVENT_OBJECT_LOCATIONCHANGE,
    ];
    let matters = if of_known.contains(&event) {
        KNOWN.with_borrow(|known| known.contains(&handle))
    } else {
        // SAFETY: a lookup on whatever window it is, gone or not.
        unsafe { GetAncestor(hwnd, GA_ROOT) == hwnd }
    };
    if matters {
        // SAFETY: a timer of this thread, for no window.
        WAITING.set(unsafe { SetTimer(None, 0, SETTLE_MS, None) });
    }
}

/// A window's process, program and AppUserModelID, asked for once.
type About = HashMap<isize, (u32, String, String)>;

/// Every window the taskbar would show, the longest known first.
fn list(places: bool, about: &mut About) -> Vec<AppWindow> {
    extern "system" fn each(hwnd: HWND, found: LPARAM) -> BOOL {
        // SAFETY: the vector below, which outlives the enumeration.
        let found = unsafe { &mut *(found.0 as *mut Vec<HWND>) };
        if belongs_on_taskbar(hwnd) {
            found.push(hwnd);
        }
        true.into()
    }
    let mut found: Vec<HWND> = Vec::new();
    // SAFETY: `found` lives through the call, which ends before it returns.
    let _ = unsafe { EnumWindows(Some(each), LPARAM((&raw mut found) as isize)) };
    about.retain(|handle, _| found.iter().any(|w| w.0 as isize == *handle));
    let mut windows: Vec<AppWindow> = found
        .into_iter()
        .map(|hwnd| {
            let handle = hwnd.0 as isize;
            let mut pid = 0;
            // SAFETY: a lookup; `pid` lives through the call.
            unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
            // A handle may be another window's by now.
            let known = about.get(&handle).filter(|(was, ..)| *was == pid);
            let (program, app_id) = match known {
                Some((_, program, app_id)) => (program.clone(), app_id.clone()),
                None => {
                    let (program, own) = process(pid);
                    let given = window_app_id(hwnd);
                    let app_id = if given.is_empty() { own } else { given };
                    about.insert(handle, (pid, program.clone(), app_id.clone()));
                    (program, app_id)
                }
            };
            AppWindow {
                handle,
                program,
                app_id,
                area: places.then(|| area(hwnd)).flatten(),
            }
        })
        .collect();
    // Windows lists them front to back, which changes with every click.
    let place = |handle| KNOWN.with_borrow(|known| known.iter().position(|k| *k == handle));
    windows.sort_by_key(|w| (place(w.handle).unwrap_or(usize::MAX), w.handle));
    windows
}

/// Where `hwnd` is to be seen, without the clear border it is dragged by.
fn area(hwnd: HWND) -> Option<PxRect> {
    let mut r = RECT::default();
    // SAFETY: lookups on a window that may close meanwhile, which then only
    // fail; the buffer is given with its size.
    unsafe {
        if IsIconic(hwnd).as_bool() {
            return None;
        }
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut r).cast(),
            size_of::<RECT>() as u32,
        )
        .ok()?;
    }
    Some(PxRect {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    })
}

fn belongs_on_taskbar(hwnd: HWND) -> bool {
    // SAFETY: lookups on a window that may close meanwhile, which then only
    // fail; every buffer is given with its size.
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() {
            return false;
        }
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let has = |bit: u32| style & bit != 0;
        if !has(WS_EX_APPWINDOW.0) {
            if has(WS_EX_TOOLWINDOW.0) || has(WS_EX_NOACTIVATE.0) {
                return false;
            }
            // Some apps own their window with one nobody sees.
            let owner = GetWindow(hwnd, GW_OWNER).unwrap_or_default();
            if !owner.is_invalid() && IsWindowVisible(owner).as_bool() {
                return false;
            }
        }
        // On another virtual desktop, or a Store app put to sleep.
        let mut cloaked = 0u32;
        let asked = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&raw mut cloaked).cast(),
            size_of::<u32>() as u32,
        );
        if asked.is_ok() && cloaked != 0 {
            return false;
        }
        let mut r = RECT::default();
        if GetWindowRect(hwnd, &mut r).is_err() || r.right <= r.left || r.bottom <= r.top {
            return false;
        }
        let mut class = [0u16; 32];
        let n = GetClassNameW(hwnd, &mut class).max(0) as usize;
        // The desktop itself.
        !matches!(
            String::from_utf16_lossy(&class[..n]).as_str(),
            "Progman" | "WorkerW"
        )
    }
}

/// The program of the process `pid` and the AppUserModelID it was installed
/// with; empty for what Windows does not say.
fn process(pid: u32) -> (String, String) {
    // SAFETY: the handle is closed below.
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return Default::default();
        };
        let named = named(process);
        let _ = CloseHandle(process);
        named
    }
}

/// The same of an open one, which has to allow the question.
fn named(process: HANDLE) -> (String, String) {
    // SAFETY: the caller's open handle; every buffer is given with its
    // length, which the call sets to what it wrote.
    unsafe {
        let mut path = [0u16; LONGEST];
        let mut n = path.len() as u32;
        let asked = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut n,
        );
        let path = asked.map_or(String::new(), |()| {
            String::from_utf16_lossy(&path[..n as usize])
        });
        let mut id = [0u16; LONGEST];
        let mut n = id.len() as u32;
        let asked = GetApplicationUserModelId(process, &mut n, Some(PWSTR(id.as_mut_ptr())));
        let id = if asked.is_ok() {
            text(&id)
        } else {
            String::new()
        };
        (path, id)
    }
}

/// The AppUserModelID a window was given itself, as a Store app's frame is.
fn window_app_id(hwnd: HWND) -> String {
    // SAFETY: COM is entered on this thread; the value is cleared after it
    // was read into a buffer given with its length.
    unsafe {
        let Ok(store) = SHGetPropertyStoreForWindow::<IPropertyStore>(hwnd) else {
            return String::new();
        };
        let Ok(mut value) = store.GetValue(&PKEY_AppUserModel_ID) else {
            return String::new();
        };
        let mut id = [0u16; LONGEST];
        let read = PropVariantToString(&value, &mut id);
        let _ = PropVariantClear(&mut value);
        read.map_or(String::new(), |()| text(&id))
    }
}

fn text(buffer: &[u16]) -> String {
    let end = buffer.iter().position(|c| *c == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..end])
}

/// What the window says it is called. Windows keeps it, so an app that
/// hangs is not waited for.
pub fn title(handle: isize) -> String {
    let mut title = [0u16; 256];
    // SAFETY: a buffer with its length, and a window that may be gone.
    let n = unsafe { GetWindowTextW(HWND(handle as *mut _), &mut title) };
    String::from_utf16_lossy(&title[..n.max(0) as usize])
}

/// Whether [`show_or_minimise`] would restore or minimise the window
/// `handle`, not only bring it to the front.
pub fn will_move(handle: isize, minimise: bool) -> bool {
    let hwnd = HWND(handle as *mut _);
    // SAFETY: lookups on a window that may be gone, which is not minimised.
    unsafe {
        IsIconic(hwnd).as_bool() || minimise && is_or_is_owned_by(GetForegroundWindow(), hwnd)
    }
}

/// Brings the window `handle` to the front, or minimises it if it is there
/// and `minimise`. One that is gone is an error of the kind `NotFound`.
pub fn show_or_minimise(handle: isize, minimise: bool) -> io::Result<Shown> {
    let hwnd = HWND(handle as *mut _);
    // SAFETY: lookups and requests on a window that may close meanwhile,
    // which then only fail. Nothing waits for the other app.
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool() {
            return Err(io::ErrorKind::NotFound.into());
        }
        let small = IsIconic(hwnd).as_bool();
        if minimise && !small && is_or_is_owned_by(GetForegroundWindow(), hwnd) {
            asked(ShowWindowAsync(hwnd, SW_MINIMIZE))?;
            return Ok(Shown::Minimised);
        }
        if small && let Err(e) = asked(ShowWindowAsync(hwnd, SW_RESTORE)) {
            // Not of an app run as administrator; as Alt+Tab does it, it may.
            if e.kind() != io::ErrorKind::PermissionDenied {
                return Err(e);
            }
            SwitchToThisWindow(hwnd, true);
            return Ok(Shown::InFront);
        }
        // A question the app has open is what has to be answered first.
        let popup = GetLastActivePopup(hwnd);
        let front = if IsWindowVisible(popup).as_bool() {
            popup
        } else {
            hwnd
        };
        if !SetForegroundWindow(front).as_bool() {
            tracing::debug!(target: "activity", "Windows only flashed the window");
        }
    }
    Ok(Shown::InFront)
}

/// Asks the window `handle` to close, as its own X does: its app may ask
/// something first, or go on without a window. One with a question open
/// comes to the front with it instead. One that is gone is an error of the
/// kind `NotFound`.
pub fn close(handle: isize) -> io::Result<()> {
    let hwnd = HWND(handle as *mut _);
    // SAFETY: a lookup and a message for a window that may be gone, which
    // then only fail. Nothing waits for the other app.
    unsafe {
        // A message for no window at all goes to this thread, and is no error.
        if !IsWindow(Some(hwnd)).as_bool() {
            return Err(io::ErrorKind::NotFound.into());
        }
        if !IsWindowEnabled(hwnd).as_bool() {
            return show_or_minimise(handle, false).map(|_| ());
        }
        PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0)).map_err(crate::watch::os_error)
    }
}

/// The processes of this session, no other user's.
fn processes() -> Vec<u32> {
    let mut all = vec![0u32; 1024];
    let n = loop {
        let mut bytes = 0;
        // SAFETY: a buffer with its size in bytes, which is all it writes.
        let asked =
            unsafe { EnumProcesses(all.as_mut_ptr(), size_of_val(&all[..]) as u32, &mut bytes) };
        if asked.is_err() {
            return Vec::new();
        }
        let n = bytes as usize / size_of::<u32>();
        // A full buffer may have left some out.
        if n < all.len() {
            break n;
        }
        all.resize(all.len() * 2, 0);
    };
    all.truncate(n);
    let session = |pid| {
        let mut id = 0;
        // SAFETY: a lookup; `id` lives through the call.
        unsafe { ProcessIdToSessionId(pid, &mut id) }
            .ok()
            .map(|()| id)
    };
    let own = session(std::process::id());
    all.retain(|pid| own.is_some() && session(*pid) == own);
    all
}

/// The programs of the running processes that are `one`'s, given a program
/// and an AppUserModelID: one entry a process, with a window or without.
pub fn running(one: impl Fn(&str, &str) -> bool) -> Vec<String> {
    let all = processes().into_iter().map(process);
    all.filter(|(program, id)| one(program, id))
        .map(|(program, _)| program)
        .collect()
}

/// Ends every process that is `one`'s at once, without asking it, and waits
/// a moment for them to be gone: how many are still there.
pub fn end(one: impl Fn(&str, &str) -> bool) -> usize {
    for pid in processes() {
        // SAFETY: the handle is closed below. The process is asked what it
        // is through that same handle, so it can't be another by now.
        unsafe {
            let access = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE;
            let Ok(process) = OpenProcess(access, false, pid) else {
                continue;
            };
            let (program, id) = named(process);
            if one(&program, &id) {
                // One that goes by itself just now is an error too.
                let _ = TerminateProcess(process, 1);
            }
            let _ = CloseHandle(process);
        }
    }
    let mut left = running(&one).len();
    for _ in 0..LOOKS {
        if left == 0 {
            break;
        }
        std::thread::sleep(LOOK_AGAIN);
        left = running(&one).len();
    }
    left
}

fn asked(done: BOOL) -> io::Result<()> {
    if done.as_bool() {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Whether `hwnd` is `of`, or a dialog of it.
fn is_or_is_owned_by(mut hwnd: HWND, of: HWND) -> bool {
    // An owner has an owner a few times at most.
    for _ in 0..16 {
        if hwnd.is_invalid() {
            return false;
        }
        if hwnd == of {
            return true;
        }
        // SAFETY: a lookup on a window that may be gone.
        hwnd = unsafe { GetWindow(hwnd, GW_OWNER) }.unwrap_or_default();
    }
    false
}

#[cfg(test)]
mod tests {
    use std::process::{Command, Stdio};
    use std::sync::mpsc::TryRecvError;

    use super::*;

    #[test]
    fn the_watcher_tells_at_once_and_ends_when_dropped() {
        let (tx, rx) = sync_channel(8);
        let watcher = Watcher::start(true, move |all| {
            let _ = tx.try_send(all);
        })
        .unwrap();
        // None at all where nobody is signed in.
        let all = rx.recv_timeout(Duration::from_secs(20)).unwrap();
        for window in &all {
            assert_ne!(window.handle, 0);
            assert!(!format!("{window:?}").contains(".exe"));
        }
        drop(watcher);
        // The callback goes with its thread; until then it may still tell.
        while rx.recv_timeout(Duration::from_secs(20)).is_ok() {}
        assert!(rx.try_recv() == Err(TryRecvError::Disconnected));
    }

    #[test]
    fn this_process_has_a_program_and_no_store_name() {
        let (program, id) = process(std::process::id());
        let own = std::env::current_exe().unwrap();
        assert!(program.eq_ignore_ascii_case(&own.display().to_string()));
        assert_eq!(id, "");
        // The idle process can't be asked.
        assert_eq!(process(0), Default::default());
    }

    #[test]
    fn an_app_without_a_window_is_found_and_ended_and_no_other() {
        let folder = std::env::temp_dir().join(format!("zenith-end-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        // Copies, so nothing else on this machine is that program.
        let cmd = crate::process::system_program("cmd.exe").unwrap();
        let start = |name: &str| {
            let copy = folder.join(name);
            std::fs::copy(&cmd, &copy).unwrap();
            // It waits for a line that never comes.
            let mut command = Command::new(&copy);
            command
                .arg("/k")
                .stdin(Stdio::piped())
                .stdout(Stdio::null());
            (copy.display().to_string(), command.spawn().unwrap())
        };
        let (path, mut one) = start("one.exe");
        let (_, mut other) = start("other.exe");
        let is_one = |program: &str, _: &str| program.eq_ignore_ascii_case(&path);
        assert_eq!(running(is_one).len(), 1);
        assert_eq!(end(is_one), 0);
        assert_eq!(one.wait().unwrap().code(), Some(1));
        assert!(other.try_wait().unwrap().is_none());
        other.kill().unwrap();
        other.wait().unwrap();
        // The loader may hold a program that just ended for a moment.
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_window_that_is_gone_is_an_error() {
        assert!(show_or_minimise(0, true).is_err());
        assert!(!will_move(0, true));
        assert!(close(0).is_err());
        assert_eq!(title(0), "");
        assert!(!is_or_is_owned_by(HWND::default(), HWND::default()));
    }
}
