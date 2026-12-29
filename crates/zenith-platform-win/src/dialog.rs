//! Windows' Open dialog, for the settings window's Choose Picture…
//! (docs/specs/settings-app.md §4.3). It runs on a thread of its own, so
//! the window keeps drawing while it is open, and answers through a
//! callback.

use std::path::PathBuf;

use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_NODEREFERENCELINKS, FOS_PICKFOLDERS,
    FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
use windows::core::{HSTRING, w};

/// Opens the dialog over the window titled `owner`, filtered to the
/// pictures Zenith decodes, and calls `answer` with the file chosen, or
/// `None` if the user cancelled or the dialog could not open (logged).
pub fn pick_picture(owner: String, answer: impl FnOnce(Option<PathBuf>) + Send + 'static) {
    pick(owner, What::Picture, answer);
}

/// The same for an item on a dock, over no window.
pub fn pick_icon(answer: impl FnOnce(Option<PathBuf>) + Send + 'static) {
    pick(String::new(), What::Icon, answer);
}

/// The same for a pack to import (docs/specs/packs.md §3).
pub fn pick_pack(owner: String, answer: impl FnOnce(Option<PathBuf>) + Send + 'static) {
    pick(owner, What::Pack, answer);
}

/// The same for a log a Log Scroller is to follow, or a folder of them.
pub fn pick_log(
    owner: String,
    folder: bool,
    answer: impl FnOnce(Option<PathBuf>) + Send + 'static,
) {
    pick(owner, if folder { What::Folder } else { What::Log }, answer);
}

/// The same for a text a Code Scroller is to play, or a folder of them.
pub fn pick_text(
    owner: String,
    folder: bool,
    answer: impl FnOnce(Option<PathBuf>) + Send + 'static,
) {
    let what = if folder { What::Texts } else { What::Text };
    pick(owner, what, answer);
}

/// What is to go on a dock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemFile {
    App,
    File,
    Folder,
}

/// The same for something to put on a dock. A shortcut is chosen as itself,
/// so what it starts its app with comes along.
pub fn pick_item(
    owner: String,
    item: ItemFile,
    answer: impl FnOnce(Option<PathBuf>) + Send + 'static,
) {
    pick(owner, What::Item(item), answer);
}

/// What the dialog is to choose.
#[derive(Clone, Copy)]
enum What {
    Picture,
    Icon,
    Pack,
    Log,
    Folder,
    Text,
    Texts,
    Item(ItemFile),
}

fn pick(owner: String, what: What, answer: impl FnOnce(Option<PathBuf>) + Send + 'static) {
    let spawned = std::thread::Builder::new()
        .name("file-dialog".into())
        .spawn(move || answer(show(&owner, what)));
    if let Err(e) = spawned {
        tracing::error!(target: "error", "the file dialog's thread could not start: {e}");
    }
}

fn show(owner: &str, what: What) -> Option<PathBuf> {
    // SAFETY: COM in a single-threaded apartment on this thread, which the
    // dialog needs, left when done; the filter strings are 'static; the
    // path Windows returns is freed once, after it is copied.
    unsafe {
        if let Err(e) = CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok() {
            tracing::error!(target: "error", "the file dialog could not start COM: {e}");
            return None;
        }
        let chosen = (|| -> windows::core::Result<Option<PathBuf>> {
            let dialog: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            let (title, name, spec) = match what {
                What::Picture => (
                    w!("Choose a Picture"),
                    w!("Pictures (PNG, JPEG, BMP, GIF)"),
                    w!("*.png;*.jpg;*.jpeg;*.bmp;*.gif"),
                ),
                What::Icon => (
                    w!("Choose an Icon"),
                    w!("Pictures and Icons (PNG, JPEG, BMP, GIF, ICO, SVG)"),
                    w!("*.png;*.jpg;*.jpeg;*.bmp;*.gif;*.ico;*.svg"),
                ),
                What::Pack => (
                    w!("Choose a Pack"),
                    w!("Zenith Desklet Packs (*.zdpack)"),
                    w!("*.zdpack"),
                ),
                What::Log => (
                    w!("Choose a Log"),
                    w!("Logs (*.log, *.txt)"),
                    w!("*.log;*.txt"),
                ),
                What::Folder => (w!("Choose a Folder of Logs"), w!(""), w!("")),
                What::Text => (
                    w!("Choose a File to Play"),
                    w!("Text and Code"),
                    w!(
                        "*.txt;*.md;*.log;*.json;*.toml;*.yaml;*.yml;*.xml;*.html;*.css;*.js;*.ts;*.rs;*.c;*.h;*.cpp;*.hpp;*.cs;*.java;*.kt;*.go;*.py;*.ps1;*.sh;*.sql;*.ini"
                    ),
                ),
                What::Texts => (w!("Choose a Folder to Play"), w!(""), w!("")),
                What::Item(ItemFile::App) => (
                    w!("Choose an App"),
                    w!("Apps and Shortcuts (*.exe, *.lnk)"),
                    w!("*.exe;*.lnk"),
                ),
                What::Item(ItemFile::File) => (w!("Choose a File"), w!("All Files"), w!("*.*")),
                What::Item(ItemFile::Folder) => (w!("Choose a Folder"), w!(""), w!("")),
            };
            dialog.SetTitle(title)?;
            let kind = if matches!(
                what,
                What::Folder | What::Texts | What::Item(ItemFile::Folder)
            ) {
                FOS_PICKFOLDERS
            } else {
                dialog.SetFileTypes(&[
                    COMDLG_FILTERSPEC {
                        pszName: name,
                        pszSpec: spec,
                    },
                    COMDLG_FILTERSPEC {
                        pszName: w!("All Files"),
                        pszSpec: w!("*.*"),
                    },
                ])?;
                if matches!(what, What::Item(ItemFile::App)) {
                    FOS_FILEMUSTEXIST | FOS_NODEREFERENCELINKS
                } else {
                    FOS_FILEMUSTEXIST
                }
            };
            dialog.SetOptions(dialog.GetOptions()? | kind | FOS_FORCEFILESYSTEM)?;
            // No name would find a window that has none.
            let parent = (!owner.is_empty())
                .then(|| FindWindowW(None, &HSTRING::from(owner)).ok())
                .flatten();
            // Cancel is an error here; it is no choice, not a failure.
            if dialog.Show(parent).is_err() {
                return Ok(None);
            }
            let item = dialog.GetResult()?;
            let name = item.GetDisplayName(SIGDN_FILESYSPATH)?;
            let path = name.to_string().ok().map(PathBuf::from);
            CoTaskMemFree(Some(name.0 as *const _));
            Ok(path)
        })();
        CoUninitialize();
        chosen.unwrap_or_else(|e| {
            tracing::error!(target: "error", "the file dialog failed: {e}");
            None
        })
    }
}
