//! The host's widgets and tray (DESIGN §3): clock instances (DESIGN §4.5)
//! fed by the bus and the scheduler; the layout arrives later in M1.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{SyncSender, sync_channel};
use std::time::Duration;

use zenith_core::bus::{Bus, WidgetId};
use zenith_core::config::{self, AppTheme, Appearance};
use zenith_core::fonts::UserFonts;
use zenith_core::provider::Provider;
use zenith_core::scheduler::Scheduler;
use zenith_core::widget::{InstanceId, Instances, Settings, TypeId, WidgetType, resolve};
use zenith_providers::time::{self as time_provider, TimeProvider};

use zenith_platform_win::appearance::{self, MenuTheme};
use zenith_platform_win::system;
use zenith_platform_win::tray::{self, Leftover, Tray};
use zenith_platform_win::widget::{
    self, App, AppEvent, WidgetContent, WidgetEvent, WidgetKey, WidgetOptions, ZOrder,
};

use crate::clock_widget::ClockWidget;

/// The app icon's resource id (`zenith.rc`).
const ICON_RESOURCE: u16 = 1;

/// One widget as the host tracks it, for the tray's two labels.
struct Shown {
    id: InstanceId,
    visible: bool,
    locked: bool,
}

/// What the windows report to (DESIGN §3): it hands the bus's dirty marks
/// to the widgets and keeps the scheduler, the tray and the saved theme in
/// step with what happens to them.
struct HostApp {
    bus: Arc<Bus>,
    scheduler: Rc<Scheduler>,
    tray: Option<Tray>,
    save_theme: SyncSender<AppTheme>,
    widgets: BTreeMap<WidgetKey, Shown>,
}

impl App for HostApp {
    fn take_dirty(&mut self) -> Vec<WidgetKey> {
        self.bus.take_dirty().into_iter().map(|w| w.0).collect()
    }

    fn widget_event(&mut self, key: WidgetKey, event: WidgetEvent) {
        let Some(shown) = self.widgets.get_mut(&key) else {
            return;
        };
        let _span = tracing::info_span!("widget", widget = %shown.id).entered();
        tracing::info!(target: "activity", "{event:?}");
        match event {
            // A hidden widget stops asking for its data; shown, its
            // providers sample at once.
            WidgetEvent::Visible(visible) => {
                shown.visible = visible;
                self.scheduler.set_active(WidgetId(key), visible);
            }
            WidgetEvent::Locked(locked) => shown.locked = locked,
            _ => return,
        }
        if let Some(tray) = &self.tray {
            // Hide All while any is shown; Unlock All once all are locked
            // (DESIGN §5.3).
            tray.set_shown(self.widgets.values().any(|w| w.visible));
            tray.set_locked(self.widgets.values().all(|w| w.locked));
        }
    }

    fn app_event(&mut self, event: AppEvent) {
        tracing::info!(target: "activity", "{event:?}");
        match event {
            AppEvent::ClockChanged | AppEvent::Resumed => self.scheduler.replan(),
            AppEvent::PowerChanged => self.scheduler.poke(zenith_providers::battery::KIND),
            AppEvent::Theme(theme) => {
                if let Some(tray) = &self.tray {
                    tray.set_theme(theme);
                }
                let theme = match theme {
                    MenuTheme::Dark => AppTheme::Dark,
                    MenuTheme::Light => AppTheme::Light,
                    MenuTheme::System => AppTheme::System,
                };
                if self.save_theme.try_send(theme).is_err() {
                    tracing::error!(
                        target: "error",
                        "the theme was not saved: earlier choices are still being written"
                    );
                }
            }
            // Each widget reported being shown.
            AppEvent::HandedOver => {}
        }
    }
}

/// Shows the clocks and the tray icon until Exit in the tray menu.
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
    let scheduler = match Scheduler::start(Arc::clone(&bus)) {
        Ok(s) => Rc::new(s),
        Err(e) => {
            tracing::error!(target: "error", "the scheduler could not start: {e}");
            return ExitCode::FAILURE;
        }
    };
    // Until `layout.toml` (FEAT-0025) the desktop is one clock; the seven
    // built-in types arrive with FEAT-0024.
    let clock_type = WidgetType {
        id: TypeId::new("zenith-nova/clock"),
        title: "Clock".into(),
        defaults: Settings::new(),
    };
    let instances = clock_instances(&clock_type.id);
    let mut contents: Vec<(WidgetKey, Box<dyn WidgetContent>)> = Vec::new();
    let mut widgets = BTreeMap::new();
    // The log line was written where the font was replaced; this is the
    // part the user sees (DESIGN §13.2), once however many widgets ask.
    let mut notices = BTreeSet::new();
    for instance in instances.iter() {
        let resolved = resolve(&clock_type, instance);
        let _span = tracing::info_span!("widget", widget = %instance.id).entered();
        tracing::info!(
            target: "activity",
            "a {} named \"{}\"",
            instance.type_id,
            resolved.label
        );
        let mut clock =
            ClockWidget::new(Arc::clone(&bus), appearance, &user_fonts, resolved.accent);
        notices.extend(clock.take_font_notices().into_iter().map(|notice| {
            format!(
                "{} isn't installed on this PC. Using {} instead.",
                notice.wanted.name(),
                notice.using.name()
            )
        }));
        contents.push((instance.widget.0, Box::new(clock)));
        widgets.insert(
            instance.widget.0,
            Shown {
                id: instance.id.clone(),
                visible: true,
                locked: false,
            },
        );
    }
    for text in &notices {
        if !tray.as_ref().is_some_and(|tray| tray.notify(text)) {
            tracing::warn!(target: "render", "the notice was not shown: {text}");
        }
    }
    #[cfg(debug_assertions)]
    if let (Some(elements), Some(first)) = (
        crate::debug_elements::from_env(&bus, appearance, &user_fonts),
        contents.first_mut(),
    ) {
        first.1 = Box::new(elements);
    }
    #[cfg(debug_assertions)]
    let mut show_providers = false;
    #[cfg(debug_assertions)]
    if let (Some(providers), Some(first)) = (
        crate::debug_providers::from_env(&bus, appearance, &user_fonts),
        contents.first_mut(),
    ) {
        first.1 = Box::new(providers);
        show_providers = true;
    }
    let app = HostApp {
        bus: Arc::clone(&bus),
        scheduler: Rc::clone(&scheduler),
        tray,
        save_theme,
        widgets,
    };
    if let Err(e) = widget::start(Box::new(app)) {
        tracing::error!(target: "error", "the widgets could not start: {e}");
        return ExitCode::FAILURE;
    }
    let (x, y) = start_position();
    for (n, (key, content)) in contents.into_iter().enumerate() {
        let options = WidgetOptions {
            x,
            // One under the other until positions are saved (FEAT-0025).
            y: y + 120 * n as i32,
            z_order: ZOrder::OnDesktop,
            locked: false,
            click_through: false,
        };
        let id = instances.get(WidgetId(key)).map(|i| i.id.to_string());
        let _span = tracing::info_span!("widget", widget = id.as_deref().unwrap_or("?")).entered();
        if let Err(e) = widget::add(key, content, options) {
            tracing::error!(target: "error", "the widget could not be shown: {e}");
            continue;
        }
        tracing::info!(target: "activity", "starting at ({}, {})", options.x, options.y);
        // The control window exists, so the first sample reaches the
        // widget. Every clock asks for the same `time{}`: one provider.
        let provider: Box<dyn Provider> = Box::new(TimeProvider::new(system::utc_offset_minutes));
        #[cfg(debug_assertions)]
        let provider = crate::debug_fault::wrap(provider);
        scheduler.subscribe(
            WidgetId(key),
            time_provider::key(),
            provider,
            Duration::from_secs(1),
            vec![(time_provider::NOW.into(), 0.0)],
        );
        #[cfg(debug_assertions)]
        if show_providers && n == 0 {
            for source in crate::providers::system() {
                scheduler.subscribe(
                    WidgetId(key),
                    source.key,
                    source.provider,
                    source.interval.min(Duration::from_secs(5)),
                    source.keys.into_iter().map(|k| (k, 0.0)).collect(),
                );
            }
        }
    }
    widget::run();
    // The loop dropped the app, and with it the tray and the sender, so
    // the saver writes what is still queued and ends.
    if let Some(saver) = saver {
        let _ = saver.join();
    }
    tracing::info!(target: "activity", "widgets closed from the tray");
    ExitCode::SUCCESS
}

/// The clocks on the desktop: one. A debug build can ask for more with
/// `ZENITH_DEBUG_CLOCKS=n`, and give the last one an accent of its own
/// with `ZENITH_DEBUG_CLOCK_ACCENT=#rrggbb`, to check several instances
/// before `layout.toml` can hold them (FEAT-0025).
fn clock_instances(clock: &TypeId) -> Instances {
    let mut instances = Instances::default();
    let mut count = 1;
    #[cfg(debug_assertions)]
    if let Some(n) = std::env::var("ZENITH_DEBUG_CLOCKS")
        .ok()
        .and_then(|v| v.trim().parse::<u32>().ok())
    {
        count = n.clamp(1, 8);
        tracing::warn!(target: "render", "debug: showing {count} clocks");
    }
    for _ in 0..count {
        instances.add(clock);
    }
    #[cfg(debug_assertions)]
    if let Some(accent) = std::env::var("ZENITH_DEBUG_CLOCK_ACCENT")
        .ok()
        .and_then(|v| config::Rgb::parse(v.trim()))
    {
        let last = instances.add(clock);
        last.name = Some("Debug accent".into());
        last.overrides.accent = Some(accent);
        tracing::warn!(target: "render", "debug: one more clock with an accent of its own");
    }
    instances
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
