//! The host's widgets and tray (DESIGN §3): one clock fed by the bus and
//! the scheduler; the layout arrives later in M1.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::mpsc::{SyncSender, sync_channel};
use std::time::Duration;

use zenith_core::bus::Bus;
use zenith_core::config::{self, AppTheme, Appearance};
use zenith_core::fonts::UserFonts;
use zenith_core::provider::Provider;
use zenith_core::scheduler::Scheduler;
use zenith_providers::time::{self as time_provider, TimeProvider};

use zenith_platform_win::appearance::{self, MenuTheme};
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
    let config_file = data.join(config::CONFIG_FILE);
    let (appearance, user_fonts) = load_config(&config_file);
    let menu_theme = menu_theme(appearance.theme);
    if !appearance::set_menu_theme(menu_theme) {
        tracing::warn!(
            target: "render",
            "this Windows can't theme popup menus; the menus stay as Windows draws them"
        );
    }
    let (save_theme, saver) = theme_saver(config_file);
    // Lives until the loop ends: dropping it removes the icon.
    let tray = match Tray::new(ICON_RESOURCE, &record, menu_theme) {
        Ok(tray) => Some(tray),
        Err(e) => {
            // The widgets still work; the user is told in the log, and in
            // M0 the clock is closed with Stop-Process.
            tracing::error!(target: "error", "no tray icon: {e}");
            None
        }
    };
    let bus = Arc::new(Bus::new(Box::new(widget::notify_dirty)));
    let mut clock = ClockWidget::new(Arc::clone(&bus), appearance, &user_fonts);
    // The log line was written where the font was replaced; this is the
    // part the user sees (DESIGN §13.2).
    for notice in clock.take_font_notices() {
        let text = format!(
            "{} isn't installed on this PC. Using {} instead.",
            notice.wanted.name(),
            notice.using.name()
        );
        if !tray.as_ref().is_some_and(|tray| tray.notify(&text)) {
            tracing::warn!(target: "render", "the notice was not shown: {text}");
        }
    }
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
        if let WidgetEvent::Theme(theme) = &e {
            if let Some(tray) = &tray {
                tray.set_theme(*theme);
            }
            let theme = match theme {
                MenuTheme::Dark => AppTheme::Dark,
                MenuTheme::Light => AppTheme::Light,
                MenuTheme::System => AppTheme::System,
            };
            if save_theme.try_send(theme).is_err() {
                tracing::error!(
                    target: "error",
                    "the theme was not saved: earlier choices are still being written"
                );
            }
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
    let content: Box<dyn widget::WidgetContent> = Box::new(clock);
    #[cfg(debug_assertions)]
    let content = match crate::debug_elements::from_env(&bus, appearance, &user_fonts) {
        Some(elements) => Box::new(elements),
        None => content,
    };
    let ran = widget::run(content, options, events);
    // The loop dropped the sender with its events, so the saver writes
    // what is still queued and ends.
    if let Some(saver) = saver {
        let _ = saver.join();
    }
    match ran {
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

/// `[appearance]` and `[fonts]` from `config.toml`, or the defaults with
/// the reason logged.
fn load_config(config_file: &Path) -> (Appearance, UserFonts) {
    match config::load(config_file) {
        Ok(loaded) => {
            for warning in &loaded.warnings {
                tracing::warn!(target: "config", "{warning}");
            }
            (loaded.appearance, loaded.fonts)
        }
        Err(e) => {
            tracing::error!(target: "error", "{e}; using the default appearance and fonts");
            (Appearance::default(), UserFonts::default())
        }
    }
}

fn menu_theme(theme: AppTheme) -> MenuTheme {
    match theme {
        AppTheme::Dark => MenuTheme::Dark,
        AppTheme::Light => MenuTheme::Light,
        AppTheme::System => MenuTheme::System,
    }
}

/// A thread that writes each theme sent to it into `config_file`, so the
/// tray menu's click never waits for the disk. Session restore (FEAT-0026)
/// replaces it with the debounced saver.
fn theme_saver(
    config_file: PathBuf,
) -> (SyncSender<AppTheme>, Option<std::thread::JoinHandle<()>>) {
    let (tx, rx) = sync_channel::<AppTheme>(8);
    let saver = std::thread::Builder::new()
        .name("config-save".into())
        .spawn(move || {
            for theme in rx {
                match config::save_theme(&config_file, theme) {
                    Ok(()) => tracing::info!(
                        target: "config",
                        "saved [appearance] theme = \"{}\"",
                        theme.as_str()
                    ),
                    Err(e) => tracing::error!(target: "error", "the theme was not saved: {e}"),
                }
            }
        });
    match saver {
        Ok(handle) => (tx, Some(handle)),
        Err(e) => {
            // The receiver is gone with the closure, so every send fails
            // and is logged where it is made.
            tracing::error!(target: "error", "the config-save thread could not start: {e}");
            (tx, None)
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
