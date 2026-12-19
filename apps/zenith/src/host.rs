//! The host's widgets and tray (DESIGN §3): the instances `layout.toml`
//! holds (DESIGN §4.5), or one of each built-in widget on a new desktop,
//! fed by the bus and the scheduler. What happens to a widget (a drag, its
//! menu) is written back to `layout.toml`.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use zenith_core::bus::{Bus, WidgetId};
use zenith_core::config::{self, AppTheme, Appearance};
use zenith_core::fonts::UserFonts;
use zenith_core::layout::{self, Placed};
use zenith_core::scheduler::Scheduler;
use zenith_core::snap::{Rect, SnapSettings};
use zenith_core::widget::{Instances, TypeId, resolve};
use zenith_providers::audio;
use zenith_render::{Action, Definition, Fonts, widgets};

use zenith_platform_win::appearance::{self, MenuTheme};
use zenith_platform_win::system;
use zenith_platform_win::tray::{self, Leftover, Tray};
use zenith_platform_win::widget::{
    self, App, AppEvent, PxRect, WidgetContent, WidgetEvent, WidgetKey, WidgetOptions, ZOrder,
};

use crate::definition_widget::DefinitionWidget;

/// The app icon's resource id (`zenith.rc`).
const ICON_RESOURCE: u16 = 1;

/// How little a value may move and still not be worth a redraw: a fifth
/// of a percent of a meter.
const EPSILON: f64 = 0.002;

/// Between widgets, and how tall a column of them may get, in DIPs, on a
/// desktop that has no `layout.toml` yet.
const GAP: f32 = 12.0;
const COLUMN: f32 = 640.0;

/// How far down and across from its original a duplicate appears, in DIPs.
const DUPLICATE_OFFSET: f32 = 24.0;

/// One widget on the desktop as the host tracks it.
struct Shown {
    /// What it is made of, for what a click or the wheel does on it.
    definition: Definition,
    /// Its `[[instance]]`, kept as the desktop has it now.
    placed: Placed,
    /// Shown now. Hide All hides without closing: `placed.visible` is
    /// what the next start does.
    visible: bool,
}

/// What the saver thread is asked to write.
enum Save {
    Theme(AppTheme),
    /// Whatever [`LayoutSaver::latest`] holds.
    Layout,
}

/// The layout on its way to `layout.toml`. Only the newest matters, so
/// however fast the changes come (Lock All is one per widget), the saver
/// writes the last and the menu never waits for the disk.
#[derive(Clone)]
struct LayoutSaver {
    latest: Arc<Mutex<Option<Vec<Placed>>>>,
    /// A `Save::Layout` is in the channel and not yet taken.
    queued: Arc<AtomicBool>,
    send: SyncSender<Save>,
}

impl LayoutSaver {
    fn save(&self, instances: Vec<Placed>) {
        *self.latest.lock().unwrap_or_else(|e| e.into_inner()) = Some(instances);
        if !self.queued.swap(true, Ordering::AcqRel) && self.send.try_send(Save::Layout).is_err() {
            self.queued.store(false, Ordering::Release);
            tracing::error!(
                target: "error",
                "the layout was not saved: earlier changes are still being written"
            );
        }
    }
}

/// What the windows report to (DESIGN §3): it puts the widgets on the
/// desktop, hands the bus's dirty marks to them, and keeps the scheduler,
/// the tray, `layout.toml` and the saved theme in step with what happens
/// to them.
struct HostApp {
    bus: Arc<Bus>,
    scheduler: Scheduler,
    tray: Option<Tray>,
    saver: LayoutSaver,
    /// One set of loaded fonts for every widget (DESIGN §13.2).
    fonts: Rc<RefCell<Fonts>>,
    appearance: Appearance,
    user_fonts: UserFonts,
    snap: SnapSettings,
    /// What the Volume widget asks; the `audio` provider does it.
    volume: audio::Control,
    instances: Instances,
    widgets: BTreeMap<WidgetKey, Shown>,
    /// What to put on the desktop once the windows can be made.
    start: Start,
    /// Instances `layout.toml` holds of types this build doesn't have:
    /// not shown, and written back as they were.
    unshown: Vec<Placed>,
    /// `layout.toml` could not be read, so it is not written either: a
    /// hand edit gone wrong is the user's to mend, not ours to replace.
    frozen: bool,
    /// Debug builds: something to show in place of the first widget, and
    /// whether it wants every provider's values.
    #[cfg(debug_assertions)]
    debug_first: Option<(Box<dyn WidgetContent>, bool)>,
}

/// What the desktop starts with.
enum Start {
    /// `layout.toml`'s instances.
    Saved(Vec<Placed>),
    /// No `layout.toml` yet (`save` it once made), or one that could not
    /// be read.
    New { save: bool },
    /// Started already.
    Done,
}

impl App for HostApp {
    fn started(&mut self) {
        match std::mem::replace(&mut self.start, Start::Done) {
            Start::Saved(instances) => {
                let monitors = work_areas();
                for placed in instances {
                    let at = layout::place(placed.monitor, placed.pos, &monitors);
                    let widget = self
                        .instances
                        .restore(placed.id.clone(), &placed.type_id)
                        .map(|instance| instance.widget);
                    // `load` never gives one id twice.
                    if let Some(widget) = widget {
                        self.add(placed, widget, at);
                    }
                }
            }
            Start::New { save } => {
                let types = new_desktop();
                let sizes: Vec<(f32, f32)> = types
                    .iter()
                    .map(|type_id| definition_of(type_id).map_or((0.0, 0.0), |d| d.size))
                    .collect();
                let positions = start_positions(&sizes, start_position(), system::system_dpi());
                for (type_id, at) in types.into_iter().zip(positions) {
                    let instance = self.instances.add(&type_id);
                    let placed = Placed::new(instance.id.clone(), type_id);
                    let widget = instance.widget;
                    self.add(placed, widget, at);
                }
                self.locate_all();
                if save {
                    self.save_layout();
                }
            }
            Start::Done => {}
        }
        // The log line was written where the font was replaced; this is
        // the part the user sees (DESIGN §13.2), once however many widgets
        // ask.
        let notices = self.fonts.borrow_mut().take_notices();
        for notice in notices {
            self.notify(&format!(
                "{} isn't installed on this PC. Using {} instead.",
                notice.wanted.name(),
                notice.using.name()
            ));
        }
        self.update_tray();
    }

    fn take_dirty(&mut self) -> Vec<WidgetKey> {
        self.bus.take_dirty().into_iter().map(|w| w.0).collect()
    }

    fn widget_event(&mut self, key: WidgetKey, event: WidgetEvent) {
        let Some(shown) = self.widgets.get_mut(&key) else {
            return;
        };
        let _span = tracing::info_span!("widget", widget = %shown.placed.id).entered();
        // The provider does it at its next sample, which the poke makes
        // now, and publishes the new volume with it.
        match event {
            WidgetEvent::Clicked => {
                if shown.definition.on_click == Some(Action::ToggleMute) {
                    tracing::info!(target: "activity", "mute switched by a click");
                    self.volume.toggle_mute();
                    self.scheduler.poke("audio");
                }
                return;
            }
            WidgetEvent::Scrolled(delta) => {
                if shown.definition.on_scroll == Some(Action::ChangeVolume) {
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
                // Hide All is for now and is not saved; being shown
                // again undoes a Close, which was.
                if !visible || shown.placed.visible {
                    self.update_tray();
                    return;
                }
                shown.placed.visible = true;
            }
            WidgetEvent::Closed => shown.placed.visible = false,
            WidgetEvent::Locked(locked) => shown.placed.locked = locked,
            WidgetEvent::ClickThrough(on) => shown.placed.click_through = on,
            WidgetEvent::ZOrder(z) => shown.placed.z_order = saved_z_order(z),
            WidgetEvent::Moved => locate(key, &mut shown.placed, &work_areas()),
            WidgetEvent::Duplicate => self.duplicate(key),
            WidgetEvent::Removed => {
                self.scheduler.unsubscribe(WidgetId(key));
                self.instances.remove(WidgetId(key));
                self.widgets.remove(&key);
            }
            _ => return,
        }
        self.update_tray();
        self.save_layout();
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
                if self.saver.send.try_send(Save::Theme(theme)).is_err() {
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

impl HostApp {
    /// Puts `placed` on the desktop at `at` (physical pixels) as the
    /// instance `widget`, and asks the scheduler for what it shows. An
    /// instance of a type this build doesn't have is kept for the file
    /// and not shown.
    fn add(&mut self, placed: Placed, widget: WidgetId, at: (i32, i32)) {
        let _span = tracing::info_span!("widget", widget = %placed.id).entered();
        let Some(definition) = definition_of(&placed.type_id) else {
            tracing::warn!(
                target: "config",
                "there is no widget type {}; {} is not shown and stays in {}",
                placed.type_id,
                placed.id,
                layout::LAYOUT_FILE
            );
            self.instances.remove(widget);
            self.unshown.push(placed);
            return;
        };
        let Some(instance) = self.instances.get_mut(widget) else {
            return;
        };
        instance.name.clone_from(&placed.name);
        instance.overrides.accent = placed.accent;
        instance.settings.clone_from(&placed.settings);
        let resolved = resolve(&definition.widget, instance);
        tracing::info!(
            target: "activity",
            "a {} named \"{}\" at ({}, {})",
            placed.type_id,
            resolved.label,
            at.0,
            at.1
        );
        let key = widget.0;
        #[allow(unused_mut, reason = "a debug build may show something else instead")]
        let mut content: Box<dyn WidgetContent> = Box::new(DefinitionWidget::new(
            definition.clone(),
            Arc::clone(&self.bus),
            Rc::clone(&self.fonts),
            self.appearance,
            &self.user_fonts,
            resolved.accent,
            self.snap,
        ));
        #[allow(unused_mut, reason = "a debug build may ask for every provider")]
        let mut every_provider = false;
        #[cfg(debug_assertions)]
        if let Some((debug, providers)) = self.debug_first.take() {
            content = debug;
            every_provider = providers;
        }
        let options = WidgetOptions {
            label: resolved.label,
            x: at.0,
            y: at.1,
            z_order: shown_z_order(placed.z_order),
            locked: placed.locked,
            click_through: placed.click_through,
            visible: placed.visible,
        };
        if let Err(e) = widget::add(key, content, options) {
            tracing::error!(target: "error", "the widget could not be shown: {e}");
            self.instances.remove(widget);
            // Still the user's: it stays in the file.
            self.unshown.push(placed);
            return;
        }
        // Two widgets asking for the same provider share one.
        let mut sources = crate::providers::system(&self.volume);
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
            self.scheduler.subscribe(
                widget,
                source.key,
                source.provider,
                wanted.interval,
                keys.iter()
                    .filter(|k| k.starts_with(&prefix))
                    .map(|k| (k.clone(), EPSILON))
                    .collect(),
            );
        }
        if every_provider {
            for source in sources {
                self.scheduler.subscribe(
                    widget,
                    source.key,
                    source.provider,
                    source.interval.min(Duration::from_secs(5)),
                    source.keys.into_iter().map(|k| (k, 0.0)).collect(),
                );
            }
        }
        if !placed.visible {
            self.scheduler.set_active(widget, false);
        }
        self.widgets.insert(
            key,
            Shown {
                definition,
                visible: placed.visible,
                placed,
            },
        );
    }

    /// A copy of the widget `key` a little down and across from it, with
    /// the same name, accent and settings, unlocked and ready to change.
    fn duplicate(&mut self, key: WidgetKey) {
        let (Some(original), Some(rect)) = (self.widgets.get(&key), widget::rect(key)) else {
            return;
        };
        let offset = (DUPLICATE_OFFSET * widget::dpi(key).unwrap_or(96) as f32 / 96.0) as i32;
        let instance = self.instances.add(&original.placed.type_id);
        let widget = instance.widget;
        let placed = Placed {
            id: instance.id.clone(),
            locked: false,
            click_through: false,
            visible: true,
            ..original.placed.clone()
        };
        self.add(placed, widget, (rect.left + offset, rect.top + offset));
        if let Some(copy) = self.widgets.get_mut(&widget.0) {
            locate(widget.0, &mut copy.placed, &work_areas());
        }
    }

    /// Reads every widget's place from where its window is.
    fn locate_all(&mut self) {
        let monitors = work_areas();
        for (key, shown) in &mut self.widgets {
            locate(*key, &mut shown.placed, &monitors);
        }
    }

    /// Sends the layout as it is now to the saver.
    fn save_layout(&mut self) {
        if self.frozen {
            tracing::debug!(
                target: "config",
                "{} is not written: it could not be read",
                layout::LAYOUT_FILE
            );
            return;
        }
        let mut instances: Vec<Placed> = self
            .widgets
            .iter()
            .map(|(key, shown)| Placed {
                size: size_in_dips(*key).or(shown.placed.size),
                ..shown.placed.clone()
            })
            .collect();
        instances.extend(self.unshown.iter().cloned());
        self.saver.save(instances);
    }

    /// Hide All while any is shown; Unlock All once all are locked
    /// (DESIGN §5.3).
    fn update_tray(&self) {
        if let Some(tray) = &self.tray {
            tray.set_shown(self.widgets.values().any(|w| w.visible));
            tray.set_locked(self.widgets.values().all(|w| w.placed.locked));
        }
    }

    /// Something the user has to see, as a notification from the tray
    /// icon.
    fn notify(&self, text: &str) {
        if !self.tray.as_ref().is_some_and(|tray| tray.notify(text)) {
            tracing::warn!(target: "render", "the notice was not shown: {text}");
        }
    }
}

/// The definition of the widget type `type_id`, if this build has it. Disk
/// Space is made for the volumes present now, so it starts at the size it
/// will have.
fn definition_of(type_id: &TypeId) -> Option<Definition> {
    let definition = widgets::built_in()
        .into_iter()
        .find(|definition| &definition.widget.id == type_id)?;
    Some(match definition.shape {
        Some(shape) if shape.key == zenith_providers::disks::LETTERS => {
            (shape.build)(&crate::providers::volume_letters())
        }
        _ => definition,
    })
}

/// What a desktop without a `layout.toml` shows: one of each built-in
/// widget, Battery only on a PC that has one. A debug build shows the
/// Battery widget anyway with `ZENITH_DEBUG_BATTERY=1`.
fn new_desktop() -> Vec<TypeId> {
    #[allow(unused_mut, reason = "a debug build can force it")]
    let mut battery = crate::providers::has_battery();
    #[cfg(debug_assertions)]
    if std::env::var_os("ZENITH_DEBUG_BATTERY").is_some() {
        battery = true;
        tracing::warn!(target: "render", "debug: showing the Battery widget whatever this PC has");
    }
    widgets::built_in()
        .into_iter()
        .map(|definition| definition.widget.id)
        .filter(|id| battery || id.name() != "battery")
        .collect()
}

/// Every monitor's work area, the primary first, as the layout counts
/// them.
fn work_areas() -> Vec<Rect> {
    widget::monitors().into_iter().map(rect).collect()
}

fn rect(r: PxRect) -> Rect {
    Rect {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    }
}

/// Sets `placed`'s monitor and position from where the widget `key` is.
fn locate(key: WidgetKey, placed: &mut Placed, monitors: &[Rect]) {
    if let Some(r) = widget::rect(key) {
        (placed.monitor, placed.pos) = layout::locate(rect(r), monitors);
    }
}

/// The widget's size as it is drawn now, in DIPs.
fn size_in_dips(key: WidgetKey) -> Option<(f32, f32)> {
    let r = widget::rect(key)?;
    let scale = widget::dpi(key)? as f32 / 96.0;
    let (w, h) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
    // A hidden widget has not been drawn: its window has no size yet.
    (w > 1.0 && h > 1.0).then(|| ((w / scale).round(), (h / scale).round()))
}

fn shown_z_order(z: layout::ZOrder) -> ZOrder {
    match z {
        layout::ZOrder::OnDesktop => ZOrder::OnDesktop,
        layout::ZOrder::Normal => ZOrder::Normal,
        layout::ZOrder::Topmost => ZOrder::Topmost,
    }
}

fn saved_z_order(z: ZOrder) -> layout::ZOrder {
    match z {
        ZOrder::OnDesktop => layout::ZOrder::OnDesktop,
        ZOrder::Normal => layout::ZOrder::Normal,
        ZOrder::Topmost => layout::ZOrder::Topmost,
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
    let layout_file = data.join(layout::LAYOUT_FILE);
    // What went wrong with a file, for the user to see once there is a
    // tray icon to say it.
    let mut notices = Vec::new();
    let loaded = load_config(&config_file, &mut notices);
    let (start, frozen) = load_layout(&layout_file, &mut notices);
    let appearance = loaded.appearance;
    let menu_theme = menu_theme(appearance.theme);
    if !appearance::set_menu_theme(menu_theme) {
        tracing::warn!(
            target: "render",
            "this Windows can't theme popup menus; the menus stay as Windows draws them"
        );
    }
    let (saver, saver_thread) = start_saver(config_file, layout_file);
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
        Ok(s) => s,
        Err(e) => {
            tracing::error!(target: "error", "the scheduler could not start: {e}");
            return ExitCode::FAILURE;
        }
    };
    let fonts = Rc::new(RefCell::new(Fonts::new(
        Box::new(zenith_platform_win::fonts::family_files),
        loaded.fonts.emoji,
    )));
    #[cfg(debug_assertions)]
    let debug_first: Option<(Box<dyn WidgetContent>, bool)> =
        match crate::debug_providers::from_env(&bus, appearance, &loaded.fonts) {
            Some(providers) => Some((Box::new(providers), true)),
            None => crate::debug_elements::from_env(&bus, appearance, &loaded.fonts)
                .map(|elements| (Box::new(elements) as Box<dyn WidgetContent>, false)),
        };
    let app = HostApp {
        bus,
        scheduler,
        tray,
        saver,
        fonts,
        appearance,
        user_fonts: loaded.fonts,
        snap: loaded.snap,
        volume: audio::Control::default(),
        instances: Instances::default(),
        widgets: BTreeMap::new(),
        start,
        unshown: Vec::new(),
        frozen,
        #[cfg(debug_assertions)]
        debug_first,
    };
    for notice in &notices {
        app.notify(notice);
    }
    if let Err(e) = widget::start(Box::new(app)) {
        tracing::error!(target: "error", "the widgets could not start: {e}");
        return ExitCode::FAILURE;
    }
    // The app puts the widgets on the desktop as the loop starts.
    widget::run();
    // The loop dropped the app, and with it the tray and the sender, so
    // the saver writes what is still queued and ends.
    if let Some(saver) = saver_thread {
        let _ = saver.join();
    }
    tracing::info!(target: "activity", "widgets closed from the tray");
    ExitCode::SUCCESS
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

/// `config.toml`, or every default if it can't be read: the reason is
/// logged and added to `notices` for the user to see.
fn load_config(config_file: &Path, notices: &mut Vec<String>) -> config::Loaded {
    match config::load(config_file) {
        Ok(loaded) => {
            for warning in &loaded.warnings {
                tracing::warn!(target: "config", "{warning}");
            }
            loaded
        }
        Err(e) => {
            tracing::error!(target: "error", "{e}; using the default settings");
            notices.push(format!("{e}. Zenith is using its default settings."));
            config::Loaded::default()
        }
    }
}

/// What the desktop starts with, and whether `layout.toml` is to be left
/// alone: its instances; a new desktop if there is no file; or, if the
/// file can't be read, a new desktop that is never written, with the
/// reason logged and added to `notices`.
fn load_layout(layout_file: &Path, notices: &mut Vec<String>) -> (Start, bool) {
    match layout::load(layout_file) {
        Ok(Some(loaded)) => {
            for warning in &loaded.warnings {
                tracing::warn!(target: "config", "{warning}");
            }
            (Start::Saved(loaded.instances), false)
        }
        Ok(None) => (Start::New { save: true }, false),
        Err(e) => {
            tracing::error!(
                target: "error",
                "{e}; showing the default widgets and leaving the file alone"
            );
            notices.push(format!(
                "{e}. Zenith is showing its default widgets and won't change the file until it is mended."
            ));
            (Start::New { save: false }, true)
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

/// A thread that writes what it is sent into `config.toml` and
/// `layout.toml`, so a menu click or a drag never waits for the disk.
/// Session restore (FEAT-0026) replaces it with the debounced saver.
fn start_saver(
    config_file: PathBuf,
    layout_file: PathBuf,
) -> (LayoutSaver, Option<std::thread::JoinHandle<()>>) {
    let (send, rx) = sync_channel::<Save>(8);
    let saver = LayoutSaver {
        latest: Arc::default(),
        queued: Arc::default(),
        send,
    };
    let (latest, queued) = (Arc::clone(&saver.latest), Arc::clone(&saver.queued));
    let thread = std::thread::Builder::new()
        .name("config-save".into())
        .spawn(move || {
            for save in rx {
                match save {
                    Save::Theme(theme) => match config::save_theme(&config_file, theme) {
                        Ok(()) => tracing::info!(
                            target: "config",
                            "saved [appearance] theme = \"{}\"",
                            theme.as_str()
                        ),
                        Err(e) => tracing::error!(target: "error", "the theme was not saved: {e}"),
                    },
                    Save::Layout => {
                        // Cleared first: a change made from here on asks
                        // again, and is not lost behind this write.
                        queued.store(false, Ordering::Release);
                        let instances = latest.lock().unwrap_or_else(|e| e.into_inner()).take();
                        let Some(instances) = instances else { continue };
                        match layout::save(&layout_file, &instances) {
                            Ok(()) => tracing::info!(
                                target: "config",
                                "saved {} with {} instance(s)",
                                layout::LAYOUT_FILE,
                                instances.len()
                            ),
                            Err(e) => {
                                tracing::error!(target: "error", "the layout was not saved: {e}");
                            }
                        }
                    }
                }
            }
        });
    match thread {
        Ok(handle) => (saver, Some(handle)),
        Err(e) => {
            // The receiver is gone with the closure, so every send fails
            // and is logged where it is made.
            tracing::error!(target: "error", "the config-save thread could not start: {e}");
            (saver, None)
        }
    }
}

/// Where the first widget of a new desktop starts, in physical pixels. A
/// debug build can be told with `ZENITH_DEBUG_AT=x,y` (to check that a
/// widget off every monitor is brought back).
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
