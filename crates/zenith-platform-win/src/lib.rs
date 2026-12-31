//! Every piece of Windows-only code: widget windows, present paths,
//! backdrops, z-order, the tray, the single-instance mutex, the Start with
//! Windows value (DESIGN §5, §11.1).

mod app_bar;
pub mod app_windows;
pub mod appearance;
pub mod apps;
pub mod autostart;
pub mod carried;
mod clipboard;
mod composition;
pub mod console;
pub mod dialog;
pub mod doing;
pub mod eventlog;
pub mod fonts;
pub mod heartbeat;
pub mod icons;
pub mod image;
pub mod instance;
pub mod ipc;
pub mod location;
pub mod metrics;
pub mod process;
pub mod shell;
pub mod system;
pub mod tray;
pub mod wallpaper;
pub mod watch;
pub mod widget;
pub mod window_effect;
