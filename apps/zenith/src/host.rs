//! The host's widgets (DESIGN §3). In M0 that is one clock; the layout,
//! the tray and the scheduler arrive with FEAT-0009 and M1.

use std::process::ExitCode;

use zenith_platform_win::widget::{self, WidgetOptions, ZOrder};

use crate::clock_widget::ClockWidget;

/// Shows the clock until its menu's Exit.
pub fn run() -> ExitCode {
    let (x, y) = start_position();
    let options = WidgetOptions {
        x,
        y,
        z_order: ZOrder::OnDesktop,
        locked: false,
        click_through: false,
    };
    tracing::info!(target: "activity", "clock widget starting at ({x}, {y})");
    let events = Box::new(|e| tracing::info!(target: "activity", "clock widget: {e:?}"));
    match widget::run(Box::new(ClockWidget::new()), options, events) {
        Ok(()) => {
            tracing::info!(target: "activity", "clock widget closed from its menu");
            ExitCode::SUCCESS
        }
        Err(e) => {
            tracing::error!(target: "error", "clock widget failed: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Where the clock starts, in physical pixels. Positions are saved in
/// `layout.toml` from M1; a debug build can be told with `ZENITH_DEBUG_AT=x,y`
/// (to check that a widget off every monitor is brought back).
fn start_position() -> (i32, i32) {
    #[cfg(debug_assertions)]
    if let Some((x, y)) = std::env::var("ZENITH_DEBUG_AT")
        .ok()
        .and_then(|v| {
            v.split_once(',')
                .map(|(x, y)| (x.trim().parse(), y.trim().parse()))
        })
        .and_then(|(x, y)| Some((x.ok()?, y.ok()?)))
    {
        return (x, y);
    }
    (120, 120)
}
