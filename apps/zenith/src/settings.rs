//! `--settings`: the settings window (docs/specs/settings-app.md). One per
//! data folder: a second one brings the first to the front and exits.

use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use zenith_core::config::{self, AppTheme};
use zenith_core::fonts::UserFonts;
use zenith_core::ipc;
use zenith_platform_win::ipc::{Pipe, session_id};
use zenith_platform_win::widget::PxRect;
use zenith_platform_win::{fonts, instance, wallpaper};
use zenith_settings::{Folder, Link, LogList, Options, WINDOW_TITLE};

pub fn run(data: &Path) -> ExitCode {
    let name = ipc::pipe_name(session_id(), data);
    let _only = match instance::SingleInstance::claim(&format!(r"Local\{name}")) {
        Ok(Some(guard)) => guard,
        Ok(None) => {
            let brought = instance::bring_to_front(WINDOW_TITLE);
            tracing::info!(target: "activity", "settings: open already; brought to the front: {brought}");
            return ExitCode::SUCCESS;
        }
        Err(e) => {
            tracing::error!(target: "error", "settings: can't check for an open window: {e}");
            return ExitCode::FAILURE;
        }
    };
    // Read only: the host owns config.toml. Its warnings are the host's
    // to log.
    let (theme, user_fonts) = match config::load(&data.join(config::CONFIG_FILE)) {
        Ok(loaded) => (loaded.appearance.theme, loaded.fonts),
        Err(e) => {
            tracing::warn!(target: "config", "settings: {e}; opening with the defaults until Zenith answers");
            (AppTheme::Dark, UserFonts::default())
        }
    };
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(e) => {
            tracing::error!(target: "error", "settings: Zenith's own path is unknown: {e}");
            return ExitCode::FAILURE;
        }
    };
    let crash = data.join("crash");
    let options = Options {
        list_crashes: {
            let crash = crash.clone();
            Arc::new(move || {
                zenith_log::list_reports(&crash)
                    .map(|reports| {
                        reports
                            .into_iter()
                            .map(|r| zenith_settings::Report {
                                name: r.name,
                                time: r.time,
                                what: r.what,
                            })
                            .collect()
                    })
                    .map_err(|e| e.to_string())
            })
        },
        open_crash: Box::new(move |report| open_crash(&crash, report)),
        logs_dir: data.join("logs"),
        export_logs: {
            let data = data.to_path_buf();
            Arc::new(move || export_logs(&data))
        },
        open_folder: {
            let data = data.to_path_buf();
            Box::new(move |folder| {
                let path = data.join(match folder {
                    Folder::Logs => "logs",
                    Folder::Exports => "exports",
                    Folder::IconPacks => crate::icon_packs::FOLDER,
                    Folder::Consoles => crate::consoles::FOLDER,
                });
                if matches!(folder, Folder::IconPacks | Folder::Consoles) {
                    // There is none until the user wants to fill it.
                    std::fs::create_dir_all(&path)
                        .map_err(|e| format!("The folder could not be made: {e}."))?;
                }
                zenith_platform_win::shell::open(&path).map_err(|e| {
                    tracing::warn!(target: "error", "settings: a folder did not open: {e}");
                    format!("The folder could not be opened: {e}.")
                })
            })
        },
        collections: {
            let data = data.to_path_buf();
            Box::new(move |file| {
                let file = match file {
                    Some(file) if zenith_skin::pack::is_console(file) => file.to_owned(),
                    Some(_) => return Err("That is not one of your collections.".into()),
                    None => crate::consoles::new_from_template(&data)
                        .map_err(|e| format!("The collection could not be written: {e}."))?,
                };
                let path = data.join(crate::consoles::FOLDER).join(&file);
                if !path.is_file() {
                    return Err("That file is gone.".into());
                }
                zenith_platform_win::shell::open_in_notepad(&path)
                    .map_err(|e| format!("Notepad did not open: {e}."))?;
                Ok(file)
            })
        },
        version: crate::VERSION.to_string(),
        theme,
        font: zenith_settings::settings_font(&user_fonts.settings, &fonts::family_files),
        font_id: user_fonts.settings.clone(),
        locate_fonts: Arc::new(fonts::family_files),
        list_fonts: Box::new(fonts::installed_families),
        connect: Box::new(move || {
            let pipe = Arc::new(Pipe::connect(&name)?);
            if !pipe.peer_runs(&exe) {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "the settings pipe is served by a program that isn't this Zenith",
                ));
            }
            Ok(Link {
                read: Box::new(End(Arc::clone(&pipe))),
                write: Box::new(End(pipe)),
            })
        }),
        raise: Box::new(|| {
            instance::bring_to_front(WINDOW_TITLE);
        }),
        close: Box::new(|| {
            instance::close_window(WINDOW_TITLE);
        }),
        pick_picture: Box::new(|answer| {
            zenith_platform_win::dialog::pick_picture(WINDOW_TITLE.to_string(), answer);
        }),
        pick_pack: Box::new(|answer| {
            zenith_platform_win::dialog::pick_pack(WINDOW_TITLE.to_string(), answer);
        }),
        pick_log: Box::new(|folder, answer| {
            zenith_platform_win::dialog::pick_log(WINDOW_TITLE.to_string(), folder, answer);
        }),
        pick_item: Box::new(|pick, answer| {
            use zenith_platform_win::dialog::{self, ItemFile};
            let what = match pick {
                zenith_settings::ItemPick::App => ItemFile::App,
                zenith_settings::ItemPick::File => ItemFile::File,
                zenith_settings::ItemPick::Folder => ItemFile::Folder,
            };
            dialog::pick_item(WINDOW_TITLE.to_string(), what, answer);
        }),
        dock_apps: zenith_settings::DockApps {
            list: Arc::new(|| {
                let apps = zenith_platform_win::apps::installed().map_err(|e| e.message())?;
                Ok(apps.into_iter().filter_map(crate::dock::offered).collect())
            }),
            find: Arc::new(|typed| {
                let path = zenith_platform_win::apps::find(typed)?;
                Some((crate::dock::kind_of_path(&path), path))
            }),
        },
        pick_text: Box::new(|folder, answer| {
            zenith_platform_win::dialog::pick_text(WINDOW_TITLE.to_string(), folder, answer);
        }),
        list_logs: Arc::new(|what| match what {
            LogList::Channels => {
                zenith_platform_win::eventlog::channels().map_err(|e| e.to_string())
            }
            LogList::Distros => crate::logs::distros(),
        }),
        skins_dir: data.join(crate::skins::SKINS_FOLDER),
        preview_backdrop: {
            let data = data.to_path_buf();
            Arc::new(move |works, picture, area| {
                // Only a picture inside `wallpapers/`, as the host keeps it.
                let picture = picture
                    .filter(|p| config::is_backdrop_picture(p))
                    .map(|p| data.join(p));
                works
                    .iter()
                    .map(|work| {
                        let rect = PxRect {
                            left: work.left,
                            top: work.top,
                            right: work.right,
                            bottom: work.bottom,
                        };
                        match wallpaper::behind(rect, picture.as_deref().map(|p| (p, area))) {
                            Ok(crop) => Some(shrink(crop.width, crop.height, &crop.rgba, PREVIEW)),
                            Err(e) => {
                                tracing::warn!(target: "render", "settings: the backdrop preview: {e}");
                                None
                            }
                        }
                    })
                    .collect()
            })
        },
    };
    tracing::info!(target: "activity", "settings: opened");
    match zenith_settings::run(options) {
        Ok(()) => {
            tracing::info!(target: "activity", "settings: closed");
            ExitCode::SUCCESS
        }
        Err(e) => {
            tracing::error!(target: "error", "settings: the window could not open: {e}");
            crate::startup::refuse(&format!("the settings window could not open: {e}"))
        }
    }
}

/// Export Logs: the redacted zip in `exports/`, named for now.
fn export_logs(data: &Path) -> Result<PathBuf, String> {
    let app = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
        .ok_or("Zenith's own folder is unknown")?;
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from);
    let now = zenith_log::LocalTime::new(
        std::time::SystemTime::now(),
        (crate::startup::offset_source())(),
    );
    let zip = zenith_log::export_logs(&zenith_log::ExportFrom {
        data,
        app: &app,
        home: home.as_deref(),
        stamp: &now.file_stamp(),
    })
    .map_err(|e| {
        tracing::error!(target: "error", "settings: the logs were not exported: {e}");
        e.to_string()
    })?;
    tracing::info!(target: "activity", "settings: logs exported to {}", zip.display());
    Ok(zip)
}

/// Opens the report named `report` in the crash folder with the program
/// Windows uses for it, or the folder itself for `None`. Only a plain
/// `.txt` file name is taken: nothing outside the crash folder is opened.
fn open_crash(crash: &Path, report: Option<&str>) -> Result<(), String> {
    let path = match report {
        None if !crash.is_dir() => {
            return Err("There is no crash folder yet: no crash has been recorded.".into());
        }
        None => crash.to_path_buf(),
        Some(name) if is_report_name(name) => crash.join(name),
        Some(name) => return Err(format!("\"{name}\" is not a crash report's name.")),
    };
    zenith_platform_win::shell::open(&path).map_err(|e| {
        tracing::warn!(target: "error", "settings: a crash report or its folder did not open: {e}");
        format!("It could not be opened: {e}.")
    })
}

/// A crash report's file name and nothing more: no folder, no drive, no
/// `..`, ending in `.txt`.
fn is_report_name(name: &str) -> bool {
    name.ends_with(".txt")
        && Path::new(name).file_name().and_then(|n| n.to_str()) == Some(name)
        && !name.contains([':', '/', '\\'])
}

/// The longest side of a monitor's backdrop in the Desktop page, in pixels:
/// the page draws a monitor a few hundred pixels wide.
const PREVIEW: u32 = 480;

/// `rgba` (`width` × `height`, four bytes a pixel) made smaller by a whole
/// factor until its longer side is at most `longest`, each pixel the
/// average of the block it stands for.
fn shrink(width: u32, height: u32, rgba: &[u8], longest: u32) -> (u32, u32, Vec<u8>) {
    let factor = width.max(height).div_ceil(longest.max(1)).max(1);
    let (w, h) = (width / factor, height / factor);
    if factor == 1 || w == 0 || h == 0 {
        return (width, height, rgba.to_vec());
    }
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let mut sum = [0u32; 4];
            for dy in 0..factor {
                for dx in 0..factor {
                    let i = (((y * factor + dy) * width + x * factor + dx) * 4) as usize;
                    for (s, v) in sum.iter_mut().zip(&rgba[i..i + 4]) {
                        *s += u32::from(*v);
                    }
                }
            }
            out.extend(sum.map(|s| (s / (factor * factor)) as u8));
        }
    }
    (w, h, out)
}

/// One direction of a connection; both share the pipe.
struct End(Arc<Pipe>);

impl Read for End {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        (&*self.0).read(buf)
    }
}

impl Write for End {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        (&*self.0).write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_plain_report_name_is_opened() {
        assert!(is_report_name("2026-12-20-183737.txt"));
        assert!(is_report_name("2026-12-19-200048-2.txt"));
        for bad in [
            r"..\config.toml",
            "../layout.toml",
            r"C:\Windows\notepad.exe",
            r"sub\report.txt",
            "sub/report.txt",
            "report.exe",
            "C:report.txt",
            "",
        ] {
            assert!(!is_report_name(bad), "{bad}");
        }
    }

    #[test]
    fn a_backdrop_is_shrunk_to_fit_and_averaged() {
        // 4 × 2: two white pixels then two black, twice.
        let row = [[255u8; 4], [255; 4], [0, 0, 0, 255], [0, 0, 0, 255]].concat();
        let rgba = [row.clone(), row].concat();
        let (w, h, out) = shrink(4, 2, &rgba, 2);
        assert_eq!((w, h), (2, 1));
        assert_eq!(out, [255, 255, 255, 255, 0, 0, 0, 255]);
        // Already small enough: kept as it is.
        let (w, h, out) = shrink(4, 2, &rgba, 480);
        assert_eq!((w, h, out.len()), (4, 2, 32));
        // 1920 × 1080 fits in 480 by a factor of 4.
        let big = vec![7u8; 1920 * 1080 * 4];
        let (w, h, _) = shrink(1920, 1080, &big, PREVIEW);
        assert_eq!((w, h), (480, 270));
    }
}
