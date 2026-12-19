//! `ZenithDesklet.exe`: the one binary that wires the crates together
//! (DESIGN §3, §15).

// A release build is a GUI-subsystem program so Windows opens no console
// window behind the widgets; a debug build keeps its console for `cargo run`.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cli;
#[cfg(debug_assertions)]
mod debug_elements;
#[cfg(debug_assertions)]
mod debug_fault;
#[cfg(debug_assertions)]
mod debug_providers;
mod definition_widget;
mod host;
mod providers;
mod self_test;
mod startup;

use std::process::ExitCode;

use cli::Mode;
use zenith_platform_win::{console, instance};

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
        Mode::Host => {
            // Claimed before logging starts, so a second copy never writes
            // to the first one's logs; held until the host returns.
            let _instance = match instance::SingleInstance::claim(instance::MUTEX_NAME) {
                Ok(Some(guard)) => guard,
                Ok(None) => {
                    instance::hand_over();
                    return ExitCode::SUCCESS;
                }
                Err(e) => return startup::refuse(&format!("can't check for a running copy: {e}")),
            };
            match startup::start(args.data_dir.as_deref()) {
                Ok(started) => {
                    let launch = host::Launch {
                        autostart: args.autostart,
                        data_dir: args.data_dir.is_some().then(|| started.data.clone()),
                    };
                    let code = host::run(&started.data, launch);
                    started.finish();
                    code
                }
                Err(message) => startup::refuse(&message),
            }
        }
        #[cfg(debug_assertions)]
        Mode::DebugPanic => match startup::start(args.data_dir.as_deref()) {
            Ok(_started) => panic!("forced by --debug-panic to check the crash report"),
            Err(message) => startup::refuse(&message),
        },
    }
}
