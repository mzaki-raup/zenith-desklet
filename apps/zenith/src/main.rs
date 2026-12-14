//! `ZenithDesklet.exe`: the one binary that wires the crates together
//! (DESIGN §3, §15).

// A release build is a GUI-subsystem program so Windows opens no console
// window behind the widgets; a debug build keeps its console for `cargo run`.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {}
