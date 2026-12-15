//! Zenith's engine core: values, providers, the data bus, the scheduler, and
//! the config and layout model (DESIGN §4). No Windows dependencies, so it
//! builds and tests anywhere.

pub mod clock;
pub mod data_dir;
pub mod snap;

pub use data_dir::{DATA_FOLDER_NAME, DataDir, DataDirError};
