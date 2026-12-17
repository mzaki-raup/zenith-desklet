//! Windows' accent colour, and the theme of Zenith's own popup menus
//! (DESIGN §4.4, ADR-025).

use std::sync::OnceLock;

use windows::UI::ViewManagement::{UIColorType, UISettings};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::core::{PCSTR, w};

/// The first build whose `uxtheme.dll` has `SetPreferredAppMode` at ordinal
/// 135 (Windows 10 1903). Before it that ordinal is another function.
const FIRST_BUILD_WITH_APP_MODE: u32 = 18362;
const SET_PREFERRED_APP_MODE: usize = 135;
const FLUSH_MENU_THEMES: usize = 136;

type SetPreferredAppMode = unsafe extern "system" fn(i32) -> i32;
type FlushMenuThemes = unsafe extern "system" fn();

/// How the tray menu and a widget's right-click menu are drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuTheme {
    Dark,
    Light,
    /// As Windows' app mode says, followed live.
    System,
}

impl MenuTheme {
    /// `PreferredAppMode`: AllowDark, ForceDark, ForceLight.
    fn app_mode(self) -> i32 {
        match self {
            Self::System => 1,
            Self::Dark => 2,
            Self::Light => 3,
        }
    }
}

/// Windows' accent colour as red, green, blue. `None` if Windows doesn't
/// answer.
pub fn accent_color() -> Option<(u8, u8, u8)> {
    let c = UISettings::new()
        .and_then(|s| s.GetColorValue(UIColorType::Accent))
        .ok()?;
    Some((c.R, c.G, c.B))
}

/// Draws every popup menu of this process in `theme` from now on. `false`
/// if this Windows can't (before Windows 10 1903): menus then stay as
/// Windows draws them.
pub fn set_menu_theme(theme: MenuTheme) -> bool {
    let Some((set_mode, flush)) = uxtheme() else {
        return false;
    };
    // SAFETY: the two exports have had these signatures since build 18362,
    // which `uxtheme()` checked; neither takes a pointer.
    unsafe {
        set_mode(theme.app_mode());
        flush();
    }
    true
}

/// Lets menus in `MenuTheme::System` pick up a change of Windows' app mode.
pub(crate) fn flush_menu_themes() {
    if let Some((_, flush)) = uxtheme() {
        // SAFETY: as in `set_menu_theme`.
        unsafe { flush() };
    }
}

/// The two undocumented exports (ADR-025), looked up once.
fn uxtheme() -> Option<(SetPreferredAppMode, FlushMenuThemes)> {
    static EXPORTS: OnceLock<Option<(SetPreferredAppMode, FlushMenuThemes)>> = OnceLock::new();
    *EXPORTS.get_or_init(|| {
        if crate::system::windows_build()? < FIRST_BUILD_WITH_APP_MODE {
            return None;
        }
        // SAFETY: loads the system's own uxtheme.dll, from System32 only,
        // and looks two exports up by ordinal (an ordinal is passed in
        // place of the name's pointer). The transmutes give them the
        // signatures they have on the builds checked above.
        unsafe {
            let dll = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
            let set_mode = GetProcAddress(dll, PCSTR(SET_PREFERRED_APP_MODE as *const u8))?;
            let flush = GetProcAddress(dll, PCSTR(FLUSH_MENU_THEMES as *const u8))?;
            Some((
                std::mem::transmute::<unsafe extern "system" fn() -> isize, SetPreferredAppMode>(
                    set_mode,
                ),
                std::mem::transmute::<unsafe extern "system" fn() -> isize, FlushMenuThemes>(flush),
            ))
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_has_an_accent_colour() {
        assert!(accent_color().is_some());
    }

    #[test]
    fn this_windows_can_theme_its_menus() {
        // Looks the exports up; no menu is opened and no window is made.
        assert!(uxtheme().is_some());
    }
}
