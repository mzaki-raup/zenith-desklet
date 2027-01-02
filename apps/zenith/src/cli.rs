//! The command line (DESIGN §3).

use std::ffi::OsString;
use std::path::PathBuf;

/// What the process was asked to be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mode {
    /// A plain run: starts the host and restarts it after a crash or hang
    /// (DESIGN §11.3).
    Supervisor,
    /// The widgets and the tray (`--host`).
    Host,
    /// The settings window (`--settings`).
    Settings,
    SelfTest,
    Version,
    Help,
    /// Debug builds only: start logging, then panic, to check the crash
    /// report.
    #[cfg(debug_assertions)]
    DebugPanic,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Args {
    pub mode: Mode,
    pub data_dir: Option<PathBuf>,
    /// Started by Windows at logon (DESIGN §11.1): wait the start delay
    /// first.
    pub autostart: bool,
    /// With `--host`: only the built-in widgets, and the question what to
    /// do (DESIGN §11.3).
    pub safe_mode: bool,
    /// Started by the supervisor of the version before, which has just put
    /// this exe in its place (docs/specs/updater.md §5).
    pub post_update: bool,
}

/// A command line that could not be understood. The message names the
/// argument.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageError(pub String);

pub const HELP: &str = "\
Zenith Desklet: desktop widgets for Windows.

Usage: ZenithDesklet.exe [options]

  (no options)        Start the widgets and the tray, and start them again
                      after a crash.
  --host              The widgets and the tray alone, without a supervisor
                      (for debugging).
  --safe-mode         With --host: only the built-in widgets, as after
                      repeated crashes.
  --settings          Open the settings window.
  --autostart         Started by Windows at logon: wait the start delay
                      first.
  --data-dir <path>   Keep all data in <path> instead of ZenithDeskletData
                      beside the exe.
  --self-test         Run the built-in checks without opening a window;
                      exit non-zero on any failure.
  --version           Print the version and exit.
  --help              Print this help and exit.
";

/// Parses the arguments after the program name.
pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Args, UsageError> {
    let mut mode: Option<Mode> = None;
    let mut data_dir = None;
    let mut autostart = false;
    let mut safe_mode = false;
    let mut post_update = false;
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let Some(text) = arg.to_str() else {
            return Err(UsageError(format!(
                "unknown argument {}",
                arg.to_string_lossy()
            )));
        };
        let next_mode = match text {
            "--host" => Mode::Host,
            "--settings" => Mode::Settings,
            "--self-test" => Mode::SelfTest,
            "--version" => Mode::Version,
            "--help" | "-h" | "/?" => Mode::Help,
            #[cfg(debug_assertions)]
            "--debug-panic" => Mode::DebugPanic,
            "--data-dir" => {
                let Some(dir) = args.next() else {
                    return Err(UsageError("--data-dir needs a folder after it".into()));
                };
                if data_dir.replace(PathBuf::from(dir)).is_some() {
                    return Err(UsageError("--data-dir is given twice".into()));
                }
                continue;
            }
            "--autostart" => {
                autostart = true;
                continue;
            }
            "--safe-mode" => {
                safe_mode = true;
                continue;
            }
            "--post-update" => {
                post_update = true;
                continue;
            }
            other => return Err(UsageError(format!("unknown argument {other}"))),
        };
        if let Some(previous) = &mode
            && *previous != next_mode
        {
            return Err(UsageError(format!(
                "{text} can't be combined with the other mode given"
            )));
        }
        mode = Some(next_mode);
    }
    let mode = mode.unwrap_or(Mode::Supervisor);
    if autostart && !matches!(mode, Mode::Supervisor | Mode::Host) {
        return Err(UsageError(
            "--autostart only goes with starting the widgets".into(),
        ));
    }
    if safe_mode && mode != Mode::Host {
        return Err(UsageError("--safe-mode only goes with --host".into()));
    }
    if post_update && mode != Mode::Supervisor {
        return Err(UsageError(
            "--post-update only goes with starting the widgets".into(),
        ));
    }
    Ok(Args {
        mode,
        data_dir,
        autostart,
        safe_mode,
        post_update,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_strs(args: &[&str]) -> Result<Args, UsageError> {
        parse(args.iter().map(OsString::from))
    }

    #[test]
    fn no_arguments_is_the_supervisor() {
        assert_eq!(
            parse_strs(&[]).unwrap(),
            Args {
                mode: Mode::Supervisor,
                data_dir: None,
                autostart: false,
                safe_mode: false,
                post_update: false,
            }
        );
    }

    #[test]
    fn post_update_only_goes_with_the_supervisor() {
        let args = parse_strs(&["--post-update", "--data-dir", r"E:\z"]).unwrap();
        assert_eq!((args.mode, args.post_update), (Mode::Supervisor, true));
        assert!(!parse_strs(&[]).unwrap().post_update);
        assert!(parse_strs(&["--host", "--post-update"]).is_err());
        assert!(parse_strs(&["--settings", "--post-update"]).is_err());
    }

    #[test]
    fn safe_mode_only_goes_with_the_host() {
        assert!(parse_strs(&["--host", "--safe-mode"]).unwrap().safe_mode);
        assert!(!parse_strs(&["--host"]).unwrap().safe_mode);
        assert!(parse_strs(&["--safe-mode"]).is_err());
        assert!(parse_strs(&["--settings", "--safe-mode"]).is_err());
    }

    #[test]
    fn autostart_starts_the_widgets_with_or_without_a_data_folder() {
        let args = parse_strs(&["--autostart", "--data-dir", r"E:\z"]).unwrap();
        assert_eq!((args.mode, args.autostart), (Mode::Supervisor, true));
        assert!(parse_strs(&["--host", "--autostart"]).unwrap().autostart);
        assert_eq!(args.data_dir, Some(PathBuf::from(r"E:\z")));
        assert!(parse_strs(&["--autostart", "--self-test"]).is_err());
    }

    #[test]
    fn data_dir_goes_with_any_mode() {
        let args = parse_strs(&["--self-test", "--data-dir", "tmp-data"]).unwrap();
        assert_eq!(args.mode, Mode::SelfTest);
        assert_eq!(args.data_dir, Some(PathBuf::from("tmp-data")));
        let args = parse_strs(&["--data-dir", "x", "--host"]).unwrap();
        assert_eq!(args.mode, Mode::Host);
    }

    #[test]
    fn an_unknown_flag_is_named() {
        let err = parse_strs(&["--self-tset"]).unwrap_err();
        assert_eq!(err.0, "unknown argument --self-tset");
    }

    #[test]
    fn data_dir_without_a_folder_is_an_error() {
        assert!(
            parse_strs(&["--data-dir"])
                .unwrap_err()
                .0
                .contains("--data-dir")
        );
    }

    #[test]
    fn two_modes_are_refused() {
        let err = parse_strs(&["--version", "--self-test"]).unwrap_err();
        assert!(err.0.contains("--self-test"), "{}", err.0);
    }

    #[test]
    fn settings_is_a_mode_of_its_own() {
        let args = parse_strs(&["--settings", "--data-dir", "tmp-data"]).unwrap();
        assert_eq!(args.mode, Mode::Settings);
        assert!(parse_strs(&["--settings", "--host"]).is_err());
        assert!(parse_strs(&["--settings", "--autostart"]).is_err());
    }

    #[test]
    fn data_dir_twice_is_refused() {
        assert!(parse_strs(&["--data-dir", "a", "--data-dir", "b"]).is_err());
    }
}
