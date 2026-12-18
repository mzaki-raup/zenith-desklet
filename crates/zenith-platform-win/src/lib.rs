//! Every piece of Windows-only code: widget windows, present paths,
//! backdrops, z-order, the tray, the single-instance mutex (DESIGN §5).

pub mod appearance;
pub mod console;
pub mod fonts;
pub mod image;
pub mod instance;
pub mod metrics;
pub mod system;
pub mod tray;
pub mod widget;
