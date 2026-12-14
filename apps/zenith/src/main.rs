//! `ZenithDesklet.exe`: the one binary that wires the crates together
//! (DESIGN §3, §15).

// A release build is a GUI-subsystem program so Windows opens no console
// window behind the widgets; a debug build keeps its console for `cargo run`.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cli;
mod self_test;
mod startup;

use std::process::ExitCode;

use cli::Mode;
use zenith_platform_win::console;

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
        Mode::Host => match startup::start(args.data_dir.as_deref()) {
            Ok(started) => {
                tracing::info!(target: "activity", "host running; no widgets yet");
                started.finish();
                ExitCode::SUCCESS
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
