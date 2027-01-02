//! Zenith's engine core: values, providers, the data bus, the scheduler, and
//! the config and layout model (DESIGN §4). No Windows dependencies, so it
//! builds and tests anywhere.

pub mod bus;
pub mod clock;
pub mod config;
pub mod data_dir;
pub mod entrance;
pub mod filler;
pub mod fonts;
pub mod format;
pub mod ipc;
pub mod layout;
pub mod loglevel;
pub mod migrate;
pub mod palette;
pub mod place;
pub mod provider;
pub mod scheduler;
pub mod session;
pub mod shape;
pub mod snap;
pub mod value;
pub mod wallpaper;
pub mod widget;

pub use data_dir::{DATA_FOLDER_NAME, DataDir, DataDirError};
