//! `--settings`: the settings window (docs/specs/settings-app.md). One per
//! data folder: a second one brings the first to the front and exits.

use std::io::{self, Read, Write};
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;

use zenith_core::config::{self, AppTheme};
use zenith_core::fonts::UserFonts;
use zenith_core::ipc;
use zenith_platform_win::ipc::{Pipe, session_id};
use zenith_platform_win::{fonts, instance};
use zenith_settings::{Link, Options, WINDOW_TITLE};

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
    let options = Options {
        version: crate::VERSION.to_string(),
        theme,
        font: zenith_settings::settings_font(&user_fonts.settings, &fonts::family_files),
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
