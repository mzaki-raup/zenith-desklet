//! The host's widgets and tray (DESIGN §3): an instance of each built-in
//! widget (DESIGN §4.5, §7) fed by the bus and the scheduler; the layout
//! arrives later in M1.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{SyncSender, sync_channel};
use std::time::Duration;

use zenith_core::bus::{Bus, WidgetId};
use zenith_core::config::{self, AppTheme, Appearance};
use zenith_core::fonts::UserFonts;
use zenith_core::scheduler::Scheduler;
use zenith_core::widget::{InstanceId, Instances, resolve};
use zenith_providers::audio;
use zenith_render::{Action, Definition, Fonts, widgets};

use zenith_platform_win::appearance::{self, MenuTheme};
use zenith_platform_win::system;
use zenith_platform_win::tray::{self, Leftover, Tray};
use zenith_platform_win::widget::{
    self, App, AppEvent, WidgetContent, WidgetEvent, WidgetKey, WidgetOptions, ZOrder,
};

use crate::definition_widget::DefinitionWidget;

/// The app icon's resource id (`zenith.rc`).
const ICON_RESOURCE: u16 = 1;

/// How little a value may move and still not be worth a redraw: a fifth
/// of a percent of a meter.
const EPSILON: f64 = 0.002;

/// Between widgets, and how tall a column of them may get, in DIPs, until
/// positions are saved (FEAT-0025).
const GAP: f32 = 12.0;
const COLUMN: f32 = 640.0;

/// One widget as the host tracks it, for the tray's two labels and for
/// what a click or the wheel does on it.
struct Shown {
    id: InstanceId,
    visible: bool,
    locked: bool,
    on_click: Option<Action>,
    on_scroll: Option<Action>,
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
    /// What the Volume widget asks; the `audio` provider does it.
    volume: audio::Control,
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
        // The provider does it at its next sample, which the poke makes
        // now, and publishes the new volume with it.
        match event {
            WidgetEvent::Clicked => {
                if shown.on_click == Some(Action::ToggleMute) {
                    tracing::info!(target: "activity", "mute switched by a click");
                    self.volume.toggle_mute();
                    self.scheduler.poke("audio");
                }
                return;
            }
            WidgetEvent::Scrolled(delta) => {
                if shown.on_scroll == Some(Action::ChangeVolume) {
                    self.volume.scroll(delta);
                    self.scheduler.poke("audio");
                }
                return;
            }
            _ => {}
        }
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

/// Shows the widgets and the tray icon until Exit in the tray menu.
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
    // One set of loaded fonts for every widget (DESIGN §13.2).
    let fonts = Rc::new(RefCell::new(Fonts::new(
        Box::new(zenith_platform_win::fonts::family_files),
        user_fonts.emoji,
    )));
    let volume = audio::Control::default();
    let mut instances = Instances::default();
    let mut placed: Vec<(WidgetKey, Definition)> = Vec::new();
    let mut contents: Vec<Box<dyn WidgetContent>> = Vec::new();
    let mut widgets = BTreeMap::new();
    for (definition, name, accent) in desktop() {
        let instance = instances.add(&definition.widget.id);
        instance.name = name;
        instance.overrides.accent = accent;
        let instance = &*instance;
        let resolved = resolve(&definition.widget, instance);
        let _span = tracing::info_span!("widget", widget = %instance.id).entered();
        tracing::info!(
            target: "activity",
            "a {} named \"{}\"",
            instance.type_id,
            resolved.label
        );
        widgets.insert(
            instance.widget.0,
            Shown {
                id: instance.id.clone(),
                visible: true,
                locked: false,
                on_click: definition.on_click,
                on_scroll: definition.on_scroll,
            },
        );
        contents.push(Box::new(DefinitionWidget::new(
            definition.clone(),
            Arc::clone(&bus),
            Rc::clone(&fonts),
            appearance,
            &user_fonts,
            resolved.accent,
        )));
        placed.push((instance.widget.0, definition));
    }
    // The log line was written where the font was replaced; this is the
    // part the user sees (DESIGN §13.2), once however many widgets ask.
    for notice in fonts.borrow_mut().take_notices() {
        let text = format!(
            "{} isn't installed on this PC. Using {} instead.",
            notice.wanted.name(),
            notice.using.name()
        );
        if !tray.as_ref().is_some_and(|tray| tray.notify(&text)) {
            tracing::warn!(target: "render", "the notice was not shown: {text}");
        }
    }
    #[cfg(debug_assertions)]
    if let (Some(elements), Some(first)) = (
        crate::debug_elements::from_env(&bus, appearance, &user_fonts),
        contents.first_mut(),
    ) {
        *first = Box::new(elements);
    }
    #[cfg(debug_assertions)]
    let mut show_providers = false;
    #[cfg(debug_assertions)]
    if let (Some(providers), Some(first)) = (
        crate::debug_providers::from_env(&bus, appearance, &user_fonts),
        contents.first_mut(),
    ) {
        *first = Box::new(providers);
        show_providers = true;
    }
    let app = HostApp {
        bus: Arc::clone(&bus),
        scheduler: Rc::clone(&scheduler),
        tray,
        save_theme,
        widgets,
        volume: volume.clone(),
    };
    if let Err(e) = widget::start(Box::new(app)) {
        tracing::error!(target: "error", "the widgets could not start: {e}");
        return ExitCode::FAILURE;
    }
    let sizes: Vec<(f32, f32)> = placed.iter().map(|(_, d)| d.size).collect();
    let positions = start_positions(&sizes, start_position(), system::system_dpi());
    for (n, (((key, definition), content), (x, y))) in
        placed.into_iter().zip(contents).zip(positions).enumerate()
    {
        let options = WidgetOptions {
            x,
            y,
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
        // The control window exists, so the first samples reach the
        // widget. Two widgets asking for the same provider share one.
        let mut sources = crate::providers::system(&volume);
        let keys = definition.keys();
        for wanted in &definition.sources {
            let Some(at) = sources.iter().position(|s| &*s.key.kind == wanted.kind) else {
                tracing::error!(target: "error", "there is no {} provider", wanted.kind);
                continue;
            };
            let source = sources.swap_remove(at);
            let prefix = format!("{}.", wanted.kind);
            #[cfg(debug_assertions)]
            let source = crate::providers::Source {
                provider: crate::debug_fault::wrap(source.provider),
                ..source
            };
            scheduler.subscribe(
                WidgetId(key),
                source.key,
                source.provider,
                wanted.interval,
                keys.iter()
                    .filter(|k| k.starts_with(&prefix))
                    .map(|k| (k.clone(), EPSILON))
                    .collect(),
            );
        }
        #[cfg(debug_assertions)]
        if show_providers && n == 0 {
            for source in sources {
                scheduler.subscribe(
                    WidgetId(key),
                    source.key,
                    source.provider,
                    source.interval.min(Duration::from_secs(5)),
                    source.keys.into_iter().map(|k| (k, 0.0)).collect(),
                );
            }
        }
        #[cfg(not(debug_assertions))]
        let _ = n;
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

/// What a new desktop shows, each with the name and accent of its own if
/// it has them: the built-in widgets, Disk Space with the volumes present
/// now, and Battery only on a PC that has one. A debug build can
/// ask for `n` clocks in all with `ZENITH_DEBUG_CLOCKS=n`, for one more
/// with an accent of its own with `ZENITH_DEBUG_CLOCK_ACCENT=#rrggbb`, and
/// for the Battery widget on a PC without a battery with
/// `ZENITH_DEBUG_BATTERY=1`, until `layout.toml` holds instances
/// (FEAT-0025).
fn desktop() -> Vec<(Definition, Option<String>, Option<config::Rgb>)> {
    let mut battery = crate::providers::has_battery();
    #[cfg(debug_assertions)]
    if std::env::var_os("ZENITH_DEBUG_BATTERY").is_some() {
        battery = true;
        tracing::warn!(target: "render", "debug: showing the Battery widget whatever this PC has");
    }
    let volumes = crate::providers::volume_letters();
    let mut desktop: Vec<_> = widgets::built_in()
        .into_iter()
        .filter(|definition| battery || definition.widget.id.name() != "battery")
        .map(|definition| match definition.shape {
            Some(shape) if shape.key == zenith_providers::disks::LETTERS => (shape.build)(&volumes),
            _ => definition,
        })
        .map(|definition| (definition, None, None))
        .collect();
    #[cfg(debug_assertions)]
    if let Some(n) = std::env::var("ZENITH_DEBUG_CLOCKS")
        .ok()
        .and_then(|v| v.trim().parse::<u32>().ok())
    {
        let count = n.clamp(1, 8);
        tracing::warn!(target: "render", "debug: showing {count} clocks");
        desktop.extend((1..count).map(|_| (widgets::clock(), None, None)));
    }
    #[cfg(debug_assertions)]
    if let Some(accent) = std::env::var("ZENITH_DEBUG_CLOCK_ACCENT")
        .ok()
        .and_then(|v| config::Rgb::parse(v.trim()))
    {
        desktop.push((widgets::clock(), Some("Debug accent".into()), Some(accent)));
        tracing::warn!(target: "render", "debug: one more clock with an accent of its own");
    }
    desktop
}

/// Where each widget of `sizes` (DIPs) starts, in physical pixels: one
/// under another from `origin`, and on to a new column when the next would
/// make this one taller than [`COLUMN`].
fn start_positions(sizes: &[(f32, f32)], origin: (i32, i32), dpi: u32) -> Vec<(i32, i32)> {
    let scale = dpi as f32 / 96.0;
    let (mut x, mut y, mut widest) = (0.0_f32, 0.0_f32, 0.0_f32);
    sizes
        .iter()
        .map(|&(w, h)| {
            if y > 0.0 && y + h > COLUMN {
                x += widest + GAP;
                (y, widest) = (0.0, 0.0);
            }
            let at = (
                origin.0 + (x * scale).round() as i32,
                origin.1 + (y * scale).round() as i32,
            );
            y += h + GAP;
            widest = widest.max(w);
            at
        })
        .collect()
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

/// Where the first widget starts, in physical pixels. Positions are saved in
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widgets_start_one_under_another_and_then_in_a_new_column() {
        let sizes = [
            (272.0, 88.0),
            (272.0, 236.0),
            (240.0, 300.0),
            (320.0, 200.0),
        ];
        // 88 + 12 + 236 + 12 + 300 is 648: the third starts a column.
        assert_eq!(
            start_positions(&sizes, (100, 50), 96),
            [(100, 50), (100, 150), (384, 50), (384, 362)]
        );
        // At 150 % every distance is half as much again; the origin is
        // already in pixels.
        assert_eq!(
            start_positions(&sizes[..2], (100, 50), 144),
            [(100, 50), (100, 200)]
        );
        // One taller than a column still gets a place.
        assert_eq!(start_positions(&[(100.0, 900.0)], (0, 0), 96), [(0, 0)]);
    }
}
