//! The apps Windows knows (docs/specs/dock.md §4.7): everything in its Apps
//! folder, which is the list Start has, and the program a typed name means.
//! All of it may read a slow disk: call it from a worker thread.

use std::path::Path;

use windows::Win32::Storage::EnhancedStorage::PKEY_Link_TargetParsingPath;
use windows::Win32::Storage::FileSystem::SearchPathW;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW,
};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, IShellItem2, KF_FLAG_DEFAULT,
    SHCreateItemFromParsingName, SHGetKnownFolderItem, SHGetKnownFolderPath, SIGDN,
    SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING,
};
use windows::core::{GUID, HSTRING, Interface, PWSTR, Result, w};

use crate::shell::in_com;

/// What a name in the Apps folder starts with.
pub const FOLDER: &str = r"shell:AppsFolder\";
/// More than any PC has; the list ends there.
const MOST: usize = 5000;
const LONGEST: usize = 2048;

/// Where an app came from, as its name in the Apps folder says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppKind {
    Desktop,
    Store,
    ChromeWebApp,
    EdgeWebApp,
    /// From another browser.
    WebApp,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstalledApp {
    pub name: String,
    /// Its name in the Apps folder: an AppUserModelID, or a program's path.
    pub id: String,
    /// The program it starts, when Windows says.
    pub program: Option<String>,
    pub kind: AppKind,
}

fn kind_of(id: &str) -> AppKind {
    if let Some((browser, _)) = id.split_once("._crx_") {
        let browser = browser.to_ascii_lowercase();
        return if browser.starts_with("msedge") {
            AppKind::EdgeWebApp
        } else if browser.starts_with("chrome") {
            AppKind::ChromeWebApp
        } else {
            AppKind::WebApp
        };
    }
    // <name>_<publisher>!<app>
    match id.split_once('!') {
        Some((family, app))
            if !app.is_empty() && family.contains('_') && !family.contains(['\\', '/']) =>
        {
            AppKind::Store
        }
        _ => AppKind::Desktop,
    }
}

/// Every app Start lists, by name.
pub fn installed() -> Result<Vec<InstalledApp>> {
    let mut apps = in_com(|| -> Result<Vec<InstalledApp>> {
        let mut apps = Vec::new();
        // SAFETY: COM is entered on this thread, and the interfaces are let
        // go before it is left.
        let items: IEnumShellItems = unsafe {
            let folder: IShellItem =
                SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
            folder.BindToHandler(None, &BHID_EnumItems)?
        };
        while apps.len() < MOST {
            let mut next = [None];
            let mut got = 0;
            // SAFETY: room for one item, and a count that lives through it.
            let _ = unsafe { items.Next(&mut next, Some(&mut got)) };
            let [Some(item)] = next else { break };
            let (Some(name), Some(id)) = (
                name(&item, SIGDN_NORMALDISPLAY),
                name(&item, SIGDN_PARENTRELATIVEPARSING),
            ) else {
                continue;
            };
            let program = program(&item, &id);
            // Windows lists shortcuts an uninstaller left behind.
            let gone = |path: &String| {
                Path::new(path).has_root() && matches!(Path::new(path).try_exists(), Ok(false))
            };
            if program.as_ref().is_some_and(gone) {
                continue;
            }
            apps.push(InstalledApp {
                kind: kind_of(&id),
                name,
                id,
                program,
            });
        }
        Ok(apps)
    })?;
    apps.sort_by_cached_key(|app| (app.name.to_lowercase(), app.id.clone()));
    apps.dedup_by(|a, b| a.id == b.id);
    Ok(apps)
}

/// The program the app `id` of the Apps folder starts, when Windows says.
pub fn program_of(id: &str) -> Option<String> {
    in_com(|| {
        let whole = HSTRING::from(format!("{FOLDER}{id}"));
        // SAFETY: COM is entered on this thread; the name is NUL-terminated
        // and lives through the call.
        let item: IShellItem = unsafe { SHCreateItemFromParsingName(&whole, None) }.ok()?;
        program(&item, id)
    })
}

fn program(item: &IShellItem, id: &str) -> Option<String> {
    // Its windows are its program's, and Windows names a folder for it.
    if id.eq_ignore_ascii_case("Microsoft.Windows.Explorer") {
        let windows = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        return Some(format!(r"{windows}\explorer.exe"));
    }
    let linked = || {
        let item: IShellItem2 = item.cast().ok()?;
        // SAFETY: the string is ours to free, which `taken` does.
        taken(unsafe { item.GetString(&PKEY_Link_TargetParsingPath) }.ok()?)
    };
    linked().or_else(|| {
        // {a known folder}\the rest
        let (folder, rest) = id.strip_prefix('{')?.split_once(r"}\")?;
        let folder = GUID::try_from(folder).ok()?;
        // SAFETY: as above.
        let path = unsafe { SHGetKnownFolderPath(&folder, KF_FLAG_DEFAULT, None) }.ok()?;
        Some(format!(r"{}\{rest}", taken(path)?))
    })
}

fn name(item: &IShellItem, form: SIGDN) -> Option<String> {
    // SAFETY: the string is ours to free, which `taken` does.
    let name = taken(unsafe { item.GetDisplayName(form) }.ok()?)?;
    // It is shown on one line.
    (!name.contains(|c: char| c.is_control())).then_some(name)
}

/// A string Windows made for us, copied and freed; `None` if it is empty.
fn taken(text: PWSTR) -> Option<String> {
    // SAFETY: a NUL-terminated string from the shell, freed once, here.
    let copy = unsafe {
        let copy = text.to_string().ok();
        CoTaskMemFree(Some(text.0 as *const _));
        copy
    };
    copy.filter(|text| !text.is_empty())
}

/// The whole path of what `typed` names: a path, with `%NAMES%` in it or
/// not, or a program Windows finds by its name alone, as its Run box does.
/// `None` if there is no such thing.
pub fn find(typed: &str) -> Option<String> {
    let typed = expanded(typed.trim());
    let path = Path::new(&typed);
    if path.is_absolute() {
        return path.exists().then_some(typed);
    }
    if typed.is_empty() || typed.contains(['\\', '/', ':']) {
        return None;
    }
    let file = if path.extension().is_some() {
        typed
    } else {
        format!("{typed}.exe")
    };
    registered(&file)
        .or_else(|| beside_browser(&file))
        .or_else(|| on_path(&file))
}

/// The browsers' helpers that open a web app are only known by the browser.
fn beside_browser(file: &str) -> Option<String> {
    let browser = match file.to_ascii_lowercase().as_str() {
        "chrome_proxy.exe" => "chrome.exe",
        "msedge_proxy.exe" => "msedge.exe",
        _ => return None,
    };
    let helper = Path::new(&registered(browser)?).with_file_name(file);
    helper.exists().then(|| helper.display().to_string())
}

/// Where the registry says the program `file` is. Only read.
fn registered(file: &str) -> Option<String> {
    let key = HSTRING::from(format!(
        r"Software\Microsoft\Windows\CurrentVersion\App Paths\{file}"
    ));
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE]
        .into_iter()
        .find_map(|root| {
            let mut path = [0u16; LONGEST];
            let mut bytes = size_of_val(&path) as u32;
            // SAFETY: the buffer is given with its size in bytes; the key is
            // NUL-terminated, and no value name asks for its default.
            let asked = unsafe {
                RegGetValueW(
                    root,
                    &key,
                    w!(""),
                    RRF_RT_REG_SZ,
                    None,
                    Some(path.as_mut_ptr().cast()),
                    Some(&mut bytes),
                )
            };
            let path = expanded(text(&path).trim_matches('"'));
            (asked.is_ok() && Path::new(&path).is_absolute() && Path::new(&path).exists())
                .then_some(path)
        })
}

fn on_path(file: &str) -> Option<String> {
    let folders = HSTRING::from(std::env::var_os("PATH")?.as_os_str());
    let mut path = [0u16; LONGEST];
    // SAFETY: a buffer with its length and NUL-terminated strings. The
    // folders are named, so the current one is not looked in.
    let n = unsafe { SearchPathW(&folders, &HSTRING::from(file), None, Some(&mut path), None) };
    (n > 0 && (n as usize) < LONGEST).then(|| text(&path))
}

fn expanded(typed: &str) -> String {
    if !typed.contains('%') {
        return typed.to_owned();
    }
    let mut out = [0u16; LONGEST];
    // SAFETY: a buffer with its length and a NUL-terminated string.
    let n = unsafe { ExpandEnvironmentStringsW(&HSTRING::from(typed), Some(&mut out)) };
    if n == 0 || n as usize > LONGEST {
        typed.to_owned()
    } else {
        text(&out)
    }
}

fn text(buffer: &[u16]) -> String {
    let end = buffer.iter().position(|c| *c == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_apps_name_says_where_it_came_from() {
        for (id, kind) in [
            (
                "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App",
                AppKind::Store,
            ),
            (
                "Chrome._crx_agimnkijcaahngcdmfeangaknmldooml",
                AppKind::ChromeWebApp,
            ),
            ("MSEdge._crx_fmgjjmmmlfnkbppnc", AppKind::EdgeWebApp),
            ("Brave._crx_abcdefghijk", AppKind::WebApp),
            ("Microsoft.Windows.Explorer", AppKind::Desktop),
            (r"C:\My_Games\Wow!\wow.exe", AppKind::Desktop),
            ("Chrome", AppKind::Desktop),
        ] {
            assert_eq!(kind_of(id), kind, "{id}");
        }
    }

    #[test]
    fn a_program_is_found_as_the_run_box_would() {
        let shell = find("cmd").expect("on the path");
        assert!(shell.to_lowercase().ends_with(r"\cmd.exe"), "{shell}");
        assert!(Path::new(&shell).is_absolute());
        assert!(find(r"%SystemRoot%\System32").is_some());
        for nothing in [
            "",
            r"..\cmd.exe",
            "no-such-program-at-all",
            r"C:\no such\a.exe",
        ] {
            assert_eq!(find(nothing), None, "{nothing}");
        }
    }
}
