//! The fonts installed in Windows, through DirectWrite's system font
//! collection, which includes fonts installed for the current user only
//! (DESIGN §13.2). Families go by their typographic name, the one a font
//! picker shows: `Segoe UI Variable` is one family, not the `Display`,
//! `Text` and `Small` that the older naming splits it into, and `Segoe UI`
//! includes its Light and Semibold. Both calls ask Windows' font cache and can take tens of
//! milliseconds the first time: [`installed_families`] belongs on a worker
//! thread, and [`family_files`] is called only for a font something uses.

use std::path::PathBuf;

use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_FAMILY_MODEL_TYPOGRAPHIC, DWRITE_FONT_SIMULATIONS_NONE,
    DWriteCreateFactory, IDWriteFactory, IDWriteFactory6, IDWriteFontCollection, IDWriteFontFile,
    IDWriteLocalFontFileLoader, IDWriteLocalizedStrings,
};
use windows::core::{BOOL, HSTRING, Interface, Result, w};

/// The files that hold the faces of the installed family `family`
/// (`Segoe UI` is a dozen files, a variable font one). Empty if the family
/// isn't installed or Windows doesn't answer.
pub fn family_files(family: &str) -> Vec<PathBuf> {
    files_of(family).unwrap_or_default()
}

/// Every installed family's name, sorted. Empty if Windows doesn't answer.
pub fn installed_families() -> Vec<String> {
    let mut names = family_names().unwrap_or_default();
    names.sort_unstable_by_key(|name| name.to_lowercase());
    names.dedup();
    names
}

/// Lists the installed families on a thread of its own, `font-list`, and
/// hands them to `done` there: a font picker never waits for Windows'
/// font cache.
pub fn list_installed_families(
    done: impl FnOnce(Vec<String>) + Send + 'static,
) -> std::io::Result<()> {
    std::thread::Builder::new()
        .name("font-list".into())
        .spawn(move || done(installed_families()))
        .map(drop)
}

/// The installed fonts by typographic family; by the older
/// weight-stretch-style families before Windows 10 1803, which has no
/// other.
fn collection() -> Result<IDWriteFontCollection> {
    // SAFETY: creates a factory and asks it for the system's fonts; the
    // out-pointer is a local that outlives the call.
    unsafe {
        let factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        if let Ok(newer) = factory.cast::<IDWriteFactory6>()
            && let Ok(typographic) =
                newer.GetSystemFontCollection(false, DWRITE_FONT_FAMILY_MODEL_TYPOGRAPHIC)
        {
            return typographic.cast();
        }
        let mut collection = None;
        factory.GetSystemFontCollection(&mut collection, false)?;
        collection.ok_or_else(windows::core::Error::empty)
    }
}

fn files_of(family: &str) -> Result<Vec<PathBuf>> {
    let collection = collection()?;
    let mut paths: Vec<PathBuf> = Vec::new();
    // SAFETY: every pointer handed to DirectWrite is a local that outlives
    // the call, and every buffer is as long as the length passed with it.
    unsafe {
        let (mut index, mut exists) = (0u32, BOOL(0));
        collection.FindFamilyName(&HSTRING::from(family), &mut index, &mut exists)?;
        if !exists.as_bool() {
            return Ok(paths);
        }
        let fonts = collection.GetFontFamily(index)?;
        for i in 0..fonts.GetFontCount() {
            let font = fonts.GetFont(i)?;
            // A bold or oblique that Windows makes up has no file of its own.
            if font.GetSimulations() != DWRITE_FONT_SIMULATIONS_NONE {
                continue;
            }
            let face = font.CreateFontFace()?;
            let mut count = 0u32;
            face.GetFiles(&mut count, None)?;
            let mut files: Vec<Option<IDWriteFontFile>> = vec![None; count as usize];
            face.GetFiles(&mut count, Some(files.as_mut_ptr()))?;
            for file in files.into_iter().flatten() {
                if let Some(path) = local_path(&file)
                    && !paths.contains(&path)
                {
                    paths.push(path);
                }
            }
        }
    }
    Ok(paths)
}

/// The path of a font file on a local disk; `None` for one that comes from
/// anywhere else (a font a program loaded from memory).
///
/// # Safety
/// `file` must be a live DirectWrite font file.
unsafe fn local_path(file: &IDWriteFontFile) -> Option<PathBuf> {
    // SAFETY: the key belongs to `file` and is valid while it lives; the
    // buffer is one longer than the length DirectWrite reported.
    unsafe {
        let mut key = std::ptr::null_mut();
        let mut key_size = 0u32;
        file.GetReferenceKey(&mut key, &mut key_size).ok()?;
        let loader: IDWriteLocalFontFileLoader = file.GetLoader().ok()?.cast().ok()?;
        let len = loader.GetFilePathLengthFromKey(key, key_size).ok()?;
        let mut path = vec![0u16; len as usize + 1];
        loader.GetFilePathFromKey(key, key_size, &mut path).ok()?;
        Some(PathBuf::from(String::from_utf16_lossy(
            &path[..len as usize],
        )))
    }
}

fn family_names() -> Result<Vec<String>> {
    let collection = collection()?;
    // SAFETY: as in `files_of`.
    unsafe {
        let count = collection.GetFontFamilyCount();
        let mut names = Vec::with_capacity(count as usize);
        for i in 0..count {
            let strings = collection.GetFontFamily(i)?.GetFamilyNames()?;
            if let Some(name) = english_or_first(&strings) {
                names.push(name);
            }
        }
        Ok(names)
    }
}

/// The family's English name, which is the one font ids use, or its first.
///
/// # Safety
/// `strings` must be a live DirectWrite string list.
unsafe fn english_or_first(strings: &IDWriteLocalizedStrings) -> Option<String> {
    // SAFETY: the buffer is one longer than the length DirectWrite reported.
    unsafe {
        let (mut index, mut exists) = (0u32, BOOL(0));
        let _ = strings.FindLocaleName(w!("en-us"), &mut index, &mut exists);
        if !exists.as_bool() {
            index = 0;
        }
        let len = strings.GetStringLength(index).ok()?;
        let mut name = vec![0u16; len as usize + 1];
        strings.GetString(index, &mut name).ok()?;
        Some(String::from_utf16_lossy(&name[..len as usize]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segoe_ui_is_installed_and_its_files_exist() {
        let files = family_files("Segoe UI");
        assert!(!files.is_empty());
        for file in &files {
            assert!(file.is_file(), "{}", file.display());
        }
        // Its faces are separate files, each named once.
        let mut unique = files.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), files.len());
    }

    #[test]
    fn a_variable_font_is_one_family_under_its_own_name() {
        // Windows 11 has it; Windows 10 doesn't, and then there is nothing
        // to check.
        let names = installed_families();
        if !names.iter().any(|n| n.starts_with("Segoe UI Variable")) {
            return;
        }
        assert!(names.iter().any(|n| n == "Segoe UI Variable"), "{names:?}");
        assert_eq!(family_files("Segoe UI Variable").len(), 1);
    }

    #[test]
    fn a_family_that_is_not_installed_has_no_files() {
        assert!(family_files("Zenith No Such Font 0019").is_empty());
        assert!(family_files("").is_empty());
    }

    #[test]
    fn the_list_is_made_on_its_own_thread() {
        let (tx, rx) = std::sync::mpsc::channel();
        list_installed_families(move |names| {
            let thread = std::thread::current().name().map(String::from);
            let _ = tx.send((thread, names.len()));
        })
        .unwrap();
        let (thread, count) = rx.recv_timeout(std::time::Duration::from_secs(30)).unwrap();
        assert_eq!(thread.as_deref(), Some("font-list"));
        assert!(count > 20);
    }

    #[test]
    fn the_installed_families_are_listed_by_name() {
        let names = installed_families();
        assert!(names.len() > 20, "{} families", names.len());
        assert!(names.iter().any(|n| n == "Segoe UI"));
        assert!(
            names
                .windows(2)
                .all(|w| w[0].to_lowercase() <= w[1].to_lowercase())
        );
    }
}
