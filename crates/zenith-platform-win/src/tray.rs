//! The tray icon and its menu (DESIGN §5.3), through `tray-icon` and `muda`.
//!
//! A killed process leaves its icon in the notification area until the
//! pointer passes over it. The icon's window and id are recorded in the data
//! folder, so the next start can remove a dead run's icon itself; a GUID
//! would tie the icon to the exe's path, which a portable app doesn't keep
//! (GOTCHAS).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, MouseButton, TrayIcon, TrayIconBuilder, TrayIconEvent};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::HiDpi::{GetDpiForSystem, GetSystemMetricsForDpi};
use windows::Win32::UI::Shell::{
    NIF_INFO, NIIF_INFO, NIM_DELETE, NIM_MODIFY, NOTIFY_ICON_MESSAGE, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{IsWindow, SM_CXSMICON};

use crate::appearance::MenuTheme;
use crate::widget::{self, WidgetCommand};

/// The highest icon id looked for. `tray-icon` doesn't say which id it
/// gives the icon: in 0.24 it is 2, because making the builder spends the
/// first value of the same counter (GOTCHAS).
const MAX_ICON_ID: u32 = 16;
const SETTINGS: &str = "settings";
const SHOW: &str = "show";
const RESTART: &str = "restart";
const LOCK: &str = "lock";
const AUTOSTART: &str = "autostart";
const EXIT: &str = "exit";
const UPDATES: &str = "updates";
/// The Theme submenu's items, in the order they are shown.
const THEMES: [(&str, &str, MenuTheme); 3] = [
    ("theme-dark", "Dark", MenuTheme::Dark),
    ("theme-light", "Light", MenuTheme::Light),
    ("theme-system", "System", MenuTheme::System),
];

const AUTOSTART_TEXT: &str = "Start with Windows";

/// Whether the widgets are shown, as the tray last heard; the menu
/// handler reads it to choose between Show and Hide.
static SHOWN: AtomicBool = AtomicBool::new(true);
/// Whether every widget is locked, as the tray last heard; chooses between
/// Lock All and Unlock All.
static LOCKED: AtomicBool = AtomicBool::new(false);

/// Something went wrong making the tray icon.
#[derive(Debug, thiserror::Error)]
pub enum TrayError {
    #[error("the app icon resource could not be loaded: {0}")]
    Icon(#[from] tray_icon::BadIcon),
    #[error("the tray icon could not be made: {0}")]
    Build(#[from] tray_icon::Error),
    #[error("the menu could not be made: {0}")]
    Menu(#[from] tray_icon::menu::Error),
}

/// The tray icon; removed from the notification area when dropped.
pub struct Tray {
    _icon: TrayIcon,
    show: MenuItem,
    restart: MenuItem,
    lock: MenuItem,
    themes: [CheckMenuItem; 3],
    autostart: CheckMenuItem,
    record: PathBuf,
    /// The icon's window and id, if Windows told us; a balloon needs them.
    icon: Option<(usize, u32)>,
}

impl Tray {
    /// Shows the tray icon (the exe's icon resource `resource`) with
    /// Settings (also a double-click on the icon), Hide All, Lock All (each turns into its opposite), Restart
    /// Widgets, which plays them in again, a Theme submenu with
    /// `theme` ticked, Start with Windows, and Exit, and records it in
    /// `record` for the next start.
    pub fn new(resource: u16, record: &Path, theme: MenuTheme) -> Result<Self, TrayError> {
        // SAFETY: plain metric queries.
        let size = unsafe { GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForSystem()) }.max(16) as u32;
        let icon = Icon::from_resource(resource, Some((size, size)))?;
        let show = MenuItem::with_id(SHOW, "Hide All", true, None);
        let restart = MenuItem::with_id(RESTART, "Restart Widgets", true, None);
        let lock = MenuItem::with_id(LOCK, "Lock All", true, None);
        let themes =
            THEMES.map(|(id, text, t)| CheckMenuItem::with_id(id, text, true, t == theme, None));
        let theme_menu = Submenu::new("Theme", true);
        theme_menu.append_items(&[&themes[0], &themes[1], &themes[2]])?;
        let autostart = CheckMenuItem::with_id(AUTOSTART, AUTOSTART_TEXT, true, false, None);
        let menu = Menu::new();
        menu.append_items(&[
            &MenuItem::with_id(SETTINGS, "Settings", true, None),
            &PredefinedMenuItem::separator(),
            &show,
            &restart,
            &lock,
            &theme_menu,
            &autostart,
            &MenuItem::with_id(UPDATES, "Check for Updates", true, None),
            &PredefinedMenuItem::separator(),
            &MenuItem::with_id(EXIT, "Exit", true, None),
        ])?;
        // Both crates queue events on an unbounded channel unless a handler
        // takes them, and the icon sends one for every pointer move over it.
        TrayIconEvent::set_event_handler(Some(|e| {
            if let TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            } = e
            {
                widget::post(WidgetCommand::OpenSettings);
            }
        }));
        MenuEvent::set_event_handler(Some(|e: MenuEvent| {
            let command = match e.id.as_ref() {
                SETTINGS => WidgetCommand::OpenSettings,
                SHOW if SHOWN.load(Ordering::Relaxed) => WidgetCommand::Hide,
                SHOW => WidgetCommand::Show,
                RESTART => WidgetCommand::Restart,
                LOCK if LOCKED.load(Ordering::Relaxed) => WidgetCommand::UnlockAll,
                LOCK => WidgetCommand::LockAll,
                EXIT => WidgetCommand::Exit,
                AUTOSTART => WidgetCommand::StartWithWindows,
                UPDATES => WidgetCommand::CheckUpdates,
                id => match THEMES.iter().find(|(theme_id, ..)| *theme_id == id) {
                    Some(&(_, _, theme)) => WidgetCommand::Theme(theme),
                    None => return,
                },
            };
            // Runs on the UI thread, inside the tray window's message.
            widget::post(command);
        }));
        let icon = TrayIconBuilder::new()
            .with_icon(icon)
            .with_tooltip("Zenith Desklet")
            .with_menu(Box::new(menu))
            .build()?;
        let window = icon.window_handle() as usize;
        let id = own_icon_id(window);
        match id {
            Some(id) => {
                if let Err(e) = write_record(record, window, id) {
                    tracing::warn!(target: "error", "could not record the tray icon in {}: {e}", record.display());
                }
            }
            None => tracing::warn!(
                target: "error",
                "the tray icon's id was not found; a killed run's icon will stay until hovered"
            ),
        }
        Ok(Self {
            _icon: icon,
            show,
            restart,
            lock,
            themes,
            autostart,
            record: record.to_path_buf(),
            icon: id.map(|id| (window, id)),
        })
    }

    /// Keeps the Lock/Unlock item in step with the widgets: Unlock All once
    /// every widget is locked.
    pub fn set_locked(&self, locked: bool) {
        LOCKED.store(locked, Ordering::Relaxed);
        self.lock
            .set_text(if locked { "Unlock All" } else { "Lock All" });
    }

    /// Shows `text` once in a notification from the tray icon, titled with
    /// the app's name. `false` if Windows didn't take it.
    pub fn notify(&self, text: &str) -> bool {
        let Some((window, id)) = self.icon else {
            return false;
        };
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: HWND(window as *mut _),
            uID: id,
            uFlags: NIF_INFO,
            dwInfoFlags: NIIF_INFO,
            ..Default::default()
        };
        copy_wide(&mut data.szInfoTitle, "Zenith Desklet");
        copy_wide(&mut data.szInfo, text);
        // SAFETY: a filled-in NOTIFYICONDATAW whose strings are inside it
        // and NUL-terminated.
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) }.as_bool()
    }

    /// Ticks `theme` in the Theme submenu and no other. A click ticks or
    /// unticks the clicked item by itself, so this runs after every choice.
    pub fn set_theme(&self, theme: MenuTheme) {
        for (item, (_, _, t)) in self.themes.iter().zip(THEMES) {
            item.set_checked(t == theme);
        }
    }

    /// Ticks Start with Windows when `on`, and says so in the item when
    /// Task Manager has Zenith turned off. A click ticks or unticks the
    /// item by itself, so this runs after every click.
    pub fn set_start_with_windows(&self, on: bool, disabled_by_windows: bool) {
        self.autostart.set_checked(on);
        self.autostart.set_text(if on && disabled_by_windows {
            "Start with Windows (Disabled by Windows)"
        } else {
            AUTOSTART_TEXT
        });
    }

    /// Keeps the Show/Hide item in step with the widgets, and Restart
    /// Widgets for when there is one to see.
    pub fn set_shown(&self, shown: bool) {
        SHOWN.store(shown, Ordering::Relaxed);
        self.show
            .set_text(if shown { "Hide All" } else { "Show All" });
        self.restart.set_enabled(shown);
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        // A clean exit leaves nothing for the next start to clean up.
        let _ = std::fs::remove_file(&self.record);
    }
}

/// What became of the icon a previous run recorded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leftover {
    /// No record: the last run exited cleanly, or this is the first.
    None,
    /// The recorded window exists, so the handle now belongs to some other
    /// window; its icons were left alone.
    WindowAlive,
    /// Windows still showed the dead run's icon, and it was removed.
    Removed,
    /// Windows no longer had that icon (the user hovered over it, or
    /// Explorer restarted).
    NotFound,
}

/// Removes the icon a previous run left behind, if `record` names one whose
/// window is gone.
pub fn remove_leftover(record: &Path) -> Leftover {
    let Some((window, id)) = std::fs::read_to_string(record)
        .ok()
        .and_then(|text| parse_record(&text))
    else {
        let _ = std::fs::remove_file(record);
        return Leftover::None;
    };
    let _ = std::fs::remove_file(record);
    let hwnd = HWND(window as *mut _);
    // SAFETY: IsWindow only tests the handle. A live one belongs to some
    // other window now (handles are reused), so it is left alone.
    if unsafe { IsWindow(Some(hwnd)) }.as_bool() {
        return Leftover::WindowAlive;
    }
    if notify(NIM_DELETE, hwnd, id) {
        Leftover::Removed
    } else {
        Leftover::NotFound
    }
}

/// The id Windows knows our icon by: the one `NIM_MODIFY` with nothing to
/// change accepts for our window.
fn own_icon_id(window: usize) -> Option<u32> {
    let hwnd = HWND(window as *mut _);
    (1..=MAX_ICON_ID).find(|&id| notify(NIM_MODIFY, hwnd, id))
}

/// `Shell_NotifyIconW` with only the window and the id: `NIM_MODIFY` then
/// changes nothing and only says whether that icon exists.
fn notify(message: NOTIFY_ICON_MESSAGE, hwnd: HWND, id: u32) -> bool {
    let data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: id,
        ..Default::default()
    };
    // SAFETY: a filled-in NOTIFYICONDATAW with no flags and no pointers.
    unsafe { Shell_NotifyIconW(message, &data) }.as_bool()
}

/// Copies `text` into `to` as UTF-16, cut to fit with its terminator and
/// never in the middle of a character.
fn copy_wide(to: &mut [u16], text: &str) {
    let mut len = 0;
    for c in text.chars() {
        let mut units = [0u16; 2];
        let units = c.encode_utf16(&mut units);
        if len + units.len() >= to.len() {
            break;
        }
        to[len..len + units.len()].copy_from_slice(units);
        len += units.len();
    }
    to[len] = 0;
}

fn write_record(record: &Path, window: usize, id: u32) -> std::io::Result<()> {
    if let Some(dir) = record.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = record.with_extension("toml.tmp");
    std::fs::write(&tmp, format!("tray_window = {window}\ntray_id = {id}\n"))?;
    std::fs::rename(&tmp, record)
}

fn parse_record(text: &str) -> Option<(usize, u32)> {
    let mut window = None;
    let mut id = None;
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key.trim() {
            "tray_window" => window = value.trim().parse().ok(),
            "tray_id" => id = value.trim().parse().ok(),
            _ => {}
        }
    }
    Some((window?, id?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_is_read_back() {
        assert_eq!(
            parse_record("tray_window = 4242\ntray_id = 1\n"),
            Some((4242, 1))
        );
        assert_eq!(
            parse_record("other = 3\ntray_id=2\ntray_window=7"),
            Some((7, 2))
        );
    }

    #[test]
    fn a_notification_text_is_cut_to_fit_with_its_terminator() {
        let mut short = [1u16; 8];
        copy_wide(&mut short, "abc");
        assert_eq!(short[..4], [97, 98, 99, 0]);
        let mut full = [1u16; 4];
        copy_wide(&mut full, "abcdef");
        assert_eq!(full, [97, 98, 99, 0]);
        // A character outside the BMP is two units and is never split.
        let mut pair = [1u16; 4];
        copy_wide(&mut pair, "ab\u{1F600}");
        assert_eq!(pair[..3], [97, 98, 0]);
    }

    #[test]
    fn a_damaged_record_is_ignored() {
        assert_eq!(parse_record(""), None);
        assert_eq!(parse_record("tray_window = x\ntray_id = 1"), None);
        assert_eq!(parse_record("tray_window = 5"), None);
    }

    #[test]
    fn the_record_is_written_where_it_is_asked_for() {
        let dir = std::path::absolute(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../target/test-scratch"
        ))
        .unwrap()
        .join(format!("tray-record-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let record = dir.join("session").join("tray.toml");
        write_record(&record, 99, 2).unwrap();
        assert_eq!(
            parse_record(&std::fs::read_to_string(&record).unwrap()),
            Some((99, 2))
        );
        assert!(!record.with_extension("toml.tmp").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
