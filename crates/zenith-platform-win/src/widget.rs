//! The widget windows (DESIGN §5) and the one control window behind them.
//!
//! A widget is a layered popup presented with `UpdateLayeredWindow`
//! (ADR-020), on the desktop by being owned by `Progman` and kept at the
//! bottom (ADR-022), dragged with snapping through its content's `snap`
//! (§5.3), lockable and click-through, with a right-click menu, and redrawn
//! at the next tick its content asks for. Each has its own state, so a drag,
//! a lock or a menu acts on that widget only.
//!
//! The control window is never shown. It takes what belongs to no single
//! widget: the tray's commands, Exit, a second launch handing over, the
//! bus's dirty marks (whatever each widget's visibility) and Windows'
//! clock and power broadcasts, which a message-only window would not get.
//!
//! The content (what to draw, when, where a drag lands) comes from the
//! caller, so this crate knows nothing about clocks, themes or snapping rules.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use windows::Win32::Foundation::{
    COLORREF, HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject,
    EnumDisplayMonitors, GetDC, GetMonitorInfoW, HBITMAP, HDC, HGDIOBJ, HMONITOR,
    MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL, MONITORINFO, MapWindowPoints, MonitorFromRect,
    ReleaseDC, SelectObject,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::RegisterPowerSettingNotification;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetDoubleClickTime, GetKeyState, ReleaseCapture, SetCapture, TME_LEAVE,
    TME_NONCLIENT, TRACKMOUSEEVENT, TrackMouseEvent, VK_CONTROL, VK_ESCAPE, VK_MENU,
};
use windows::Win32::UI::Shell::{
    ABN_FULLSCREENAPP, DragAcceptFiles, DragFinish, DragQueryFileW, DragQueryPoint, HDROP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CallNextHookEx, CreatePopupMenu, CreateWindowExW, DEVICE_NOTIFY_WINDOW_HANDLE,
    DefWindowProcW, DestroyMenu, DestroyWindow, DispatchMessageW, FindWindowExW, FindWindowW,
    GW_HWNDPREV, GW_OWNER, GWL_EXSTYLE, GWLP_HWNDPARENT, GetCursorPos, GetForegroundWindow,
    GetMessageTime, GetMessageW, GetWindow, GetWindowLongPtrW, GetWindowRect, HC_ACTION, HHOOK,
    HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT,
    HTTOPRIGHT, HWND_BOTTOM, HWND_NOTOPMOST, HWND_TOP, HWND_TOPMOST, IDC_ARROW, IDYES, IsWindow,
    KillTimer, LoadCursorW, MB_DEFBUTTON2, MB_ICONQUESTION, MB_SETFOREGROUND, MB_TOPMOST, MB_YESNO,
    MENUITEMINFOW, MF_CHECKED, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, MIIM_BITMAP,
    MONITORINFOF_PRIMARY, MSG, MSLLHOOKSTRUCT, MessageBoxW, PBT_APMPOWERSTATUSCHANGE,
    PBT_APMRESUMEAUTOMATIC, PBT_POWERSETTINGCHANGE, PostMessageW, PostQuitMessage, RegisterClassW,
    RegisterWindowMessageW, SC_MINIMIZE, SMTO_NORMAL, SPI_SETDESKWALLPAPER, SPI_SETWORKAREA,
    SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SendMessageTimeoutW, SetForegroundWindow, SetMenuItemInfoW, SetTimer, SetWindowLongPtrW,
    SetWindowPos, SetWindowsHookExW, ShowWindow, TPM_BOTTOMALIGN, TPM_CENTERALIGN, TPM_LEFTALIGN,
    TPM_RETURNCMD, TPM_RIGHTALIGN, TPM_RIGHTBUTTON, TPM_TOPALIGN, TPM_VCENTERALIGN, TrackPopupMenu,
    TranslateMessage, ULW_ALPHA, UnhookWindowsHookEx, UpdateLayeredWindow, WA_INACTIVE,
    WH_MOUSE_LL, WINDOWPOS, WM_ACTIVATE, WM_APP, WM_CAPTURECHANGED, WM_CLOSE, WM_DESTROY,
    WM_DISPLAYCHANGE, WM_DPICHANGED, WM_DROPFILES, WM_ENDSESSION, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_MOVING,
    WM_NCHITTEST, WM_NCLBUTTONDBLCLK, WM_NCLBUTTONDOWN, WM_NCMBUTTONUP, WM_NCMOUSELEAVE,
    WM_NCMOUSEMOVE, WM_NCRBUTTONUP, WM_NULL, WM_POWERBROADCAST, WM_QUERYENDSESSION, WM_RBUTTONDOWN,
    WM_RBUTTONUP, WM_SETTINGCHANGE, WM_SYSCOMMAND, WM_TIMECHANGE, WM_TIMER, WM_WINDOWPOSCHANGING,
    WNDCLASSW, WS_CHILD, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP,
    WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::{BOOL, GUID, HSTRING, PCWSTR, Result, w};

use zenith_core::value::ImageRef;

use crate::app_bar;
use crate::appearance::{self, MenuTheme};
use crate::carried::{self, CarriedOff};
use crate::composition::Composed;
use crate::heartbeat::Signal;
use crate::{doing, heartbeat};

mod edge;
pub use edge::reserve;

/// A rectangle in physical pixels; `right` and `bottom` are exclusive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PxRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// Premultiplied RGBA pixels, row by row, top row first.
pub struct Frame<'a> {
    pub width: u32,
    pub height: u32,
    pub rgba: &'a [u8],
}

/// What a tick produced: a new frame if anything changed, and how long to
/// wait before the next one; `None` waits for [`notify_dirty`] instead.
pub struct Tick<'a> {
    pub frame: Option<Frame<'a>>,
    pub next: Option<Duration>,
}

/// What the widget shows and how it behaves; supplied by the caller.
pub trait WidgetContent {
    /// Called at each tick. With `redraw` the content must return a frame
    /// (at `dpi`, which may have changed); otherwise only if it changed.
    fn tick(&mut self, dpi: u32, redraw: bool) -> Tick<'_>;
    /// Where a drag should put the widget, given the rectangle Windows
    /// proposes, the work area of the monitor it is on and where the other
    /// widgets on screen are.
    fn snap(&mut self, proposed: PxRect, work_area: PxRect, others: &[PxRect], dpi: u32) -> PxRect;
    /// The pointer came over the widget, or left it.
    fn pointer(&mut self, _over: bool) {}
    /// The pointer moved to `at`, in pixels from the widget's corner:
    /// whether something is to be drawn for it.
    fn moved(&mut self, _at: (i32, i32)) -> bool {
        false
    }
    /// The wheel turned at `at`, in pixels from the widget's corner: 120 to
    /// a notch, away from the user positive. Whether the content took it.
    fn wheel(&mut self, _at: (i32, i32), _delta: i32) -> bool {
        false
    }
    /// A click at `at`, if it is on something of the content's.
    fn click(&mut self, _at: (i32, i32)) -> Option<Clicked> {
        None
    }
    /// A middle click or a Ctrl+click at `at`: the command of its own it is
    /// for, if it is for one.
    fn other_click(&mut self, _at: (i32, i32)) -> Option<usize> {
        None
    }
    /// It has things on it that can be held and carried to another place, so
    /// a press on it is its own before it is a drag of the widget.
    fn holdable(&mut self) -> bool {
        false
    }
    /// How long the one at `at` is held before [`Self::take`], if there is
    /// one.
    fn holds(&mut self, _at: (i32, i32)) -> Option<Duration> {
        None
    }
    /// It is taken up: whether there was one.
    fn take(&mut self, _at: (i32, i32)) -> bool {
        false
    }
    /// It is carried to `at`: whether something is to be drawn for it.
    fn carry(&mut self, _at: (i32, i32)) -> bool {
        false
    }
    /// It is let go where it is, or back where it was if not `done`: what
    /// became of it.
    fn let_go(&mut self, _done: bool) -> Option<LetGo> {
        None
    }
    /// It is being carried where the widget can't draw it.
    fn off(&mut self) -> bool {
        false
    }
    /// The pictures of it there, given once.
    fn carried_off(&mut self) -> Option<CarriedOff> {
        None
    }
    /// Files were dropped at `at`: the place of the first among its things.
    fn drop_place(&mut self, _at: (i32, i32)) -> usize {
        0
    }
    /// Windows' region settings changed.
    fn locale_changed(&mut self);
    /// Windows' colours changed: the accent colour or the app mode. The
    /// next tick draws with whatever the content now reads.
    fn colors_changed(&mut self);
    /// A Windows setting changed that may be "Animation effects"
    /// ([`crate::system::animations_enabled`]). Content that never
    /// animates has nothing to do.
    fn animations_changed(&mut self) {}
    /// Be `size` DIPs from the next tick, or as near as the content allows
    /// (its minimum). Content of a fixed size ignores it.
    fn resize(&mut self, _size: (f32, f32)) {}
    /// Flash a frame for the user to find it by; the next ticks draw it.
    fn identify(&mut self) {}
    /// Whether the user may select it with a click and resize it by its
    /// edges and corners (FEAT-0114).
    fn sizable(&self) -> bool {
        false
    }
    /// Selected or no longer: it shows where it is held to resize it.
    fn selected(&mut self, _on: bool) {}
    /// Draw in this accent from the next tick; `None` is the global one.
    fn set_accent(&mut self, _accent: Option<(u8, u8, u8)>) {}
    /// Draw in this secondary colour from the next tick; `None` is the
    /// global one.
    fn set_secondary(&mut self, _secondary: Option<(u8, u8, u8)>) {}
    /// Draw main text in this colour from the next tick; `None` is the
    /// global one.
    fn set_text(&mut self, _text: Option<(u8, u8, u8)>) {}
    /// Draw labels in this colour from the next tick; `None` is the global
    /// one.
    fn set_label(&mut self, _label: Option<(u8, u8, u8)>) {}
    /// Draw its frame line in this colour, this many half DIPs thick and
    /// this much shown in percent, from the next tick; `None` is the
    /// theme's.
    fn set_outline(&mut self, _outline: Option<((u8, u8, u8), u8, u8)>) {}
    /// A choice of look this content offers in its menu (a clock's face),
    /// if it has one.
    fn choice(&self) -> Option<Choice> {
        None
    }
    /// Be the option numbered `option` of [`Self::choice`] from the next
    /// tick, at that look's own size.
    fn choose(&mut self, _option: usize) {}
    /// One of its on/off settings is now `on`: be drawn from it from the
    /// next tick, if it changes what is drawn.
    fn set_switch(&mut self, _setting: &str, _on: bool) {}
    /// The same for one of its numbers.
    fn set_number(&mut self, _setting: &str, _n: i64) {}
    /// The same for a choice other than [`Self::choice`]: `value` is what
    /// the setting is written as.
    fn set_option(&mut self, _setting: &str, _value: &str) {}
    /// What this content can be asked to do, first in its menu: each is
    /// known by its place in the list.
    fn commands(&self) -> Vec<String> {
        Vec::new()
    }
    /// Do its part of the command numbered `n`; the app then hears of it.
    fn command(&mut self, _n: usize) {}
    /// A second click right after the first: the command it is, if any.
    fn double_click(&mut self, _at: (i32, i32)) -> Option<usize> {
        None
    }
    /// The wheel turned with Ctrl held: the command it is, if any.
    fn ctrl_wheel(&mut self, _delta: i32) -> Option<usize> {
        None
    }
    /// What it is made from changed outside it: be drawn from that from
    /// the next tick.
    fn remake(&mut self) {}
    /// It is being put on the desktop, as number `nth` of those coming
    /// together: the next ticks may play it in.
    fn enter(&mut self, _nth: usize) {}
    /// It is being taken off the desktop: true if the next ticks play it
    /// out, until [`Self::leaving`] says it is gone.
    fn leave(&mut self) -> bool {
        false
    }
    fn leaving(&self) -> bool {
        false
    }
    /// The side of the screen it hides behind when nothing keeps it, if it
    /// does, and whether it is there to be seen now: a strip along that side
    /// says when the pointer touches it.
    fn strip(&self) -> Option<(Side, bool)> {
        None
    }
    /// The pointer came onto that strip, or left it: whether that is news.
    fn touched(&mut self, _on: bool) -> bool {
        false
    }
    /// A menu of it is open or it is being dragged, or no longer.
    fn busy(&mut self, _on: bool) {}
}

/// What became of something that was carried and let go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LetGo {
    /// It went from the first place to the second.
    Moved(usize, usize),
    /// The one at this place was let go off the widget.
    Off(usize),
}

/// What a click on a widget's content asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Clicked {
    /// Nothing more than to be drawn again.
    Taken,
    /// This text on the clipboard.
    Copy(String),
    /// One of its [`WidgetContent::commands`].
    Command(usize),
    /// A link it shows: the app's to open, once the user has said so.
    Link(String),
    /// A menu of these names, whose first is the command `first`.
    Menu {
        names: Vec<String>,
        first: usize,
        /// To the left of every name.
        icon: Option<Arc<ImageRef>>,
        /// The point it is beside, in pixels from the widget's corner, and
        /// on which side of that; `None` is at the pointer.
        beside: Option<((i32, i32), Side)>,
    },
}

/// The side of a point that a menu is on, its middle in line with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Above,
    Below,
    Left,
    Right,
}

/// One look out of a few that a widget's content can take: a submenu of
/// its menu, the current one ticked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    /// The submenu's name: "Face".
    pub title: String,
    pub options: Vec<String>,
    pub current: usize,
}

/// Where a widget sits among other windows (DESIGN §5.2 spike 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZOrder {
    OnDesktop,
    Normal,
    Topmost,
}

/// How a widget starts.
#[derive(Clone, Debug)]
pub struct WidgetOptions {
    /// What the user knows it as; a question about it names it.
    pub label: String,
    /// What the supervisor is told the host was working on, should this
    /// widget crash it ([`crate::doing`]).
    pub about: String,
    /// Top-left corner, in physical pixels.
    pub x: i32,
    pub y: i32,
    pub z_order: ZOrder,
    pub locked: bool,
    pub click_through: bool,
    /// `false` starts it hidden, until something shows every widget.
    pub visible: bool,
    /// Its number among the widgets put on the desktop together.
    pub nth: usize,
    /// Its size in DIPs, if not its content's own ([`WidgetContent::resize`]).
    pub size: Option<(f32, f32)>,
    /// How opaque the whole widget is, in percent: applied when it is
    /// shown, so changing it draws nothing again.
    pub opacity: u8,
    /// It opens for a moment, as a menu does: it has the keyboard, and
    /// [`WidgetEvent::Dismissed`] says when it is to go.
    pub popup: bool,
}

/// One monitor: its work area (the monitor minus the taskbar and app
/// bars), in physical pixels, and its DPI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Monitor {
    pub work: PxRect,
    /// The whole monitor, taskbar included.
    pub full: PxRect,
    pub dpi: u32,
}

/// An edit to one widget from outside it (the settings window), done as
/// its menu does it and reported the same way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Lock(bool),
    ClickThrough(bool),
    ZOrder(ZOrder),
    /// Already confirmed by the user: no question is asked.
    Remove,
    Identify,
    Accent(Option<(u8, u8, u8)>),
    Secondary(Option<(u8, u8, u8)>),
    /// Main text.
    Text(Option<(u8, u8, u8)>),
    /// Labels, units and captions.
    Label(Option<(u8, u8, u8)>),
    /// The frame line: its colour, half DIPs and percent.
    Outline(Option<((u8, u8, u8), u8, u8)>),
    /// An option of its content's [`Choice`].
    Choose(usize),
    /// One of its content's on/off settings.
    Switch(String, bool),
    /// One of its content's numbers.
    Number(String, i64),
    /// One of its content's other choices: the setting and its value.
    Option(String, String),
    /// Percent; the picture is shown again as it is, not drawn again.
    Opacity(u8),
    /// Something the content draws from changed outside it (its
    /// background): it draws again.
    Redraw,
    /// What its content is made from changed (a skin's file): it makes
    /// itself again and draws.
    Remake,
    /// What the user calls it now, for its Remove question.
    Name(String),
    /// Bring it back after Close.
    Show,
    /// Come in again where it is, for the user to see how.
    Enter,
}

/// The caller's name for a widget, given to [`add`] and handed back with
/// everything that widget reports.
pub type WidgetKey = u64;

/// What one widget reports back as it runs.
#[derive(Debug)]
pub enum WidgetEvent {
    /// The widget was off every monitor and was moved onto one.
    BroughtBack {
        from: (i32, i32),
        to: (i32, i32),
    },
    DpiChanged(u32),
    /// `TaskbarCreated` arrived: Explorer restarted, or the display changed;
    /// the widget was re-owned and re-pinned either way.
    TaskbarCreated,
    Locked(bool),
    ClickThrough(bool),
    ZOrder(ZOrder),
    /// Shown or hidden: by the tray, or Close in its menu.
    Visible(bool),
    /// A drag ended with the widget somewhere else.
    Moved,
    /// Close was chosen in its menu; it is hidden already.
    Closed,
    /// Duplicate was chosen in its menu.
    Duplicate,
    /// Remove was chosen in its menu and confirmed; its window closes as
    /// soon as this has been heard.
    Removed,
    /// The left button was pressed and let go on the widget without
    /// dragging it.
    Clicked,
    /// The wheel was turned over the widget: 120 to a notch, away from the
    /// user positive.
    Scrolled(i32),
    /// Edit in Settings was chosen in its menu.
    EditInSettings,
    /// An option of its content's [`Choice`] was chosen in its menu; the
    /// content has taken it already.
    Chose(usize),
    /// One of its content's [`WidgetContent::commands`] was asked for; the
    /// content has done its part.
    Command(usize),
    /// A link the content shows was clicked.
    Link(String),
    /// The thing at the first place was carried to the second.
    Rearranged(usize, usize),
    /// The thing at this place was carried off the widget.
    TakenOff(usize),
    /// These files were dropped on it, before the thing at this place; told
    /// after [`accept_files`].
    Dropped(Vec<PathBuf>, usize),
    /// Esc, or another window came to the front: a popup is to be closed.
    Dismissed,
    /// A new frame was presented; reported only while
    /// [`report_presents`] is on.
    Presented,
}

/// What the control window reports: things that belong to no one widget.
#[derive(Debug)]
pub enum AppEvent {
    /// An app fills the monitor of this number (in the order of
    /// [`monitors`]), or none does; told after [`watch_full_screen`].
    FullScreen(Option<usize>),
    /// The user launched the exe again; it handed over to this copy, which
    /// opens Settings.
    HandedOver,
    /// Settings was chosen in the tray menu, or the tray icon was
    /// double-clicked.
    OpenSettings,
    /// The settings pipe has something for the UI thread
    /// ([`notify_settings`]).
    Settings,
    /// Check for Updates was chosen in the tray menu.
    CheckUpdates,
    /// A minute after [`set_slow_clock`], and every hour from then on: for
    /// what is due by the day, not by the second.
    SlowClock,
    /// The system clock or time zone changed.
    ClockChanged,
    /// Windows resumed from sleep.
    Resumed,
    /// The battery's charge changed, or the PC was plugged in or unplugged.
    PowerChanged,
    /// An address of this PC came, went or changed.
    NetworkChanged,
    /// A theme was chosen in the tray; the menus are already drawn in it.
    Theme(MenuTheme),
    /// Start with Windows was clicked in the tray.
    StartWithWindows,
    /// Windows is logging off or shutting down; the windows close next.
    EndSession,
    /// The wallpaper, or how it is placed, changed.
    WallpaperChanged,
    /// A monitor was added, removed or changed its resolution.
    DisplayChanged,
    /// A monitor's work area changed: a taskbar or another bar was docked,
    /// resized, closed or set to hide itself.
    WorkAreaChanged,
}

/// Who the windows answer to; supplied by the caller. Called on the UI
/// thread, never from inside another of its own calls: what a call sets
/// off (it may [`add`] a widget, which reports in turn) is told once the
/// call has returned.
pub trait App {
    /// The control window exists and [`run`] is about to serve it: the
    /// moment to [`add`] the widgets.
    fn started(&mut self);
    /// The widgets the bus marked dirty since the last call. Asked for at
    /// every notification, whether those widgets are shown or not, so the
    /// bus can notify again.
    fn take_dirty(&mut self) -> Vec<WidgetKey>;
    fn widget_event(&mut self, widget: WidgetKey, event: WidgetEvent);
    fn app_event(&mut self, event: AppEvent);
}

/// What the tray (or anything else on this thread) can ask of the widgets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WidgetCommand {
    Show,
    Hide,
    /// Play the widgets that are shown in again, as at the start.
    Restart,
    LockAll,
    UnlockAll,
    Exit,
    /// Exit, and have the supervisor start the widgets again as usual.
    StartAgain,
    /// Exit, and have the supervisor put the downloaded update in place.
    Update,
    /// Check for Updates was chosen in the tray menu.
    CheckUpdates,
    /// Draw Zenith's menus in this theme.
    Theme(MenuTheme),
    /// Switch Start with Windows; the app decides which way.
    StartWithWindows,
    /// Open the settings window, or bring it to the front.
    OpenSettings,
}

impl WidgetCommand {
    fn code(self) -> usize {
        match self {
            Self::Show => 1,
            Self::Hide => 2,
            Self::LockAll => 3,
            Self::Exit => 4,
            Self::UnlockAll => 5,
            Self::Theme(MenuTheme::Dark) => 6,
            Self::Theme(MenuTheme::Light) => 7,
            Self::Theme(MenuTheme::System) => 8,
            Self::StartWithWindows => 9,
            Self::OpenSettings => 10,
            Self::Restart => 11,
            Self::StartAgain => 12,
            Self::Update => 13,
            Self::CheckUpdates => 14,
        }
    }
}

/// Queues `command` for the control window, from any thread. `false` if there
/// is none (it has not been created yet, or it has closed).
pub fn post(command: WidgetCommand) -> bool {
    let hwnd = HWND(DIRTY_TARGET.load(Ordering::Acquire) as *mut _);
    if hwnd.is_invalid() {
        return false;
    }
    // SAFETY: a message with no pointers in it, to our own window.
    unsafe {
        PostMessageW(
            Some(hwnd),
            WM_APP_COMMAND,
            WPARAM(command.code()),
            LPARAM(0),
        )
    }
    .is_ok()
}

/// Tells the control window that the bus has dirty widgets for it, from any
/// thread. `false` if there is no window (yet, or any more); the bus then
/// tries again with its next publish.
pub fn notify_dirty() -> bool {
    let hwnd = HWND(DIRTY_TARGET.load(Ordering::Acquire) as *mut _);
    if hwnd.is_invalid() {
        return false;
    }
    // SAFETY: a message with no pointers in it; a window handle that has
    // been destroyed makes the call fail, nothing more.
    unsafe { PostMessageW(Some(hwnd), WM_APP_DIRTY, WPARAM(0), LPARAM(0)) }.is_ok()
}

/// Tells the control window, from any thread, that the settings pipe has
/// something for the UI thread: the app hears [`AppEvent::Settings`].
/// `false` if there is no window.
pub fn notify_settings() -> bool {
    let hwnd = HWND(DIRTY_TARGET.load(Ordering::Acquire) as *mut _);
    if hwnd.is_invalid() {
        return false;
    }
    // SAFETY: a message with no pointers in it, as for notify_dirty.
    unsafe { PostMessageW(Some(hwnd), WM_APP_SETTINGS, WPARAM(0), LPARAM(0)) }.is_ok()
}

/// The control window, for [`notify_dirty`] on other threads.
static DIRTY_TARGET: AtomicUsize = AtomicUsize::new(0);
/// [`WidgetEvent::Presented`] is reported ([`report_presents`]).
static REPORT_PRESENTS: AtomicBool = AtomicBool::new(false);

const TICK: usize = 1;
/// The timer of a press that is held, and how often a carry looks for Esc:
/// a widget never has the keyboard focus.
const HOLD: usize = 2;
const CARRY_MS: u32 = 50;
/// How far a press may stray and still be a hold, in DIPs.
const STRAY: i32 = 6;
/// `MK_CONTROL`: Ctrl was held.
const MK_CONTROL: usize = 0x0008;
const WM_APP_COMMAND: u32 = WM_APP + 1;
const WM_APP_DIRTY: u32 = WM_APP + 2;
const WM_APP_SETTINGS: u32 = WM_APP + 3;
pub(crate) const WM_APP_BAR: u32 = WM_APP + 4;
/// A button went down off every widget: a selected one no longer is.
const WM_APP_UNSELECT: u32 = WM_APP + 5;
/// An address of this PC changed ([`network_changed`]).
const WM_APP_NETWORK: u32 = WM_APP + 6;
/// One is on its way to the control window: Windows tells of each address
/// of each adapter, and one message says it all.
static NETWORK_TOLD: AtomicBool = AtomicBool::new(false);

/// Tells the control window, from Windows' own thread, that an address
/// changed: the app hears [`AppEvent::NetworkChanged`].
fn network_changed() {
    let hwnd = HWND(DIRTY_TARGET.load(Ordering::Acquire) as *mut _);
    if hwnd.is_invalid() || NETWORK_TOLD.swap(true, Ordering::AcqRel) {
        return;
    }
    // SAFETY: a message with no pointers in it, as for notify_dirty.
    if unsafe { PostMessageW(Some(hwnd), WM_APP_NETWORK, WPARAM(0), LPARAM(0)) }.is_err() {
        NETWORK_TOLD.store(false, Ordering::Release);
    }
}
/// DIPs from an edge of a selected widget within which it is held to be
/// resized; twice that along each edge from a corner.
const GRIP: i32 = 8;
const CMD_LOCK: usize = 1;
const CMD_CLICK_THROUGH: usize = 2;
const CMD_ON_DESKTOP: usize = 3;
const CMD_NORMAL: usize = 4;
const CMD_TOPMOST: usize = 5;
const CMD_DUPLICATE: usize = 6;
const CMD_REMOVE: usize = 7;
const CMD_CLOSE: usize = 8;
const CMD_EDIT_IN_SETTINGS: usize = 9;
/// The side of an icon in a menu, in DIPs.
const MENU_ICON: u32 = 20;
/// The first of the content's own commands; there is room for 50.
const CMD_OWN: usize = 50;
/// The first option of the content's [`Choice`]; the others follow it.
const CMD_CHOICE: usize = 100;

struct Surface {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    width: u32,
    height: u32,
}

impl Surface {
    fn new(width: u32, height: u32) -> Option<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                biHeight: -(height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        // SAFETY: a memory DC and a 32-bit top-down DIB section selected into
        // it; `bits` stays valid until Drop deletes the bitmap.
        unsafe {
            let dc = CreateCompatibleDC(None);
            let bitmap =
                CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
            let old = SelectObject(dc, bitmap.into());
            Some(Self {
                dc,
                bitmap,
                old,
                bits: bits.cast(),
                width,
                height,
            })
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        // SAFETY: undoes exactly what `new` did, once.
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

/// One widget window's state. What the window procedure reads while the
/// content may be borrowed (a present that resizes the window sends
/// `WM_WINDOWPOSCHANGING` at once) is in cells outside `inner`.
struct Widget {
    key: WidgetKey,
    label: RefCell<String>,
    about: String,
    hwnd: HWND,
    z_order: Cell<ZOrder>,
    locked: Cell<bool>,
    click_through: Cell<bool>,
    visible: Cell<bool>,
    /// Not visible any more, but still being played out.
    leaving: Cell<Option<Leaving>>,
    /// The press now held has moved the widget.
    dragged: Cell<bool>,
    /// Clicked, and showing where it is held to resize it.
    selected: Cell<bool>,
    /// Held by an edge or a corner, and following the pointer.
    sizing: Cell<Option<Sizing>>,
    /// When and where the last click was, for a double click while locked.
    last_click: Cell<Option<(i32, (i32, i32))>>,
    /// The left button is down on content that can be held.
    press: Cell<Option<Press>>,
    /// The pointer is over it, and Windows will say when it leaves.
    pointed: Cell<bool>,
    /// The constant alpha it is shown with, 0–255.
    alpha: Cell<u8>,
    /// [`WidgetOptions::popup`].
    popup: bool,
    edge: edge::AtEdge,
    inner: RefCell<Inner>,
}

/// A press on content that can be held.
#[derive(Clone, Copy)]
struct Press {
    /// Where it began, from the widget's corner.
    at: (i32, i32),
    /// It went too far to become a hold.
    moved: bool,
    /// It was held long enough: something is being carried.
    carrying: bool,
}

/// What happens to a widget once it has been played out.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Leaving {
    Hide,
    Remove,
}

struct Inner {
    content: Box<dyn WidgetContent>,
    surface: Option<Surface>,
}

thread_local! {
    static WIDGETS: RefCell<Vec<Rc<Widget>>> = const { RefCell::new(Vec::new()) };
    static APP: RefCell<Option<Box<dyn App>>> = const { RefCell::new(None) };
    /// What the app has still to be told, in order ([`tell`]).
    static QUEUE: RefCell<VecDeque<Told>> = const { RefCell::new(VecDeque::new()) };
    static CONTROL: Cell<usize> = const { Cell::new(0) };
    /// The control window is registered to hear of full-screen apps.
    static WATCHING: Cell<bool> = const { Cell::new(false) };
    /// The mouse hook, installed exactly while some widget is click-through
    /// or selected.
    static HOOK: Cell<Option<HHOOK>> = const { Cell::new(None) };
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
    static HAND_OVER: Cell<u32> = const { Cell::new(0) };
    /// The first present is logged under `perf` (startup to visible), the
    /// first failure under `render`; later ones are not, so a widget that
    /// can't be shown doesn't fill the log once a second.
    static PRESENTED: Cell<bool> = const { Cell::new(false) };
    /// The supervisor's pipe, when there is a supervisor ([`set_heartbeat`]).
    static HEARTBEAT: RefCell<Option<heartbeat::Client>> = const { RefCell::new(None) };
    static PRESENT_FAILED: Cell<bool> = const { Cell::new(false) };
    /// The desktop backdrop window ([`set_desktop_backdrop`]), while there
    /// is one, and whether it is behind the desktop icons.
    static BACKDROP: Cell<usize> = const { Cell::new(0) };
    static BACKDROP_BEHIND: Cell<bool> = const { Cell::new(false) };
    /// Behind the icons, what shows the backdrop's picture.
    static BACKDROP_COMPOSED: RefCell<Option<Composed>> = const { RefCell::new(None) };
}

/// The window class a second launch looks for ([`crate::instance`]).
/// `GUID_BATTERY_PERCENTAGE_REMAINING`: the power setting whose change
/// is the battery's charge moving by a percent.
const BATTERY_PERCENTAGE_REMAINING: GUID = GUID::from_u128(0xa7ad8041_b45a_4cae_87a3_eecbb468a9e1);

pub(crate) const CONTROL_CLASS: PCWSTR = w!("ZenithControl");
const BACKDROP_CLASS: PCWSTR = w!("ZenithBackdrop");

/// The widget whose window is `hwnd`, if it is one of ours and still open.
fn find(hwnd: HWND) -> Option<Rc<Widget>> {
    WIDGETS.with_borrow(|all| all.iter().find(|w| w.hwnd == hwnd).cloned())
}

/// Every open widget, copied out so no borrow is held while they are acted on.
fn widgets() -> Vec<Rc<Widget>> {
    WIDGETS.with_borrow(Clone::clone)
}

/// Creates the control window on this thread, answering to `app`. After
/// this [`post`] and [`notify_dirty`] reach it; [`add`] the widgets, then
/// [`run`]. The process declared its DPI awareness first
/// (`system::set_per_monitor_dpi_aware`).
pub fn start(app: Box<dyn App>) -> Result<()> {
    // SAFETY: both classes are registered and the window created on this
    // thread, which also drives and destroys them.
    unsafe {
        let instance = GetModuleHandleW(None)?;
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            lpszClassName: w!("ZenithWidget"),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        });
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(backdrop_proc),
            hInstance: instance.into(),
            lpszClassName: BACKDROP_CLASS,
            ..Default::default()
        });
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(control_proc),
            hInstance: instance.into(),
            lpszClassName: CONTROL_CLASS,
            ..Default::default()
        });
        edge::register_class()?;
        TASKBAR_CREATED.set(RegisterWindowMessageW(w!("TaskbarCreated")));
        HAND_OVER.set(crate::instance::hand_over_message());
        // A top-level window that is never shown: Windows' broadcasts
        // (clock, power) reach it, which they would not a message-only one.
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            CONTROL_CLASS,
            w!("Zenith Desklet"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        // Every percent of battery charge is reported; without this only
        // plugging in, unplugging and a low battery are. Kept until the
        // window, and with it the process, ends. A PC that refuses still
        // gets those coarser reports.
        if let Err(e) = RegisterPowerSettingNotification(
            HANDLE(hwnd.0),
            &BATTERY_PERCENTAGE_REMAINING,
            DEVICE_NOTIFY_WINDOW_HANDLE,
        ) {
            tracing::warn!(target: "provider", "battery changes are reported coarsely: {e}");
        }
        APP.with_borrow_mut(|a| *a = Some(app));
        CONTROL.set(hwnd.0 as usize);
        DIRTY_TARGET.store(hwnd.0 as usize, Ordering::Release);
        if !crate::metrics::watch_addresses(network_changed) {
            tracing::warn!(target: "provider", "address changes are not reported");
        }
    }
    Ok(())
}

/// Beats to the supervisor through `client` every
/// [`heartbeat::BEAT_EVERY`] from this thread's control window, so a frozen
/// message loop is a hang (DESIGN §11.3), and tells it before an exit on
/// purpose. Call after [`start`].
pub fn set_heartbeat(mut client: heartbeat::Client) {
    let hwnd = HWND(CONTROL.get() as *mut _);
    if hwnd.is_invalid() {
        return;
    }
    if let Err(e) = client.beat() {
        tracing::error!(target: "supervisor", "the supervisor can't be reached: {e}");
        return;
    }
    HEARTBEAT.set(Some(client));
    let ms = heartbeat::BEAT_EVERY.as_millis() as u32;
    // SAFETY: a timer on our own window, on its own thread.
    unsafe { SetTimer(Some(hwnd), HEARTBEAT_TIMER, ms, None) };
}

/// The control window's timer that beats.
const HEARTBEAT_TIMER: usize = 1;

/// The control window's timer behind [`AppEvent::SlowClock`].
const SLOW_CLOCK_TIMER: usize = 2;
const SLOW_CLOCK_FIRST_MS: u32 = 60 * 1000;
const SLOW_CLOCK_EVERY_MS: u32 = 60 * 60 * 1000;

/// Starts [`AppEvent::SlowClock`]: once a minute from now, then hourly. One
/// timer of the control window; nothing runs in between. Call after
/// [`start`].
pub fn set_slow_clock() {
    let hwnd = HWND(CONTROL.get() as *mut _);
    if !hwnd.is_invalid() {
        // SAFETY: a timer on our own window, on its own thread.
        unsafe { SetTimer(Some(hwnd), SLOW_CLOCK_TIMER, SLOW_CLOCK_FIRST_MS, None) };
    }
}

/// Sends `signal` to the supervisor if there is one. A supervisor that has
/// gone is logged once and not tried again.
fn tell_supervisor(signal: Signal) {
    let failed = HEARTBEAT.with_borrow_mut(|client| {
        let result = client.as_mut().map(|c| match signal {
            Signal::Beat => c.beat(),
            Signal::CleanExit => c.clean_exit(),
            Signal::Again => c.again(),
            Signal::Update => c.update(),
        });
        matches!(result, Some(Err(_))).then(|| client.take())
    });
    if failed.is_some() {
        tracing::error!(target: "supervisor", "the supervisor can't be reached any more; no more heartbeats");
    }
}

/// Closes every widget and then the control window, which ends the loop.
fn close_all(control: HWND) {
    // SAFETY: our own windows, from their own thread; the control window
    // last.
    unsafe {
        for widget in widgets() {
            let _ = DestroyWindow(widget.hwnd);
        }
        if let Some(backdrop) = backdrop_window() {
            let _ = DestroyWindow(backdrop);
        }
        let _ = DestroyWindow(control);
    }
}

/// Puts one more widget on the desktop, named `key` in everything it
/// reports. Drawn, placed and shown before this returns.
pub fn add(key: WidgetKey, content: Box<dyn WidgetContent>, options: WidgetOptions) -> Result<()> {
    // The window is created on the thread that called `start`, which drives
    // and destroys it.
    let style = if options.popup {
        WS_EX_LAYERED | WS_EX_TOOLWINDOW
    } else {
        WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE
    };
    // SAFETY: as said above.
    let hwnd = unsafe {
        CreateWindowExW(
            style,
            w!("ZenithWidget"),
            w!("Zenith Desklet widget"),
            WS_POPUP,
            options.x,
            options.y,
            1,
            1,
            None,
            None,
            Some(GetModuleHandleW(None)?.into()),
            None,
        )?
    };
    let widget = Rc::new(Widget {
        key,
        label: RefCell::new(options.label),
        about: options.about,
        hwnd,
        z_order: Cell::new(options.z_order),
        locked: Cell::new(options.locked),
        click_through: Cell::new(options.click_through),
        visible: Cell::new(options.visible),
        leaving: Cell::new(None),
        dragged: Cell::new(false),
        selected: Cell::new(false),
        sizing: Cell::new(None),
        last_click: Cell::new(None),
        press: Cell::new(None),
        pointed: Cell::new(false),
        alpha: Cell::new(alpha_of(options.opacity)),
        popup: options.popup,
        edge: edge::AtEdge::default(),
        inner: RefCell::new(Inner {
            content,
            surface: None,
        }),
    });
    let _doing = doing::note(&widget.about);
    WIDGETS.with_borrow_mut(|all| all.push(Rc::clone(&widget)));
    if let Some(size) = options.size {
        widget.inner.borrow_mut().content.resize(size);
    }
    if options.visible {
        widget.inner.borrow_mut().content.enter(options.nth);
    }
    redraw(&widget, true);
    bring_onto_a_monitor(&widget);
    apply_z_order(&widget);
    apply_click_through(&widget);
    if options.visible {
        // SAFETY: shows our own window without activating it.
        let _ = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
    }
    if options.popup {
        // SAFETY: our own window; Windows allows it after the user's click.
        let _ = unsafe { SetForegroundWindow(hwnd) };
    }
    Ok(())
}

/// Closes the widget `key` at once and reports nothing.
pub fn close(key: WidgetKey) {
    if let Some(widget) = by_key(key) {
        destroy(&widget);
    }
}

/// Has the widget `key` take files dropped on it.
pub fn accept_files(key: WidgetKey) {
    if let Some(widget) = by_key(key) {
        // SAFETY: a flag of our own window.
        unsafe { DragAcceptFiles(widget.hwnd, true) };
    }
}

/// The most files one drop is read for.
const MOST_DROPPED: u32 = 200;

/// The files of a drop, and where on the widget that was.
fn dropped(drop: HDROP) -> (Vec<PathBuf>, (i32, i32)) {
    // SAFETY: the handle came with the message and is let go here, once;
    // every buffer has room for the name and its end.
    unsafe {
        let mut at = POINT::default();
        let _ = DragQueryPoint(drop, &mut at);
        let count = DragQueryFileW(drop, u32::MAX, None).min(MOST_DROPPED);
        let files = (0..count).map(|n| {
            let mut name = vec![0u16; DragQueryFileW(drop, n, None) as usize + 1];
            let length = DragQueryFileW(drop, n, Some(&mut name)) as usize;
            PathBuf::from(String::from_utf16_lossy(&name[..length]))
        });
        let files = files.collect();
        DragFinish(drop);
        (files, (at.x, at.y))
    }
}

/// The open widget `key`.
fn by_key(key: WidgetKey) -> Option<Rc<Widget>> {
    WIDGETS.with_borrow(|all| all.iter().find(|w| w.key == key).cloned())
}

/// Has Explorer tell the control window when an app goes full screen, as it
/// tells every app bar, or no longer. No space is reserved: that needs a
/// position, which is never sent. `again` registers anew, for an Explorer
/// that started after the last time.
pub fn watch_full_screen(on: bool, again: bool) {
    let control = CONTROL.get();
    if control == 0 {
        return;
    }
    let was = WATCHING.replace(on);
    if was == on && !(on && again) {
        return;
    }
    if was {
        app_bar::register(HWND(control as *mut _), false);
    }
    if on {
        app_bar::register(HWND(control as *mut _), true);
    }
}

/// Which monitor the window in front is on, counted as [`monitors`] does.
fn monitor_in_front() -> Option<usize> {
    // SAFETY: lookups on whatever window is in front.
    let front = unsafe { GetForegroundWindow() };
    if front.is_invalid() {
        return None;
    }
    let r = window_rect(front);
    let middle = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
    monitor_info().iter().position(|m| {
        (m.full.left..m.full.right).contains(&middle.0)
            && (m.full.top..m.full.bottom).contains(&middle.1)
    })
}

/// Takes the widget `key` out of the way of a full-screen app, or puts it
/// back; it stays shown in every other sense.
pub fn cover(key: WidgetKey, covered: bool) {
    let Some(widget) = by_key(key).filter(|w| w.visible.get()) else {
        return;
    };
    let how = if covered { SW_HIDE } else { SW_SHOWNOACTIVATE };
    // SAFETY: shows or hides our own window without activating it.
    let _ = unsafe { ShowWindow(widget.hwnd, how) };
    widget.edge.covered.set(covered);
    edge::follow(&widget);
}

/// Where the widget `key` is, in physical pixels. `None` if there is no
/// such widget.
pub fn rect(key: WidgetKey) -> Option<PxRect> {
    let widget = by_key(key)?;
    let r = window_rect(widget.hwnd);
    Some(PxRect {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    })
}

/// The DPI of the monitor the widget `key` is on.
pub fn dpi(key: WidgetKey) -> Option<u32> {
    let widget = by_key(key)?;
    // SAFETY: the DPI of our own window.
    Some(unsafe { GetDpiForWindow(widget.hwnd) }.max(96))
}

/// The work area of every monitor (the monitor minus the taskbar and app
/// bars), in physical pixels: the primary monitor first, then the others
/// from left to right and top to bottom. A widget's saved place counts
/// monitors in this order.
pub fn monitors() -> Vec<PxRect> {
    monitor_info().into_iter().map(|m| m.work).collect()
}

/// Every monitor in the order of [`monitors`], with its DPI.
pub fn monitor_info() -> Vec<Monitor> {
    extern "system" fn each(monitor: HMONITOR, _: HDC, _: *mut RECT, found: LPARAM) -> BOOL {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: `found` is the vector `monitor_info` passed, which
        // outlives the enumeration; the info struct has its size set.
        unsafe {
            if GetMonitorInfoW(monitor, &mut info).as_bool() {
                let found = &mut *(found.0 as *mut Vec<(bool, RECT, RECT, u32)>);
                found.push((
                    info.dwFlags & MONITORINFOF_PRIMARY != 0,
                    info.rcWork,
                    info.rcMonitor,
                    monitor_dpi(monitor),
                ));
            }
        }
        true.into()
    }
    let mut found: Vec<(bool, RECT, RECT, u32)> = Vec::new();
    // SAFETY: the callback is called before this returns, with the pointer
    // to `found` given here.
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(each), LPARAM(&raw mut found as isize)) };
    found.sort_by_key(|(primary, r, _, _)| (!primary, r.left, r.top));
    found
        .into_iter()
        .map(|(_, work, full, dpi)| Monitor {
            work: px(work),
            full: px(full),
            dpi,
        })
        .collect()
}

/// A monitor's DPI; 96 if Windows won't say.
fn monitor_dpi(monitor: HMONITOR) -> u32 {
    let (mut x, mut y) = (0, 0);
    // SAFETY: a DPI query on a monitor handle Windows gave us.
    match unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y) } {
        Ok(()) => x.max(96),
        Err(_) => 96,
    }
}

fn px(r: RECT) -> PxRect {
    PxRect {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    }
}

/// Reports [`WidgetEvent::Presented`] from now on (`true`) or no longer:
/// on only while the settings window's Desktop page shows the widgets.
pub fn report_presents(on: bool) {
    REPORT_PRESENTS.store(on, Ordering::Release);
}

/// What the widget `key` shows now: its width, height and premultiplied
/// BGRA pixels. `None` if it has not been drawn or is not open.
pub fn pixels(key: WidgetKey) -> Option<(u32, u32, Vec<u8>)> {
    let widget = by_key(key)?;
    let inner = widget.inner.try_borrow().ok()?;
    let surface = inner.surface.as_ref()?;
    let len = (surface.width * surface.height * 4) as usize;
    // SAFETY: the DIB section holds exactly width × height 32-bit pixels,
    // and lives as long as `inner` is borrowed.
    let bgra = unsafe { std::slice::from_raw_parts(surface.bits, len) }.to_vec();
    Some((surface.width, surface.height, bgra))
}

/// Puts the widget `key` at `to` (physical pixels): moved, and drawn at
/// that size in DIPs at the DPI of the monitor `to` is on, or as near as
/// its content allows; kept inside that monitor's work area. With `done`
/// the move is reported as a drag's end is ([`WidgetEvent::Moved`]).
pub fn place(key: WidgetKey, to: PxRect, done: bool) {
    let Some(widget) = by_key(key) else {
        return;
    };
    let r = RECT {
        left: to.left,
        top: to.top,
        right: to.right,
        bottom: to.bottom,
    };
    let work = edge::own_area(&widget, work_area(&r));
    // SAFETY: a monitor lookup by rectangle.
    let dpi = monitor_dpi(unsafe { MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST) });
    let scale = dpi as f32 / 96.0;
    let width = (to.right - to.left).clamp(1, (work.right - work.left).max(1));
    let height = (to.bottom - to.top).clamp(1, (work.bottom - work.top).max(1));
    widget
        .inner
        .borrow_mut()
        .content
        .resize((width as f32 / scale, height as f32 / scale));
    // Moved first, so a new monitor's DPI is known (`WM_DPICHANGED`) when
    // the content draws at its new size.
    move_window(widget.hwnd, to.left, to.top);
    redraw(&widget, true);
    // The content may be larger than asked (its minimum): kept inside.
    let shown = window_rect(widget.hwnd);
    let (w, h) = (shown.right - shown.left, shown.bottom - shown.top);
    let x = to.left.clamp(work.left, (work.right - w).max(work.left));
    let y = to.top.clamp(work.top, (work.bottom - h).max(work.top));
    if (x, y) != (shown.left, shown.top) {
        move_window(widget.hwnd, x, y);
    }
    edge::follow(&widget);
    if done {
        emit(&widget, WidgetEvent::Moved);
    }
}

/// Has the widget `key` look at what it is drawn from again, and draw if
/// that changed.
pub fn nudge(key: WidgetKey) {
    if let Some(widget) = by_key(key) {
        redraw(&widget, false);
    }
}

fn move_window(hwnd: HWND, x: i32, y: i32) {
    // SAFETY: moves our own window.
    let _ = unsafe {
        SetWindowPos(
            hwnd,
            None,
            x,
            y,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        )
    };
}

/// Makes `change` to the widget `key` as its menu would, and reports it
/// the same way.
pub fn change(key: WidgetKey, change: Change) {
    let Some(widget) = by_key(key) else {
        return;
    };
    match change {
        Change::Lock(on) => set_locked(&widget, on),
        Change::ClickThrough(on) => {
            if widget.click_through.get() != on {
                widget.click_through.set(on);
                apply_click_through(&widget);
                emit(&widget, WidgetEvent::ClickThrough(on));
            }
        }
        Change::ZOrder(z) => {
            if widget.z_order.get() != z {
                widget.z_order.set(z);
                apply_z_order(&widget);
                emit(&widget, WidgetEvent::ZOrder(z));
            }
        }
        Change::Remove => remove(&widget),
        Change::Identify => {
            widget.inner.borrow_mut().content.identify();
            redraw(&widget, true);
        }
        Change::Choose(option) => {
            widget.inner.borrow_mut().content.choose(option);
            redraw(&widget, true);
        }
        Change::Switch(setting, on) => {
            widget.inner.borrow_mut().content.set_switch(&setting, on);
            redraw(&widget, true);
        }
        Change::Number(setting, n) => {
            widget.inner.borrow_mut().content.set_number(&setting, n);
            redraw(&widget, true);
        }
        Change::Option(setting, value) => {
            let mut inner = widget.inner.borrow_mut();
            inner.content.set_option(&setting, &value);
            drop(inner);
            redraw(&widget, true);
        }
        Change::Remake => {
            widget.inner.borrow_mut().content.remake();
            redraw(&widget, true);
        }
        Change::Accent(accent) => {
            widget.inner.borrow_mut().content.set_accent(accent);
            redraw(&widget, true);
        }
        Change::Secondary(secondary) => {
            widget.inner.borrow_mut().content.set_secondary(secondary);
            redraw(&widget, true);
        }
        Change::Text(text) => {
            widget.inner.borrow_mut().content.set_text(text);
            redraw(&widget, true);
        }
        Change::Label(label) => {
            widget.inner.borrow_mut().content.set_label(label);
            redraw(&widget, true);
        }
        Change::Outline(outline) => {
            widget.inner.borrow_mut().content.set_outline(outline);
            redraw(&widget, true);
        }
        Change::Redraw => redraw(&widget, true),
        Change::Name(name) => *widget.label.borrow_mut() = name,
        Change::Show => set_visible(&widget, true, 0),
        Change::Enter => {
            if widget.visible.get() {
                play_in(&widget, 0);
            }
        }
        Change::Opacity(opacity) => {
            widget.alpha.set(alpha_of(opacity));
            let inner = widget.inner.borrow();
            if let Some(surface) = &inner.surface
                && widget.visible.get()
                && let Err(e) = show_surface(widget.hwnd, surface, widget.alpha.get())
            {
                tracing::warn!(target: "render", "a widget's opacity was not applied: {e}");
            }
        }
    }
}

/// Serves every window on this thread (the widgets, the control window and
/// any made beforehand, such as the tray's) until `WidgetCommand::Exit`,
/// then drops the app given to [`start`].
pub fn run() {
    tell(Told::Started);
    let mut msg = MSG::default();
    // SAFETY: this thread's own message loop.
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    if let Some(hook) = HOOK.take() {
        // SAFETY: our own hook, installed on this thread.
        let _ = unsafe { UnhookWindowsHookEx(hook) };
    }
    WIDGETS.with_borrow_mut(Vec::clear);
    CONTROL.set(0);
    DIRTY_TARGET.store(0, Ordering::Release);
    // Taken out first: dropping it may run the caller's own clean-up.
    let app = APP.take();
    drop(app);
    QUEUE.with_borrow_mut(VecDeque::clear);
}

/// Something the app is told.
enum Told {
    Started,
    Widget(WidgetKey, WidgetEvent),
    App(AppEvent),
}

/// Tells the app, after everything it was to be told before. The app is
/// taken out of its cell while it is called, so what it does in a call
/// (adding a widget, which reports in turn) only joins the queue, and is
/// told once that call has returned.
fn tell(told: Told) {
    QUEUE.with_borrow_mut(|queue| queue.push_back(told));
    let Some(mut app) = APP.take() else {
        // In a call already: that call's loop below tells this one.
        return;
    };
    while let Some(next) = QUEUE.with_borrow_mut(VecDeque::pop_front) {
        match next {
            Told::Started => app.started(),
            Told::Widget(key, event) => app.widget_event(key, event),
            Told::App(event) => app.app_event(event),
        }
    }
    APP.set(Some(app));
}

fn emit(widget: &Widget, event: WidgetEvent) {
    tell(Told::Widget(widget.key, event));
}

fn emit_app(event: AppEvent) {
    tell(Told::App(event));
}

/// Asks the content for a frame (forced with `redraw`), presents it, and
/// sets the timer for the next tick. A widget that has been played out goes
/// for good here.
fn redraw(widget: &Widget, redraw: bool) {
    let leaving = widget.leaving.get();
    if !widget.visible.get() && leaving.is_none() {
        return;
    }
    draw(widget, redraw);
    let Some(leaving) = leaving else {
        edge::follow(widget);
        return;
    };
    if widget.inner.borrow().content.leaving() {
        return;
    }
    widget.leaving.set(None);
    match leaving {
        Leaving::Hide => {
            hide(widget);
            // Whole again, for the settings window's picture of it.
            draw(widget, true);
            stop_ticking(widget);
        }
        Leaving::Remove => destroy(widget),
    }
}

fn draw(widget: &Widget, redraw: bool) {
    let _doing = doing::note(&widget.about);
    let hwnd = widget.hwnd;
    let mut presented = false;
    {
        let state = &mut *widget.inner.borrow_mut();
        // SAFETY: the DPI of our own window.
        let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96);
        let tick = state.content.tick(dpi, redraw);
        if let Some(frame) = tick.frame {
            presented = true;
            let fits = state
                .surface
                .as_ref()
                .is_some_and(|s| s.width == frame.width && s.height == frame.height);
            if !fits {
                state.surface = Surface::new(frame.width, frame.height);
            }
            let shown = match &state.surface {
                Some(surface) => present(hwnd, surface, &frame, widget.alpha.get()),
                None => Err(windows::core::Error::new(
                    windows::Win32::Foundation::E_FAIL,
                    "the drawing surface could not be made",
                )),
            };
            match shown {
                Ok(()) if !PRESENTED.replace(true) => {
                    let ms = crate::system::process_uptime().map_or(-1, |d| d.as_millis() as i64);
                    tracing::info!(target: "perf", "first widget present {ms} ms after process start");
                }
                Err(e) if !PRESENT_FAILED.replace(true) => {
                    tracing::error!(target: "render", "a widget could not be presented: {e}");
                }
                _ => {}
            }
        }
        match tick.next {
            Some(next) => {
                let ms = u32::try_from(next.as_millis()).unwrap_or(u32::MAX).max(1);
                // SAFETY: replaces this window's one timer.
                unsafe { SetTimer(Some(hwnd), TICK, ms, None) };
            }
            // SAFETY: our own window's timer; fails harmlessly if none is set.
            None => unsafe {
                let _ = KillTimer(Some(hwnd), TICK);
            },
        }
    }
    // Told once the content is no longer borrowed: the app reads the
    // pixels.
    if presented && REPORT_PRESENTS.load(Ordering::Acquire) {
        emit(widget, WidgetEvent::Presented);
    }
}

/// An opacity in percent as a constant alpha.
fn alpha_of(opacity: u8) -> u8 {
    (u32::from(opacity.clamp(10, 100)) * 255 / 100) as u8
}

fn present(hwnd: HWND, surface: &Surface, frame: &Frame<'_>, alpha: u8) -> Result<()> {
    let len = (surface.width * surface.height * 4) as usize;
    // SAFETY: the DIB section holds exactly width × height 32-bit pixels.
    let dst = unsafe { std::slice::from_raw_parts_mut(surface.bits, len) };
    for (d, s) in dst
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(frame.rgba.as_chunks::<4>().0)
    {
        *d = [s[2], s[1], s[0], s[3]];
    }
    show_surface(hwnd, surface, alpha)
}

/// Shows what `surface` holds, at `alpha` over all of it.
fn show_surface(hwnd: HWND, surface: &Surface, alpha: u8) -> Result<()> {
    // SAFETY: Win32 calls on our window and DCs; no destination point, so
    // the window keeps its position and only its size follows the frame.
    unsafe {
        let screen = GetDC(None);
        let size = SIZE {
            cx: surface.width as i32,
            cy: surface.height as i32,
        };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: alpha,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let shown = UpdateLayeredWindow(
            hwnd,
            Some(screen),
            None,
            Some(&size),
            Some(surface.dc),
            Some(&POINT::default()),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        );
        ReleaseDC(None, screen);
        shown
    }
}

fn window_rect(hwnd: HWND) -> RECT {
    let mut r = RECT::default();
    // SAFETY: our own window and a RECT to fill.
    let _ = unsafe { GetWindowRect(hwnd, &mut r) };
    r
}

fn work_area(r: &RECT) -> RECT {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: monitor lookups with valid pointers.
    unsafe {
        let _ = GetMonitorInfoW(MonitorFromRect(r, MONITOR_DEFAULTTONEAREST), &mut info);
    }
    info.rcWork
}

/// Moves the widget onto the nearest monitor's work area if it is on none
/// (a start position off screen, a monitor unplugged).
fn bring_onto_a_monitor(widget: &Widget) {
    let hwnd = widget.hwnd;
    let r = window_rect(hwnd);
    // SAFETY: a monitor lookup by rectangle.
    if !unsafe { MonitorFromRect(&r, MONITOR_DEFAULTTONULL) }.is_invalid() {
        return;
    }
    let work = work_area(&r);
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let x = r.left.clamp(work.left, (work.right - w).max(work.left));
    let y = r.top.clamp(work.top, (work.bottom - h).max(work.top));
    // SAFETY: moves our own window.
    let _ = unsafe {
        SetWindowPos(
            hwnd,
            None,
            x,
            y,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        )
    };
    emit(
        widget,
        WidgetEvent::BroughtBack {
            from: (r.left, r.top),
            to: (x, y),
        },
    );
}

/// `Progman`, the desktop window, as an owner handle; 0 if Explorer isn't
/// running.
fn progman() -> isize {
    // SAFETY: a window lookup by class.
    unsafe { FindWindowW(w!("Progman"), None) }.map_or(0, |p| p.0 as isize)
}

/// The desktop backdrop window, if there is one. Behind the icons it is
/// a child of Explorer's window and goes when Explorer restarts.
fn backdrop_window() -> Option<HWND> {
    let hwnd = HWND(BACKDROP.get() as *mut _);
    // SAFETY: IsWindow only tests the handle.
    (!hwnd.is_invalid() && unsafe { IsWindow(Some(hwnd)) }.as_bool()).then_some(hwnd)
}

/// The desktop backdrop is on the screen.
pub fn desktop_backdrop_shown() -> bool {
    backdrop_window().is_some()
}

/// Where a window goes to be between the wallpaper and the desktop icons:
/// its parent, and the window to go just below (`None`: the bottom).
/// `0x052C` to `Progman` makes Explorer's `WorkerW` layer for it
/// (undocumented, as wallpaper programs use it). On Windows 11 24H2 and
/// later that layer is a child of `Progman`, which has no surface of its own
/// (`WS_EX_NOREDIRECTIONBITMAP`), so nothing inside the `WorkerW` is drawn:
/// the window is a child of `Progman` just below the icons'
/// `SHELLDLL_DefView`. Before, it is a child of the top-level `WorkerW`
/// after the one holding the icons.
fn layer_behind_icons() -> Option<(HWND, Option<HWND>)> {
    let progman = HWND(progman() as *mut _);
    if progman.is_invalid() {
        return None;
    }
    // SAFETY: a message with no pointers in it, with a timeout, and window
    // lookups by class.
    unsafe {
        let mut answer = 0;
        SendMessageTimeoutW(
            progman,
            0x052C,
            WPARAM(0xD),
            LPARAM(1),
            SMTO_NORMAL,
            1000,
            Some(&mut answer),
        );
        if FindWindowExW(Some(progman), None, w!("WorkerW"), None).is_ok() {
            let icons = FindWindowExW(Some(progman), None, w!("SHELLDLL_DefView"), None).ok()?;
            return Some((progman, Some(icons)));
        }
        let mut after = None;
        while let Ok(worker) = FindWindowExW(None, after, w!("WorkerW"), None) {
            if FindWindowExW(Some(worker), None, w!("SHELLDLL_DefView"), None).is_ok() {
                let layer = FindWindowExW(None, Some(worker), w!("WorkerW"), None).ok()?;
                return Some((layer, None));
            }
            after = Some(worker);
        }
        None
    }
}

/// Shows `picture` — premultiplied RGBA pixels covering `rect`, in physical
/// pixels — as the desktop's backdrop: one click-through window over the
/// wallpaper. In front of the icons it is owned by `Progman` and kept at the
/// bottom, under every widget that is on the desktop (they are owned by it
/// while it is there); `behind_icons`, it is a child of Explorer's layer
/// between the wallpaper and the icons. `None` takes it away. The pixels
/// are copied to Windows and not kept.
pub fn set_desktop_backdrop(picture: Option<(PxRect, &[u8])>, behind_icons: bool) -> Result<()> {
    // Moving between in front of and behind the icons is a new window.
    if picture.is_none() || BACKDROP_BEHIND.get() != behind_icons {
        if let Some(hwnd) = backdrop_window() {
            BACKDROP.set(0);
            // Owned windows close with their owner: the widgets go back to
            // the desktop first.
            for widget in widgets() {
                if widget.z_order.get() == ZOrder::OnDesktop {
                    apply_z_order(&widget);
                }
            }
            BACKDROP_COMPOSED.set(None);
            // SAFETY: our own window, on its own thread.
            unsafe { DestroyWindow(hwnd)? };
        }
        BACKDROP.set(0);
    }
    let Some((rect, rgba)) = picture else {
        return Ok(());
    };
    BACKDROP_BEHIND.set(behind_icons);
    let (width, height) = (
        (rect.right - rect.left).max(1) as u32,
        (rect.bottom - rect.top).max(1) as u32,
    );
    if rgba.len() != (width * height * 4) as usize {
        return Err(windows::core::Error::from(
            windows::Win32::Foundation::E_INVALIDARG,
        ));
    }
    let layer = if behind_icons {
        Some(layer_behind_icons().ok_or_else(|| {
            windows::core::Error::new(
                windows::Win32::Foundation::E_FAIL,
                "Explorer has no layer behind the desktop icons",
            )
        })?)
    } else {
        None
    };
    let (layer, below) = layer.unzip();
    let below = below.flatten();
    // Behind the icons the place is in the parent's client coordinates.
    let mut at = [POINT {
        x: rect.left,
        y: rect.top,
    }];
    if let Some(layer) = layer {
        // SAFETY: maps one point from the screen into the layer.
        unsafe { MapWindowPoints(None, Some(layer), &mut at) };
    }
    let created = backdrop_window().is_none();
    let hwnd = match backdrop_window() {
        Some(hwnd) => hwnd,
        // SAFETY: created on the thread that called `start`, which drives
        // and destroys it. Behind the icons it is a plain child with no
        // surface of its own, shown through DirectComposition (ADR-022).
        None => unsafe {
            CreateWindowExW(
                if layer.is_some() {
                    WS_EX_NOREDIRECTIONBITMAP | WS_EX_NOACTIVATE
                } else {
                    WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE
                },
                BACKDROP_CLASS,
                w!("Zenith Desklet backdrop"),
                if layer.is_some() { WS_CHILD } else { WS_POPUP },
                at[0].x,
                at[0].y,
                width as i32,
                height as i32,
                layer,
                None,
                Some(GetModuleHandleW(None)?.into()),
                None,
            )?
        },
    };
    // SAFETY: owner, place and z-order of our own window.
    unsafe {
        if layer.is_none() {
            SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, progman());
        }
        SetWindowPos(
            hwnd,
            Some(below.unwrap_or(HWND_BOTTOM)),
            at[0].x,
            at[0].y,
            width as i32,
            height as i32,
            if layer.is_some() {
                SWP_NOACTIVATE
            } else {
                SWP_NOSIZE | SWP_NOACTIVATE
            },
        )?;
    }
    let shown = if layer.is_some() {
        if created {
            BACKDROP_COMPOSED.set(None);
        }
        BACKDROP_COMPOSED.with_borrow_mut(|composed| {
            if composed.is_none() {
                *composed = Some(Composed::new(hwnd)?);
            }
            composed
                .as_ref()
                .expect("made above")
                .show(width, height, rgba)
        })
    } else {
        show_layered(hwnd, width, height, rgba)
    };
    if created {
        BACKDROP.set(hwnd.0 as usize);
        // SAFETY: shows our own window without activating it.
        let _ = unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE) };
        for widget in widgets() {
            if widget.z_order.get() == ZOrder::OnDesktop {
                apply_z_order(&widget);
            }
        }
    }
    shown
}

/// Shows premultiplied RGBA pixels in a layered window.
pub(crate) fn show_layered(hwnd: HWND, width: u32, height: u32, rgba: &[u8]) -> Result<()> {
    let surface = Surface::new(width, height)
        .ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_OUTOFMEMORY))?;
    let frame = Frame {
        width,
        height,
        rgba,
    };
    present(hwnd, &surface, &frame, 255)
}

/// The desktop backdrop's window: in front of the icons, kept at the bottom
/// and owned by the new `Progman` after Explorer restarts; behind them, left
/// where [`set_desktop_backdrop`] put it.
extern "system" fn backdrop_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg != 0 && msg == TASKBAR_CREATED.get() && !BACKDROP_BEHIND.get() {
        // SAFETY: owner and z-order of our own window.
        unsafe {
            SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, progman());
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_BOTTOM),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
        return LRESULT(0);
    }
    if msg == WM_WINDOWPOSCHANGING && !BACKDROP_BEHIND.get() {
        // SAFETY: lParam is a WINDOWPOS for this message.
        let pos = unsafe { &mut *(lparam.0 as *mut WINDOWPOS) };
        if !pos.flags.contains(SWP_NOZORDER) {
            pos.hwndInsertAfter = HWND_BOTTOM;
        }
    }
    // SAFETY: the default handler.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn apply_z_order(widget: &Widget) {
    let (hwnd, mode) = (widget.hwnd, widget.z_order.get());
    // SAFETY: changes the owner and z-order of our own window; Progman is
    // only looked up.
    unsafe {
        let owner = match mode {
            // Over the desktop backdrop, which Windows keeps it above as
            // its owner; else over the desktop itself.
            ZOrder::OnDesktop => match backdrop_window() {
                Some(backdrop) if !BACKDROP_BEHIND.get() => backdrop.0 as isize,
                _ => progman(),
            },
            _ => 0,
        };
        SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, owner);
        let after = match mode {
            ZOrder::OnDesktop => HWND_BOTTOM,
            ZOrder::Normal => HWND_NOTOPMOST,
            ZOrder::Topmost => HWND_TOPMOST,
        };
        let _ = SetWindowPos(
            hwnd,
            Some(after),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

/// What an on-desktop widget goes under to be right above what it is owned
/// by, the desktop or the backdrop over it. The very bottom is under those,
/// where it can't be seen (BUG-0005). `None` if it is there already.
fn just_above_owner(hwnd: HWND) -> Option<HWND> {
    // SAFETY: lookups on our own window and its owner, which may be gone.
    unsafe {
        let Ok(owner) = GetWindow(hwnd, GW_OWNER) else {
            return Some(HWND_BOTTOM);
        };
        let above = GetWindow(owner, GW_HWNDPREV).unwrap_or(HWND_TOP);
        (above != hwnd).then_some(above)
    }
}

impl Widget {
    /// Locked and click-through: clicks pass to what is behind it.
    fn lets_clicks_through(&self) -> bool {
        self.locked.get() && self.click_through.get()
    }
}

/// Sets `WS_EX_TRANSPARENT` when the widget is locked and click-through,
/// and keeps the Ctrl hook installed exactly while some widget is.
fn apply_click_through(widget: &Widget) {
    // A locked widget is not resized.
    if widget.locked.get() {
        unselect(widget);
    }
    set_transparent(widget.hwnd, widget.lets_clicks_through());
    apply_click_through_hook();
}

/// Installs or removes the Ctrl hook for the widgets there are now.
fn apply_click_through_hook() {
    let wanted = WIDGETS.with_borrow(|all| {
        all.iter()
            .any(|w| w.lets_clicks_through() || w.selected.get())
    });
    match (wanted, HOOK.get()) {
        (true, None) => {
            // SAFETY: a low-level mouse hook for this thread's message
            // loop; it sees mouse positions only, never keys.
            HOOK.set(unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), None, 0) }.ok());
        }
        (false, Some(hook)) => {
            // SAFETY: our own hook.
            let _ = unsafe { UnhookWindowsHookEx(hook) };
            HOOK.set(None);
        }
        _ => {}
    }
}

fn set_transparent(hwnd: HWND, on: bool) {
    // SAFETY: reads and changes our own window's extended style.
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let flag = WS_EX_TRANSPARENT.0 as isize;
        let new = if on { ex | flag } else { ex & !flag };
        if new != ex {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new);
        }
    }
}

/// While a widget is click-through, Ctrl held with the mouse over it makes
/// it take clicks again (DESIGN §5.2 spike 4); anywhere else it lets them
/// through.
extern "system" fn mouse_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && wparam.0 == WM_MOUSEMOVE as usize {
        // SAFETY: lParam is an MSLLHOOKSTRUCT for HC_ACTION.
        let pt = unsafe { (*(lparam.0 as *const MSLLHOOKSTRUCT)).pt };
        // SAFETY: a key-state query.
        let ctrl = unsafe { GetAsyncKeyState(i32::from(VK_CONTROL.0)) } < 0;
        for widget in widgets().iter().filter(|w| w.lets_clicks_through()) {
            let r = window_rect(widget.hwnd);
            let inside = pt.x >= r.left && pt.x < r.right && pt.y >= r.top && pt.y < r.bottom;
            set_transparent(widget.hwnd, !(inside && ctrl));
        }
    }
    let down = [WM_LBUTTONDOWN, WM_RBUTTONDOWN, WM_MBUTTONDOWN];
    if code == HC_ACTION as i32 && down.iter().any(|m| wparam.0 == *m as usize) {
        // SAFETY: lParam is an MSLLHOOKSTRUCT for HC_ACTION.
        let pt = unsafe { (*(lparam.0 as *const MSLLHOOKSTRUCT)).pt };
        let all = widgets();
        let on_one = all.iter().filter(|w| w.visible.get()).any(|w| {
            let r = window_rect(w.hwnd);
            pt.x >= r.left && pt.x < r.right && pt.y >= r.top && pt.y < r.bottom
        });
        if !on_one {
            // Told by a message: the hook itself does as little as it can.
            for widget in all.iter().filter(|w| w.selected.get()) {
                // SAFETY: a message with no pointers, to our own window.
                let _ = unsafe {
                    PostMessageW(Some(widget.hwnd), WM_APP_UNSELECT, WPARAM(0), LPARAM(0))
                };
            }
        }
    }
    // SAFETY: passes the event on, as every hook must.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// A widget held by an edge or a corner.
#[derive(Clone, Copy)]
struct Sizing {
    grip: (i8, i8),
    /// Its place, and where the pointer was on the screen, when taken.
    start: RECT,
    from: (i32, i32),
}

/// Which edges of a selected widget `size` pixels large are held at `at`:
/// left or top -1, right or bottom 1, neither 0; `None` off its edges,
/// where a hold moves it. Within `zone` of an edge it is that edge, and
/// within twice that of two it is their corner.
fn grip_at(at: (i32, i32), size: (i32, i32), zone: i32) -> Option<(i8, i8)> {
    let near = |p: i32, len: i32, zone: i32| -> i8 {
        if p < zone {
            -1
        } else if p >= len - zone {
            1
        } else {
            0
        }
    };
    let edge = (near(at.0, size.0, zone), near(at.1, size.1, zone));
    if edge == (0, 0) {
        return None;
    }
    let corner = (near(at.0, size.0, zone * 2), near(at.1, size.1, zone * 2));
    Some(if corner.0 != 0 && corner.1 != 0 {
        corner
    } else {
        edge
    })
}

/// `start` with the edges `grip` holds moved by `by`.
fn sized(start: RECT, grip: (i8, i8), by: (i32, i32)) -> RECT {
    let mut to = start;
    match grip.0 {
        -1 => to.left = (start.left + by.0).min(start.right - 1),
        1 => to.right = (start.right + by.0).max(start.left + 1),
        _ => {}
    }
    match grip.1 {
        -1 => to.top = (start.top + by.1).min(start.bottom - 1),
        1 => to.bottom = (start.bottom + by.1).max(start.top + 1),
        _ => {}
    }
    to
}

/// What Windows is told a grip is, so that it shows the cursor for it.
fn hit_of(grip: (i8, i8)) -> u32 {
    match grip {
        (-1, -1) => HTTOPLEFT,
        (1, -1) => HTTOPRIGHT,
        (-1, 1) => HTBOTTOMLEFT,
        (1, 1) => HTBOTTOMRIGHT,
        (-1, _) => HTLEFT,
        (1, _) => HTRIGHT,
        (_, -1) => HTTOP,
        _ => HTBOTTOM,
    }
}

/// The grip of the selected widget under the screen point in `lparam`.
fn grip_under(widget: &Widget, lparam: LPARAM) -> Option<(i8, i8)> {
    if !widget.selected.get() || widget.locked.get() {
        return None;
    }
    let r = window_rect(widget.hwnd);
    // SAFETY: the DPI of our own window.
    let dpi = unsafe { GetDpiForWindow(widget.hwnd) }.max(96) as i32;
    let size = (r.right - r.left, r.bottom - r.top);
    grip_at(from_corner(widget, lparam), size, GRIP * dpi / 96)
}

/// Selects the widget, if its content is one the user resizes; any other
/// is selected no longer.
fn select(widget: &Widget) {
    if widget.popup || widget.locked.get() || !widget.inner.borrow().content.sizable() {
        return;
    }
    for other in widgets().iter().filter(|w| w.hwnd != widget.hwnd) {
        unselect(other);
    }
    if !widget.selected.replace(true) {
        widget.inner.borrow_mut().content.selected(true);
        redraw(widget, true);
        apply_click_through_hook();
    }
}

fn unselect(widget: &Widget) {
    if widget.selected.replace(false) {
        end_sizing(widget);
        if let Ok(mut inner) = widget.inner.try_borrow_mut() {
            inner.content.selected(false);
        }
        redraw(widget, true);
        apply_click_through_hook();
    }
}

/// The widget follows the pointer, now at `at` on the screen, by the edges
/// it is held by; its content may keep it larger than asked.
fn size_to(widget: &Widget, sizing: Sizing, at: (i32, i32)) {
    let by = (at.0 - sizing.from.0, at.1 - sizing.from.1);
    let to = sized(sizing.start, sizing.grip, by);
    // SAFETY: the DPI of our own window.
    let scale = unsafe { GetDpiForWindow(widget.hwnd) }.max(96) as f32 / 96.0;
    let (w, h) = ((to.right - to.left) as f32, (to.bottom - to.top) as f32);
    widget
        .inner
        .borrow_mut()
        .content
        .resize((w / scale, h / scale));
    // Moved first, so an edge dragged left or up is not seen to jump.
    let now = window_rect(widget.hwnd);
    if (to.left, to.top) != (now.left, now.top) {
        move_window(widget.hwnd, to.left, to.top);
    }
    redraw(widget, true);
    // At its least size the edge across stays where it was.
    let shown = window_rect(widget.hwnd);
    let (w, h) = (shown.right - shown.left, shown.bottom - shown.top);
    let x = if sizing.grip.0 < 0 {
        sizing.start.right - w
    } else {
        sizing.start.left
    };
    let y = if sizing.grip.1 < 0 {
        sizing.start.bottom - h
    } else {
        sizing.start.top
    };
    if (x, y) != (shown.left, shown.top) {
        move_window(widget.hwnd, x, y);
    }
    edge::follow(widget);
}

/// The hold by an edge is over: told as a drag's end is, so that the new
/// size and place are kept.
fn end_sizing(widget: &Widget) {
    // Cleared first: letting the capture go tells this window at once.
    if widget.sizing.take().is_some() {
        // SAFETY: our own window's capture.
        let _ = unsafe { ReleaseCapture() };
        emit(widget, WidgetEvent::Moved);
    }
}

fn show_menu(widget: &Widget) {
    let hwnd = widget.hwnd;
    let (locked, mode) = (widget.locked.get(), widget.z_order.get());
    let click_through = widget.click_through.get();
    let check = |on: bool| if on { MF_CHECKED } else { Default::default() };
    // SAFETY: a popup menu built, shown and destroyed here. The widget is
    // made the foreground window first, so a click elsewhere or Esc closes
    // the menu, and a WM_NULL afterwards lets it close properly.
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let Ok(z) = CreatePopupMenu() else {
            let _ = DestroyMenu(menu);
            return;
        };
        let own = widget.inner.borrow().content.commands();
        for (n, command) in own.iter().enumerate() {
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                CMD_OWN + n,
                &HSTRING::from(command.as_str()),
            );
        }
        if !own.is_empty() {
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        }
        let _ = AppendMenuW(menu, MF_STRING | check(locked), CMD_LOCK, w!("Lock"));
        let through_flags = MF_STRING
            | check(click_through)
            | if locked {
                Default::default()
            } else {
                MF_GRAYED
            };
        let _ = AppendMenuW(menu, through_flags, CMD_CLICK_THROUGH, w!("Click-Through"));
        let _ = AppendMenuW(
            z,
            MF_STRING | check(mode == ZOrder::OnDesktop),
            CMD_ON_DESKTOP,
            w!("On Desktop"),
        );
        let _ = AppendMenuW(
            z,
            MF_STRING | check(mode == ZOrder::Normal),
            CMD_NORMAL,
            w!("Normal"),
        );
        let _ = AppendMenuW(
            z,
            MF_STRING | check(mode == ZOrder::Topmost),
            CMD_TOPMOST,
            w!("Always on Top"),
        );
        let _ = AppendMenuW(menu, MF_POPUP, z.0 as usize, w!("Z-Order"));
        // What the content offers of its own: a clock's Face.
        let choice = widget.inner.borrow().content.choice();
        if let Some(choice) = choice
            && let Ok(looks) = CreatePopupMenu()
        {
            for (i, option) in choice.options.iter().enumerate() {
                let _ = AppendMenuW(
                    looks,
                    MF_STRING | check(i == choice.current),
                    CMD_CHOICE + i,
                    &HSTRING::from(option.as_str()),
                );
            }
            // A submenu goes with the menu it is in.
            let _ = AppendMenuW(
                menu,
                MF_POPUP,
                looks.0 as usize,
                &HSTRING::from(choice.title.as_str()),
            );
        }
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            CMD_EDIT_IN_SETTINGS,
            w!("Edit in Settings"),
        );
        let _ = AppendMenuW(menu, MF_STRING, CMD_DUPLICATE, w!("Duplicate"));
        let _ = AppendMenuW(menu, MF_STRING, CMD_REMOVE, w!("Remove..."));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(menu, MF_STRING, CMD_CLOSE, w!("Close"));
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            pt.x,
            pt.y,
            None,
            hwnd,
            None,
        );
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        run_command(widget, cmd.0 as usize);
    }
}

/// `picture` as a bitmap for a menu, `side` pixels square, which is the
/// caller's to delete.
fn menu_bitmap(picture: &ImageRef, side: u32) -> Option<HBITMAP> {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: side as i32,
            biHeight: -(side as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let small = shrunk(picture, side as usize);
    let mut bits = std::ptr::null_mut();
    // SAFETY: a 32-bit top-down DIB section of side × side pixels, which is
    // exactly as large as `small`.
    unsafe {
        let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        std::ptr::copy_nonoverlapping(small.as_ptr(), bits.cast::<u8>(), small.len());
        Some(bitmap)
    }
}

/// `picture` as premultiplied BGRA, `side` pixels square: each is the mean
/// of those it stands for.
fn shrunk(picture: &ImageRef, side: usize) -> Vec<u8> {
    let (w, h) = (picture.width() as usize, picture.height() as usize);
    let pixels = picture.rgba().as_chunks::<4>().0;
    let span = |n: usize, of: usize| {
        let from = n * of / side;
        from..((n + 1) * of)
            .div_ceil(side)
            .clamp(from + 1, of.max(from + 1))
    };
    let mut out = Vec::with_capacity(side * side * 4);
    for y in 0..side {
        for x in 0..side {
            let (mut sum, mut count) = ([0u32; 4], 0);
            for row in span(y, h) {
                for pixel in &pixels[row * w..][span(x, w)] {
                    for (sum, c) in sum.iter_mut().zip(pixel) {
                        *sum += u32::from(*c);
                    }
                    count += 1;
                }
            }
            let [r, g, b, a] = sum.map(|c| (c / count) as u8);
            out.extend([b, g, r, a]);
        }
    }
    out
}

/// Lets the user pick one of `names` in a menu: its place. See
/// [`Clicked::Menu`] for the rest.
fn pick(
    widget: &Widget,
    names: &[String],
    icon: Option<&ImageRef>,
    beside: Option<((i32, i32), Side)>,
) -> Option<usize> {
    let hwnd = widget.hwnd;
    // SAFETY: as in `show_menu`; the bitmap outlives the menu that shows it
    // and is deleted once.
    unsafe {
        let side = MENU_ICON * GetDpiForWindow(hwnd).max(96) / 96;
        let menu = CreatePopupMenu().ok()?;
        for (n, name) in names.iter().enumerate() {
            // Another program's words: an & is no shortcut key in them.
            let name = HSTRING::from(name.replace('&', "&&"));
            let _ = AppendMenuW(menu, MF_STRING, n + 1, &name);
        }
        let bitmap = icon.and_then(|icon| menu_bitmap(icon, side));
        if let Some(bitmap) = bitmap {
            let info = MENUITEMINFOW {
                cbSize: size_of::<MENUITEMINFOW>() as u32,
                fMask: MIIM_BITMAP,
                hbmpItem: bitmap,
                ..Default::default()
            };
            for n in 1..=names.len() as u32 {
                let _ = SetMenuItemInfoW(menu, n, false, &info);
            }
        }
        let mut pt = POINT::default();
        let mut how = TPM_RETURNCMD | TPM_RIGHTBUTTON;
        if let Some(((x, y), side)) = beside {
            let corner = window_rect(hwnd);
            pt = POINT {
                x: corner.left + x,
                y: corner.top + y,
            };
            how |= match side {
                Side::Above => TPM_CENTERALIGN | TPM_BOTTOMALIGN,
                Side::Below => TPM_CENTERALIGN | TPM_TOPALIGN,
                Side::Left => TPM_RIGHTALIGN | TPM_VCENTERALIGN,
                Side::Right => TPM_LEFTALIGN | TPM_VCENTERALIGN,
            };
        } else {
            let _ = GetCursorPos(&mut pt);
        }
        let _ = SetForegroundWindow(hwnd);
        let picked = TrackPopupMenu(menu, how, pt.x, pt.y, None, hwnd, None);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        if let Some(bitmap) = bitmap {
            let _ = DeleteObject(bitmap.into());
        }
        (picked.0 as usize).checked_sub(1)
    }
}

fn run_command(widget: &Widget, cmd: usize) {
    let event = match cmd {
        CMD_LOCK => {
            widget.locked.set(!widget.locked.get());
            apply_click_through(widget);
            WidgetEvent::Locked(widget.locked.get())
        }
        CMD_CLICK_THROUGH => {
            widget.click_through.set(!widget.click_through.get());
            apply_click_through(widget);
            WidgetEvent::ClickThrough(widget.click_through.get())
        }
        CMD_ON_DESKTOP | CMD_NORMAL | CMD_TOPMOST => {
            widget.z_order.set(match cmd {
                CMD_ON_DESKTOP => ZOrder::OnDesktop,
                CMD_NORMAL => ZOrder::Normal,
                _ => ZOrder::Topmost,
            });
            apply_z_order(widget);
            WidgetEvent::ZOrder(widget.z_order.get())
        }
        CMD_DUPLICATE => WidgetEvent::Duplicate,
        CMD_EDIT_IN_SETTINGS => WidgetEvent::EditInSettings,
        CMD_CLOSE => {
            set_visible(widget, false, 0);
            WidgetEvent::Closed
        }
        CMD_REMOVE => {
            // Copied out: the question runs a message loop of its own.
            let label = widget.label.borrow().clone();
            if confirm_remove(&label) {
                remove(widget);
            }
            return;
        }
        own @ CMD_OWN..CMD_CHOICE => {
            command(widget, own - CMD_OWN);
            return;
        }
        option if option >= CMD_CHOICE => {
            let option = option - CMD_CHOICE;
            widget.inner.borrow_mut().content.choose(option);
            redraw(widget, true);
            WidgetEvent::Chose(option)
        }
        _ => return,
    };
    emit(widget, event);
}

/// The content does its part of its command `n`, and the app the rest.
fn command(widget: &Widget, n: usize) {
    widget.inner.borrow_mut().content.command(n);
    redraw(widget, false);
    emit(widget, WidgetEvent::Command(n));
}

/// Takes the widget off the desktop for good; the user has said so. The
/// app hears of it at once, and the window goes when it has been played
/// out.
fn remove(widget: &Widget) {
    // Before the app lets go of what the widget shows.
    let plays = widget.visible.get() && widget.inner.borrow_mut().content.leave();
    emit(widget, WidgetEvent::Removed);
    if plays {
        widget.visible.set(false);
        start_leaving(widget, Leaving::Remove);
    } else {
        destroy(widget);
    }
}

fn destroy(widget: &Widget) {
    // SAFETY: our own window, from its own thread.
    let _ = unsafe { DestroyWindow(widget.hwnd) };
    apply_click_through_hook();
}

/// Asks whether the widget the user knows as `label` is to go for good.
fn confirm_remove(label: &str) -> bool {
    ask(&format!(
        "Remove \"{label}\" from the desktop? Its own settings go with it."
    ))
}

/// Asks the user `question` in a box, and waits for the answer: whether it
/// was Yes. No is the default button. The box has no owner: a widget pinned
/// to the desktop would keep it under every other window.
pub fn ask(question: &str) -> bool {
    let text = HSTRING::from(question);
    // SAFETY: a message box with text that lives through the call.
    let answer = unsafe {
        MessageBoxW(
            None,
            &text,
            w!("Zenith Desklet"),
            MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2 | MB_TOPMOST | MB_SETFOREGROUND,
        )
    };
    answer == IDYES
}

/// Plays the widget in again, the `nth` of those that do.
fn play_in(widget: &Widget, nth: usize) {
    widget.inner.borrow_mut().content.enter(nth);
    redraw(widget, true);
}

/// Plays the widget out; nothing on it can be clicked meanwhile.
fn start_leaving(widget: &Widget, then: Leaving) {
    widget.leaving.set(Some(then));
    set_transparent(widget.hwnd, true);
    redraw(widget, true);
}

fn hide(widget: &Widget) {
    unselect(widget);
    // SAFETY: hides our own window.
    let _ = unsafe { ShowWindow(widget.hwnd, SW_HIDE) };
    edge::follow(widget);
    stop_ticking(widget);
    apply_click_through(widget);
}

fn stop_ticking(widget: &Widget) {
    // SAFETY: our own window's timer; fails harmlessly if none is set.
    let _ = unsafe { KillTimer(Some(widget.hwnd), TICK) };
}

/// Shows or hides the widget; `nth` is its number among those shown
/// together.
fn set_visible(widget: &Widget, visible: bool, nth: usize) {
    if widget.visible.get() == visible || widget.leaving.get() == Some(Leaving::Remove) {
        return;
    }
    let plays = {
        let content = &mut widget.inner.borrow_mut().content;
        if visible {
            content.enter(nth);
        }
        !visible && content.leave()
    };
    widget.visible.set(visible);
    widget.leaving.set(None);
    // First, so a resumed subscription is already sampling while the
    // window comes back.
    emit(widget, WidgetEvent::Visible(visible));
    if visible {
        // SAFETY: shows our own window without activating it.
        let _ = unsafe { ShowWindow(widget.hwnd, SW_SHOWNOACTIVATE) };
        apply_z_order(widget);
        // It may have been on its way out.
        apply_click_through(widget);
        redraw(widget, true);
    } else if plays {
        start_leaving(widget, Leaving::Hide);
    } else {
        hide(widget);
    }
}

fn set_locked(widget: &Widget, locked: bool) {
    if widget.locked.get() != locked {
        widget.locked.set(locked);
        apply_click_through(widget);
        emit(widget, WidgetEvent::Locked(locked));
    }
}

/// A command from the tray: all but Exit, Theme and Start with Windows go
/// to every widget.
fn run_widget_command(control: HWND, code: usize) {
    match code {
        c if c == WidgetCommand::Show.code() => {
            let hidden = widgets().into_iter().filter(|w| !w.visible.get());
            hidden
                .enumerate()
                .for_each(|(n, w)| set_visible(&w, true, n));
        }
        c if c == WidgetCommand::Hide.code() => {
            widgets().iter().for_each(|w| set_visible(w, false, 0))
        }
        c if c == WidgetCommand::Restart.code() => {
            let shown = widgets().into_iter().filter(|w| w.visible.get());
            shown.enumerate().for_each(|(n, w)| play_in(&w, n));
        }
        c if c == WidgetCommand::LockAll.code() => {
            widgets().iter().for_each(|w| set_locked(w, true))
        }
        c if c == WidgetCommand::UnlockAll.code() => {
            widgets().iter().for_each(|w| set_locked(w, false))
        }
        c if c == WidgetCommand::Exit.code() => {
            // The supervisor first, so it doesn't start the host again.
            tell_supervisor(Signal::CleanExit);
            close_all(control);
        }
        c if c == WidgetCommand::StartAgain.code() => {
            tell_supervisor(Signal::Again);
            close_all(control);
        }
        c if c == WidgetCommand::Update.code() => {
            tell_supervisor(Signal::Update);
            close_all(control);
        }
        c if c == WidgetCommand::StartWithWindows.code() => emit_app(AppEvent::StartWithWindows),
        c if c == WidgetCommand::OpenSettings.code() => emit_app(AppEvent::OpenSettings),
        c if c == WidgetCommand::CheckUpdates.code() => emit_app(AppEvent::CheckUpdates),
        c => {
            let themes = [MenuTheme::Dark, MenuTheme::Light, MenuTheme::System];
            if let Some(&theme) = themes
                .iter()
                .find(|&&t| c == WidgetCommand::Theme(t).code())
            {
                appearance::set_menu_theme(theme);
                emit_app(AppEvent::Theme(theme));
            }
        }
    }
}

/// The control window: everything that belongs to no single widget.
extern "system" fn control_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg != 0 && msg == HAND_OVER.get() {
        emit_app(AppEvent::HandedOver);
        return LRESULT(0);
    }
    match msg {
        WM_APP_COMMAND => {
            run_widget_command(hwnd, wparam.0);
            LRESULT(0)
        }
        WM_APP_DIRTY => {
            // Taken whether or not the widgets are shown: the bus notifies
            // again only once its marks are taken. The borrow ends before
            // anything is drawn.
            let Some(mut app) = APP.take() else {
                // The app is in a call that is serving messages (none
                // does); asked again once it is back.
                // SAFETY: a message with no pointers, to our own window.
                let _ = unsafe { PostMessageW(Some(hwnd), msg, wparam, lparam) };
                return LRESULT(0);
            };
            let dirty = app.take_dirty();
            APP.set(Some(app));
            let all = widgets();
            for widget in all.iter().filter(|w| dirty.contains(&w.key)) {
                redraw(widget, false);
            }
            LRESULT(0)
        }
        WM_APP_SETTINGS => {
            emit_app(AppEvent::Settings);
            LRESULT(0)
        }
        WM_APP_NETWORK => {
            NETWORK_TOLD.store(false, Ordering::Release);
            emit_app(AppEvent::NetworkChanged);
            LRESULT(0)
        }
        WM_APP_BAR => {
            if wparam.0 == ABN_FULLSCREENAPP as usize {
                // It says whether one opened or closed, not where.
                let open = lparam.0 != 0;
                emit_app(AppEvent::FullScreen(open.then(monitor_in_front).flatten()));
            }
            LRESULT(0)
        }
        WM_TIMECHANGE => {
            emit_app(AppEvent::ClockChanged);
            LRESULT(0)
        }
        WM_DISPLAYCHANGE => {
            emit_app(AppEvent::DisplayChanged);
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == SLOW_CLOCK_TIMER => {
            // SAFETY: the same timer of our own window, with its lasting pace.
            unsafe { SetTimer(Some(hwnd), SLOW_CLOCK_TIMER, SLOW_CLOCK_EVERY_MS, None) };
            emit_app(AppEvent::SlowClock);
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == HEARTBEAT_TIMER => {
            tell_supervisor(Signal::Beat);
            LRESULT(0)
        }
        // Asked to close (`taskkill` without /F, which sends it to a
        // widget, passed on here): an exit on purpose, as the tray's Exit.
        WM_CLOSE => {
            tell_supervisor(Signal::CleanExit);
            close_all(hwnd);
            LRESULT(0)
        }
        // Logoff and shutdown are exits on purpose (DESIGN §11.3).
        WM_QUERYENDSESSION => LRESULT(1),
        WM_ENDSESSION if wparam.0 != 0 => {
            tell_supervisor(Signal::CleanExit);
            emit_app(AppEvent::EndSession);
            close_all(hwnd);
            LRESULT(0)
        }
        WM_POWERBROADCAST => {
            match wparam.0 as u32 {
                PBT_APMRESUMEAUTOMATIC => emit_app(AppEvent::Resumed),
                PBT_APMPOWERSTATUSCHANGE | PBT_POWERSETTINGCHANGE => {
                    emit_app(AppEvent::PowerChanged);
                }
                _ => {}
            }
            LRESULT(1)
        }
        WM_SETTINGCHANGE => {
            // SAFETY: lParam is null or a NUL-terminated string for this message.
            let area = (lparam.0 != 0)
                .then(|| unsafe { PCWSTR(lparam.0 as *const u16).to_string() }.unwrap_or_default());
            if area.as_deref() == Some("ImmersiveColorSet") {
                appearance::flush_menu_themes();
            }
            if wparam.0 == SPI_SETDESKWALLPAPER.0 as usize {
                emit_app(AppEvent::WallpaperChanged);
            }
            if wparam.0 == SPI_SETWORKAREA.0 as usize {
                emit_app(AppEvent::WorkAreaChanged);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            watch_full_screen(false, false);
            // SAFETY: ends this thread's message loop.
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        // SAFETY: the default handler for everything else.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// The point a mouse message holds: signed, for a monitor left of or above
/// the first.
fn point(lparam: LPARAM) -> (i32, i32) {
    let at = lparam.0 as u32;
    (
        i32::from(at as u16 as i16),
        i32::from((at >> 16) as u16 as i16),
    )
}

/// The same for one that holds a point on the screen, from the widget's
/// corner.
fn from_corner(widget: &Widget, lparam: LPARAM) -> (i32, i32) {
    let (x, y) = point(lparam);
    let corner = window_rect(widget.hwnd);
    (x - corner.left, y - corner.top)
}

/// A press let go on the widget without a drag: its content's, or else the
/// app's.
fn clicked(widget: &Widget, at: (i32, i32)) {
    // SAFETY: a key-state query.
    if unsafe { GetKeyState(i32::from(VK_CONTROL.0)) } < 0 && clicked_otherwise(widget, at) {
        return;
    }
    let taken = widget.inner.borrow_mut().content.click(at);
    match taken {
        None => emit(widget, WidgetEvent::Clicked),
        Some(Clicked::Command(n)) => command(widget, n),
        Some(Clicked::Link(link)) => emit(widget, WidgetEvent::Link(link)),
        Some(Clicked::Menu {
            names,
            first,
            icon,
            beside,
        }) => {
            // The menu has the pointer now: what was under it lets go, and
            // hears of it again with the next move.
            widget.pointed.set(false);
            widget.inner.borrow_mut().content.pointer(false);
            redraw(widget, false);
            let picked = busy(widget, || pick(widget, &names, icon.as_deref(), beside));
            if let Some(n) = picked {
                command(widget, first + n);
            }
        }
        Some(what) => {
            if let Clicked::Copy(text) = what
                && let Err(e) = crate::clipboard::set_text(widget.hwnd, &text)
            {
                tracing::warn!(target: "activity", "the line was not copied: {e}");
            }
            redraw(widget, false);
        }
    }
}

/// A middle click, or a click with Ctrl: whether the content has a command
/// for it, which is then done.
fn clicked_otherwise(widget: &Widget, at: (i32, i32)) -> bool {
    let asked = widget.inner.borrow_mut().content.other_click(at);
    if let Some(n) = asked {
        command(widget, n);
    }
    asked.is_some()
}

/// Drags the widget by a press at `at` on the screen, until the button is
/// up. A press that never moved it was a click.
fn drag(widget: &Widget, at: LPARAM) -> LRESULT {
    widget.dragged.set(false);
    // SAFETY: the default handler, which drags our own window.
    let result = busy(widget, || unsafe {
        DefWindowProcW(
            widget.hwnd,
            WM_NCLBUTTONDOWN,
            WPARAM(HTCAPTION as usize),
            at,
        )
    });
    if widget.dragged.get() {
        emit(widget, WidgetEvent::Moved);
    }
    result
}

/// Does `what`, which serves messages until the user is done, with the
/// content knowing it: one that hides itself stays meanwhile.
fn busy<T>(widget: &Widget, what: impl FnOnce() -> T) -> T {
    widget.inner.borrow_mut().content.busy(true);
    let result = what();
    // It may be gone by now.
    if find(widget.hwnd).is_some() {
        widget.inner.borrow_mut().content.busy(false);
        redraw(widget, false);
    }
    result
}

/// The press on the widget is over: what was carried is let go where it
/// is, or back where it was if not `done`. The press, if there was one.
fn end_press(widget: &Widget, done: bool) -> Option<Press> {
    // Cleared first: letting the capture go tells this window at once.
    let press = widget.press.take()?;
    // SAFETY: our own window's timer and capture.
    unsafe {
        let _ = KillTimer(Some(widget.hwnd), HOLD);
        let _ = ReleaseCapture();
    }
    if press.carrying {
        let went = widget.inner.borrow_mut().content.let_go(done);
        carried::end(matches!(went, Some(LetGo::Off(_))));
        redraw(widget, false);
        match went {
            Some(LetGo::Moved(from, to)) => emit(widget, WidgetEvent::Rearranged(from, to)),
            Some(LetGo::Off(from)) => emit(widget, WidgetEvent::TakenOff(from)),
            None => {}
        }
    }
    Some(press)
}

/// What is carried off the widget goes on under the pointer.
fn follow(widget: &Widget) {
    let mut inner = widget.inner.borrow_mut();
    if !inner.content.off() {
        drop(inner);
        carried::end(false);
        return;
    }
    let pictures = inner.content.carried_off();
    drop(inner);
    carried::follow(pictures);
}

/// The pointer is at `at` with the button down since `press`: whether that
/// is all there is to do for it.
fn press_moved(widget: &Widget, mut press: Press, at: (i32, i32)) -> bool {
    if press.carrying {
        let draw = widget.inner.borrow_mut().content.carry(at);
        if draw {
            redraw(widget, false);
        }
        follow(widget);
        return true;
    }
    // SAFETY: the DPI of our own window.
    let dpi = unsafe { GetDpiForWindow(widget.hwnd) }.max(96) as i32;
    let far = (at.0 - press.at.0).abs().max((at.1 - press.at.1).abs()) > STRAY * dpi / 96;
    if press.moved || !far {
        return false;
    }
    if widget.locked.get() {
        press.moved = true;
        widget.press.set(Some(press));
        // SAFETY: our own window's timer.
        let _ = unsafe { KillTimer(Some(widget.hwnd), HOLD) };
        return false;
    }
    // Moved off at once: the whole widget is meant, as on its other parts.
    end_press(widget, false);
    let corner = window_rect(widget.hwnd);
    let (x, y) = (corner.left + at.0, corner.top + at.1);
    let packed = (x as u16 as u32) | ((y as u16 as u32) << 16);
    drag(widget, LPARAM(packed as i32 as isize));
    true
}

/// A press has been held for as long as it takes, or something is being
/// carried and Esc may put it back.
fn held(widget: &Widget) {
    let press = widget.press.get();
    // SAFETY: a key-state query.
    let escape = unsafe { GetAsyncKeyState(i32::from(VK_ESCAPE.0)) } < 0;
    match press {
        Some(press) if press.carrying => {
            if escape {
                end_press(widget, false);
            } else {
                follow(widget);
            }
        }
        Some(mut press) if widget.inner.borrow_mut().content.take(press.at) => {
            press.carrying = true;
            widget.press.set(Some(press));
            // SAFETY: our own window's timer.
            unsafe { SetTimer(Some(widget.hwnd), HOLD, CARRY_MS, None) };
            redraw(widget, false);
        }
        // SAFETY: the same.
        _ => unsafe {
            let _ = KillTimer(Some(widget.hwnd), HOLD);
        },
    }
}

/// Windows may ask what a point is while the content is at work.
fn holdable(widget: &Widget) -> bool {
    let inner = widget.inner.try_borrow_mut();
    inner.is_ok_and(|mut inner| inner.content.holdable())
}

/// A second click at `at` right after one: whether the content has a
/// command for it, which is then done.
fn double_clicked(widget: &Widget, at: (i32, i32)) -> bool {
    let asked = widget.inner.borrow_mut().content.double_click(at);
    if let Some(n) = asked {
        command(widget, n);
    }
    asked.is_some()
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // None while the window is being created, and once it is destroyed.
    let Some(widget) = find(hwnd) else {
        // SAFETY: the default handler.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    };
    let widget = &*widget;
    let _doing = doing::note(&widget.about);
    if msg != 0 && msg == TASKBAR_CREATED.get() {
        // Explorer restarted (a new Progman to belong to) or the display
        // changed; re-owning and re-pinning is right for both.
        apply_z_order(widget);
        edge::again(widget);
        emit(widget, WidgetEvent::TaskbarCreated);
        return LRESULT(0);
    }
    match msg {
        WM_ACTIVATE if widget.popup && (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE => {
            emit(widget, WidgetEvent::Dismissed);
            LRESULT(0)
        }
        WM_KEYDOWN if widget.popup && wparam.0 == usize::from(VK_ESCAPE.0) => {
            emit(widget, WidgetEvent::Dismissed);
            LRESULT(0)
        }
        WM_APP_BAR => {
            edge::told(widget, wparam.0 as u32);
            LRESULT(0)
        }
        // It has no menu.
        WM_RBUTTONUP if widget.popup => LRESULT(0),
        WM_DROPFILES => {
            let (files, at) = dropped(HDROP(wparam.0 as *mut _));
            let place = widget.inner.borrow_mut().content.drop_place(at);
            emit(widget, WidgetEvent::Dropped(files, place));
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == HOLD => {
            held(widget);
            LRESULT(0)
        }
        WM_TIMER => {
            redraw(widget, false);
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            // SAFETY: lParam is null or a NUL-terminated string for this message.
            let area = (lparam.0 != 0)
                .then(|| unsafe { PCWSTR(lparam.0 as *const u16).to_string() }.unwrap_or_default());
            match area.as_deref() {
                Some("intl") => {
                    widget.inner.borrow_mut().content.locale_changed();
                    redraw(widget, true);
                }
                // The accent colour or the app mode; Windows sends several
                // of these for one change, and the content redraws only if
                // a colour it draws with is different.
                Some("ImmersiveColorSet") => {
                    widget.inner.borrow_mut().content.colors_changed();
                    redraw(widget, false);
                }
                // Anything else may be "Animation effects": the content
                // asks Windows which, and a meter on its way jumps at this
                // draw.
                _ => {
                    widget.inner.borrow_mut().content.animations_changed();
                    redraw(widget, false);
                }
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            // SAFETY: lParam is the suggested RECT for the new DPI.
            let r = unsafe { *(lparam.0 as *const RECT) };
            redraw(widget, true);
            // SAFETY: moves our own window to the suggested place.
            let _ = unsafe {
                SetWindowPos(
                    hwnd,
                    None,
                    r.left,
                    r.top,
                    0,
                    0,
                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                )
            };
            emit(widget, WidgetEvent::DpiChanged((wparam.0 & 0xFFFF) as u32));
            LRESULT(0)
        }
        WM_DISPLAYCHANGE => {
            bring_onto_a_monitor(widget);
            LRESULT(0)
        }
        WM_NCLBUTTONDOWN => {
            // Unlocked, the whole widget is its caption: Windows runs the
            // drag inside this call and returns once the button is up. A
            // press that never moved the widget was a click.
            let at = from_corner(widget, lparam);
            if let Some(grip) = grip_under(widget, lparam) {
                widget.sizing.set(Some(Sizing {
                    grip,
                    start: window_rect(hwnd),
                    from: point(lparam),
                }));
                // SAFETY: our own window's capture.
                unsafe { SetCapture(hwnd) };
                return LRESULT(0);
            }
            if wparam.0 != HTCAPTION as usize {
                // SAFETY: the default handler.
                return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
            }
            let result = drag(widget, lparam);
            if !widget.dragged.get() {
                clicked(widget, at);
                // It may be gone by now.
                if find(hwnd).is_some() {
                    select(widget);
                }
            }
            result
        }
        WM_APP_UNSELECT => {
            unselect(widget);
            LRESULT(0)
        }
        WM_LBUTTONDOWN if holdable(widget) => {
            let at = point(lparam);
            let hold = widget.inner.borrow_mut().content.holds(at);
            widget.press.set(Some(Press {
                at,
                moved: false,
                carrying: false,
            }));
            // SAFETY: our own window's capture and timer.
            unsafe {
                SetCapture(hwnd);
                if let Some(hold) = hold {
                    let ms = u32::try_from(hold.as_millis()).unwrap_or(u32::MAX);
                    SetTimer(Some(hwnd), HOLD, ms, None);
                }
            }
            LRESULT(0)
        }
        // Another window took the button away.
        WM_CAPTURECHANGED => {
            end_sizing(widget);
            end_press(widget, false);
            LRESULT(0)
        }
        // Locked, the widget is client area and gets the button itself.
        WM_LBUTTONUP if widget.sizing.get().is_some() => {
            end_sizing(widget);
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let at = point(lparam);
            if let Some(press) = widget.press.get() {
                if press.carrying {
                    widget.inner.borrow_mut().content.carry(at);
                }
                end_press(widget, true);
                if press.carrying {
                    return LRESULT(0);
                }
            }
            // SAFETY: queries with no arguments.
            let (now, within) = unsafe { (GetMessageTime(), GetDoubleClickTime()) };
            let second = widget.last_click.take().is_some_and(|(then, was)| {
                now.wrapping_sub(then) as u32 <= within
                    && (at.0 - was.0).abs() <= 4
                    && (at.1 - was.1).abs() <= 4
            });
            if !second {
                widget.last_click.set(Some((now, at)));
            }
            if !(second && double_clicked(widget, at)) {
                clicked(widget, at);
            }
            LRESULT(0)
        }
        // Unlocked, Windows itself tells the second press.
        WM_NCLBUTTONDBLCLK if double_clicked(widget, from_corner(widget, lparam)) => LRESULT(0),
        // Unlocked, a widget is all caption, and the pointer over it is
        // told as over the frame.
        WM_MOUSEMOVE if widget.sizing.get().is_some() => {
            let mut at = POINT::default();
            // SAFETY: an out-parameter for the pointer's place.
            if let (Some(sizing), Ok(())) = (widget.sizing.get(), unsafe { GetCursorPos(&mut at) })
            {
                size_to(widget, sizing, (at.x, at.y));
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE | WM_NCMOUSEMOVE => {
            if let Some(press) = widget.press.get()
                && msg == WM_MOUSEMOVE
                && press_moved(widget, press, point(lparam))
            {
                return LRESULT(0);
            }
            if !widget.pointed.replace(true) {
                let mut track = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: if msg == WM_NCMOUSEMOVE {
                        TME_LEAVE | TME_NONCLIENT
                    } else {
                        TME_LEAVE
                    },
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                // SAFETY: a filled-in struct for our own window.
                if unsafe { TrackMouseEvent(&mut track) }.is_ok() {
                    widget.inner.borrow_mut().content.pointer(true);
                    redraw(widget, false);
                } else {
                    // Without a leave it would stand still for good.
                    widget.pointed.set(false);
                }
            }
            let at = if msg == WM_NCMOUSEMOVE {
                from_corner(widget, lparam)
            } else {
                point(lparam)
            };
            let changed = widget.inner.borrow_mut().content.moved(at);
            if changed {
                redraw(widget, false);
            }
            // SAFETY: the default handler.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_MOUSELEAVE | WM_NCMOUSELEAVE => {
            widget.pointed.set(false);
            widget.inner.borrow_mut().content.pointer(false);
            redraw(widget, false);
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            // The high word of wParam, signed.
            let delta = i32::from((wparam.0 >> 16) as u16 as i16);
            // The low word says which keys were held.
            if wparam.0 & MK_CONTROL != 0 {
                let asked = widget.inner.borrow_mut().content.ctrl_wheel(delta);
                if let Some(n) = asked {
                    command(widget, n);
                    return LRESULT(0);
                }
            }
            let at = from_corner(widget, lparam);
            let taken = widget.inner.borrow_mut().content.wheel(at, delta);
            if taken {
                redraw(widget, false);
            } else {
                emit(widget, WidgetEvent::Scrolled(delta));
            }
            LRESULT(0)
        }
        WM_MOVING => {
            widget.dragged.set(true);
            // SAFETY: lParam is the proposed window RECT for this message.
            let proposed = unsafe { &mut *(lparam.0 as *mut RECT) };
            // A widget never has the keyboard focus, so read Alt itself.
            // SAFETY: a key-state query.
            let alt = unsafe { GetAsyncKeyState(i32::from(VK_MENU.0)) } < 0;
            if !alt {
                let work = work_area(proposed);
                // SAFETY: the DPI of our own window.
                let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96);
                let px = |r: &RECT| PxRect {
                    left: r.left,
                    top: r.top,
                    right: r.right,
                    bottom: r.bottom,
                };
                let others: Vec<PxRect> = widgets()
                    .iter()
                    .filter(|w| w.hwnd != hwnd && w.visible.get())
                    .map(|w| px(&window_rect(w.hwnd)))
                    .collect();
                let to =
                    widget
                        .inner
                        .borrow_mut()
                        .content
                        .snap(px(proposed), px(&work), &others, dpi);
                *proposed = RECT {
                    left: to.left,
                    top: to.top,
                    right: to.right,
                    bottom: to.bottom,
                };
            }
            LRESULT(1)
        }
        WM_WINDOWPOSCHANGING => {
            if widget.z_order.get() == ZOrder::OnDesktop {
                // SAFETY: lParam is a WINDOWPOS for this message.
                let pos = unsafe { &mut *(lparam.0 as *mut WINDOWPOS) };
                if !pos.flags.contains(SWP_NOZORDER) {
                    match just_above_owner(hwnd) {
                        Some(after) => pos.hwndInsertAfter = after,
                        None => pos.flags |= SWP_NOZORDER,
                    }
                }
            }
            // SAFETY: the default handler, with the WINDOWPOS as adjusted.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_SYSCOMMAND if (wparam.0 & 0xFFF0) == SC_MINIMIZE as usize => LRESULT(0),
        // A close asked of one widget closes Zenith, cleanly: the control
        // window does it (left to the default, the widget would vanish
        // unsaved).
        WM_CLOSE => {
            let control = HWND(CONTROL.get() as *mut _);
            // SAFETY: a message with no pointers, to our own window.
            let _ = unsafe { PostMessageW(Some(control), WM_CLOSE, WPARAM(0), LPARAM(0)) };
            LRESULT(0)
        }
        WM_NCHITTEST => LRESULT(if widget.locked.get() || holdable(widget) {
            HTCLIENT
        } else if let Some(grip) = grip_under(widget, lparam) {
            hit_of(grip)
        } else {
            HTCAPTION
        } as isize),
        WM_MBUTTONUP | WM_NCMBUTTONUP => {
            let at = if msg == WM_MBUTTONUP {
                point(lparam)
            } else {
                from_corner(widget, lparam)
            };
            clicked_otherwise(widget, at);
            LRESULT(0)
        }
        WM_NCRBUTTONUP | WM_RBUTTONUP => {
            end_press(widget, false);
            busy(widget, || show_menu(widget));
            LRESULT(0)
        }
        WM_DESTROY => {
            // SAFETY: our timer on our window.
            unsafe {
                let _ = KillTimer(Some(hwnd), TICK);
            }
            edge::end(widget);
            WIDGETS.with_borrow_mut(|all| all.retain(|w| w.hwnd != hwnd));
            LRESULT(0)
        }
        // SAFETY: the default handler for everything else.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where a selected widget is held to resize it, and where to move it
    /// (FEAT-0114).
    #[test]
    fn a_selected_widget_is_resized_by_its_edges_and_corners_and_moved_by_the_rest() {
        let size = (200, 100);
        let grip = |x, y| grip_at((x, y), size, 8);
        // Its middle moves it.
        assert_eq!(grip(100, 50), None);
        assert_eq!(grip(8, 50), None);
        assert_eq!(grip(191, 91), None);
        // An edge.
        assert_eq!(grip(7, 50), Some((-1, 0)));
        assert_eq!(grip(192, 50), Some((1, 0)));
        assert_eq!(grip(100, 0), Some((0, -1)));
        assert_eq!(grip(100, 99), Some((0, 1)));
        // A corner reaches twice as far along each edge.
        assert_eq!(grip(0, 0), Some((-1, -1)));
        assert_eq!(grip(15, 3), Some((-1, -1)));
        assert_eq!(grip(16, 3), Some((0, -1)));
        assert_eq!(grip(199, 90), Some((1, 1)));
        assert_eq!(grip(3, 84), Some((-1, 1)));
        assert_eq!(grip(190, 2), Some((1, -1)));
        assert_eq!(hit_of((-1, -1)), HTTOPLEFT);
        assert_eq!(hit_of((1, 0)), HTRIGHT);
        assert_eq!(hit_of((0, 1)), HTBOTTOM);
    }

    #[test]
    fn a_held_edge_follows_the_pointer_and_the_others_stay() {
        let start = RECT {
            left: 100,
            top: 50,
            right: 300,
            bottom: 150,
        };
        let edges = |r: RECT| (r.left, r.top, r.right, r.bottom);
        assert_eq!(edges(sized(start, (1, 0), (40, 99))), (100, 50, 340, 150));
        assert_eq!(edges(sized(start, (-1, -1), (-10, 20))), (90, 70, 300, 150));
        assert_eq!(edges(sized(start, (0, 1), (7, -30))), (100, 50, 300, 120));
        // Never through the edge across.
        assert_eq!(edges(sized(start, (-1, 0), (900, 0))), (299, 50, 300, 150));
        assert_eq!(edges(sized(start, (0, 1), (0, -900))), (100, 50, 300, 51));
    }

    #[test]
    fn a_menus_icon_is_the_whole_picture_made_small() {
        // Red over blue, 6 by 4, to 2 by 2.
        let mut rgba = [200, 0, 0, 200].repeat(12);
        rgba.extend([0, 0, 100, 255].repeat(12));
        let picture = ImageRef::new(6, 4, rgba.into()).unwrap();
        let small = shrunk(&picture, 2);
        assert_eq!(small[..8], [0, 0, 200, 200, 0, 0, 200, 200]);
        assert_eq!(small[8..], [100, 0, 0, 255, 100, 0, 0, 255]);
        // One smaller than the menu's fills it too.
        assert_eq!(shrunk(&picture, 24).len(), 24 * 24 * 4);
    }
}
