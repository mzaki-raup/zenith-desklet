//! The built-in data providers (DESIGN §7). Each publishes values to the bus
//! on the scheduler's timing; none knows which widgets show them. Windows
//! facts reach them as functions the host passes in, so this crate builds
//! and tests anywhere.

pub mod time;
