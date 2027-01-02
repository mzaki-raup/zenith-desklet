//! `ZenithDesklet.exe`: the one binary that wires the crates together
//! (DESIGN §3, §15).

// A release build is a GUI-subsystem program so Windows opens no console
// window behind the widgets; a debug build keeps its console for `cargo run`.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod backdrop;
mod cli;
mod code;
mod consoles;
#[cfg(debug_assertions)]
mod debug_elements;
#[cfg(debug_assertions)]
mod debug_fault;
#[cfg(debug_assertions)]
mod debug_providers;
#[cfg(debug_assertions)]
mod debug_test_host;
mod definition_widget;
mod dock;
mod feed;
mod folder;
mod host;
mod icon_packs;
mod location;
mod logs;
mod network;
mod place;
mod prayer;
mod providers;
mod reload;
mod safe_mode;
mod scripts;
mod self_test;
mod settings;
mod settings_pipe;
mod skins;
mod startup;
mod supervise;
mod update;
mod weather;

use std::process::ExitCode;

use cli::Mode;
use zenith_platform_win::{console, heartbeat, instance};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

fn main() -> ExitCode {
    let args = match cli::parse(std::env::args_os().skip(1)) {
        Ok(args) => args,
        Err(e) => {
            console::attach_parent_console();
            eprintln!("ZenithDesklet: {}\n\n{}", e.0, cli::HELP);
            return ExitCode::from(2);
        }
    };
    match args.mode {
        Mode::Version => {
            console::attach_parent_console();
            println!("Zenith Desklet {VERSION}");
            ExitCode::SUCCESS
        }
        Mode::Help => {
            console::attach_parent_console();
            print!("{}", cli::HELP);
            ExitCode::SUCCESS
        }
        Mode::SelfTest => {
            console::attach_parent_console();
            self_test::run(args.data_dir.as_deref())
        }
        Mode::Supervisor => {
            // The supervisor holds the mutex for the host it starts.
            let _instance = match claim_after(args.post_update) {
                Ok(Some(guard)) => guard,
                Ok(None) => return ExitCode::SUCCESS,
                Err(code) => return code,
            };
            match startup::start(args.data_dir.as_deref()) {
                Ok(started) => {
                    let code = supervise::run(
                        &started.data,
                        args.data_dir.as_deref(),
                        (args.autostart, args.post_update),
                        &started.log,
                    );
                    started.finish();
                    code
                }
                Err(message) => startup::refuse(&message),
            }
        }
        Mode::Host => {
            // A host the supervisor started runs under its mutex; one
            // started by hand claims it, or hands over to the copy running.
            let _instance = if std::env::var_os(heartbeat::PIPE_ENV).is_some() {
                None
            } else {
                match claim() {
                    Ok(Some(guard)) => Some(guard),
                    Ok(None) => return ExitCode::SUCCESS,
                    Err(code) => return code,
                }
            };
            match startup::start(args.data_dir.as_deref()) {
                Ok(started) => {
                    #[cfg(debug_assertions)]
                    if let Some(step) = debug_test_host::step() {
                        let code = debug_test_host::run(&step, args.safe_mode);
                        started.finish();
                        return code;
                    }
                    let launch = host::Launch {
                        autostart: args.autostart,
                        data_dir: args.data_dir.is_some().then(|| started.data.clone()),
                        safe_mode: args
                            .safe_mode
                            .then(|| safe_mode::SafeMode::new(&started.data)),
                    };
                    let code = host::run(&started.data, launch, &started.log);
                    started.finish();
                    code
                }
                Err(message) => startup::refuse(&message),
            }
        }
        // Never claims the widgets' mutex: it runs beside them.
        Mode::Settings => match startup::start(args.data_dir.as_deref()) {
            Ok(started) => {
                let code = settings::run(&started.data);
                started.finish();
                code
            }
            Err(message) => startup::refuse(&message),
        },
        #[cfg(debug_assertions)]
        Mode::DebugPanic => match startup::start(args.data_dir.as_deref()) {
            Ok(_started) => panic!("forced by --debug-panic to check the crash report"),
            Err(message) => startup::refuse(&message),
        },
    }
}

/// Claims the mutex as [`claim`] does. After an update the supervisor of
/// the version before still holds it for a moment: its exit is waited for,
/// for 15 s at most, before this copy would hand over to it.
fn claim_after(update: bool) -> Result<Option<instance::SingleInstance>, ExitCode> {
    if update {
        #[cfg(debug_assertions)]
        let name = debug_test_host::mutex_name();
        #[cfg(not(debug_assertions))]
        let name = instance::MUTEX_NAME.to_string();
        for _ in 0..150 {
            if let Ok(Some(guard)) = instance::SingleInstance::claim(&name) {
                return Ok(Some(guard));
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }
    claim()
}

/// Claims the single-instance mutex before logging starts, so a second copy
/// never writes to the first one's logs. `Ok(None)` when another copy has
/// it: that copy was told to open Settings.
fn claim() -> Result<Option<instance::SingleInstance>, ExitCode> {
    #[cfg(debug_assertions)]
    let name = debug_test_host::mutex_name();
    #[cfg(not(debug_assertions))]
    let name = instance::MUTEX_NAME.to_string();
    match instance::SingleInstance::claim(&name) {
        Ok(Some(guard)) => Ok(Some(guard)),
        Ok(None) => {
            instance::hand_over();
            Ok(None)
        }
        Err(e) => Err(startup::refuse(&format!(
            "can't check for a running copy: {e}"
        ))),
    }
}
