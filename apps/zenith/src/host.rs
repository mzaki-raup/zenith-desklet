//! The host's widgets and tray (DESIGN §3): one clock fed by the bus and
//! the scheduler; the layout arrives later in M1.

use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use zenith_core::bus::Bus;
use zenith_core::provider::Provider;
use zenith_core::scheduler::Scheduler;
use zenith_providers::time::{self as time_provider, TimeProvider};

use zenith_platform_win::system;
use zenith_platform_win::tray::{self, Leftover, Tray};
use zenith_platform_win::widget::{self, WidgetEvent, WidgetOptions, ZOrder};

use crate::clock_widget::{CLOCK_ID, ClockWidget};

/// The app icon's resource id (`zenith.rc`).
const ICON_RESOURCE: u16 = 1;

/// Shows the clock and the tray icon until Exit in the tray menu.
pub fn run(data: &Path) -> ExitCode {
    system::set_per_monitor_dpi_aware();
    let record = data.join("session").join("tray.toml");
    match tray::remove_leftover(&record) {
        Leftover::None => {}
        Leftover::Removed => {
            tracing::info!(target: "activity", "removed the tray icon a previous run left behind")
        }
        Leftover::NotFound => {
            tracing::info!(target: "activity", "a previous run's tray icon was already gone")
        }
        Leftover::WindowAlive => tracing::info!(
            target: "activity",
            "a previous run's tray window handle is in use again; its icons were left alone"
        ),
    }
    // Lives until the loop ends: dropping it removes the icon.
    let tray = match Tray::new(ICON_RESOURCE, &record) {
        Ok(tray) => Some(tray),
        Err(e) => {
            // The widgets still work; the user is told in the log, and in
            // M0 the clock is closed with Stop-Process.
            tracing::error!(target: "error", "no tray icon: {e}");
            None
        }
    };
    let bus = Arc::new(Bus::new(Box::new(widget::notify_dirty)));
    let scheduler = match Scheduler::start(Arc::clone(&bus)) {
        Ok(s) => s,
        Err(e) => {
            tracing::error!(target: "error", "the scheduler could not start: {e}");
            return ExitCode::FAILURE;
        }
    };
    let (x, y) = start_position();
    let options = WidgetOptions {
        x,
        y,
        z_order: ZOrder::OnDesktop,
        locked: false,
        click_through: false,
    };
    tracing::info!(target: "activity", "clock widget starting at ({x}, {y})");
    let events = Box::new(move |e: WidgetEvent| {
        if let (WidgetEvent::Visible(shown), Some(tray)) = (&e, &tray) {
            tray.set_shown(*shown);
        }
        if let (WidgetEvent::Locked(locked), Some(tray)) = (&e, &tray) {
            tray.set_locked(*locked);
        }
        if let (WidgetEvent::HandedOver, Some(tray)) = (&e, &tray) {
            tray.set_shown(true);
        }
        match e {
            // The window can be notified now, so the first sample reaches it.
            WidgetEvent::Ready => {
                let provider: Box<dyn Provider> =
                    Box::new(TimeProvider::new(system::utc_offset_minutes));
                #[cfg(debug_assertions)]
                let provider = crate::debug_fault::wrap(provider);
                scheduler.subscribe(
                    CLOCK_ID,
                    time_provider::key(),
                    provider,
                    Duration::from_secs(1),
                    vec![(time_provider::NOW.into(), 0.0)],
                );
            }
            // A hidden clock stops the time provider; shown, it samples at once.
            WidgetEvent::Visible(shown) => scheduler.set_active(CLOCK_ID, shown),
            WidgetEvent::ClockChanged | WidgetEvent::Resumed => scheduler.replan(),
            _ => {}
        }
        tracing::info!(target: "activity", "clock widget: {e:?}");
    });
    match widget::run(Box::new(ClockWidget::new(bus)), options, events) {
        Ok(()) => {
            tracing::info!(target: "activity", "clock widget closed from the tray");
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
