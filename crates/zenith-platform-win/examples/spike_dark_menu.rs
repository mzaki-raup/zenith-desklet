//! Spike for FEAT-0018: can a Win32 popup menu be drawn dark or light at
//! our choice? `muda` 0.19 themes menu bars only, so this tries the
//! undocumented `uxtheme.dll` exports `SetPreferredAppMode` (ordinal 135)
//! and `FlushMenuThemes` (ordinal 136).
//!
//! For each mode it opens a popup menu, reads the menu's most common screen
//! colour, closes the menu and prints the colour. Run it with the screen
//! unlocked: `cargo run -p zenith-platform-win --example spike_dark_menu`.

use std::collections::HashMap;
use std::time::Duration;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{GetDC, GetPixel, ReleaseDC};
use windows::Win32::System::LibraryLoader::{
    GetModuleHandleW, GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    FindWindowW, GetWindowRect, MF_CHECKED, MF_STRING, PostMessageW, RegisterClassW,
    SetForegroundWindow, TPM_RETURNCMD, TrackPopupMenu, WM_CANCELMODE, WNDCLASSW, WS_EX_TOOLWINDOW,
    WS_POPUP,
};
use windows::core::{PCSTR, PCWSTR, w};

type SetPreferredAppMode = unsafe extern "system" fn(i32) -> i32;
type FlushMenuThemes = unsafe extern "system" fn();

extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: the default procedure for our own window.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn main() -> windows::core::Result<()> {
    // SAFETY: a spike; one thread makes a window and menus, a second reads
    // screen pixels and posts a message.
    unsafe {
        let uxtheme = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)?;
        let set_mode = GetProcAddress(uxtheme, PCSTR(135 as *const u8))
            .map(|f| std::mem::transmute::<_, SetPreferredAppMode>(f));
        let flush = GetProcAddress(uxtheme, PCSTR(136 as *const u8))
            .map(|f| std::mem::transmute::<_, FlushMenuThemes>(f));
        println!(
            "ordinal 135: {}, ordinal 136: {}",
            set_mode.is_some(),
            flush.is_some()
        );
        let instance = GetModuleHandleW(None)?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            lpszClassName: w!("ZenithSpikeDarkMenu"),
            ..Default::default()
        };
        RegisterClassW(&class);
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("ZenithSpikeDarkMenu"),
            w!("spike"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        // 0 Default, 1 AllowDark (follow Windows), 2 ForceDark, 3 ForceLight.
        for (name, mode) in [
            ("untouched", None),
            ("ForceDark", Some(2)),
            ("ForceLight", Some(3)),
            ("AllowDark", Some(1)),
            ("ForceDark again", Some(2)),
        ] {
            if let (Some(mode), Some(set_mode), Some(flush)) = (mode, set_mode, flush) {
                set_mode(mode);
                flush();
            }
            let menu = CreatePopupMenu()?;
            let _ = AppendMenuW(menu, MF_STRING | MF_CHECKED, 1, w!("Dark"));
            let _ = AppendMenuW(menu, MF_STRING, 2, w!("Light"));
            let _ = AppendMenuW(menu, MF_STRING, 3, w!("System"));
            let owner = hwnd.0 as usize;
            let reader = std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(700));
                let colour = menu_colour();
                let _ = PostMessageW(
                    Some(HWND(owner as *mut _)),
                    WM_CANCELMODE,
                    WPARAM(0),
                    LPARAM(0),
                );
                colour
            });
            let _ = SetForegroundWindow(hwnd);
            let _ = TrackPopupMenu(menu, TPM_RETURNCMD, 300, 300, None, hwnd, None);
            let _ = DestroyMenu(menu);
            match reader.join().ok().flatten() {
                Some((r, g, b)) => println!("{name:16} menu colour #{r:02X}{g:02X}{b:02X}"),
                None => println!("{name:16} no menu window found"),
            }
        }
        let _ = DestroyWindow(hwnd);
    }
    Ok(())
}

/// The most common colour over a grid of points inside the open popup menu.
unsafe fn menu_colour() -> Option<(u8, u8, u8)> {
    // SAFETY: looks a window up by class, reads its rectangle and reads
    // screen pixels.
    unsafe {
        let menu = FindWindowW(w!("#32768"), PCWSTR::null()).ok()?;
        let mut r = RECT::default();
        GetWindowRect(menu, &mut r).ok()?;
        let dc = GetDC(None);
        let mut seen: HashMap<u32, u32> = HashMap::new();
        for iy in 1..12 {
            for ix in 1..12 {
                let x = r.left + (r.right - r.left) * ix / 12;
                let y = r.top + (r.bottom - r.top) * iy / 12;
                *seen.entry(GetPixel(dc, x, y).0).or_default() += 1;
            }
        }
        ReleaseDC(None, dc);
        let (colour, _) = seen.into_iter().max_by_key(|&(_, n)| n)?;
        Some((colour as u8, (colour >> 8) as u8, (colour >> 16) as u8))
    }
}
