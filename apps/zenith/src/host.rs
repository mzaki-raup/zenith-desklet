//! The host's widgets and tray (DESIGN §3): the instances `layout.toml`
//! holds (DESIGN §4.5), or one of each built-in widget on a new desktop,
//! fed by the bus and the scheduler. What happens to a widget (a drag, its
//! menu) is written back to `layout.toml`.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, Sender, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use zenith_core::bus::{Bus, WidgetId};
use zenith_core::config::{
    self, AccentMode, AppTheme, Appearance, Backdrop, BackdropArea, Background, LogLevel, Logging,
    Motion, OPACITY, Recovery, Rgb, Startup,
};
use zenith_core::fonts::{FontId, InstanceFonts, Role, UserFonts};
use zenith_core::ipc::{self, AppearanceChange, InstanceInfo, Message, Snapshot, State};
use zenith_core::layout::{self, Placed};
use zenith_core::provider::{Provider, ProviderKey};
use zenith_core::scheduler::Scheduler;
use zenith_core::session::{self, Debounce};
use zenith_core::snap::{Rect, SnapSettings};
use zenith_core::value::{ImageRef, Key, Value};
use zenith_core::widget::{Instances, Setting, Settings, TypeId, resolve};
use zenith_providers::audio;
use zenith_render::hiding::AutoHide;
use zenith_render::window_effect::WindowEffect;
use zenith_render::{
    Action, Definition, Dock, Edge, FolderEntry, FolderView, Fonts, Larger, Number, Spread, Switch,
    Theme, Token,
};

use crate::code;
use crate::consoles::{self, Consoles};
use crate::dock;
use crate::feed;
use crate::folder::{self, FolderWindow, Has, LargerWindow};
use crate::network;
use crate::place;
use crate::prayer;
use crate::skins::{self, definition_of};
use crate::weather;

use zenith_platform_win::app_windows;
use zenith_platform_win::appearance::{self, MenuTheme};
use zenith_platform_win::autostart::{self, RunKey};
use zenith_platform_win::doing;
use zenith_platform_win::heartbeat;
use zenith_platform_win::instance;
use zenith_platform_win::system;
use zenith_platform_win::tray::{self, Leftover, Tray};
use zenith_platform_win::widget::{
    self, App, AppEvent, Change, PxRect, WidgetContent, WidgetEvent, WidgetKey, WidgetOptions,
    ZOrder,
};

use crate::backdrop::{self, Backdrops, DesktopPicture, Job, Source};
use crate::definition_widget::{self, DefinitionWidget, Shared, same_shape};
use crate::reload::Reload;
use crate::safe_mode::{self, SafeMode, Suspect};
use crate::settings_pipe::{Inbound, SettingsPipe};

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

/// A change to the layout is written once changes have stopped for
/// `SAVE_QUIET`, and no later than `SAVE_WITHIN` after the first: inside
/// the second DESIGN §11.2 allows, with room for the write itself.
const SAVE_QUIET: Duration = Duration::from_millis(400);
const SAVE_WITHIN: Duration = Duration::from_millis(900);
/// How often the values on show are written for the next start. A host
/// that is killed loses at most this much of a graph.
const VALUES_EVERY: Duration = Duration::from_secs(30);
/// How long the host stays up before its files count as good (§11.2).
const LAST_GOOD_AFTER: Duration = Duration::from_secs(5 * 60);
/// Values saved longer ago than this are still shown until fresh ones
/// arrive, but no graph carries on from them: a minute of history from
/// last night is not the last minute.
const CARRY_ON_WITHIN_MS: i64 = 2 * 60 * 1000;
/// How long the saver waits when nothing is due.
const SAVER_IDLE: Duration = Duration::from_secs(60);
/// The restart notice is shown at most this often (DESIGN §11.3).
const RESTART_NOTICE_EVERY_MS: i64 = 10 * 60 * 1000;

/// One widget on the desktop as the host tracks it.
struct Shown {
    /// What it is made of, for what a click or the wheel does on it.
    definition: Definition,
    /// Its `[[instance]]`, kept as the desktop has it now.
    placed: Placed,
    /// Shown now. Hide All hides without closing: `placed.visible` is
    /// what the next start does.
    visible: bool,
    /// What its panel is made of now; its content reads it.
    background: Rc<Cell<Background>>,
    /// How much of its solid panel shows, if it has its own; its content
    /// reads it.
    panel_opacity: Rc<Cell<Option<u8>>>,
    /// Its own entrance and easing; its content reads them.
    coming: Rc<Cell<definition_widget::Coming>>,
    /// Its own fonts as they are now; its content reads them.
    fonts: Shared<InstanceFonts>,
    /// Reads what it plays, if it is a Code Scroller.
    code: Rc<code::Feed>,
    /// Asks for what it plays, if it is a Console Runner.
    console: Rc<consoles::Feed>,
    /// What is on it, if it is a dock.
    dock: Rc<dock::Shared>,
}

impl Shown {
    /// What the supervisor is told the host is working on at this widget.
    fn about(&self) -> String {
        let (id, type_id) = (self.placed.id.to_string(), &self.placed.type_id);
        let title = &self.definition.widget.title;
        Suspect::note(
            &id,
            type_id.as_str(),
            self.placed.name.as_ref().unwrap_or(title),
        )
    }

    /// Notes in its settings where it is in the text it plays, when it is
    /// to go on there; whether that is another place than was noted.
    fn note_place(&mut self) -> bool {
        let settings = &mut self.placed.settings;
        if settings.get("start") != Some(&Setting::Text("resume".into())) {
            return false;
        }
        let Some(place) = self.code.place() else {
            return false;
        };
        settings.insert("place".to_owned(), place.clone()) != Some(place)
    }
}

/// What the saver thread is asked to write.
enum Save {
    Theme(AppTheme),
    Animations(bool, Motion),
    StartWithWindows(bool),
    /// Whatever [`LayoutSaver::latest`] holds.
    Layout,
    /// Whatever [`LayoutSaver::appearance`] holds.
    Appearance,
    /// `[appearance] backdrop_picture`, just copied in.
    BackdropPicture(String),
    /// The skin's fonts, as they are now.
    Fonts(UserFonts),
    /// The app's part of `[fonts]`: the Settings font and whether the
    /// user's fonts win over a skin's.
    AppFonts(UserFonts),
    /// `[startup]` but for Start with Windows, as the page left it.
    Startup(Startup),
    /// `[recovery]`, as the page left it.
    Recovery(Recovery),
    /// `[privacy]`, as the page left it.
    Privacy(config::Privacy),
    /// `[update]`, as the page left it.
    Update(config::Update),
    /// `[logging.categories]`: one category's level.
    LogLevel(String, LogLevel),
    /// An action on the Skins page, after whatever is still to be saved.
    Skin(ipc::SkinAsk),
    /// `approvals.toml`, as it is now.
    Approvals(zenith_skin::approvals::Approvals),
    /// An export or an import, after whatever is still to be saved: on
    /// this thread, so no save runs while a pack is moved in.
    Pack(ipc::PackAsk),
}

/// What the saver tells the UI thread about the skins.
enum SkinNews {
    /// The user's own copy of a read-only skin was made at the first
    /// change, and is current. `of` is the name of the one copied.
    Copied {
        id: String,
        name: String,
        of: String,
    },
    /// What came of an export or an import, for the page.
    Pack {
        ok: bool,
        exported: bool,
        text: String,
        notes: Vec<String>,
    },
    /// The skins with these ids are about to be replaced by a pack's:
    /// nothing the old ones were allowed is the new ones'.
    Replaced(Vec<String>),
    /// Another skin is current.
    Switched(Box<Switched>),
    /// What was asked could not be done, for the Skins page to say.
    Refused(String),
}

/// A skin made current, read by the saver.
struct Switched {
    id: String,
    /// Its look; the app's part of this is not used.
    look: config::Loaded,
    layout: NewLayout,
}

/// What the desktop holds after a switch.
enum NewLayout {
    /// The widgets as they are (Keep My Layout).
    Keep,
    /// The skin's own.
    Saved(Vec<Placed>),
    /// The starting widgets: a skin with no layout yet (`save` it once
    /// made), or the built-in skin.
    New { save: bool },
}

/// The layout on its way to `layout.toml`. Only the newest matters, so
/// however fast the changes come (Lock All is one per widget), the saver
/// writes the last, once they stop, and the menu never waits for the
/// disk.
#[derive(Clone)]
struct LayoutSaver {
    latest: Arc<Mutex<Option<Vec<Placed>>>>,
    /// A `Save::Layout` is in the channel and not yet taken.
    queued: Arc<AtomicBool>,
    /// `[appearance]` as the Appearance page left it: a slider dragged
    /// sends many, and only the newest is written.
    appearance: Arc<Mutex<Option<Appearance>>>,
    /// A `Save::Appearance` is in the channel and not yet taken.
    appearance_queued: Arc<AtomicBool>,
    /// What the saver did with the skins, until the UI thread takes it.
    news: Arc<Mutex<Vec<SkinNews>>>,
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

    fn save_appearance(&self, appearance: Appearance) {
        *self.appearance.lock().unwrap_or_else(|e| e.into_inner()) = Some(appearance);
        if !self.appearance_queued.swap(true, Ordering::AcqRel)
            && self.send.try_send(Save::Appearance).is_err()
        {
            self.appearance_queued.store(false, Ordering::Release);
            tracing::error!(
                target: "error",
                "the appearance was not saved: earlier changes are still being written"
            );
        }
    }
}

/// How the host was started.
pub struct Launch {
    /// By Windows at logon (`--autostart`).
    pub autostart: bool,
    /// The data folder, when `--data-dir` named it.
    pub data_dir: Option<PathBuf>,
    /// After a crash loop (`--safe-mode`).
    pub safe_mode: Option<SafeMode>,
}

/// What the user sees when Task Manager has Zenith turned off.
const DISABLED_BY_WINDOWS: &str = "Start with Windows is on, but Zenith is turned off in Windows' startup apps (Task Manager, Startup apps). Zenith won't turn it back on itself.";

/// Start with Windows as the host keeps it (DESIGN §11.1).
struct StartWithWindows {
    on: bool,
    disabled_by_windows: bool,
    /// This exe; `None` if Windows wouldn't say, and then nothing is
    /// written.
    exe: Option<PathBuf>,
    /// `--data-dir`, named in the command so the copy Windows starts reads
    /// the same settings.
    data_dir: Option<PathBuf>,
}

impl StartWithWindows {
    /// Brings the `Run` value in line with the option `on` from
    /// `config.toml`: written if missing or the exe has moved, deleted if
    /// the option is off and it still starts this exe. With `None` (the
    /// file could not be read as it is, so the option is not known) the
    /// value is only read: a broken file never turns Start with Windows
    /// off. What went wrong is logged and added to `notices`.
    fn start(on: Option<bool>, data_dir: Option<PathBuf>, notices: &mut Vec<String>) -> Self {
        let exe = std::env::current_exe()
            .inspect_err(|e| tracing::error!(target: "error", "ZenithDesklet.exe's own path is unknown: {e}"))
            .ok();
        let mut this = Self {
            on: false,
            disabled_by_windows: false,
            exe,
            data_dir,
        };
        let result = match on {
            Some(on) => this.apply(on),
            None => this.read().map(|()| autostart::Fix::Nothing),
        };
        match result {
            Ok(autostart::Fix::Write) => tracing::info!(
                target: "activity",
                "Start with Windows: the Run value now starts this copy"
            ),
            Ok(autostart::Fix::Delete) => tracing::info!(
                target: "activity",
                "Start with Windows is off: the Run value left behind was deleted"
            ),
            Ok(autostart::Fix::Nothing) => {}
            Err(e) => {
                tracing::error!(target: "error", "{e}");
                notices.push(format!("Start with Windows couldn't be set up: {e}."));
            }
        }
        if this.on && this.disabled_by_windows {
            tracing::warn!(target: "activity", "Start with Windows is on, but turned off in Task Manager");
            notices.push(DISABLED_BY_WINDOWS.into());
        }
        this
    }

    /// Reads how the `Run` value stands, changing nothing.
    fn read(&mut self) -> Result<(), String> {
        let exe = self
            .exe
            .as_deref()
            .ok_or("ZenithDesklet.exe's own path is unknown")?;
        let status = autostart::status(&RunKey::current_user(), exe).map_err(|e| e.to_string())?;
        self.on = status.on;
        self.disabled_by_windows = status.disabled_by_windows;
        Ok(())
    }

    /// Makes the `Run` value match `on`. The option is what the registry
    /// now holds: unchanged if it could not be written.
    fn apply(&mut self, on: bool) -> Result<autostart::Fix, String> {
        let exe = self
            .exe
            .as_deref()
            .ok_or("ZenithDesklet.exe's own path is unknown")?;
        let (status, fix) =
            autostart::sync(&RunKey::current_user(), on, exe, self.data_dir.as_deref())
                .map_err(|e| e.to_string())?;
        self.on = status.on;
        self.disabled_by_windows = status.disabled_by_windows;
        Ok(fix)
    }
}

/// Turns Start with Windows `on` or off, from the tray or the Startup &
/// Recovery page alike: the `Run` value written or deleted first, and the
/// option sent to be saved only if that worked (DESIGN §11.1). A refusal
/// comes back as the sentence the user is shown, and nothing is saved.
fn switch_start_with_windows(
    start: &mut StartWithWindows,
    on: bool,
    save: &SyncSender<Save>,
) -> Result<(), String> {
    let word = if on { "on" } else { "off" };
    match start.apply(on) {
        Ok(_) => {
            tracing::info!(target: "activity", "Start with Windows turned {word}");
            if save.try_send(Save::StartWithWindows(on)).is_err() {
                tracing::error!(
                    target: "error",
                    "Start with Windows was not saved: earlier changes are still being written"
                );
            }
            Ok(())
        }
        Err(e) => {
            tracing::error!(target: "error", "Start with Windows was not turned {word}: {e}");
            Err(format!(
                "Start with Windows couldn't be turned {word}: {e}."
            ))
        }
    }
}

/// A folder of a dock, or the windows of an app on it, shown in a window of
/// its own.
struct OpenFolder {
    window: WidgetKey,
    /// The dock it is on, and which it is.
    dock: WidgetKey,
    item: dock::Item,
    has: Has,
    /// Its entries, with the pictures left out.
    entries: Vec<FolderEntry>,
    theme: Theme,
    larger: LargerPreview,
}

/// The larger preview beside such a window.
#[derive(Default)]
struct LargerPreview {
    /// What is sent here is made, once something was wanted.
    ask: Option<Sender<usize>>,
    /// What the pointer rests on, and where.
    wanted: Option<(usize, (i32, i32))>,
    window: Option<WidgetKey>,
}

/// The keys of folder windows, far from those of widgets.
const FOLDER_WINDOWS: WidgetKey = 1 << 48;

/// The work area of the monitor numbered `n`, or of the first one.
fn work_area(n: usize) -> Option<PxRect> {
    let monitors = widget::monitor_info();
    Some(monitors.get(n).or(monitors.first())?.work)
}

/// What the windows report to (DESIGN §3): it puts the widgets on the
/// desktop, hands the bus's dirty marks to them, and keeps the scheduler,
/// the tray, `layout.toml` and the saved theme in step with what happens
/// to them.
struct HostApp {
    bus: Arc<Bus>,
    /// Only the built-in widgets are shown, and nothing is saved.
    safe_mode: Option<SafeMode>,
    scheduler: Scheduler,
    tray: Option<Tray>,
    saver: LayoutSaver,
    /// One set of loaded fonts for every widget (DESIGN §13.2).
    fonts: Rc<RefCell<Fonts>>,
    appearance: Appearance,
    /// `appearance`, as every widget reads it when it draws.
    global: Rc<Cell<Appearance>>,
    /// How many widgets have come in at this start; none counts after it.
    arriving: Option<usize>,
    user_fonts: UserFonts,
    /// `user_fonts`, as every widget reads it when it draws.
    shared_fonts: Shared<UserFonts>,
    snap: SnapSettings,
    /// `[startup]` and `[recovery]` as the Startup & Recovery page shows
    /// and changes them. They are read where they act: the start delay,
    /// the session and its values when Zenith starts, `[recovery]` by the
    /// supervisor when it does.
    startup: Startup,
    recovery: Recovery,
    /// The running log, and `[logging]` as the Logs page changes it.
    log: zenith_log::LogHandle,
    logging: Logging,
    /// Everything asked of the internet goes through it; `[privacy]
    /// allow_network` switches it (docs/specs/network.md).
    net: Arc<zenith_providers::net::Net>,
    /// *Look Up My Public IP Address*, as the provider that asks reads it.
    public_ip: Arc<std::sync::atomic::AtomicBool>,
    /// Every feed asked since the start, so one address is asked once
    /// whatever widgets show it.
    feeds: Arc<zenith_providers::feed::Feeds>,
    /// `[privacy]` as the Data & Privacy page changes it.
    privacy: config::Privacy,
    /// Where the PC is, and the search for a place
    /// (docs/specs/location.md).
    location: crate::location::Location,
    updater: crate::update::Updater,
    start_with_windows: StartWithWindows,
    /// `session/state.toml`.
    state_file: PathBuf,
    /// What the Volume widget asks; the `audio` provider does it.
    volume: audio::Control,
    /// The settings window's pipe, and the window when it is open.
    settings: SettingsPipe,
    /// Makes the acrylic, Mica and picture panels.
    backdrops: Backdrops,
    /// What the Log Scrollers follow; and one of their sources is doing
    /// something else than the settings window was told.
    logs: Option<crate::logs::Feeds>,
    logs_changed: Arc<AtomicBool>,
    /// Fetches the docks' icons, and has what their threads say.
    docks: dock::Docks,
    /// A setting of a dock that its place goes by was changed.
    docks_moved: bool,
    /// The folder of a dock that is open, and the window the next one gets.
    folder: Option<OpenFolder>,
    next_folder: WidgetKey,
    /// The files the user just let Open File open.
    opened: Arc<Mutex<Vec<String>>>,
    /// The layout as it was last saved, to add the places to at the end.
    last_saved: Option<Vec<Placed>>,
    /// The data folder.
    data: PathBuf,
    /// The backdrop picture (relative to `data`), why the last one chosen
    /// was refused, and the answer of a copy under way.
    backdrop_picture: Option<String>,
    backdrop_note: Option<String>,
    imported: Arc<Mutex<Option<Result<String, String>>>>,
    /// The desktop backdrop being made, and the number of the latest ask:
    /// an older answer is dropped.
    desktop: Arc<Mutex<Option<(u64, DesktopPicture)>>>,
    desktop_asked: u64,
    /// The latest ask is being made.
    desktop_pending: bool,
    /// The window's Desktop page wants the widgets' snapshots.
    subscribed: bool,
    /// The widget whose Edit in Settings started a window that has not
    /// said Hello yet.
    edit_pending: Option<String>,
    instances: Instances,
    widgets: BTreeMap<WidgetKey, Shown>,
    /// What to put on the desktop once the windows can be made.
    start: Start,
    /// Instances `layout.toml` holds of types this build doesn't have:
    /// not shown, and written back as they were.
    unshown: Vec<Placed>,
    /// The thread watching the skins' files and `config.toml`; it stops
    /// when this goes.
    reload: Option<Reload>,
    /// What Console Runners play.
    consoles: Consoles,
    /// A change is being applied from `config.toml` as someone else
    /// wrote it, or from a skin made current: it is not saved back.
    from_file: bool,
    /// The id of the current skin.
    skin: String,
    /// What the user allowed each skin (`approvals.toml`).
    approvals: zenith_skin::approvals::Approvals,
    /// The skins the user was told are waiting for an approval, this run.
    waiting: std::collections::BTreeSet<String>,
    /// Raised to stop the import the saver is doing.
    pack_cancel: Arc<AtomicBool>,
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

impl Drop for HostApp {
    /// The windows are gone, and the saver still writes: where each Code
    /// Scroller stopped goes into the layout as it was.
    fn drop(&mut self) {
        let mut noted = BTreeMap::new();
        for shown in self.widgets.values_mut() {
            if shown.note_place()
                && let Some(place) = shown.placed.settings.get("place")
            {
                noted.insert(shown.placed.id.to_string(), place.clone());
            }
        }
        if self.frozen || noted.is_empty() {
            return;
        }
        let mut instances = self.last_saved.take().unwrap_or_else(|| {
            let shown = self.widgets.values().map(|shown| &shown.placed);
            shown.chain(&self.unshown).cloned().collect()
        });
        for placed in &mut instances {
            if let Some(place) = noted.remove(&placed.id.to_string()) {
                placed.settings.insert("place".to_owned(), place);
            }
        }
        self.saver.save(instances);
    }
}

impl App for HostApp {
    fn started(&mut self) {
        if let Some(safe) = &self.safe_mode {
            safe.ask();
        }
        self.request_colours();
        // Before the widgets, so that Weather starts with the place.
        // Nobody is asked unless the user chose Windows or the service.
        self.location.follow(&self.privacy);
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
                    .map(|type_id| {
                        definition_of(type_id, &Settings::new()).map_or((0.0, 0.0), |d| d.size)
                    })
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
        self.arriving = None;
        self.show_desktop_backdrop();
        // The log line was written where the font was replaced; this is
        // the part the user sees (DESIGN §13.2), once however many widgets
        // ask.
        self.report_missing_fonts();
        self.update_tray();
    }

    fn take_dirty(&mut self) -> Vec<WidgetKey> {
        self.bus.take_dirty().into_iter().map(|w| w.0).collect()
    }

    fn widget_event(&mut self, key: WidgetKey, event: WidgetEvent) {
        if key >= FOLDER_WINDOWS {
            self.folder_event(key, &event);
            return;
        }
        // A click on a widget leaves the keyboard where it is, so an open
        // folder does not hear of it.
        if matches!(event, WidgetEvent::Clicked | WidgetEvent::Moved) {
            self.close_folder();
        }
        let Some(shown) = self.widgets.get_mut(&key) else {
            return;
        };
        let _span = tracing::info_span!("widget", widget = %shown.placed.id).entered();
        let _doing = doing::note(&shown.about());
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
                    // Sounded once the wheel rests, unless this one's beep
                    // is switched off.
                    if beeps(&shown.definition, &shown.placed.settings) {
                        self.volume.scroll(delta);
                    } else {
                        self.volume.scroll_quietly(delta);
                    }
                    self.scheduler.poke("audio");
                }
                return;
            }
            WidgetEvent::Command(n) if dock::is_dock(&shown.definition) => {
                self.dock_command(key, n);
                return;
            }
            WidgetEvent::Rearranged(from, to) => {
                let own = shown.dock.own.get();
                if from >= own {
                    // One that only runs, dragged in among the user's.
                    if let Some(item) = shown.dock.extra(from).filter(|_| to < own) {
                        self.keep_on_dock(key, &item, to);
                    }
                    return;
                }
                if let Some(items) = dock::rearranged(&shown.placed.settings, from, to) {
                    tracing::info!(target: "activity", "dock: item {from} moved to {to}");
                    self.set_dock_items(key, items, &[]);
                }
                return;
            }
            WidgetEvent::TakenOff(at) => {
                self.take_off_dock(key, at);
                return;
            }
            WidgetEvent::Dropped(files, place) => {
                tracing::info!(target: "activity", "dock: {} files dropped on it", files.len());
                self.docks
                    .dropped(&shown.placed.id.to_string(), files, place);
                return;
            }
            WidgetEvent::Link(link) => {
                // Only a Feed Ticker shows links; asked once for a site.
                let name = feed::approval_of(&link).filter(|_| feed::is_feed(&shown.definition));
                if let Some(name) = name {
                    let asked = self.approvals.allows_open(&name);
                    let opened = Arc::clone(&self.opened);
                    feed::open(link, asked, move || {
                        opened.lock().unwrap_or_else(|e| e.into_inner()).push(name);
                        widget::notify_settings();
                    });
                }
                return;
            }
            WidgetEvent::Command(n) => {
                self.code_command(key, n);
                return;
            }
            // The window shows its Widgets page with this one selected: told
            // now if it is connected, or when it says Hello.
            WidgetEvent::EditInSettings => {
                let id = self.widgets.get(&key).map(|s| s.placed.id.to_string());
                self.open_settings();
                if self.settings.connected() {
                    if let Some(id) = id {
                        self.settings.send(Message::Edit { id });
                    }
                } else {
                    self.edit_pending = id;
                }
                return;
            }
            WidgetEvent::Presented => {
                self.send_snapshot(key);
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
                if let Some(logs) = &self.logs {
                    logs.show(&shown.placed.id.to_string(), visible);
                }
                // The space it keeps free is kept only while it is there.
                self.place_dock(key);
                let Some(shown) = self.widgets.get_mut(&key) else {
                    return;
                };
                // Hide All is for now and is not saved; being shown
                // again undoes a Close, which was.
                if !visible || shown.placed.visible {
                    let moved = !visible && shown.note_place();
                    self.watch_windows();
                    self.update_tray();
                    if moved {
                        self.save_layout();
                    }
                    return;
                }
                shown.placed.visible = true;
            }
            WidgetEvent::Closed => shown.placed.visible = false,
            WidgetEvent::Locked(locked) => shown.placed.locked = locked,
            WidgetEvent::ClickThrough(on) => shown.placed.click_through = on,
            WidgetEvent::ZOrder(z) => {
                shown.placed.z_order = saved_z_order(z);
                // Behind other windows it would not come back when called.
                if z != ZOrder::Topmost {
                    self.stop_hiding(key);
                }
                self.watch_full_screen(false);
            }
            WidgetEvent::Moved => {
                locate(key, &mut shown.placed, &work_areas());
                self.dock_dropped(key);
                // The crop follows once the drag or resize has ended.
                self.request_backdrop(key);
            }
            WidgetEvent::Duplicate => self.duplicate(key),
            WidgetEvent::Chose(option) => self.chose(key, option),
            WidgetEvent::Removed => {
                // Its picture is let go.
                self.bus.publish(vec![(
                    backdrop::key(&shown.placed.id.to_string()),
                    Value::Unavailable("".into()),
                )]);
                if let Some(logs) = &self.logs {
                    logs.remove(&shown.placed.id.to_string());
                }
                if dock::is_dock(&shown.definition) {
                    self.docks.forget(&shown.placed.id.to_string());
                }
                self.scheduler.unsubscribe(WidgetId(key));
                self.instances.remove(WidgetId(key));
                self.widgets.remove(&key);
                self.watch_full_screen(false);
            }
            // Where the Desktop page draws it, or the monitors, changed.
            WidgetEvent::DpiChanged(_) => {
                self.show_dock(key);
                self.request_backdrop(key);
                self.send_settings_state();
                return;
            }
            WidgetEvent::BroughtBack { .. } => {
                self.place_dock(key);
                self.send_settings_state();
                return;
            }
            // Explorer restarted: a backdrop behind the icons went with its
            // windows. Every widget says so; it is made again once.
            WidgetEvent::TaskbarCreated => {
                if !self.desktop_pending
                    && self.backdrop_source().is_some()
                    && !widget::desktop_backdrop_shown()
                {
                    self.show_desktop_backdrop();
                }
                if self
                    .widgets
                    .get(&key)
                    .is_some_and(|shown| dock::is_dock(&shown.definition))
                {
                    // It forgot who asked about full-screen apps.
                    self.watch_full_screen(true);
                    self.place_dock(key);
                }
                self.send_settings_state();
                return;
            }
            _ => return,
        }
        self.watch_windows();
        self.update_tray();
        self.save_layout();
    }

    fn app_event(&mut self, event: AppEvent) {
        // Not that Settings sent something: what it sent says so itself, and
        // a line for each filled the log (BUG-0017).
        if !matches!(event, AppEvent::Settings) {
            tracing::info!(target: "activity", "{event:?}");
        }
        match event {
            AppEvent::ClockChanged | AppEvent::Resumed => self.scheduler.replan(),
            AppEvent::SlowClock => {
                if self.updater.check_if_due() {
                    self.send_update();
                }
            }
            AppEvent::CheckUpdates => {
                tracing::info!(target: "activity", "tray: check for updates");
                match self.updater.check_from_tray() {
                    Some(said) => self.notify(said),
                    None => self.send_update(),
                }
            }
            AppEvent::PowerChanged => self.scheduler.poke(zenith_providers::battery::KIND),
            AppEvent::NetworkChanged => {
                self.scheduler.poke(zenith_providers::ip::KIND);
                self.scheduler.poke(zenith_providers::ip::PUBLIC_KIND);
            }
            AppEvent::Theme(theme) => {
                if let Some(tray) = &self.tray {
                    tray.set_theme(theme);
                }
                let theme = match theme {
                    MenuTheme::Dark => AppTheme::Dark,
                    MenuTheme::Light => AppTheme::Light,
                    MenuTheme::System => AppTheme::System,
                };
                self.appearance.theme = theme;
                self.global.set(self.appearance);
                self.send_settings_state();
                if self.saver.send.try_send(Save::Theme(theme)).is_err() {
                    tracing::error!(
                        target: "error",
                        "the theme was not saved: earlier choices are still being written"
                    );
                }
            }
            AppEvent::StartWithWindows => self.switch_start_with_windows(),
            // Written now: Windows may end the process soon after the
            // windows close.
            AppEvent::EndSession => mark_clean_exit(&self.state_file),
            // A second launch opens Settings (docs/specs/settings-app.md §3).
            AppEvent::HandedOver | AppEvent::OpenSettings => self.open_settings(),
            AppEvent::Settings => {
                self.skins_reloaded();
                self.config_reloaded();
                self.consoles_changed();
                self.skin_news();
                self.follow_backdrop_colours();
                self.heard_from_settings();
                let notes = self.backdrops.notes_changed.swap(false, Ordering::AcqRel);
                if self.logs_changed.swap(false, Ordering::AcqRel) || notes {
                    self.send_settings_state();
                }
                let opened =
                    std::mem::take(&mut *self.opened.lock().unwrap_or_else(|e| e.into_inner()));
                if !opened.is_empty() {
                    for file in opened {
                        self.approvals.allow_open(file);
                    }
                    self.save_approvals();
                }
                self.heard_from_docks();
                let imported = self
                    .imported
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .take();
                if let Some(imported) = imported {
                    self.backdrop_imported(imported);
                }
                let desktop = self
                    .desktop
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .take();
                if let Some((asked, picture)) = desktop {
                    self.desktop_backdrop_made(asked, picture);
                }
                self.updater_heard();
                let was = self.location.place().cloned();
                if self.location.take() {
                    self.send_privacy();
                    if self.location.place() != was.as_ref() {
                        self.weather_moved(None);
                    }
                }
            }
            AppEvent::DisplayChanged => {
                self.show_desktop_backdrop();
                self.place_docks();
            }
            AppEvent::FullScreen(monitor) => self.full_screen(monitor),
            // The user's picture fills the work area, and the Desktop page
            // draws the monitors by theirs.
            AppEvent::WorkAreaChanged => {
                self.place_docks();
                if self.backdrop_source().is_some() {
                    self.show_desktop_backdrop();
                    self.request_wallpaper_backdrops();
                }
                self.send_settings_state();
            }
            // Windows' wallpaper is not what the panels show while the
            // user's own picture is.
            AppEvent::WallpaperChanged if self.backdrop_source().is_some() => {}
            AppEvent::WallpaperChanged => {
                self.request_wallpaper_backdrops();
                self.request_colours();
            }
        }
    }
}

impl HostApp {
    /// Puts `placed` on the desktop at `at` (physical pixels) as the
    /// instance `widget`, and asks the scheduler for what it shows. An
    /// instance of a type no skin has shows a panel saying so, in its
    /// place.
    fn add(&mut self, placed: Placed, widget: WidgetId, at: (i32, i32)) {
        let _span = tracing::info_span!("widget", widget = %placed.id).entered();
        let definition = definition_of(&placed.type_id, &placed.settings).unwrap_or_else(|| {
            let why = skins::why_missing(&placed.type_id);
            tracing::warn!(
                target: "skin",
                "there is no widget type {}; {} shows that it is missing ({why})",
                placed.type_id,
                placed.id
            );
            skins::missing(&placed.type_id, &why)
        });
        let Some(instance) = self.instances.get_mut(widget) else {
            return;
        };
        instance.name.clone_from(&placed.name);
        instance.overrides.accent = placed.accent;
        instance.overrides.secondary = placed.secondary;
        instance.overrides.text = placed.text;
        instance.overrides.label = placed.label;
        instance.overrides.outline = placed.outline;
        instance.settings.clone_from(&placed.settings);
        let resolved = resolve(&definition.widget, instance);
        let about = Suspect::note(
            &placed.id.to_string(),
            placed.type_id.as_str(),
            &resolved.label,
        );
        let _doing = doing::note(&about);
        #[cfg(debug_assertions)]
        if placed.visible {
            crate::debug_fault::crash_at(&placed.id.to_string());
        }
        tracing::info!(
            target: "activity",
            "a {} named \"{}\" at ({}, {})",
            placed.type_id,
            resolved.label,
            at.0,
            at.1
        );
        let key = widget.0;
        let panel_opacity = Rc::new(Cell::new(placed.background_opacity));
        let coming = Rc::new(Cell::new((placed.entrance, placed.easing)));
        let background = Rc::new(Cell::new(
            placed.background.unwrap_or(self.appearance.background),
        ));
        let backdrop_key = backdrop::key(&placed.id.to_string());
        let own_fonts: Shared<InstanceFonts> = Rc::new(RefCell::new((
            u64::from(placed.fonts != InstanceFonts::default()),
            placed.fonts.clone(),
        )));
        let code: Rc<code::Feed> = Rc::default();
        let console: Rc<consoles::Feed> = if consoles::plays(&definition) {
            Rc::new(self.consoles.feed(&placed.id.to_string()))
        } else {
            Rc::default()
        };
        let dock = Rc::new(self.docks.shared(&placed.id.to_string()));
        #[allow(unused_mut, reason = "a debug build may show something else instead")]
        let mut content: Box<dyn WidgetContent> = Box::new(
            DefinitionWidget::new(
                definition.clone(),
                Arc::clone(&self.bus),
                Rc::clone(&self.fonts),
                self.appearance,
                &self.user_fonts,
                resolved.accent,
                self.snap,
            )
            .named(placed.id.to_string())
            .with_code(Rc::clone(&code))
            .with_console(Rc::clone(&console))
            .with_dock(Rc::clone(&dock))
            .with_background(Rc::clone(&background), backdrop_key.clone())
            .with_panel_opacity(Rc::clone(&panel_opacity))
            .with_coming(Rc::clone(&coming))
            .with_secondary(resolved.secondary)
            .with_text(resolved.text, resolved.label_colour)
            .with_outline(resolved.outline)
            .with_settings(placed.settings.clone())
            .with_fonts(Rc::clone(&self.shared_fonts), Rc::clone(&own_fonts))
            .with_global(Rc::clone(&self.global)),
        );
        #[allow(unused_mut, reason = "a debug build may ask for every provider")]
        let mut every_provider = false;
        #[cfg(debug_assertions)]
        if let Some((debug, providers)) = self.debug_first.take() {
            content = debug;
            every_provider = providers;
        }
        let options = WidgetOptions {
            label: resolved.label,
            about,
            x: at.0,
            y: at.1,
            z_order: shown_z_order(placed.z_order),
            locked: placed.locked,
            click_through: placed.click_through,
            visible: placed.visible,
            nth: match &mut self.arriving {
                Some(n) if placed.visible => std::mem::replace(n, *n + 1),
                _ => 0,
            },
            size: placed.size,
            opacity: placed.opacity.unwrap_or(self.appearance.opacity),
            popup: false,
        };
        if let Err(e) = widget::add(key, content, options) {
            tracing::error!(target: "error", "the widget could not be shown: {e}");
            self.instances.remove(widget);
            // Still the user's: it stays in the file.
            self.unshown.push(placed);
            return;
        }
        self.subscribe(widget, &definition, every_provider);
        if !placed.visible {
            self.scheduler.set_active(widget, false);
        }
        // Its panel picture redraws it when the backdrop thread has made one.
        self.bus.subscribe(widget, backdrop_key, 0.0);
        self.widgets.insert(
            key,
            Shown {
                definition,
                visible: placed.visible,
                placed,
                background,
                panel_opacity,
                coming,
                fonts: own_fonts,
                code,
                console,
                dock,
            },
        );
        self.show_dock(key);
        self.watch_full_screen(false);
        self.watch_windows();
        self.request_backdrop(key);
        self.follow(key);
        self.play(key, code::Begin::New, None);
    }

    /// The switches for what moves, and how widgets come in. Another
    /// entrance is played at once by every widget that follows it, to be
    /// seen.
    fn set_motion(&mut self, all: bool, motion: Motion) {
        let old = self.appearance.motion;
        self.appearance.animations = all;
        self.appearance.motion = motion;
        self.global.set(self.appearance);
        for (&key, shown) in &self.widgets {
            let (entrance, easing) = shown.coming.get();
            if (old.entrance != motion.entrance && entrance.is_none())
                || (old.easing != motion.easing && easing.is_none())
            {
                widget::change(key, Change::Enter);
            }
        }
    }

    /// Has the widget `key` play what its settings say, if it is a Code
    /// Scroller or a Console Runner; `pasted` is a text just chosen for it.
    fn play(&self, key: WidgetKey, begin: code::Begin, pasted: Option<(String, String)>) {
        let Some(shown) = self.widgets.get(&key) else {
            return;
        };
        if begin == code::Begin::New && shown.console.is_on() {
            shown.console.tell(&shown.placed.settings);
            shown.console.play(&shown.placed.settings);
        }
        if !code::plays(&shown.definition) {
            return;
        }
        shown.code.play(
            &shown.placed.id.to_string(),
            &self.bus,
            &self.data,
            &shown.placed.settings,
            &|identity| self.approvals.allows_log(identity),
            (begin, pasted),
        );
    }

    /// A Code Scroller's own command, from its menu, a click or the wheel:
    /// the widget has done its part.
    fn code_command(&mut self, key: WidgetKey, n: usize) {
        let Some(shown) = self.widgets.get_mut(&key) else {
            return;
        };
        match n {
            code::PAUSE => {
                if shown.note_place() {
                    self.save_layout();
                }
            }
            code::RESTART => self.play(key, code::Begin::Again, None),
            code::FASTER | code::SLOWER => {
                let settings = &shown.placed.settings;
                let paces = code::paces(&shown.definition, settings, n == code::FASTER);
                for (setting, n, _) in paces {
                    self.set_own(key, &setting, Setting::Integer(n));
                }
                self.save_layout();
            }
            code::OPEN => {
                let Some(file) = shown.code.file(&shown.placed.settings) else {
                    return;
                };
                let name = file.display().to_string();
                let asked = self.approvals.allows_open(&name);
                let opened = Arc::clone(&self.opened);
                code::open(file, asked, move || {
                    opened.lock().unwrap_or_else(|e| e.into_inner()).push(name);
                    widget::notify_settings();
                });
            }
            _ => {}
        }
    }

    /// The settings window chose what the Code Scroller `key` plays.
    fn set_source(&mut self, key: WidgetKey, source: Settings) {
        let Some(shown) = self.widgets.get_mut(&key) else {
            return;
        };
        if !code::plays(&shown.definition) {
            return;
        }
        let chosen = match code::chosen(source) {
            Ok(chosen) => chosen,
            Err(reason) => {
                self.settings.send(Message::Refused { reason });
                return;
            }
        };
        let settings = &mut shown.placed.settings;
        settings.remove("place");
        settings.remove("source");
        settings.extend(chosen.source.map(|source| ("source".to_owned(), source)));
        if let Some(instance) = self.instances.get_mut(WidgetId(key)) {
            instance.settings.clone_from(settings);
        }
        if let Some(identity) = chosen.identity {
            self.approvals.allow_log(identity);
            self.save_approvals();
        }
        self.play(key, code::Begin::New, chosen.pasted);
        self.save_layout();
    }

    /// Whether the Console Runner `key` plays a list, and which, from its
    /// beginning.
    fn set_plays(&mut self, key: WidgetKey, lists: Settings) {
        let Some(shown) = self.widgets.get_mut(&key) else {
            return;
        };
        if !shown.console.is_on() {
            return;
        }
        let settings = &mut shown.placed.settings;
        settings.extend(consoles::chosen(lists));
        shown.console.tell(settings);
        if let Some(instance) = self.instances.get_mut(WidgetId(key)) {
            instance.settings.clone_from(settings);
        }
        // Its content plays from the beginning, on an empty screen.
        let one = shown.console.plays_one();
        widget::change(key, Change::Option(consoles::COLLECTION.into(), one));
        self.save_layout();
    }

    /// Hands the feed what the widget `key` follows, if it is a Log
    /// Scroller.
    fn follow(&self, key: WidgetKey) {
        let (Some(logs), Some(shown)) = (&self.logs, self.widgets.get(&key)) else {
            return;
        };
        if !follows_logs(&shown.definition) {
            return;
        }
        let id = shown.placed.id.to_string();
        let config = crate::logs::Config::read(&shown.placed.settings, &|identity| {
            self.approvals.allows_log(identity)
        });
        for why in &config.problems {
            tracing::warn!(target: "config", "{id}: {why}");
        }
        logs.set(&id, config, shown.visible);
    }

    /// What the widget `key` follows and how it goes, if it is a Log
    /// Scroller.
    fn logs_told(&self, shown: &Shown) -> Option<ipc::LogsInfo> {
        follows_logs(&shown.definition).then(|| {
            let id = shown.placed.id.to_string();
            let states = self.logs.as_ref().map(|logs| logs.states(&id));
            crate::logs::told(&id, &shown.placed.settings, states.unwrap_or_default())
        })
    }

    /// The Log Scroller's dialog changed what `key` follows.
    fn set_logs(&mut self, key: WidgetKey, lists: Settings) {
        let Some(shown) = self.widgets.get_mut(&key) else {
            return;
        };
        if !follows_logs(&shown.definition) {
            return;
        }
        let (lists, approved) = match crate::logs::chosen(lists) {
            Ok(chosen) => chosen,
            Err(reason) => {
                self.settings.send(Message::Refused { reason });
                return;
            }
        };
        let placed = &mut shown.placed.settings;
        placed.retain(|key, _| !crate::logs::LISTS.contains(&key.as_str()));
        placed.extend(lists);
        if let Some(instance) = self.instances.get_mut(WidgetId(key)) {
            instance.settings.clone_from(placed);
        }
        if !approved.is_empty() {
            for identity in approved {
                self.approvals.allow_log(identity);
            }
            let save = Save::Approvals(self.approvals.clone());
            if self.saver.send.try_send(save).is_err() {
                tracing::error!(
                    target: "error",
                    "what you allowed was not saved: earlier changes are still being written"
                );
            }
        }
        self.follow(key);
        self.save_layout();
    }

    /// The user's backdrop picture, while acrylic and Mica are to blur it
    /// rather than Windows' wallpaper.
    /// Asks the scheduler for what `definition` shows, for `widget`; with
    /// `every_provider`, for every other provider too. Two widgets asking
    /// for the same provider share one.
    fn subscribe(&mut self, widget: WidgetId, definition: &Definition, every_provider: bool) {
        let prayer_cache = self.data.join("cache").join("prayer");
        let mut sources = crate::providers::system(&self.volume, Some(&prayer_cache));
        let keys = definition.keys();
        for wanted in &definition.sources {
            if wanted.kind == zenith_skin::LOG_SOURCE {
                // Its own lines, which the feed publishes ([`Self::follow`]).
                if let Some(instance) = self.instances.get_mut(widget) {
                    let key = crate::logs::key(&instance.id.to_string());
                    self.bus.subscribe(widget, key, 0.0);
                }
                continue;
            }
            if wanted.kind == zenith_skin::CODE_SOURCE {
                // The same, from its own thread ([`Self::play`]).
                if let Some(instance) = self.instances.get_mut(widget) {
                    let key = code::key(&instance.id.to_string());
                    self.bus.subscribe(widget, key, 0.0);
                }
                continue;
            }
            if wanted.kind == zenith_skin::TERMINAL_SOURCE {
                // Its round, from the thread that makes them all.
                if let Some(instance) = self.instances.get_mut(widget) {
                    let key = consoles::key(&instance.id.to_string());
                    self.bus.subscribe(widget, key, 0.0);
                }
                continue;
            }
            if wanted.kind == zenith_skin::DOCK_SOURCE {
                // Its items, from the thread that fetches their icons.
                if let Some(instance) = self.instances.get_mut(widget) {
                    let key = dock::key(&instance.id.to_string());
                    self.bus.subscribe(widget, key, 0.0);
                }
                continue;
            }
            if wanted.kind == weather::KIND {
                self.subscribe_weather(widget, definition, wanted.interval);
                continue;
            }
            if wanted.kind == place::KIND {
                self.subscribe_place(widget, definition);
                continue;
            }
            if wanted.kind == feed::KIND {
                self.subscribe_feed(widget, definition, wanted.interval);
                continue;
            }
            if wanted.kind == zenith_providers::ip::PUBLIC_KIND {
                // Asked of a service, and only once Data & Privacy says so.
                use zenith_providers::ip;
                let provider =
                    ip::PublicIpProvider::new(Arc::clone(&self.net), Arc::clone(&self.public_ip));
                self.scheduler.subscribe(
                    widget,
                    ip::public_key(),
                    Box::new(provider),
                    wanted.interval,
                    vec![(Key::from(ip::ADDRESS), 0.0), (Key::from(ip::SHOWN), 0.0)],
                );
                continue;
            }
            if wanted.kind == prayer::KIND {
                self.subscribe_prayer(widget, definition, wanted.interval);
                continue;
            }
            if wanted.kind == network::KIND && self.subscribe_adapter(widget, wanted.interval) {
                continue;
            }
            if wanted.kind.contains('/') {
                // A skin's script (docs/specs/scripts-and-permissions.md).
                let prefix = format!("{}.", wanted.kind.replace('/', "."));
                let own: Vec<Key> = keys
                    .iter()
                    .filter(|k| k.starts_with(&prefix))
                    .cloned()
                    .collect();
                match self.script_provider(&wanted.kind) {
                    Ok(provider) => self.scheduler.subscribe(
                        widget,
                        ProviderKey::plain(&wanted.kind),
                        provider,
                        wanted.interval,
                        own.into_iter().map(|k| (k, EPSILON)).collect(),
                    ),
                    Err(why) => {
                        for key in &own {
                            self.bus.subscribe(widget, key.clone(), EPSILON);
                        }
                        self.bus.publish(
                            own.into_iter()
                                .map(|k| (k, Value::Unavailable(Arc::from(why.as_str()))))
                                .collect(),
                        );
                    }
                }
                continue;
            }
            let Some(at) = sources.iter().position(|s| *s.key.kind == wanted.kind) else {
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
    }

    /// Tells `widget` where its traffic is, and asks for its one adapter,
    /// shared with every widget that chose it. `false` when it counts
    /// them all, as every other widget of the network does.
    fn subscribe_adapter(&mut self, widget: WidgetId, interval: Duration) -> bool {
        use zenith_providers::network as provider;
        let Some(instance) = self.instances.get_mut(widget) else {
            return false;
        };
        let at = network::at_key(&instance.id.to_string());
        let adapter = network::adapter_of(&instance.settings);
        self.bus.subscribe(widget, at.clone(), 0.0);
        if !adapter.is_empty() {
            self.scheduler.subscribe(
                widget,
                provider::provider_key_of(&adapter),
                crate::providers::adapter(&adapter),
                interval,
                provider::keys_of(&adapter)
                    .into_iter()
                    .map(|key| (key, EPSILON))
                    .collect(),
            );
        }
        let prefix = provider::prefix_of(&adapter);
        self.bus
            .publish(vec![(at, Value::Text(prefix.as_str().into()))]);
        !adapter.is_empty()
    }

    /// The feeds `widget` has in its settings, shared with every widget
    /// that has the same ones.
    fn subscribe_feed(&mut self, widget: WidgetId, definition: &Definition, interval: Duration) {
        use zenith_providers::feed::{FeedProvider, keys, prefix, provider_key};
        let Some(instance) = self.instances.get_mut(widget) else {
            return;
        };
        let at = feed::at_key(&instance.id.to_string());
        let addresses = feed::addresses_of(definition, &instance.settings);
        self.bus.subscribe(widget, at.clone(), 0.0);
        let provider = FeedProvider::new(
            Arc::clone(&self.net),
            Arc::clone(&self.feeds),
            addresses.clone(),
        );
        self.scheduler.subscribe(
            widget,
            provider_key(&addresses),
            Box::new(provider),
            interval,
            keys(&addresses).into_iter().map(|key| (key, 0.0)).collect(),
        );
        let told = Value::Text(prefix(&addresses).into());
        self.bus.publish(vec![(at, told)]);
    }

    /// Asks again for what the widget `key` shows, after a setting that
    /// says whose values they are.
    fn ask_again(&mut self, key: WidgetKey) {
        let Some(shown) = self.widgets.get(&key) else {
            return;
        };
        let (definition, visible) = (shown.definition.clone(), shown.placed.visible);
        self.scheduler.unsubscribe(WidgetId(key));
        self.subscribe(WidgetId(key), &definition, false);
        if !visible {
            self.scheduler.set_active(WidgetId(key), false);
        }
    }

    /// The adapters a Network widget can count, as its settings list them.
    fn adapters(&self, shown: &Shown) -> Option<ipc::ChoiceInfo> {
        network::is_network(&shown.definition).then(|| {
            let now = network::adapter_of(&shown.placed.settings);
            network::choice(&now, self.bus.get(network::NAMES))
        })
    }

    /// Tells `widget` the place its map's dot is at, its heading and the
    /// line under it. Nobody is asked anything.
    fn subscribe_place(&mut self, widget: WidgetId, definition: &Definition) {
        let Some(instance) = self.instances.get_mut(widget) else {
            return;
        };
        let id = instance.id.to_string();
        let told = place::told(&id, definition, &instance.settings, self.location.place());
        for key in place::keys(&id) {
            self.bus.subscribe(widget, key, 0.0);
        }
        self.bus.publish(told);
    }

    /// The weather of the place `widget` shows, shared with every widget
    /// of that place; with no place nobody is asked, and the widget says
    /// so.
    fn subscribe_weather(&mut self, widget: WidgetId, definition: &Definition, interval: Duration) {
        use zenith_providers::weather::{Spot, WeatherProvider};
        let Some(instance) = self.instances.get_mut(widget) else {
            return;
        };
        let id = instance.id.to_string();
        let place = weather::place_of(definition, &instance.settings, self.location.place());
        let (at, name) = (weather::at_key(&id), weather::name_key(&id));
        let coords = weather::coords_key(&id);
        self.bus.subscribe(widget, at.clone(), 0.0);
        self.bus.subscribe(widget, name.clone(), 0.0);
        self.bus.subscribe(widget, coords.clone(), 0.0);
        let told = match place {
            Some(place) => {
                let spot = Spot::new(place.lat, place.lon, self.privacy.weather_units);
                let cache = self.data.join("cache").join("weather");
                let provider = WeatherProvider::new(Arc::clone(&self.net), spot, &cache);
                self.scheduler.subscribe(
                    widget,
                    spot.provider_key(),
                    Box::new(provider),
                    interval,
                    // A tenth of a degree is a change.
                    spot.keys().into_iter().map(|key| (key, 0.0)).collect(),
                );
                (
                    Value::Text(spot.prefix().into()),
                    Value::Text(place.name.as_str().into()),
                    Value::Text(weather::coords_of(&place).into()),
                )
            }
            None => {
                // Said once, by the widget's last line.
                let none = Value::Unavailable(Arc::from(weather::NO_PLACE));
                (none, Value::Text("".into()), Value::Text("".into()))
            }
        };
        self.bus
            .publish(vec![(at, told.0), (name, told.1), (coords, told.2)]);
    }

    /// The prayer times `widget` asks for, shared with every widget that
    /// asks the same; with neither a zone nor a place nobody is asked, and
    /// the widget says so.
    fn subscribe_prayer(&mut self, widget: WidgetId, definition: &Definition, interval: Duration) {
        use zenith_providers::prayer::provider::PrayerProvider;
        let Some(instance) = self.instances.get_mut(widget) else {
            return;
        };
        let at = prayer::at_key(&instance.id.to_string());
        let wanted = prayer::wanted_of(definition, &instance.settings, self.location.place());
        self.bus.subscribe(widget, at.clone(), 0.0);
        let told = match wanted {
            Some(wanted) => {
                let cache = self.data.join("cache").join("prayer");
                let offset = Box::new(zenith_platform_win::system::utc_offset_minutes);
                let provider =
                    PrayerProvider::new(Arc::clone(&self.net), wanted.clone(), &cache, offset);
                self.scheduler.subscribe(
                    widget,
                    wanted.provider_key(),
                    Box::new(provider),
                    interval,
                    wanted.keys().into_iter().map(|key| (key, 0.0)).collect(),
                );
                Value::Text(wanted.prefix().into())
            }
            None => Value::Unavailable(Arc::from(weather::NO_PLACE)),
        };
        self.bus.publish(vec![(at, told)]);
    }

    /// `setting` of the widget `key` was set: its feeds are asked again if
    /// it says which they are.
    fn feeds_set(&mut self, key: WidgetKey, setting: &str) {
        let sets = |shown: &Shown| feed::sets_feeds(&shown.definition, setting);
        if self.widgets.get(&key).is_some_and(sets) {
            self.ask_again(key);
        }
    }

    /// Asks again for the weather of every Weather widget and the times of
    /// every Prayer Times widget, or of `only`: a place, the units or whose
    /// times they are changed.
    fn weather_moved(&mut self, only: Option<WidgetKey>) {
        let showing: Vec<WidgetKey> = self
            .widgets
            .iter()
            .filter(|(key, shown)| {
                only.is_none_or(|only| only == **key)
                    && (weather::is_weather(&shown.definition)
                        || place::is_placed(&shown.definition)
                        || prayer::is_prayer(&shown.definition))
            })
            .map(|(key, _)| *key)
            .collect();
        for key in &showing {
            self.scheduler.unsubscribe(WidgetId(*key));
        }
        for key in showing {
            let Some(shown) = self.widgets.get(&key) else {
                continue;
            };
            let (definition, visible) = (shown.definition.clone(), shown.placed.visible);
            self.subscribe(WidgetId(key), &definition, false);
            if !visible {
                self.scheduler.set_active(WidgetId(key), false);
            }
        }
    }

    /// The provider for the script `kind` (`<skin id>/<id>`), or why its
    /// values are unavailable: nothing of a skin is compiled or run until
    /// the user has approved its scripts.
    fn script_provider(&mut self, kind: &str) -> Result<Box<dyn Provider>, String> {
        use zenith_skin::approvals;
        let Some((file, manifest)) = skins::script(kind) else {
            return Err("its script did not load".into());
        };
        // After the script was read: a pack's was not there before this
        // was said.
        self.forget_replaced();
        let asks = approvals::asks(&manifest);
        let granted = self.approvals.granted(&manifest.id, &asks);
        if !granted.scripts {
            if self.waiting.insert(manifest.id.clone()) {
                self.notify(&format!(
                    "{} is waiting for your approval to run its scripts. Open Settings, Skins, then its Permissions.",
                    manifest.name
                ));
            }
            return Err("needs your approval".into());
        }
        let readable =
            crate::scripts::readable(&manifest.permissions.providers, &granted.providers);
        let fns = crate::scripts::Fns {
            name: kind.to_owned(),
            bus: Arc::clone(&self.bus),
            assets: self
                .data
                .join(skins::SKINS_FOLDER)
                .join(&manifest.id)
                .join("assets"),
            hosts: granted.network,
            readable,
            net: Arc::clone(&self.net),
        };
        Ok(Box::new(crate::scripts::ScriptProvider::new(file, fns)))
    }

    /// Starts again every scripted provider of the skin `skin`: all its
    /// widgets let go of them first, so none keeps the old one alive.
    fn restart_scripts(&mut self, skin: &str) {
        let prefix = format!("{skin}/");
        let using: Vec<WidgetKey> = self
            .widgets
            .iter()
            .filter(|(_, shown)| {
                shown
                    .definition
                    .sources
                    .iter()
                    .any(|source| source.kind.starts_with(&prefix))
            })
            .map(|(key, _)| *key)
            .collect();
        for key in &using {
            self.scheduler.unsubscribe(WidgetId(*key));
        }
        for key in using {
            let Some(shown) = self.widgets.get(&key) else {
                continue;
            };
            let (definition, visible) = (shown.definition.clone(), shown.placed.visible);
            self.subscribe(WidgetId(key), &definition, false);
            if !visible {
                self.scheduler.set_active(WidgetId(key), false);
            }
            widget::change(key, Change::Remake);
        }
    }

    /// Takes back what the skins a pack replaces were allowed, as soon as
    /// the saver has said so.
    fn forget_replaced(&mut self) {
        let mut replaced = Vec::new();
        let mut news = self.saver.news.lock().unwrap_or_else(|e| e.into_inner());
        news.retain_mut(|one| match one {
            SkinNews::Replaced(ids) => {
                replaced.append(ids);
                false
            }
            _ => true,
        });
        drop(news);
        self.forget(&replaced);
    }

    fn forget(&mut self, ids: &[String]) {
        if ids.is_empty() {
            return;
        }
        for id in ids {
            self.approvals.remove(id);
            self.waiting.remove(id);
        }
        self.save_approvals();
    }

    /// What the user allows the skin `id`, from its Permissions dialog.
    fn approve(&mut self, id: &str, grants: ipc::SkinGrants) {
        self.forget_replaced();
        self.approvals.set(
            id,
            zenith_skin::approvals::Grants {
                scripts: grants.scripts,
                network: grants.network,
                providers: grants.providers,
            },
        );
        self.save_approvals();
        // Asked again if it is taken back and wanted later.
        self.waiting.remove(id);
        self.restart_scripts(id);
        self.send_settings_state();
    }

    fn save_approvals(&mut self) {
        if self
            .saver
            .send
            .try_send(Save::Approvals(self.approvals.clone()))
            .is_err()
        {
            tracing::error!(
                target: "error",
                "what you allowed was not saved: earlier changes are still being written"
            );
        }
    }

    /// The other skins' files were read again (docs/specs/hot-reload.md
    /// §4.3): each widget of theirs whose definition is now another is
    /// drawn from it and asks for what it now shows. One that no longer
    /// loads keeps its last good definition, marked, and is said once.
    fn skins_reloaded(&mut self) {
        let Some(report) = skins::take_reread() else {
            return;
        };
        // The Skins page lists what is there now.
        self.send_settings_state();
        for why in &report.newly_broken {
            self.notify(why);
        }
        let mut changed = report.types_changed;
        let mut resized = false;
        let keys: Vec<WidgetKey> = self.widgets.keys().copied().collect();
        for key in keys {
            let Some(shown) = self.widgets.get_mut(&key) else {
                continue;
            };
            if skins::is_built_in(&shown.placed.type_id) {
                continue;
            }
            let definition = skins::definition_or_missing(
                &shown.placed.type_id,
                &shown.placed.settings,
                &|_| None,
            );
            if definition == shown.definition {
                continue;
            }
            if skins::is_broken(&shown.placed.type_id) {
                tracing::warn!(
                    target: "skin",
                    "{} keeps the last version of its file that loaded, with a mark",
                    shown.placed.id
                );
            } else {
                tracing::info!(
                    target: "skin",
                    "{} is drawn from its file as it is now",
                    shown.placed.id
                );
            }
            if definition.size != shown.definition.size {
                shown.placed.size = None;
                resized = true;
            }
            let visible = shown.placed.visible;
            shown.definition = definition.clone();
            let widget = WidgetId(key);
            self.scheduler.unsubscribe(widget);
            self.subscribe(widget, &definition, false);
            if !visible {
                self.scheduler.set_active(widget, false);
            }
            widget::change(key, Change::Remake);
            self.play(key, code::Begin::Here, None);
            changed = true;
        }
        for skin in &report.scripts_changed {
            self.restart_scripts(skin);
        }
        if resized {
            self.save_layout();
        }
        if changed {
            self.send_settings_state();
            self.send_gallery();
        }
    }

    /// Every widget without a shape of its own follows the app's: it is made
    /// again, at the size it has in that shape.
    fn shape_all(&mut self) {
        let mut resized = false;
        for (&key, shown) in &mut self.widgets {
            let placed = &mut shown.placed;
            let Some(definition) = definition_of(&placed.type_id, &placed.settings) else {
                continue;
            };
            if definition == shown.definition {
                continue;
            }
            if definition.size != shown.definition.size {
                placed.size = None;
                resized = true;
            }
            shown.definition = definition;
            widget::change(key, Change::Remake);
        }
        if resized {
            self.save_layout();
        }
        self.send_gallery();
    }

    /// What the saver did with the skins since the last call: a copy
    /// made at the first change is said once, where the user sees it; a
    /// skin made current is shown; a refusal goes to the Skins page.
    fn skin_news(&mut self) {
        self.forget_replaced();
        let news = std::mem::take(&mut *self.saver.news.lock().unwrap_or_else(|e| e.into_inner()));
        if news.is_empty() {
            return;
        }
        for one in news {
            match one {
                SkinNews::Copied { id, name, of } => {
                    self.skin = id;
                    self.notify(&format!(
                        "{of} stays as it came. Your changes are saved to a skin of your own: {name}."
                    ));
                }
                SkinNews::Pack {
                    ok,
                    exported,
                    text,
                    notes,
                } => self.settings.send(Message::PackDone {
                    ok,
                    exported,
                    text,
                    notes,
                }),
                SkinNews::Refused(reason) => self.settings.send(Message::Refused { reason }),
                SkinNews::Switched(to) => self.skin_switched(*to),
                // Told since: the next news has it no more.
                SkinNews::Replaced(ids) => self.forget(&ids),
            }
        }
        self.send_settings_state();
    }

    /// Another skin is current (docs/specs/skins-hold-the-look.md §4.5):
    /// its look is applied as the same changes from Settings would be,
    /// without saving them back, and its layout takes the desktop unless
    /// the widgets are kept.
    fn skin_switched(&mut self, to: Switched) {
        tracing::info!(target: "activity", "the current skin is now {}", to.id);
        for warning in &to.look.warnings {
            tracing::warn!(target: "skin", "{}/{}/{warning}", skins::SKINS_FOLDER, to.id);
        }
        self.skin = to.id;
        let new = self.as_loaded().with_look(
            &to.look.appearance,
            to.look.backdrop_picture.as_deref(),
            &to.look.fonts,
        );
        self.apply_settings(new);
        match to.layout {
            // Into the skin that is current now.
            NewLayout::Keep => self.save_layout(),
            NewLayout::Saved(instances) => {
                self.clear_desktop();
                self.start = Start::Saved(instances);
                self.started();
            }
            NewLayout::New { save } => {
                self.clear_desktop();
                self.start = Start::New { save };
                self.started();
            }
        }
    }

    /// Takes every widget off the desktop, as Remove does one, without
    /// saving: the layout they were in stays as it was written.
    fn clear_desktop(&mut self) {
        let keys: Vec<WidgetKey> = self.widgets.keys().copied().collect();
        for key in keys {
            if let Some(shown) = self.widgets.remove(&key) {
                // Its picture is let go.
                self.bus.publish(vec![(
                    backdrop::key(&shown.placed.id.to_string()),
                    Value::Unavailable("".into()),
                )]);
                if let Some(logs) = &self.logs {
                    logs.remove(&shown.placed.id.to_string());
                }
            }
            self.scheduler.unsubscribe(WidgetId(key));
            self.instances.remove(WidgetId(key));
            widget::change(key, Change::Remove);
        }
        self.unshown.clear();
    }

    /// The settings as they are now, in the shape a file gives them.
    fn as_loaded(&self) -> config::Loaded {
        config::Loaded {
            appearance: self.appearance,
            backdrop_picture: self.backdrop_picture.clone(),
            fonts: self.user_fonts.clone(),
            snap: self.snap,
            startup: Startup {
                start_with_windows: self.start_with_windows.on,
                ..self.startup
            },
            recovery: self.recovery,
            logging: self.logging.clone(),
            privacy: self.privacy.clone(),
            update: self.updater.settings(),
            skin: None,
            warnings: Vec::new(),
        }
    }

    /// The Skins page asked for something: done by the saver, after
    /// whatever it still has to write.
    fn skin_ask(&mut self, ask: ipc::SkinAsk) {
        tracing::info!(target: "activity", "settings: {ask:?}");
        match &ask {
            ipc::SkinAsk::Approve { id, grants } => {
                self.approve(&id.clone(), grants.clone());
                return;
            }
            // What a deleted skin was allowed goes with it.
            ipc::SkinAsk::Delete { id } => {
                self.approvals.remove(id);
                self.save_approvals();
            }
            _ => {}
        }
        if self.saver.send.try_send(Save::Skin(ask)).is_err() {
            self.settings.send(Message::Refused {
                reason: "Zenith is still saving earlier changes. Try again in a moment.".into(),
            });
        }
    }

    /// The Import / Export page asked for something
    /// (docs/specs/packs.md): done by the saver, so nothing is saved
    /// while a pack is moved in. Cancel only raises the flag it looks at.
    fn pack_ask(&mut self, ask: ipc::PackAsk) {
        match &ask {
            ipc::PackAsk::Cancel => {
                tracing::info!(target: "activity", "settings: cancel the import");
                self.pack_cancel.store(true, Ordering::Release);
                return;
            }
            ipc::PackAsk::Import { replace, .. } => {
                tracing::info!(target: "activity", "settings: import a pack (replace: {replace})");
            }
            ipc::PackAsk::Export { kind, skin, .. } => {
                tracing::info!(target: "activity", "settings: export {} {skin}", kind.as_str());
            }
        }
        self.pack_cancel.store(false, Ordering::Release);
        let exported = matches!(ask, ipc::PackAsk::Export { .. });
        if self.saver.send.try_send(Save::Pack(ask)).is_err() {
            self.settings.send(Message::PackDone {
                ok: false,
                exported,
                text: "Zenith is still saving earlier changes. Try again in a moment.".into(),
                notes: Vec::new(),
            });
        }
    }

    /// A file in `consoles/` changed, or the list of them did: the settings
    /// window shows it, and what could not be played is tried again.
    fn consoles_changed(&mut self) {
        if self.reload.as_ref().is_some_and(Reload::take_consoles) {
            self.consoles.look_again();
        }
        if self.consoles.take_changed() {
            for shown in self.widgets.values() {
                shown.console.retry(&shown.placed.settings);
            }
            self.send_settings_state();
        }
    }

    /// `config.toml` was changed outside Zenith (docs/specs/hot-reload.md
    /// §4.4): each setting that is now another is applied the way the
    /// same change from Settings is, and not saved back. A file that is
    /// wrong changes nothing and is said.
    fn config_reloaded(&mut self) {
        let Some(read) = self.reload.as_ref().and_then(|reload| reload.take_config()) else {
            return;
        };
        let new = match read {
            Ok(new) => new,
            Err(e) => {
                tracing::error!(target: "error", "{e}; the settings stay as they are");
                self.notify(&format!("{e}. Zenith keeps the settings it has."));
                return;
            }
        };
        for warning in &new.warnings {
            tracing::warn!(target: "config", "{warning}");
        }
        // The look is the current skin's, not this file's.
        let new = new.with_look(
            &self.appearance,
            self.backdrop_picture.as_deref(),
            &self.user_fonts,
        );
        let applied = self.apply_settings(new);
        if applied > 0 {
            tracing::info!(
                target: "config",
                "config.toml was changed outside Zenith: {applied} setting(s) taken from it"
            );
            self.send_settings_state();
        }
    }

    /// Applies each setting of `new` that is another than the one in use,
    /// the way the same change from Settings is applied, and saves none
    /// of them. Gives how many there were.
    fn apply_settings(&mut self, new: config::Loaded) -> usize {
        self.from_file = true;
        let mut applied = 0_usize;

        let (old, now) = (self.appearance, new.appearance);
        let looks = [
            (old.accent_mode != now.accent_mode)
                .then_some(AppearanceChange::AccentMode(now.accent_mode)),
            (old.accent != now.accent).then_some(AppearanceChange::Accent(now.accent)),
            (old.secondary_mode != now.secondary_mode)
                .then_some(AppearanceChange::SecondaryMode(now.secondary_mode)),
            (old.harmony != now.harmony).then_some(AppearanceChange::Harmony(now.harmony)),
            (old.widget_icons != now.widget_icons)
                .then_some(AppearanceChange::WidgetIcons(now.widget_icons)),
            (old.panel_shape != now.panel_shape)
                .then_some(AppearanceChange::PanelShape(now.panel_shape)),
            (old.edge_filler != now.edge_filler)
                .then_some(AppearanceChange::EdgeFiller(now.edge_filler)),
            (old.secondary != now.secondary).then_some(AppearanceChange::Secondary(now.secondary)),
            (old.text_mode != now.text_mode).then_some(AppearanceChange::TextMode(now.text_mode)),
            (old.text != now.text).then_some(AppearanceChange::Text(now.text)),
            (old.label_mode != now.label_mode)
                .then_some(AppearanceChange::LabelMode(now.label_mode)),
            (old.label != now.label).then_some(AppearanceChange::Label(now.label)),
            (old.background != now.background)
                .then_some(AppearanceChange::Background(now.background)),
            (old.opacity != now.opacity).then_some(AppearanceChange::Opacity(now.opacity)),
            (old.theme != now.theme).then_some(AppearanceChange::Theme(now.theme)),
            (old.backdrop != now.backdrop).then_some(AppearanceChange::Backdrop(now.backdrop)),
            (old.backdrop_behind_icons != now.backdrop_behind_icons).then_some(
                AppearanceChange::BackdropBehindIcons(now.backdrop_behind_icons),
            ),
            (old.backdrop_area != now.backdrop_area)
                .then_some(AppearanceChange::BackdropArea(now.backdrop_area)),
        ];
        for change in looks.into_iter().flatten() {
            self.set_appearance(change);
            applied += 1;
        }
        // No page sets this one: the widgets read it as they draw.
        if old.animations != now.animations || old.motion != now.motion {
            self.set_motion(now.animations, now.motion);
            for &key in self.widgets.keys() {
                widget::change(key, Change::Redraw);
            }
            applied += 1;
        }
        if self.backdrop_picture != new.backdrop_picture {
            self.backdrop_picture = new.backdrop_picture;
            self.request_wallpaper_backdrops();
            self.show_desktop_backdrop();
            self.request_colours();
            applied += 1;
        }

        let (old, now) = (self.user_fonts.clone(), new.fonts);
        let roles = [
            (Role::Settings, &old.settings, &now.settings),
            (Role::WidgetText, &old.widget_text, &now.widget_text),
            (
                Role::WidgetDisplay,
                &old.widget_display,
                &now.widget_display,
            ),
            (Role::WidgetMono, &old.widget_mono, &now.widget_mono),
            (Role::DockLabels, &old.dock_labels, &now.dock_labels),
        ];
        for (role, was, is) in roles {
            if was != is {
                self.set_fonts(ipc::FontsChange::Role(role, is.clone()));
                applied += 1;
            }
        }
        if old.emoji != now.emoji {
            self.set_fonts(ipc::FontsChange::Emoji(now.emoji));
            applied += 1;
        }
        if old.use_my_fonts_in_every_skin != now.use_my_fonts_in_every_skin {
            self.set_fonts(ipc::FontsChange::UseMyFontsInEverySkin(
                now.use_my_fonts_in_every_skin,
            ));
            applied += 1;
        }

        let (old, now) = (self.startup, new.startup);
        let seconds = |d: Duration| u32::try_from(d.as_secs()).unwrap_or(u32::MAX);
        let starts = [
            (self.start_with_windows.on != now.start_with_windows)
                .then_some(ipc::StartupChange::StartWithWindows(now.start_with_windows)),
            (old.start_delay != now.start_delay)
                .then_some(ipc::StartupChange::StartDelay(seconds(now.start_delay))),
            (old.restore_session != now.restore_session)
                .then_some(ipc::StartupChange::RestoreSession(now.restore_session)),
            (old.show_cached_values != now.show_cached_values)
                .then_some(ipc::StartupChange::ShowCachedValues(now.show_cached_values)),
        ];
        for change in starts.into_iter().flatten() {
            self.set_startup(change);
            applied += 1;
        }

        let (old, now) = (self.recovery, new.recovery);
        let recovers = [
            (old.auto_restart != now.auto_restart)
                .then_some(ipc::RecoveryChange::AutoRestart(now.auto_restart)),
            (old.max_restarts != now.max_restarts)
                .then_some(ipc::RecoveryChange::MaxRestarts(now.max_restarts)),
            (old.hang_timeout != now.hang_timeout)
                .then_some(ipc::RecoveryChange::HangTimeout(seconds(now.hang_timeout))),
        ];
        for change in recovers.into_iter().flatten() {
            self.set_recovery(change);
            applied += 1;
        }

        if self.logging != new.logging {
            self.logging = new.logging;
            crate::startup::apply_log_levels(&self.log, &self.logging, false);
            applied += 1;
        }
        self.updater.set(new.update);
        if self.privacy != new.privacy {
            if self.privacy.allow_network != new.privacy.allow_network {
                let now = if new.privacy.allow_network {
                    "on"
                } else {
                    "off"
                };
                tracing::info!(target: "activity", "the network was switched {now} in config.toml");
            }
            self.apply_privacy(new.privacy);
            applied += 1;
        }
        self.from_file = false;
        applied
    }

    fn backdrop_source(&self) -> Option<(PathBuf, BackdropArea)> {
        (self.appearance.backdrop == Backdrop::Picture)
            .then(|| self.backdrop_picture.as_ref().map(|p| self.data.join(p)))
            .flatten()
            .map(|picture| (picture, self.appearance.backdrop_area))
    }

    /// Has the backdrop's colours found, while the accent comes from it.
    fn request_colours(&self) {
        if self.appearance.accent_mode == AccentMode::Backdrop {
            let picture = self.backdrop_source().map(|(picture, _)| picture);
            self.backdrops.request_colours(picture);
        }
    }

    /// Draws in the colours found in the backdrop, if they are others than
    /// before.
    fn follow_backdrop_colours(&mut self) {
        let found = backdrop::colours(&self.bus);
        if found.is_none() || found == self.appearance.found {
            return;
        }
        self.appearance.found = found;
        self.global.set(self.appearance);
        if self.appearance.accent_mode == AccentMode::Backdrop {
            tracing::info!(target: "activity", "the accent and secondary colour follow the backdrop");
            for &key in self.widgets.keys() {
                widget::change(key, Change::Redraw);
            }
            self.send_settings_state();
        }
    }

    /// Asks every acrylic, Mica and solid widget for a new panel: what is
    /// behind them changed.
    fn request_wallpaper_backdrops(&self) {
        for &key in self.widgets.keys() {
            if self
                .background_of(key)
                .is_some_and(Background::follows_wallpaper)
            {
                self.request_backdrop(key);
            }
        }
    }

    /// Copies the picture at `path` into `wallpapers/` on a thread of its
    /// own (it is read, checked and decoded); [`Self::backdrop_imported`]
    /// takes the answer.
    fn import_backdrop(&mut self, path: String) {
        tracing::info!(target: "activity", "settings: import a backdrop picture");
        let data = self.data.clone();
        let answer = Arc::clone(&self.imported);
        let started = std::thread::Builder::new()
            .name("backdrop-import".into())
            .spawn(move || {
                let result = backdrop::import(&data, Path::new(&path));
                *answer.lock().unwrap_or_else(|e| e.into_inner()) = Some(result);
                widget::notify_settings();
            });
        if let Err(e) = started {
            self.backdrop_imported(Err(format!("The picture could not be copied in: {e}")));
        }
    }

    /// Puts the backdrop picture across the desktop, under the widgets,
    /// while it is the backdrop; takes it away otherwise. The picture is
    /// made on a thread of its own; [`Self::desktop_backdrop_made`] shows it.
    fn show_desktop_backdrop(&mut self) {
        self.desktop_asked += 1;
        let Some((picture, area)) = self.backdrop_source() else {
            if let Err(e) = widget::set_desktop_backdrop(None, false) {
                tracing::error!(target: "render", "the desktop backdrop could not be taken away: {e}");
            }
            return;
        };
        let asked = self.desktop_asked;
        self.desktop_pending = true;
        let answer = Arc::clone(&self.desktop);
        let started = std::thread::Builder::new()
            .name("desktop-backdrop".into())
            .spawn(move || {
                let made = backdrop::desktop(&picture, area, &widget::monitor_info());
                *answer.lock().unwrap_or_else(|e| e.into_inner()) = Some((asked, made));
                widget::notify_settings();
            });
        if let Err(e) = started {
            self.desktop_backdrop_made(asked, Err(format!("its thread could not start: {e}")));
        }
    }

    /// A desktop backdrop was made for the ask numbered `asked`: shown if
    /// it is still the one wanted.
    fn desktop_backdrop_made(&mut self, asked: u64, picture: DesktopPicture) {
        if asked != self.desktop_asked {
            return;
        }
        self.desktop_pending = false;
        if self.backdrop_source().is_none() {
            return;
        }
        let behind = self.appearance.backdrop_behind_icons;
        let shown = picture.and_then(|(rect, rgba)| {
            widget::set_desktop_backdrop(Some((rect, &rgba)), behind).map_err(|e| e.to_string())
        });
        if let Err(why) = shown {
            tracing::warn!(target: "render", "the desktop backdrop could not be shown: {why}");
            self.backdrop_note = Some(backdrop::BACKDROP_NOTE.to_string());
            self.send_settings_state();
        }
    }

    /// A copy has ended: use the picture, or say why not.
    fn backdrop_imported(&mut self, imported: Result<String, String>) {
        match imported {
            Ok(picture) => {
                self.backdrop_note = None;
                self.backdrop_picture = Some(picture.clone());
                self.appearance.backdrop = Backdrop::Picture;
                self.global.set(self.appearance);
                if self
                    .saver
                    .send
                    .try_send(Save::BackdropPicture(picture))
                    .is_err()
                {
                    tracing::error!(
                        target: "error",
                        "the backdrop picture was not saved: earlier changes are still being written"
                    );
                }
                self.saver.save_appearance(self.appearance);
                self.request_wallpaper_backdrops();
                self.show_desktop_backdrop();
                self.request_colours();
            }
            Err(why) => {
                tracing::warn!(target: "error", "{why}");
                self.backdrop_note = Some(why);
            }
        }
        self.send_settings_state();
    }

    /// What the widget `key`'s panel is made of: its own choice or
    /// `[appearance]`'s.
    fn background_of(&self, key: WidgetKey) -> Option<Background> {
        self.widgets.get(&key).map(|shown| shown.background.get())
    }

    /// Asks the backdrop thread for the widget `key`'s panel picture, for
    /// where it is now, or for a solid one how bright it is there; a
    /// transparent panel lets the last one go.
    fn request_backdrop(&self, key: WidgetKey) {
        let Some(shown) = self.widgets.get(&key) else {
            return;
        };
        let id = shown.placed.id.to_string();
        let source = match shown.background.get() {
            Background::Acrylic => Source::Wallpaper(
                zenith_render::backdrop::Material::Acrylic,
                self.backdrop_source(),
            ),
            Background::Mica => Source::Wallpaper(
                zenith_render::backdrop::Material::Mica,
                self.backdrop_source(),
            ),
            Background::Image => match &shown.placed.background_image {
                Some(path) => Source::Picture(path.into()),
                None => {
                    self.bus.publish(vec![(
                        backdrop::key(&id),
                        Value::Unavailable(backdrop::NO_PICTURE.into()),
                    )]);
                    return;
                }
            },
            Background::Solid => Source::Brightness(self.backdrop_source()),
            Background::Transparent => {
                if self.bus.get(&backdrop::key(&id)).is_some() {
                    self.bus
                        .publish(vec![(backdrop::key(&id), Value::Unavailable("".into()))]);
                }
                return;
            }
        };
        let Some(mut rect) = widget::rect(key) else {
            return;
        };
        if dock::is_dock(&shown.definition) {
            // Only what is behind the bar, not behind its clear window.
            let scale = widget::dpi(key).unwrap_or(96) as f32 / 96.0;
            let size = (rect.right - rect.left, rect.bottom - rect.top);
            let (x, y, w, h) = Dock::of(&shown.placed.settings).panel(
                separators(&shown.dock).into_iter(),
                (size.0 as f32, size.1 as f32),
                scale,
            );
            rect = PxRect {
                left: rect.left + x,
                top: rect.top + y,
                right: rect.left + x + w,
                bottom: rect.top + y + h,
            };
        }
        let panel = Theme::nova().color(Token::Bg);
        self.backdrops.request(Job {
            id,
            source,
            rect,
            scale: widget::dpi(key).unwrap_or(96) as f32 / 96.0,
            panel,
        });
    }

    /// A copy of the widget `key` a little down and across from it, with
    /// the same name, accent and settings, unlocked and ready to change.
    fn duplicate(&mut self, key: WidgetKey) {
        let (Some(original), Some(rect)) = (self.widgets.get(&key), widget::rect(key)) else {
            return;
        };
        let type_id = original.placed.type_id.clone();
        if !self.room_for(type_id.as_str()) {
            return;
        }
        let Some(original) = self.widgets.get(&key) else {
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

    /// True when another widget of `type_id` may be made. At the limit of
    /// [`ipc::most_of`] it, hidden ones counted, it says so in a notice
    /// and to the settings window, and makes nothing.
    fn room_for(&mut self, type_id: &str) -> bool {
        let have = self
            .widgets
            .values()
            .filter(|shown| shown.placed.type_id.as_str() == type_id)
            .count();
        if have < ipc::most_of(type_id) {
            return true;
        }
        let reason = format!("{}. Remove one to add another.", ipc::full_hint(type_id));
        tracing::info!(target: "activity", "no more {type_id} widgets: {have} is the limit");
        self.notify(&reason);
        self.settings.send(Message::Refused { reason });
        false
    }

    /// Tells the user of each chosen font that had to be replaced since
    /// the last call.
    fn report_missing_fonts(&mut self) {
        let notices = self.fonts.borrow_mut().take_notices();
        for notice in notices {
            self.notify(&format!(
                "{} isn't installed on this PC. Using {} instead.",
                notice.wanted.name(),
                notice.using.name()
            ));
        }
    }

    /// The widget took the look numbered `option` (a clock's face): its
    /// `[instance.settings]` names it, and it is at that look's own size.
    fn chose(&mut self, key: WidgetKey, option: usize) {
        let Some(shown) = self.widgets.get_mut(&key) else {
            return;
        };
        // The widget plays it already.
        if shown.console.is_on() {
            if let Some(id) = shown.console.one() {
                self.set_own(key, consoles::COLLECTION, Setting::Text(id));
            }
            return;
        }
        let Some(looks) = shown.definition.looks.clone() else {
            return;
        };
        let Some((value, _)) = looks.options.get(option) else {
            return;
        };
        if option == looks.current {
            return;
        }
        shown
            .placed
            .settings
            .insert(looks.setting, Setting::Text(value.clone()));
        if let Some(definition) = definition_of(&shown.placed.type_id, &shown.placed.settings) {
            if !same_shape(&definition, &shown.definition) {
                shown.placed.size = None;
            }
            shown.definition = definition;
        }
        if let Some(instance) = self.instances.get_mut(WidgetId(key)) {
            instance.settings.clone_from(&shown.placed.settings);
        }
    }

    /// Sets one of a widget's own settings, if its definition has it and
    /// can hold `value`; says whether it did.
    fn set_own(&mut self, key: WidgetKey, setting: &str, value: Setting) -> bool {
        let Some(shown) = self.widgets.get_mut(&key) else {
            return false;
        };
        let known = can_hold(&shown.definition, setting, &value);
        if !known {
            tracing::warn!(
                target: "activity",
                "settings: {} has no setting {setting} that can be what was asked",
                shown.placed.type_id
            );
            return false;
        }
        shown
            .placed
            .settings
            .insert(setting.to_owned(), value.clone());
        // A corner has its marks or a reflection, never both (FEAT-0117).
        let instead = match (setting, &value) {
            ("reflection", Setting::Text(lies)) if lies != "off" => Some(("corner", "none")),
            ("corner", Setting::Text(mark)) if mark != "none" => Some(("reflection", "off")),
            _ => None,
        };
        let instead = instead.filter(|(other, _)| {
            let has = |choice: &zenith_render::Looks| choice.setting == *other;
            shown.definition.choices.iter().any(has)
        });
        if let Some((other, off)) = instead {
            shown
                .placed
                .settings
                .insert(other.to_owned(), Setting::Text(off.into()));
        }
        if setting == consoles::COLLECTION {
            shown.console.tell(&shown.placed.settings);
        }
        // A setting its definition is made from (a clock's date): the
        // widget is drawn from the new one, at its own size if that is
        // another.
        if let Some(definition) = definition_of(&shown.placed.type_id, &shown.placed.settings) {
            if definition.size != shown.definition.size {
                shown.placed.size = None;
            }
            shown.definition = definition;
        }
        if let Some(instance) = self.instances.get_mut(WidgetId(key)) {
            instance.settings.insert(setting.to_owned(), value);
            if let Some((other, off)) = instead {
                instance
                    .settings
                    .insert(other.to_owned(), Setting::Text(off.into()));
            }
        }
        // Its heading and its dot may be another's now (`crate::place`).
        if let Some(shown) = self.widgets.get(&key)
            && place::is_placed(&shown.definition)
            && let Some(instance) = self.instances.get_mut(WidgetId(key))
        {
            let id = instance.id.to_string();
            let shared = self.location.place();
            let told = place::told(&id, &shown.definition, &instance.settings, shared);
            self.bus.publish(told);
        }
        // The window is told of the setting first.
        self.docks_moved |= DOCK_SHOWN_BY.contains(&setting);
        true
    }

    /// Reads every widget's place from where its window is.
    fn locate_all(&mut self) {
        let monitors = work_areas();
        for (key, shown) in &mut self.widgets {
            locate(*key, &mut shown.placed, &monitors);
        }
    }

    /// The dock `key` no longer hides itself.
    fn stop_hiding(&mut self, key: WidgetKey) {
        let hides = self.widgets.get(&key).is_some_and(|shown| {
            dock::is_dock(&shown.definition)
                && Dock::of(&shown.placed.settings).hides.when != AutoHide::Never
        });
        if hides && self.set_own(key, "auto_hide", Setting::Text("never".into())) {
            widget::change(key, Change::Option("auto_hide".into(), "never".into()));
        }
    }

    /// Reads what the dock `key` has on it from its settings, has its icons
    /// fetched for the scale it is shown at, and puts it in its place. One
    /// that never had an item is given its first ones.
    fn show_dock(&mut self, key: WidgetKey) {
        let Some(shown) = self.widgets.get(&key) else {
            return;
        };
        if !dock::is_dock(&shown.definition) {
            return;
        }
        let id = shown.placed.id.to_string();
        let items = match dock::items(&shown.placed.settings) {
            None => {
                self.docks.first(&id);
                Vec::new()
            }
            Some((items, problems)) => {
                for why in problems {
                    tracing::warn!(target: "config", "{id}: {why}");
                }
                items
            }
        };
        shown
            .dock
            .fill(items, Dock::of(&shown.placed.settings).running);
        widget::accept_files(key);
        self.place_dock(key);
        self.watch_windows();
        let scale = widget::dpi(key).unwrap_or(96) as f32 / 96.0;
        if let Some(shown) = self.widgets.get(&key) {
            let dock = Dock::of(&shown.placed.settings);
            let side = (dock.largest() * scale).ceil() as u32;
            shown.dock.show(dock, side);
        }
    }

    /// Puts the dock `key` on its edge, in the middle or as far along as
    /// its setting says, as large as its items make it.
    fn place_dock(&mut self, key: WidgetKey) {
        let Some(shown) = self.widgets.get(&key) else {
            return;
        };
        if !dock::is_dock(&shown.definition) {
            return;
        }
        let monitors = widget::monitor_info();
        let on = monitors.get(shown.placed.monitor as usize);
        let Some(monitor) = on.or(monitors.first()) else {
            return;
        };
        let dock = Dock::of(&shown.placed.settings);
        let (w, h) = dock.size(separators(&shown.dock).into_iter());
        let scale = monitor.dpi as f32 / 96.0;
        let size = ((w * scale).ceil() as i32, (h * scale).ceil() as i32);
        let offset = match shown.placed.settings.get("offset") {
            Some(Setting::Integer(n)) => (*n).clamp(0, 100) as i32,
            _ => 50,
        };
        let gap = (DOCK_GAP * scale).round() as i32;
        let side = match dock.edge {
            Edge::Bottom => widget::Side::Below,
            Edge::Top => widget::Side::Above,
            Edge::Left => widget::Side::Left,
            Edge::Right => widget::Side::Right,
        };
        // One that hides itself leaves its place to the windows.
        let keeps = dock.reserve && dock.hides.when == AutoHide::Never && shown.visible;
        let thick = (dock.thickness() * scale).ceil() as i32 + 2 * gap;
        let kept_free = widget::reserve(key, keeps.then_some((monitor.full, side, thick)));
        // The work area is without that space by now, or will be.
        let within = kept_free.unwrap_or(monitor.work);
        let to = dock_place(dock.edge, offset, size, rect(within), gap);
        // Kept on the monitor the user gave it while that one is unplugged.
        let (kept, there) = (shown.placed.monitor, on.is_some());
        let at = PxRect {
            left: to.left,
            top: to.top,
            right: to.right,
            bottom: to.bottom,
        };
        if widget::rect(key) != Some(at) {
            widget::place(key, at, false);
        }
        if let Some(shown) = self.widgets.get_mut(&key) {
            locate(key, &mut shown.placed, &work_areas());
            if !there {
                shown.placed.monitor = kept;
            }
        }
        self.look_for_cover();
    }

    /// Tells the docks that hide from windows whether one is over them.
    fn look_for_cover(&self) {
        let mut places = None;
        for (key, shown) in &self.widgets {
            if !shown.visible || !dock::is_dock(&shown.definition) {
                continue;
            }
            let dock = Dock::of(&shown.placed.settings);
            if dock.hides.when != AutoHide::Covered {
                continue;
            }
            let Some(at) = widget::rect(*key) else {
                continue;
            };
            let scale = widget::dpi(*key).unwrap_or(96) as f32 / 96.0;
            let size = ((at.right - at.left) as f32, (at.bottom - at.top) as f32);
            let (x, y, w, h) = dock.panel(separators(&shown.dock).into_iter(), size, scale);
            let (left, top) = (at.left + x, at.top + y);
            let places = places.get_or_insert_with(|| self.docks.places());
            let covered = places.iter().any(|window| {
                window.left < left + w
                    && window.right > left
                    && window.top < top + h
                    && window.bottom > top
            });
            if shown.dock.covered.replace(covered) != covered {
                widget::nudge(*key);
            }
        }
    }

    fn place_docks(&mut self) {
        for key in self.widgets.keys().copied().collect::<Vec<_>>() {
            self.place_dock(key);
            if self
                .widgets
                .get(&key)
                .is_some_and(|s| dock::is_dock(&s.definition))
            {
                self.request_backdrop(key);
            }
        }
    }

    /// The dock `key` was dragged somewhere: it takes the nearest edge of
    /// the monitor it is on now.
    fn dock_dropped(&mut self, key: WidgetKey) {
        let (Some(shown), Some(at)) = (self.widgets.get(&key), widget::rect(key)) else {
            return;
        };
        if !dock::is_dock(&shown.definition) {
            return;
        }
        let was = Dock::of(&shown.placed.settings);
        let scale = widget::dpi(key).unwrap_or(96) as f32 / 96.0;
        let size = ((at.right - at.left) as f32, (at.bottom - at.top) as f32);
        // Its bar is what the user dragged, not the clear window.
        let (x, y, w, h) = was.panel(separators(&shown.dock).into_iter(), size, scale);
        let middle = (at.left + x + w / 2, at.top + y + h / 2);
        let areas = work_areas();
        let Some(work) = areas.get(shown.placed.monitor as usize) else {
            return;
        };
        // It is placed by its whole window, so that is what goes along.
        let long = if was.edge.lies() { size.0 } else { size.1 };
        let (edge, offset) = nearest_edge(middle, *work, (long as i32, 0));
        for (setting, value) in [
            ("edge", Setting::Text(edge.as_str().into())),
            ("offset", Setting::Integer(i64::from(offset))),
        ] {
            if self.set_own(key, setting, value.clone()) {
                widget::change(
                    key,
                    match value {
                        Setting::Text(text) => Change::Option(setting.into(), text),
                        _ => Change::Number(setting.into(), i64::from(offset)),
                    },
                );
            }
        }
        self.docks_moved = false;
        self.place_dock(key);
    }

    /// The user asked for command `n` of the picked item of the dock `key`.
    fn dock_command(&mut self, key: WidgetKey, n: usize) {
        let was_open = self.close_folder();
        let Some(shown) = self.widgets.get_mut(&key) else {
            return;
        };
        let Some(command) = shown.dock.command(n) else {
            return;
        };
        if command == dock::Command::Undo {
            self.undo_take_off(key);
            return;
        }
        let Some((at, item)) = shown.dock.picked() else {
            return;
        };
        // What runs already is no pack's doing.
        let approved = at >= shown.dock.own.get()
            || item
                .identity()
                .is_none_or(|identity| self.approvals.allows_open(&identity));
        // The icon of what is open, clicked again, only closes it.
        let again = was_open.is_some_and(|was| was == (key, item.clone()));
        if item.kind == dock::Kind::Folder
            && matches!(command, dock::Command::Click | dock::Command::Open)
        {
            if again {
                return;
            }
            let (view, order) = folder::chosen(&shown.placed.settings);
            if let folder::View::As(spread) = view {
                let id = shown.placed.id.to_string();
                let scale = widget::dpi(key).unwrap_or(96) as f32 / 96.0;
                let (cards, _) = folder::previews(&shown.placed.settings, false);
                let most = spread.most(false).unwrap_or(1);
                let spread = self.fitting(key, spread, most, false);
                self.docks
                    .read_folder(&id, item, (spread, order), (scale, cards), approved);
                return;
            }
        }
        if command == dock::Command::Click
            && let Some(spread) = Dock::of(&shown.placed.settings).windows_view
            && let Some((windows, names)) = shown.dock.several()
        {
            if !again {
                self.show_windows(key, (at, item), windows, names, spread);
            }
            return;
        }
        let (window, minimise) = match command {
            dock::Command::Click => (shown.dock.windows().first().copied(), true),
            dock::Command::Show(window) => (Some(window), false),
            _ => (None, false),
        };
        // One closed a moment ago is opened again, as the user asked.
        if let Some(window) = window
            && self.move_window(key, &item, window, minimise)
        {
            return;
        }
        let Some(shown) = self.widgets.get_mut(&key) else {
            return;
        };
        match command {
            // One picked from the list is another's window by now, or none.
            dock::Command::Show(_) | dock::Command::Undo => {}
            dock::Command::Open | dock::Command::Click if item.target == "settings" => {
                self.open_settings();
            }
            dock::Command::Open | dock::Command::Click | dock::Command::OpenInExplorer => {
                dock::open(item, false, approved, &self.docks.answers)
            }
            dock::Command::OpenAsAdministrator => {
                dock::open(item, true, approved, &self.docks.answers);
            }
            dock::Command::ShowInFolder => dock::show_in_folder(&item),
            dock::Command::ChangeIcon => {
                self.docks.change_icon(&shown.placed.id.to_string(), item);
            }
            dock::Command::ResetIcon => {
                if let Some(items) = dock::with_icon(&shown.placed.settings, &item, "") {
                    tracing::info!(target: "activity", "dock: {item:?} has its app's icon again");
                    self.set_dock_items(key, items, &[]);
                }
            }
            dock::Command::Close => {
                tracing::info!(target: "activity", "dock: {item:?} asked to close");
                for window in shown.dock.windows() {
                    if let Err(e) = app_windows::close(window)
                        && e.kind() != std::io::ErrorKind::NotFound
                    {
                        let code = e.raw_os_error();
                        tracing::error!(target: "error", "dock: {item:?} can't be closed ({code:?})");
                        self.notify(&dock::not_let("close", &item));
                        break;
                    }
                }
            }
            dock::Command::ForceClose => {
                if let Some(app) = shown.dock.program() {
                    dock::force_close(item, app, &self.docks.answers);
                }
            }
            dock::Command::Remove => self.take_off_dock(key, at),
            dock::Command::Keep => self.keep_on_dock(key, &item, usize::MAX),
        }
    }

    /// Puts `item`, which is on the dock `key` only because it runs, among
    /// the user's items there, before the one at `place`.
    fn keep_on_dock(&mut self, key: WidgetKey, item: &dock::Item, place: usize) {
        let Some(shown) = self.widgets.get(&key) else {
            return;
        };
        let new = std::slice::from_ref(item);
        let (items, fit) = dock::with_dropped(&shown.placed.settings, place, new);
        if fit == 0 {
            self.notify(&too_many());
            return;
        }
        tracing::info!(target: "activity", "dock: {item:?} kept");
        // Not on it twice until the next look.
        shown.dock.extras.borrow_mut().retain(|extra| extra != item);
        self.set_dock_items(key, items, new);
    }

    /// Brings the window `window` of the app `item` on the dock `key` to the
    /// front, or minimises it if it is there and may be: false if it is gone.
    fn move_window(
        &mut self,
        key: WidgetKey,
        item: &dock::Item,
        window: isize,
        minimise: bool,
    ) -> bool {
        // A second click while it is on its way ends that at once.
        if self.docks.end_effect(window) {
            return true;
        }
        let Some(shown) = self.widgets.get(&key) else {
            return false;
        };
        let look = Dock::of(&shown.placed.settings);
        let plays = look.window_effect != WindowEffect::None;
        if let (Some(mut spot), Some(at)) = (shown.dock.spot.get(), widget::rect(key))
            && plays
            && app_windows::will_move(window, minimise)
        {
            spot.icon.x += at.left as f32;
            spot.icon.y += at.top as f32;
            self.docks
                .move_window(item.clone(), window, minimise, spot, &look);
            return true;
        }
        match app_windows::show_or_minimise(window, minimise) {
            Ok(how) => tracing::info!(target: "activity", "dock: {item:?} {how:?}"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return false,
            Err(e) => {
                let code = e.raw_os_error();
                tracing::error!(target: "error", "dock: {item:?} did not come forward ({code:?})");
                self.notify(&dock::not_let("move", item));
            }
        }
        true
    }

    /// The item shown at `at` of the dock `key` is no longer on it, and can
    /// be put back.
    fn take_off_dock(&mut self, key: WidgetKey, at: usize) {
        self.close_folder();
        let Some(shown) = self.widgets.get(&key) else {
            return;
        };
        // An app that only runs is there for as long as it does.
        let own = at < shown.dock.own.get();
        let item = shown.dock.items.borrow().get(at).cloned();
        let left = own.then(|| dock::without(&shown.placed.settings, at));
        let left = left.flatten();
        let (Some(item), Some((items, removed))) = (item, left) else {
            return;
        };
        tracing::info!(target: "activity", "dock: {item:?} removed");
        shown.dock.removed.replace(Some(removed));
        self.set_dock_items(key, items, &[]);
        widget::change(key, Change::Redraw);
    }

    /// Puts back what was last taken off the dock `key`.
    fn undo_take_off(&mut self, key: WidgetKey) {
        let Some(shown) = self.widgets.get(&key) else {
            return;
        };
        let Some(removed) = shown.dock.removed.take() else {
            return;
        };
        match dock::put_back(&shown.placed.settings, &removed) {
            Some(items) => {
                tracing::info!(target: "activity", "dock: the item removed last is back");
                self.set_dock_items(key, items, &[]);
            }
            None => self.notify(&too_many()),
        }
        widget::change(key, Change::Redraw);
    }

    /// Closes the folder that is open: the dock it is on and which it was.
    fn close_folder(&mut self) -> Option<(WidgetKey, dock::Item)> {
        let open = self.folder.take()?;
        if let Some(larger) = open.larger.window {
            widget::change(larger, Change::Remove);
        }
        // Played out first, if it opened by an animation.
        widget::change(open.window, Change::Remove);
        if let Some(shown) = self.widgets.get(&open.dock) {
            shown.dock.held.set(false);
            widget::nudge(open.dock);
        }
        Some((open.dock, open.item))
    }

    /// Shows the folder `item` of the dock `key`, as it was read, beside its
    /// icon.
    fn show_folder(
        &mut self,
        key: WidgetKey,
        item: dock::Item,
        listing: Arc<folder::Listing>,
        spread: Spread,
    ) {
        let view = FolderView {
            title: item.label.clone(),
            entries: listing.entries(),
            left_out: listing.left_out.clone(),
            // Reading it, how much there is was not known.
            spread: if listing.names.is_empty() {
                Spread::Grid
            } else {
                spread
            },
            ..FolderView::default()
        };
        let icons = Arc::clone(&listing.icons);
        self.show_view(key, item, view, icons, Has::Folder(listing));
    }

    /// Shows the `windows` of the app `item`, called `names`, beside its
    /// icon, the one at `at` on the dock `key`.
    fn show_windows(
        &mut self,
        key: WidgetKey,
        (at, item): (usize, dock::Item),
        windows: Vec<isize>,
        names: Vec<String>,
        spread: Spread,
    ) {
        let id = self
            .widgets
            .get(&key)
            .map(|shown| shown.placed.id.to_string());
        let items = id.and_then(|id| self.bus.get(&dock::key(&id)));
        let icon = items.and_then(|items| dock::icon_of(&items, at));
        let entry = |name: String| FolderEntry {
            name: name.into(),
            icon: icon.clone(),
            picture: None,
        };
        let view = FolderView {
            title: item.label.clone(),
            entries: names.into_iter().map(entry).collect(),
            spread: self.fitting(key, spread, windows.len(), true),
            windows: true,
            ..FolderView::default()
        };
        tracing::info!(target: "activity", "dock: {item:?} shown, {} windows", windows.len());
        let arrivals = Arc::<folder::Arrivals>::default();
        let scale = widget::dpi(key).unwrap_or(96) as f32 / 96.0;
        // As large as the largest view has them.
        let most = ((420.0 * scale) as u32, (260.0 * scale) as u32);
        let shown = self.widgets.get(&key);
        if shown.is_some_and(|shown| folder::previews(&shown.placed.settings, true).0) {
            self.docks
                .picture_windows(windows.clone(), most, Arc::clone(&arrivals));
        }
        self.show_view(key, item, view, arrivals, Has::Windows(windows));
    }

    /// `spread`, or what `count` entries are shown as instead beside the
    /// item of the dock `key` that was clicked.
    fn fitting(&self, key: WidgetKey, spread: Spread, count: usize, windows: bool) -> Spread {
        let place = self.widgets.get(&key).and_then(|shown| {
            let work = work_area(shown.placed.monitor as usize)?;
            Some((shown.dock.beside.get()?, widget::rect(key)?, work))
        });
        let Some((((x, y), edge), at, work)) = place else {
            return Spread::Grid;
        };
        let scale = widget::dpi(key).unwrap_or(96) as f32 / 96.0;
        let (x, y) = (at.left as f32 + x, at.top as f32 + y);
        let (wide, high) = (work.right - work.left, work.bottom - work.top);
        let (wide, high) = match edge {
            Edge::Bottom => (wide as f32, y - work.top as f32),
            Edge::Top => (wide as f32, work.bottom as f32 - y),
            Edge::Left => (work.right as f32 - x, high as f32),
            Edge::Right => (x - work.left as f32, high as f32),
        };
        spread.fitting(count, windows, edge, (wide / scale, high / scale))
    }

    /// Opens a window with `view` beside the icon of `item` on the dock `key`.
    fn show_view(
        &mut self,
        key: WidgetKey,
        item: dock::Item,
        view: FolderView,
        arrivals: Arc<folder::Arrivals>,
        has: Has,
    ) {
        self.close_folder();
        let Some(shown) = self.widgets.get(&key).filter(|shown| shown.visible) else {
            arrivals.close();
            return;
        };
        let place = (
            shown.dock.beside.get(),
            widget::rect(key),
            shown.dock.theme(),
            work_area(shown.placed.monitor as usize),
        );
        let (Some(((x, y), edge)), Some(at), Some(theme), Some(work)) = place else {
            arrivals.close();
            return;
        };
        let scale = widget::dpi(key).unwrap_or(96) as f32 / 96.0;
        let view = FolderView {
            edge,
            opening: folder::opening(&shown.placed.settings, view.windows),
            ..view
        };
        let role = Role::DockLabels;
        let font = self.user_fonts.resolve(role, None, None, None);
        let face = self.fonts.borrow_mut().face(&font, role);
        let (_, larger) = folder::previews(&shown.placed.settings, view.windows);
        let entries = view.entries.clone();
        let mut content = FolderWindow::new(
            view,
            arrivals,
            (face, Rc::clone(&self.fonts)),
            theme,
            self.appearance.animations && system::animations_enabled(),
        );
        let beside = (at.left as f32 + x, at.top as f32 + y);
        let (x, y) = content.corner(beside, work, scale);
        let about = shown.about();
        self.next_folder += 1;
        let window = self.next_folder;
        if larger {
            content.tell_of_rest(self.docks.rests(window));
        }
        let options = WidgetOptions {
            label: item.label.clone(),
            about,
            x,
            y,
            z_order: widget::ZOrder::Topmost,
            // All of it is there to be clicked, nothing to drag it by.
            locked: true,
            click_through: false,
            visible: true,
            nth: 0,
            size: None,
            opacity: 100,
            popup: true,
        };
        if let Err(e) = widget::add(window, Box::new(content), options) {
            tracing::error!(target: "error", "the folder could not be shown: {e}");
            return;
        }
        if let Some(shown) = self.widgets.get(&key) {
            shown.dock.held.set(true);
            widget::nudge(key);
        }
        self.folder = Some(OpenFolder {
            window,
            dock: key,
            item,
            has,
            entries,
            theme,
            larger: LargerPreview::default(),
        });
    }

    /// In the view `window` the pointer rests on this entry, or on none.
    fn pointer_rests(&mut self, window: WidgetKey, on: Option<(usize, (i32, i32))>) {
        let Some(open) = self.folder.as_mut().filter(|open| open.window == window) else {
            return;
        };
        open.larger.wanted = on;
        if let Some(shown) = open.larger.window.take() {
            widget::change(shown, Change::Remove);
        }
        let Some((n, _)) = on else {
            return;
        };
        if open.larger.ask.is_none() {
            let scale = widget::dpi(window).unwrap_or(96) as f32 / 96.0;
            open.larger.ask = self.docks.larger_pictures(window, open.has.clone(), scale);
        }
        if let Some(ask) = &open.larger.ask {
            // Its thread ends only once this is gone.
            let _ = ask.send(n);
        }
    }

    /// Shows the larger `picture` of the entry `n` of the view `window`
    /// beside it, if it is still wanted (dock.md §4.13).
    fn show_larger(&mut self, window: WidgetKey, n: usize, picture: Arc<ImageRef>) {
        let role = Role::DockLabels;
        let font = self.user_fonts.resolve(role, None, None, None);
        let face = self.fonts.borrow_mut().face(&font, role);
        let animated = self.appearance.animations && system::animations_enabled();
        let Some(open) = self.folder.as_mut().filter(|open| open.window == window) else {
            return;
        };
        let Some((_, (_, y))) = open.larger.wanted.filter(|(wanted, _)| *wanted == n) else {
            return;
        };
        let dock = self.widgets.get(&open.dock);
        let place = (
            widget::rect(window),
            dock.and_then(|shown| work_area(shown.placed.monitor as usize)),
            open.entries.get(n).cloned(),
        );
        let (Some(at), Some(work), Some(entry)) = place else {
            return;
        };
        let scale = widget::dpi(window).unwrap_or(96) as f32 / 96.0;
        let larger = Larger {
            entry: FolderEntry {
                picture: Some(picture),
                ..entry
            },
        };
        let Some(((x, y), room)) = folder::beside(&larger, (at, work), at.top + y, scale) else {
            return;
        };
        let mut fonts = self.fonts.borrow_mut();
        let drawn = larger.draw(&face, &mut fonts, &open.theme, scale, room);
        drop(fonts);
        let Some(drawn) = drawn else {
            return;
        };
        let drawn = (drawn.width(), drawn.height(), drawn.take());
        self.next_folder += 1;
        let options = WidgetOptions {
            label: open.item.label.clone(),
            about: dock.map_or_else(String::new, Shown::about),
            x,
            y,
            z_order: widget::ZOrder::Topmost,
            locked: true,
            click_through: true,
            visible: true,
            nth: 0,
            size: None,
            opacity: 100,
            popup: false,
        };
        let content = Box::new(LargerWindow::new(drawn, animated));
        match widget::add(self.next_folder, content, options) {
            Ok(()) => open.larger.window = Some(self.next_folder),
            Err(e) => tracing::warn!(target: "render", "a larger preview could not be shown: {e}"),
        }
    }

    /// What the window `window` of a folder says; one that is closed already
    /// may still say something.
    fn folder_event(&mut self, window: WidgetKey, event: &WidgetEvent) {
        let Some(open) = self.folder.as_ref().filter(|open| open.window == window) else {
            return;
        };
        match (event, &open.has) {
            (WidgetEvent::Command(folder::EXPLORER), Has::Folder(listing)) => {
                dock::open_entry(listing.folder.clone(), &self.docks.answers);
            }
            (WidgetEvent::Command(n), Has::Folder(listing)) => {
                if let Some(path) = listing.paths.get(n - folder::ENTRY) {
                    dock::open_entry(path.clone(), &self.docks.answers);
                }
            }
            (WidgetEvent::Command(n), Has::Windows(windows)) => {
                let window = n
                    .checked_sub(folder::ENTRY)
                    .and_then(|n| windows.get(n).copied());
                if let (Some(window), Some((dock, item))) = (window, self.close_folder()) {
                    // One that is gone by now is no window to show.
                    self.move_window(dock, &item, window, false);
                }
                return;
            }
            (WidgetEvent::Dismissed | WidgetEvent::Visible(false), _) => {}
            _ => return,
        }
        self.close_folder();
    }

    /// The dialog changed what is on the dock `key`.
    fn choose_items(&mut self, key: WidgetKey, mut lists: Settings) {
        let Some(shown) = self.widgets.get(&key) else {
            return;
        };
        if !dock::is_dock(&shown.definition) {
            return;
        }
        let had = shown.placed.settings.get("items");
        match dock::chosen(lists.remove("items"), had) {
            Ok((items, new)) => self.set_dock_items(key, items, &new),
            Err(reason) => self.settings.send(Message::Refused { reason }),
        }
    }

    /// Puts `items` on the dock `key` in place of what is there. The `new`
    /// ones are the user's choice and open without asking.
    fn set_dock_items(&mut self, key: WidgetKey, items: Setting, new: &[dock::Item]) {
        let Some(shown) = self.widgets.get_mut(&key) else {
            return;
        };
        let settings = &mut shown.placed.settings;
        settings.insert("items".to_owned(), items);
        if let Some(instance) = self.instances.get_mut(WidgetId(key)) {
            instance.settings.clone_from(settings);
        }
        if !new.is_empty() {
            for identity in new.iter().filter_map(dock::Item::identity) {
                self.approvals.allow_open(identity);
            }
            self.save_approvals();
        }
        self.show_dock(key);
        self.request_backdrop(key);
        self.save_layout();
    }

    /// What the docks' threads had to say since the last time.
    fn heard_from_docks(&mut self) {
        let heard =
            std::mem::take(&mut *self.docks.answers.lock().unwrap_or_else(|e| e.into_inner()));
        for answer in heard {
            match answer {
                dock::Answer::First(id, items) => {
                    let empty = |key: &WidgetKey| {
                        let settings = &self.widgets[key].placed.settings;
                        !settings.contains_key("items")
                    };
                    if let Some(key) = self.key_of(&id).filter(empty) {
                        self.set_dock_items(key, dock::setting(&items), &items);
                    }
                }
                dock::Answer::Approved(identity) => {
                    self.approvals.allow_open(identity);
                    self.save_approvals();
                }
                dock::Answer::Known(id, item, now) => {
                    let Some(key) = self.key_of(&id) else {
                        continue;
                    };
                    let settings = &self.widgets[&key].placed.settings;
                    if let Some(items) = dock::with_target(settings, &item, &now) {
                        tracing::info!(target: "activity", "dock: {now:?} is kept by its Store name");
                        // The same app: what the user allowed stays allowed.
                        let allowed = item
                            .identity()
                            .is_some_and(|identity| self.approvals.allows_open(&identity));
                        let known = if allowed { vec![now] } else { Vec::new() };
                        self.set_dock_items(key, items, &known);
                    }
                }
                dock::Answer::Icon(id, item, name) => {
                    let Some(key) = self.key_of(&id) else {
                        continue;
                    };
                    let settings = &self.widgets[&key].placed.settings;
                    // Taken off meanwhile, it needs none.
                    if let Some(items) = dock::with_icon(settings, &item, &name) {
                        tracing::info!(target: "activity", "dock: {item:?} has an icon of the user's");
                        self.set_dock_items(key, items, &[]);
                    }
                }
                dock::Answer::Dropped(id, place, items, mut not) => {
                    let Some(key) = self.key_of(&id) else {
                        continue;
                    };
                    let settings = &self.widgets[&key].placed.settings;
                    let (all, fit) = dock::with_dropped(settings, place, &items);
                    not += items.len() - fit;
                    if fit > 0 {
                        for item in &items[..fit] {
                            tracing::info!(target: "activity", "dock: {item:?} added");
                        }
                        self.set_dock_items(key, all, &items[..fit]);
                    }
                    if not > 0 {
                        self.notify(&format!(
                            "{not} of what you dropped was not added. A dock takes files and folders, {} items at most.",
                            dock::MAX_ITEMS
                        ));
                    }
                }
                dock::Answer::Folder(id, item, listing, spread) => match self.key_of(&id) {
                    Some(key) => self.show_folder(key, item, listing, spread),
                    None => listing.icons.close(),
                },
                dock::Answer::FolderIcons => {
                    if let Some(open) = &self.folder {
                        widget::change(open.window, Change::Redraw);
                    }
                }
                dock::Answer::Rests(window, on) => self.pointer_rests(window, on),
                dock::Answer::Larger(window, n, picture) => {
                    if let Some(picture) = picture {
                        self.show_larger(window, n, picture);
                    }
                }
                dock::Answer::Extras(id, extras) => {
                    if let Some(key) = self.key_of(&id) {
                        self.widgets[&key].dock.extras.replace(extras);
                        self.show_dock(key);
                        self.request_backdrop(key);
                    }
                }
                dock::Answer::Places => self.look_for_cover(),
                dock::Answer::Packs => self.send_settings_state(),
                dock::Answer::Notice(text) => self.notify(&text),
            }
        }
    }

    /// The icon packs the dock `shown` can have, for its settings.
    fn icon_packs(&self, shown: &Shown) -> Option<ipc::ChoiceInfo> {
        if !dock::is_dock(&shown.definition) {
            return None;
        }
        let now = Dock::of(&shown.placed.settings).pack;
        let mut options = vec!["None".to_owned()];
        let packs = self.docks.packs.lock().unwrap_or_else(|e| e.into_inner());
        options.extend(packs.iter().cloned());
        // One that is not there, or not any more, is still what it has.
        if !now.is_empty() && !packs.contains(&now) {
            options.push(now.clone());
        }
        let current = options.iter().skip(1).position(|name| *name == now);
        Some(ipc::ChoiceInfo {
            setting: ICON_PACK.into(),
            title: "Icon Pack".into(),
            current: current.map_or(0, |n| n + 1) as u8,
            options,
        })
    }

    /// Follows the windows of apps while a dock is there to be seen.
    fn watch_windows(&mut self) {
        let docks: Vec<AutoHide> = self
            .widgets
            .values()
            .filter(|shown| shown.visible && dock::is_dock(&shown.definition))
            .map(|shown| Dock::of(&shown.placed.settings).hides.when)
            .collect();
        let places = docks.contains(&AutoHide::Covered);
        self.docks.watch(!docks.is_empty(), places);
    }

    /// Has Windows say when an app is full screen, while a dock is above
    /// the other windows; `again` after Explorer started anew.
    fn watch_full_screen(&self, again: bool) {
        let wanted = self.widgets.values().any(|shown| {
            dock::is_dock(&shown.definition) && shown.placed.z_order == layout::ZOrder::Topmost
        });
        widget::watch_full_screen(wanted, again);
    }

    /// An app is full screen on the monitor numbered `monitor`, or none is:
    /// the docks above the other windows there are out of its way.
    fn full_screen(&self, monitor: Option<usize>) {
        for (key, shown) in &self.widgets {
            if dock::is_dock(&shown.definition) {
                let covered = shown.placed.z_order == layout::ZOrder::Topmost
                    && monitor == Some(shown.placed.monitor as usize);
                widget::cover(*key, covered);
            }
        }
    }

    /// Sends the layout as it is now to the saver.
    fn save_layout(&mut self) {
        if std::mem::take(&mut self.docks_moved) {
            for key in self.widgets.keys().copied().collect::<Vec<_>>() {
                self.show_dock(key);
                self.request_backdrop(key);
            }
        }
        if self.frozen {
            tracing::debug!(
                target: "config",
                "{} is not written: it could not be read",
                layout::LAYOUT_FILE
            );
            return;
        }
        for shown in self.widgets.values_mut() {
            shown.note_place();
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
        self.last_saved = Some(instances.clone());
        self.saver.save(instances);
        self.send_settings_state();
    }

    /// Opens Settings, or brings it to the front; the user is told if it
    /// can't start.
    fn open_settings(&mut self) {
        // Its window would change what is not saved now.
        if let Some(safe) = &self.safe_mode {
            safe.ask();
            return;
        }
        if let Err(e) = self.settings.open() {
            tracing::error!(target: "error", "{e}");
            self.notify(&format!("{e}."));
        }
    }

    /// What the settings window sent.
    fn heard_from_settings(&mut self) {
        for inbound in self.settings.take() {
            match inbound {
                Inbound::Message(Message::Hello { version }) => {
                    if version == crate::VERSION {
                        tracing::info!(target: "activity", "settings: connected");
                    } else {
                        tracing::warn!(
                            target: "activity",
                            "settings: connected, but the window is version {version} and Zenith {}",
                            crate::VERSION
                        );
                    }
                    self.settings.send(Message::Welcome {
                        version: crate::VERSION.into(),
                    });
                    self.send_settings_state();
                    self.docks.look_for_packs();
                    // After the state, so the window knows the widget.
                    if let Some(id) = self.edit_pending.take() {
                        self.settings.send(Message::Edit { id });
                    }
                }
                Inbound::Message(Message::Subscribe) => {
                    self.subscribed = true;
                    // The user may have been in their folder.
                    self.docks.look_for_packs();
                    widget::report_presents(true);
                    let keys: Vec<WidgetKey> = self.widgets.keys().copied().collect();
                    for key in keys {
                        self.send_snapshot(key);
                    }
                }
                Inbound::Message(Message::Unsubscribe) => self.unsubscribe(),
                Inbound::Message(Message::Place { id, rect, done }) => {
                    if let Some(key) = self.key_of(&id) {
                        widget::place(
                            key,
                            PxRect {
                                left: rect.left,
                                top: rect.top,
                                right: rect.right,
                                bottom: rect.bottom,
                            },
                            done,
                        );
                    }
                }
                Inbound::Message(Message::Change { id, change }) => {
                    if let Some(key) = self.key_of(&id) {
                        self.change(key, change);
                    }
                }
                Inbound::Message(Message::AskLogs { id }) => {
                    let told = self
                        .key_of(&id)
                        .and_then(|key| self.widgets.get(&key))
                        .and_then(|shown| self.logs_told(shown).or_else(|| dock_told(shown)));
                    if let Some(told) = told {
                        self.settings.send(Message::Logs(Box::new(told)));
                    }
                }
                Inbound::Message(Message::Add { type_id }) => self.add_new(&type_id),
                Inbound::Message(Message::Gallery) => self.send_gallery(),
                Inbound::Message(Message::SetAppearance(change)) => self.set_appearance(change),
                Inbound::Message(Message::SetFonts(change)) => self.set_fonts(change),
                Inbound::Message(Message::SetStartup(change)) => self.set_startup(change),
                Inbound::Message(Message::SetRecovery(change)) => self.set_recovery(change),
                Inbound::Message(Message::SetPrivacy(change)) => self.set_privacy(change),
                Inbound::Message(Message::AskPrivacy) => self.send_privacy(),
                Inbound::Message(Message::FindPlace { query }) => {
                    // The words are not logged: they may be where the user lives.
                    tracing::info!(target: "activity", "settings: a place search");
                    self.location.find(query);
                    self.send_privacy();
                }
                Inbound::Message(Message::AskUpdate) => self.send_update(),
                Inbound::Message(Message::SetUpdate(update)) => {
                    tracing::info!(target: "activity", "settings: check for updates {}, channel {}", update.check.as_str(), update.channel.as_str());
                    self.updater.set(update);
                    if !self.from_file && self.saver.send.try_send(Save::Update(update)).is_err() {
                        tracing::error!(target: "error", "[update] was not saved: earlier changes are still being written");
                    }
                    self.send_update();
                }
                Inbound::Message(Message::Updater(ask)) => {
                    tracing::info!(target: "activity", "settings: updater, {}", ask.as_str());
                    match ask {
                        ipc::UpdateAsk::Check => self.updater.check(),
                        ipc::UpdateAsk::Install => {
                            let supervised = std::env::var_os(heartbeat::PIPE_ENV).is_some();
                            self.updater.install(supervised);
                        }
                        ipc::UpdateAsk::Cancel => self.updater.cancel(),
                        ipc::UpdateAsk::Notes => {
                            if let Some(link) = self.updater.notes().map(str::to_owned) {
                                let opened = std::thread::Builder::new()
                                    .name("open-link".into())
                                    .spawn(move || {
                                        if let Err(e) = zenith_platform_win::shell::open_link(&link) {
                                            tracing::warn!(target: "error", "the release's page was not opened: {e}");
                                        }
                                    });
                                if let Err(e) = opened {
                                    tracing::warn!(target: "error", "the release's page was not opened: {e}");
                                }
                            }
                        }
                    }
                    self.send_update();
                }
                Inbound::Message(Message::Locate) => {
                    tracing::info!(target: "activity", "settings: find the location now");
                    self.location.follow(&self.privacy);
                    self.send_privacy();
                }
                Inbound::Message(Message::SetLogLevels { category, level }) => {
                    self.set_log_level(category, level);
                }
                Inbound::Message(Message::ImportBackdrop { path }) => self.import_backdrop(path),
                Inbound::Message(Message::Skin(ask)) => self.skin_ask(ask),
                Inbound::Message(Message::Pack(ask)) => self.pack_ask(ask),
                Inbound::Message(other) => tracing::warn!(
                    target: "error",
                    "settings: {other:?} is not a message for Zenith; ignored"
                ),
                Inbound::Gone => {
                    tracing::info!(target: "activity", "settings: disconnected");
                    self.unsubscribe();
                }
            }
        }
    }

    /// The widget whose instance id is `id`, if it is on the desktop; the
    /// window may name one removed a moment ago.
    fn key_of(&self, id: &str) -> Option<WidgetKey> {
        let key = self
            .widgets
            .iter()
            .find(|(_, shown)| shown.placed.id.to_string() == id)
            .map(|(key, _)| *key);
        if key.is_none() {
            tracing::warn!(target: "activity", "settings: there is no widget {id}");
        }
        key
    }

    /// An edit from the Desktop page's row, done as the widget's menu does
    /// it: the widget reports back, and that is what saves.
    fn change(&mut self, key: WidgetKey, change: ipc::Change) {
        tracing::info!(target: "activity", "settings: {}", change.logged());
        match change {
            ipc::Change::Lock(on) => widget::change(key, Change::Lock(on)),
            ipc::Change::ClickThrough(on) => widget::change(key, Change::ClickThrough(on)),
            ipc::Change::ZOrder(z) => widget::change(key, Change::ZOrder(shown_z_order(z))),
            ipc::Change::Identify => widget::change(key, Change::Identify),
            // The widget takes it and reports back, as from its menu.
            ipc::Change::Choose(option) => {
                widget::change(key, Change::Choose(usize::from(option)));
                self.chose(key, usize::from(option));
                self.save_layout();
            }
            ipc::Change::Remove => widget::change(key, Change::Remove),
            // The widget reports itself shown, which saves it.
            ipc::Change::Show => widget::change(key, Change::Show),
            ipc::Change::Rename(name) => {
                let Some(name) = layout::valid_name(&name) else {
                    return;
                };
                if let Some(shown) = self.widgets.get_mut(&key) {
                    shown.placed.name = Some(name.clone());
                }
                if let Some(instance) = self.instances.get_mut(WidgetId(key)) {
                    instance.name = Some(name.clone());
                }
                widget::change(key, Change::Name(name));
                self.save_layout();
            }
            ipc::Change::Switch(setting, on) => {
                if self.set_own(key, &setting, Setting::Bool(on)) {
                    if weather::PLACED_BY.contains(&setting.as_str()) {
                        self.weather_moved(Some(key));
                    }
                    widget::change(key, Change::Switch(setting, on));
                    self.save_layout();
                }
            }
            ipc::Change::Number(setting, n) => {
                if self.set_own(key, &setting, Setting::Integer(n)) {
                    let tab = code::is_read_with(&setting);
                    widget::change(key, Change::Number(setting, n));
                    // How many lines are kept is one of them.
                    self.follow(key);
                    if tab {
                        self.play(key, code::Begin::Here, None);
                    }
                    self.save_layout();
                }
            }
            ipc::Change::Option(setting, n) if setting == network::ADAPTER => {
                let adapters = self
                    .widgets
                    .get(&key)
                    .and_then(|shown| self.adapters(shown));
                let name = adapters.and_then(|list| list.options.get(usize::from(n)).cloned());
                let name = name.map(|name| if n == 0 { String::new() } else { name });
                if let Some(name) = name
                    && self.set_own(key, network::ADAPTER, Setting::Text(name))
                {
                    self.ask_again(key);
                    self.save_layout();
                }
            }
            ipc::Change::Option(setting, n) if setting == ICON_PACK => {
                let packs = self
                    .widgets
                    .get(&key)
                    .and_then(|shown| self.icon_packs(shown));
                let name = packs.and_then(|packs| packs.options.get(usize::from(n)).cloned());
                let name = name.map(|name| if n == 0 { String::new() } else { name });
                if let Some(name) = name
                    && self.set_own(key, ICON_PACK, Setting::Text(name))
                {
                    self.save_layout();
                }
            }
            ipc::Change::Option(setting, n) => {
                let value = self.widgets.get(&key).and_then(|shown| {
                    let mut choices = shown.definition.choices.iter();
                    let choice = choices.find(|choice| choice.setting == setting)?;
                    choice.options.get(usize::from(n)).map(|(v, _)| v.clone())
                });
                if let Some(value) = value
                    && self.set_own(key, &setting, Setting::Text(value.clone()))
                {
                    if code::is_read_with(&setting) {
                        self.play(key, code::Begin::Here, None);
                    }
                    if prayer::MOVED_BY.contains(&setting.as_str()) {
                        self.weather_moved(Some(key));
                    }
                    self.feeds_set(key, &setting);
                    // Only above all windows can it be called back.
                    if setting == "auto_hide" && value != "never" {
                        widget::change(key, Change::ZOrder(ZOrder::Topmost));
                    }
                    widget::change(key, Change::Option(setting, value));
                    self.save_layout();
                }
            }
            ipc::Change::Color(setting, own) => {
                // Following the theme again is its default by name.
                let value = own.map(Rgb::hex).or_else(|| {
                    let colors = &self.widgets.get(&key)?.definition.colors;
                    let color = colors.iter().find(|color| color.setting == setting)?;
                    Some(color.default.clone())
                });
                if let Some(value) = value
                    && self.set_own(key, &setting, Setting::Text(value.clone()))
                {
                    widget::change(key, Change::Option(setting, value));
                    self.save_layout();
                }
            }
            ipc::Change::Words(setting, words) => {
                if self.set_own(key, &setting, Setting::Text(words.clone())) {
                    if weather::PLACED_BY.contains(&setting.as_str()) {
                        self.weather_moved(Some(key));
                    }
                    self.feeds_set(key, &setting);
                    widget::change(key, Change::Option(setting, words));
                    self.save_layout();
                }
            }
            ipc::Change::Source(source) => self.set_source(key, source.0),
            ipc::Change::Plays(plays) => self.set_plays(key, plays.0),
            ipc::Change::Logs(lists) => self.set_logs(key, lists.0),
            ipc::Change::Items(items) => self.choose_items(key, items.0),
            ipc::Change::Duplicate => {
                self.duplicate(key);
                self.update_tray();
                self.save_layout();
            }
            ipc::Change::Accent(accent) => {
                widget::change(key, Change::Accent(accent.map(|Rgb(r, g, b)| (r, g, b))));
                if let Some(shown) = self.widgets.get_mut(&key) {
                    shown.placed.accent = accent;
                }
                if let Some(instance) = self.instances.get_mut(WidgetId(key)) {
                    instance.overrides.accent = accent;
                }
                self.save_layout();
            }
            ipc::Change::Secondary(secondary) => {
                widget::change(
                    key,
                    Change::Secondary(secondary.map(|Rgb(r, g, b)| (r, g, b))),
                );
                if let Some(shown) = self.widgets.get_mut(&key) {
                    shown.placed.secondary = secondary;
                }
                if let Some(instance) = self.instances.get_mut(WidgetId(key)) {
                    instance.overrides.secondary = secondary;
                }
                self.save_layout();
            }
            ipc::Change::Text(text) => {
                widget::change(key, Change::Text(text.map(|Rgb(r, g, b)| (r, g, b))));
                if let Some(shown) = self.widgets.get_mut(&key) {
                    shown.placed.text = text;
                }
                if let Some(instance) = self.instances.get_mut(WidgetId(key)) {
                    instance.overrides.text = text;
                }
                self.save_layout();
            }
            ipc::Change::Label(label) => {
                widget::change(key, Change::Label(label.map(|Rgb(r, g, b)| (r, g, b))));
                if let Some(shown) = self.widgets.get_mut(&key) {
                    shown.placed.label = label;
                }
                if let Some(instance) = self.instances.get_mut(WidgetId(key)) {
                    instance.overrides.label = label;
                }
                self.save_layout();
            }
            ipc::Change::Outline(outline) => {
                let outline = outline.map(zenith_core::widget::Outline::clamped);
                widget::change(
                    key,
                    Change::Outline(outline.map(|o| {
                        let Rgb(r, g, b) = o.color;
                        ((r, g, b), (o.width * 2.0).round() as u8, o.opacity)
                    })),
                );
                if let Some(shown) = self.widgets.get_mut(&key) {
                    shown.placed.outline = outline;
                }
                if let Some(instance) = self.instances.get_mut(WidgetId(key)) {
                    instance.overrides.outline = outline;
                }
                self.save_layout();
            }
            ipc::Change::Font(role, id) => {
                if let Some(shown) = self.widgets.get_mut(&key)
                    && shown.placed.fonts.set(role, id)
                {
                    let mut fonts = shown.fonts.borrow_mut();
                    *fonts = (fonts.0 + 1, shown.placed.fonts.clone());
                }
                widget::change(key, Change::Redraw);
                self.report_missing_fonts();
                self.save_layout();
            }
            ipc::Change::Background(background) => {
                if let Some(shown) = self.widgets.get_mut(&key) {
                    shown.placed.background = Some(background);
                    shown.background.set(background);
                }
                self.request_backdrop(key);
                widget::change(key, Change::Redraw);
                self.save_layout();
            }
            ipc::Change::BackgroundImage(path) => {
                if let Some(shown) = self.widgets.get_mut(&key) {
                    shown.placed.background_image = (!path.is_empty()).then_some(path);
                }
                self.request_backdrop(key);
                self.save_layout();
            }
            ipc::Change::BackgroundOpacity(percent) => {
                let percent = percent.min(100);
                if let Some(shown) = self.widgets.get_mut(&key) {
                    shown.placed.background_opacity = Some(percent);
                    shown.panel_opacity.set(Some(percent));
                }
                widget::change(key, Change::Redraw);
                self.save_layout();
            }
            ipc::Change::Entrance(entrance, easing) => {
                if let Some(shown) = self.widgets.get_mut(&key) {
                    shown.placed.entrance = entrance;
                    shown.placed.easing = easing;
                    shown.coming.set((entrance, easing));
                }
                widget::change(key, Change::Enter);
                self.save_layout();
            }
            ipc::Change::Opacity(opacity) => {
                let opacity = opacity.clamp(*OPACITY.start(), *OPACITY.end());
                if let Some(shown) = self.widgets.get_mut(&key) {
                    shown.placed.opacity = Some(opacity);
                }
                widget::change(key, Change::Opacity(opacity));
                self.save_layout();
            }
        }
    }

    /// A new widget of the type `type_id`, from the Widgets page: always
    /// another instance, unlocked, where the start layout would put the
    /// next one.
    fn add_new(&mut self, type_id: &str) {
        tracing::info!(target: "activity", "settings: add a {type_id}");
        let found = skins::all_types()
            .into_iter()
            .find(|id| id.as_str() == type_id)
            .and_then(|id| Some((definition_of(&id, &Settings::new())?.size, id)));
        let Some((size, type_id)) = found else {
            tracing::warn!(target: "activity", "settings: there is no widget type {type_id}");
            self.settings.send(Message::Refused {
                reason: format!("There is no widget type {type_id}"),
            });
            return;
        };
        if !self.room_for(type_id.as_str()) {
            return;
        }
        let sizes: Vec<(f32, f32)> = self.widgets.values().map(|s| s.definition.size).collect();
        let at = next_position(&sizes, size, start_position(), system::system_dpi());
        let instance = self.instances.add(&type_id);
        let mut placed = Placed::new(instance.id.clone(), type_id);
        if definition_of(&placed.type_id, &placed.settings).is_some_and(|d| dock::is_dock(&d)) {
            // A dock under the windows would be of little use.
            placed.z_order = layout::ZOrder::Topmost;
        }
        let widget = instance.widget;
        self.add(placed, widget, at);
        if let Some(shown) = self.widgets.get_mut(&widget.0) {
            locate(widget.0, &mut shown.placed, &work_areas());
        }
        self.update_tray();
        self.save_layout();
    }

    /// Each widget type drawn once with made-up values, for the Widgets
    /// page's gallery.
    fn send_gallery(&self) {
        let scale = system::system_dpi() as f32 / 96.0;
        for type_id in skins::all_types() {
            // Disk Space with two drives, as its made-up values have.
            let two_drives =
                |key: &str| (key == zenith_providers::disks::LETTERS).then(|| "C D".to_owned());
            let Some(definition) = skins::definition_with(&type_id, &Settings::new(), &two_drives)
            else {
                continue;
            };
            let drawn = definition_widget::thumbnail(
                &definition,
                &mut self.fonts.borrow_mut(),
                &self.user_fonts,
                &self.appearance,
                scale,
            );
            match drawn {
                Some((width, height, bgra)) => self.settings.send_snapshot(Snapshot {
                    id: ipc::gallery_id(type_id.as_str()),
                    width,
                    height,
                    bgra,
                }),
                None => {
                    tracing::warn!(target: "render", "the gallery picture of {type_id} could not be drawn");
                }
            }
        }
    }

    /// An edit to the fonts on the Appearance page: every widget lays its
    /// texts out again in them, and `[fonts]` is saved.
    fn set_fonts(&mut self, change: ipc::FontsChange) {
        tracing::info!(target: "activity", "settings: {change:?}");
        let draws = fonts_draw_again(&change);
        let the_apps = matches!(
            change,
            ipc::FontsChange::Role(Role::Settings, _) | ipc::FontsChange::UseMyFontsInEverySkin(_)
        );
        match change {
            ipc::FontsChange::Role(role, id) => self.user_fonts.set(role, id),
            ipc::FontsChange::Emoji(style) => {
                self.user_fonts.emoji = style;
                // The emoji font is loaded with the first missing glyph and
                // kept: another style is another set of loaded fonts.
                *self.fonts.borrow_mut() =
                    Fonts::new(Box::new(zenith_platform_win::fonts::family_files), style);
            }
            ipc::FontsChange::UseMyFontsInEverySkin(on) => {
                self.user_fonts.use_my_fonts_in_every_skin = on;
            }
        }
        if draws {
            {
                let mut shared = self.shared_fonts.borrow_mut();
                *shared = (shared.0 + 1, self.user_fonts.clone());
            }
            let keys: Vec<WidgetKey> = self.widgets.keys().copied().collect();
            for key in keys {
                widget::change(key, Change::Redraw);
            }
            self.report_missing_fonts();
        }
        if !self.from_file
            && self
                .saver
                .send
                .try_send(if the_apps {
                    Save::AppFonts(self.user_fonts.clone())
                } else {
                    Save::Fonts(self.user_fonts.clone())
                })
                .is_err()
        {
            tracing::error!(
                target: "error",
                "the fonts were not saved: earlier changes are still being written"
            );
        }
        self.send_settings_state();
    }

    /// An edit on the Appearance page: applied at once to every widget
    /// that doesn't set its own, the tray kept in step, and saved.
    fn set_appearance(&mut self, change: AppearanceChange) {
        tracing::info!(target: "activity", "settings: {change:?}");
        let keys: Vec<WidgetKey> = self.widgets.keys().copied().collect();
        match change {
            AppearanceChange::AccentMode(mode) => {
                self.appearance.accent_mode = mode;
                self.request_colours();
            }
            AppearanceChange::Accent(accent) => self.appearance.accent = accent,
            AppearanceChange::SecondaryMode(mode) => self.appearance.secondary_mode = mode,
            AppearanceChange::Harmony(harmony) => self.appearance.harmony = harmony,
            AppearanceChange::WidgetIcons(look) => self.appearance.widget_icons = look,
            AppearanceChange::PanelShape(shape) => {
                self.appearance.panel_shape = shape;
                skins::set_panel_shape(shape);
                self.shape_all();
            }
            AppearanceChange::EdgeFiller(filler) => {
                self.appearance.edge_filler = filler;
                skins::set_edge_filler(filler);
                self.shape_all();
            }
            AppearanceChange::Secondary(secondary) => self.appearance.secondary = secondary,
            AppearanceChange::TextMode(mode) => self.appearance.text_mode = mode,
            AppearanceChange::Text(text) => self.appearance.text = text,
            AppearanceChange::LabelMode(mode) => self.appearance.label_mode = mode,
            AppearanceChange::Label(label) => self.appearance.label = label,
            AppearanceChange::Background(background) => {
                self.appearance.background = background;
                for &key in &keys {
                    let follows = self
                        .widgets
                        .get(&key)
                        .filter(|s| s.placed.background.is_none());
                    if let Some(shown) = follows {
                        shown.background.set(background);
                        self.request_backdrop(key);
                    }
                }
            }
            AppearanceChange::Opacity(opacity) => {
                let opacity = opacity.clamp(*OPACITY.start(), *OPACITY.end());
                self.appearance.opacity = opacity;
                for (&key, shown) in &self.widgets {
                    if shown.placed.opacity.is_none() {
                        widget::change(key, Change::Opacity(opacity));
                    }
                }
            }
            AppearanceChange::Backdrop(backdrop) => {
                self.appearance.backdrop = backdrop;
                self.request_colours();
                self.request_wallpaper_backdrops();
                self.show_desktop_backdrop();
            }
            AppearanceChange::BackdropBehindIcons(behind) => {
                self.appearance.backdrop_behind_icons = behind;
                self.show_desktop_backdrop();
            }
            AppearanceChange::BackdropArea(area) => {
                self.appearance.backdrop_area = area;
                self.request_wallpaper_backdrops();
                self.show_desktop_backdrop();
            }
            AppearanceChange::Animations(all, motion) => self.set_motion(all, motion),
            AppearanceChange::Theme(theme) => {
                self.appearance.theme = theme;
                let menus = menu_theme(theme);
                appearance::set_menu_theme(menus);
                if let Some(tray) = &self.tray {
                    tray.set_theme(menus);
                }
            }
        }
        self.global.set(self.appearance);
        // A new accent or background draws again; opacity and the theme
        // of the menus draw nothing.
        if draws_again(&change) {
            for &key in &keys {
                widget::change(key, Change::Redraw);
            }
        }
        if self.from_file {
            // Read from the file: not written back.
        } else if let AppearanceChange::Animations(all, motion) = change {
            // The app's, like the theme: no skin holds them.
            if self
                .saver
                .send
                .try_send(Save::Animations(all, motion))
                .is_err()
            {
                tracing::error!(
                    target: "error",
                    "the animation switches were not saved: earlier changes are still being written"
                );
            }
        } else if let AppearanceChange::Theme(theme) = change {
            // The theme is the app's, not the skin's.
            if self.saver.send.try_send(Save::Theme(theme)).is_err() {
                tracing::error!(
                    target: "error",
                    "the theme was not saved: earlier changes are still being written"
                );
            }
        } else {
            self.saver.save_appearance(self.appearance);
        }
        self.send_settings_state();
    }

    /// No more snapshots: the Desktop page closed or the window went.
    fn unsubscribe(&mut self) {
        self.subscribed = false;
        widget::report_presents(false);
        self.settings.clear_snapshots();
    }

    /// Hands what the widget `key` shows now to the pipe, while the
    /// Desktop page is open and the window is not minimised.
    fn send_snapshot(&self, key: WidgetKey) {
        if !self.subscribed || instance::is_minimized(zenith_settings::WINDOW_TITLE) {
            return;
        }
        let (Some(shown), Some((width, height, bgra))) =
            (self.widgets.get(&key), widget::pixels(key))
        else {
            return;
        };
        if !shown.visible {
            return;
        }
        self.settings.send_snapshot(Snapshot {
            id: shown.placed.id.to_string(),
            width,
            height,
            bgra,
        });
    }

    /// Tells an open settings window how things stand now.
    fn send_settings_state(&self) {
        // It is much to put together, and asks every drive; the window has
        // it when it says Hello.
        if !self.settings.connected() {
            return;
        }
        let instances = self
            .widgets
            .iter()
            .map(|(key, shown)| InstanceInfo {
                id: shown.placed.id.to_string(),
                type_id: shown.placed.type_id.as_str().to_string(),
                name: shown.placed.name.clone(),
                visible: shown.placed.visible,
                rect: shown
                    .visible
                    .then(|| widget::rect(*key))
                    .flatten()
                    .map(rect),
                min_size: shown.definition.min_size,
                locked: shown.placed.locked,
                click_through: shown.placed.click_through,
                z_order: shown.placed.z_order,
                accent: shown.placed.accent,
                secondary: shown.placed.secondary,
                text: shown.placed.text,
                label: shown.placed.label,
                outline: shown.placed.outline,
                background: shown.background.get(),
                background_image: shown.placed.background_image.clone(),
                background_note: match self.bus.get(&backdrop::key(&shown.placed.id.to_string())) {
                    Some(Value::Unavailable(note)) if !note.is_empty() => Some(note.to_string()),
                    _ => None,
                },
                background_opacity: shown.placed.background_opacity.unwrap_or_else(|| {
                    let theme = definition_widget::global_theme(&self.appearance);
                    (theme.color(Token::Bg).alpha() * 100.0).round() as u8
                }),
                opacity: shown.placed.opacity.unwrap_or(self.appearance.opacity),
                entrance: shown.placed.entrance,
                easing: shown.placed.easing,
                fonts: shown.placed.fonts.clone(),
                choice: shown.definition.looks.as_ref().map(choice_info),
                choices: shown
                    .definition
                    .choices
                    .iter()
                    .map(choice_info)
                    .chain(self.icon_packs(shown))
                    .chain(self.adapters(shown))
                    .collect(),
                runner: {
                    let console = &shown.console;
                    let is_on = console.is_on();
                    is_on.then(|| console.info())
                },
                code: code::plays(&shown.definition).then(|| {
                    code::told(&shown.placed.settings, &|identity| {
                        self.approvals.allows_log(identity)
                    })
                }),
                groups: {
                    let mut groups = shown.definition.groups.clone();
                    if dock::is_dock(&shown.definition) {
                        groups.push((ICON_PACK.into(), "Icons".into()));
                    }
                    groups
                },
                texts: shown
                    .definition
                    .texts
                    .iter()
                    .map(|text| ipc::TextInfo {
                        setting: text.setting.clone(),
                        title: text.title.clone(),
                        now: match shown.placed.settings.get(&text.setting) {
                            Some(Setting::Text(now)) => now.clone(),
                            _ => String::new(),
                        },
                        default: text.default.clone(),
                        place: text.place,
                        address: text.address,
                    })
                    .collect(),
                switches: shown
                    .definition
                    .switches
                    .iter()
                    .map(|switch| ipc::SwitchInfo {
                        setting: switch.setting.clone(),
                        title: switch.title.clone(),
                        on: switch_on(switch, &shown.placed.settings),
                    })
                    .collect(),
                numbers: shown
                    .definition
                    .numbers
                    .iter()
                    .map(|number| ipc::NumberInfo {
                        setting: number.setting.clone(),
                        title: number.title.clone(),
                        unit: number.unit.clone(),
                        now: number_now(number, &shown.placed.settings),
                        min: number.min,
                        max: number.max,
                        default: number.default,
                    })
                    .collect(),
                colors: shown
                    .definition
                    .colors
                    .iter()
                    .map(|color| ipc::ColorInfo {
                        setting: color.setting.clone(),
                        title: color.title.clone(),
                        own: match shown.placed.settings.get(&color.setting) {
                            Some(Setting::Text(text)) => Rgb::parse(text),
                            _ => None,
                        },
                    })
                    .collect(),
                logs: self.logs_told(shown).map(|told| {
                    let count = |is: fn(&ipc::SourceState) -> bool| {
                        told.states.iter().filter(|s| is(s)).count() as u8
                    };
                    ipc::LogsCount {
                        sources: count(|_| true),
                        waiting: count(|s| *s == ipc::SourceState::NeedsApproval),
                        problems: count(|s| matches!(s, ipc::SourceState::Problem(_))),
                    }
                }),
                dock: dock_told(shown).map(|told| match told.lists.0.get("items") {
                    Some(Setting::List(items)) => items.len().min(usize::from(u8::MAX)) as u8,
                    _ => 0,
                }),
            })
            .collect();
        let types = skins::all_types()
            .into_iter()
            .filter_map(|id| definition_of(&id, &Settings::new()))
            .map(|definition| ipc::TypeInfo {
                id: definition.widget.id.as_str().to_string(),
                title: definition.widget.title,
                description: definition.description,
            })
            .collect();
        let monitors = widget::monitor_info()
            .into_iter()
            .map(|m| ipc::Monitor {
                work: rect(m.work),
                dpi: m.dpi,
            })
            .collect();
        self.settings.send(Message::State(Box::new(State {
            theme: self.appearance.theme,
            accent_mode: self.appearance.accent_mode,
            accent: self.appearance.accent,
            windows_accent: appearance::accent_color().map(|(r, g, b)| Rgb(r, g, b)),
            found: self.appearance.found,
            secondary_mode: self.appearance.secondary_mode,
            harmony: self.appearance.harmony,
            widget_icons: self.appearance.widget_icons,
            panel_shape: self.appearance.panel_shape,
            edge_filler: self.appearance.edge_filler,
            secondary: self.appearance.secondary,
            text_mode: self.appearance.text_mode,
            text: self.appearance.text,
            label_mode: self.appearance.label_mode,
            label: self.appearance.label,
            background: self.appearance.background,
            opacity: self.appearance.opacity,
            backdrop: self.appearance.backdrop,
            backdrop_behind_icons: self.appearance.backdrop_behind_icons,
            animations: self.appearance.animations,
            motion: self.appearance.motion,
            backdrop_area: self.appearance.backdrop_area,
            backdrop_picture: self.backdrop_picture.clone(),
            backdrop_note: self.backdrop_note.clone(),
            fonts: self.user_fonts.clone(),
            startup: Startup {
                start_with_windows: self.start_with_windows.on,
                ..self.startup
            },
            start_disabled_by_windows: self.start_with_windows.on
                && self.start_with_windows.disabled_by_windows,
            recovery: self.recovery,
            log_levels: crate::startup::log_levels(&self.log),
            snap: self.snap,
            monitors,
            types,
            instances,
            skins: skins::list(&self.skin, &self.approvals),
        })));
    }

    /// Hide All while any is shown; Unlock All once all are locked
    /// (DESIGN §5.3); Start with Windows as the registry has it.
    fn update_tray(&self) {
        if let Some(tray) = &self.tray {
            tray.set_shown(self.widgets.values().any(|w| w.visible));
            tray.set_locked(self.widgets.values().all(|w| w.placed.locked));
            tray.set_start_with_windows(
                self.start_with_windows.on,
                self.start_with_windows.disabled_by_windows,
            );
        }
    }

    /// The tray's Start with Windows was clicked: the `Run` value written
    /// or deleted, then `config.toml` (DESIGN §11.1).
    fn switch_start_with_windows(&mut self) {
        let on = !self.start_with_windows.on;
        match switch_start_with_windows(&mut self.start_with_windows, on, &self.saver.send) {
            Ok(()) => {
                if on && self.start_with_windows.disabled_by_windows {
                    self.notify(DISABLED_BY_WINDOWS);
                }
            }
            Err(reason) => self.notify(&reason),
        }
        self.update_tray();
        self.send_settings_state();
    }

    /// An edit to `[startup]` on the Startup & Recovery page. Start with
    /// Windows goes the tray item's way, and a `Run` value that could not
    /// be written is refused with the reason; the rest are saved, and act
    /// the next time Zenith starts.
    fn set_startup(&mut self, change: ipc::StartupChange) {
        tracing::info!(target: "activity", "settings: {change:?}");
        match change {
            ipc::StartupChange::StartWithWindows(on) => {
                if let Err(reason) =
                    switch_start_with_windows(&mut self.start_with_windows, on, &self.saver.send)
                {
                    self.settings.send(Message::Refused { reason });
                }
                self.update_tray();
                self.send_settings_state();
                return;
            }
            ipc::StartupChange::StartDelay(seconds) => {
                self.startup.start_delay = Duration::from_secs(u64::from(seconds));
            }
            ipc::StartupChange::RestoreSession(on) => self.startup.restore_session = on,
            ipc::StartupChange::ShowCachedValues(on) => self.startup.show_cached_values = on,
        }
        if !self.from_file
            && self
                .saver
                .send
                .try_send(Save::Startup(self.startup))
                .is_err()
        {
            tracing::error!(
                target: "error",
                "[startup] was not saved: earlier changes are still being written"
            );
        }
        self.send_settings_state();
    }

    /// A log category's level from the Logs page: written at it from now
    /// on, through the call that applies `config.toml`'s at start, and
    /// saved. The supervisor takes it when it next starts.
    fn set_log_level(&mut self, category: String, level: LogLevel) {
        if zenith_log::Category::from_target(&category).is_none() {
            self.settings.send(Message::Refused {
                reason: format!("There is no log called \"{category}\"."),
            });
            return;
        }
        self.logging.categories.insert(category.clone(), level);
        crate::startup::apply_log_levels(&self.log, &self.logging, false);
        // After the change, so turning the activity log off still says so
        // nowhere, and turning it on does.
        tracing::info!(target: "activity", "settings: the {category} log is now written at {}", level.as_str());
        if self
            .saver
            .send
            .try_send(Save::LogLevel(category, level))
            .is_err()
        {
            tracing::error!(
                target: "error",
                "the log level was not saved: earlier changes are still being written"
            );
        }
        self.send_settings_state();
    }

    /// An edit to `[recovery]` on the Startup & Recovery page: saved, for
    /// the supervisor to read when it next starts.
    fn set_recovery(&mut self, change: ipc::RecoveryChange) {
        tracing::info!(target: "activity", "settings: {change:?}");
        match change {
            ipc::RecoveryChange::AutoRestart(on) => self.recovery.auto_restart = on,
            ipc::RecoveryChange::MaxRestarts(n) => self.recovery.max_restarts = n,
            ipc::RecoveryChange::HangTimeout(seconds) => {
                self.recovery.hang_timeout = Duration::from_secs(u64::from(seconds));
            }
        }
        if !self.from_file
            && self
                .saver
                .send
                .try_send(Save::Recovery(self.recovery))
                .is_err()
        {
            tracing::error!(
                target: "error",
                "[recovery] was not saved: earlier changes are still being written"
            );
        }
        self.send_settings_state();
    }

    /// One edit on the Data & Privacy page: applied, saved and told back.
    fn set_privacy(&mut self, change: ipc::PrivacyChange) {
        // A place's `Debug` does not say where it is.
        tracing::info!(target: "activity", "settings: {change:?}");
        let mut privacy = self.privacy.clone();
        match change {
            ipc::PrivacyChange::AllowNetwork(on) => privacy.allow_network = on,
            ipc::PrivacyChange::PublicIp(on) => privacy.public_ip = on,
            ipc::PrivacyChange::Location(source) => privacy.location = source,
            ipc::PrivacyChange::ManualLocation(place) => privacy.manual_location = place,
            ipc::PrivacyChange::WeatherUnits(units) => privacy.weather_units = units,
            ipc::PrivacyChange::Service(name, on) => {
                privacy.off.retain(|off| *off != name);
                let known = zenith_providers::net::SERVICES
                    .iter()
                    .any(|service| service.name == name);
                if !on && known {
                    privacy.off.push(name);
                }
            }
        }
        if privacy != self.privacy {
            self.apply_privacy(privacy);
            if !self.from_file
                && self
                    .saver
                    .send
                    .try_send(Save::Privacy(self.privacy.clone()))
                    .is_err()
            {
                tracing::error!(
                    target: "error",
                    "[privacy] was not saved: earlier changes are still being written"
                );
            }
        }
        self.send_privacy();
    }

    /// Makes `privacy` what counts: the fetcher's switches at once, and
    /// the place asked for anew if its source or the manual place changed.
    fn apply_privacy(&mut self, privacy: config::Privacy) {
        self.net.set_allowed(privacy.allow_network);
        self.net.set_off(&privacy.off);
        self.public_ip
            .store(privacy.public_ip, std::sync::atomic::Ordering::Relaxed);
        // Whatever changed, the public address is looked at again: it is
        // asked for, or forgotten, at once.
        self.scheduler.poke(zenith_providers::ip::PUBLIC_KIND);
        let moved = (self.privacy.location, &self.privacy.manual_location)
            != (privacy.location, &privacy.manual_location);
        // The units, or a switch that lets the weather be asked again.
        let asks = (self.privacy.weather_units, self.privacy.allow_network)
            != (privacy.weather_units, privacy.allow_network)
            || self.privacy.off != privacy.off;
        self.privacy = privacy;
        let was = self.location.place().cloned();
        if moved {
            self.location.follow(&self.privacy);
        }
        if asks || self.location.place() != was.as_ref() {
            self.weather_moved(None);
        }
    }

    /// Tells the settings window what its Updates page shows.
    fn send_update(&self) {
        if self.settings.connected() {
            self.settings
                .send(Message::Update(Box::new(self.updater.info())));
        }
    }

    /// What the `update` thread brought back, if it has.
    fn updater_heard(&mut self) {
        match self.updater.take() {
            crate::update::Next::Nothing => return,
            crate::update::Next::Changed => {}
            crate::update::Next::Notify(text) => self.notify(&text),
            crate::update::Next::Install => {
                tracing::info!(target: "activity", "exiting for the update to be put in place");
                widget::post(widget::WidgetCommand::Update);
            }
        }
        self.send_update();
    }

    /// Tells the settings window what its Data & Privacy page shows.
    fn send_privacy(&self) {
        if self.settings.connected() {
            let info = self.location.info(&self.privacy);
            self.settings.send(Message::Privacy(Box::new(info)));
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
/// Whether a change to `[fonts]` changes what a widget is drawn in. The
/// settings window's font and the dock's labels are not on a widget.
/// Whether `switch` is on for an instance with `settings`: what its
/// `[instance.settings]` says, else the type's default.
fn switch_on(switch: &Switch, settings: &Settings) -> bool {
    match settings.get(&switch.setting) {
        Some(Setting::Bool(on)) => *on,
        _ => switch.default,
    }
}

/// Where a widget of `size` added after ones of `sizes` goes: where the
/// start layout would put the next one.
fn next_position(
    sizes: &[(f32, f32)],
    size: (f32, f32),
    origin: (i32, i32),
    dpi: u32,
) -> (i32, i32) {
    let mut all = sizes.to_vec();
    all.push(size);
    start_positions(&all, origin, dpi).pop().unwrap_or(origin)
}

fn fonts_draw_again(change: &ipc::FontsChange) -> bool {
    match change {
        ipc::FontsChange::Role(Role::Settings | Role::DockLabels, _) => false,
        ipc::FontsChange::Role(
            Role::WidgetText | Role::WidgetDisplay | Role::WidgetMono,
            FontId::Default | FontId::Bundled(_) | FontId::Skin(_) | FontId::System(_),
        )
        | ipc::FontsChange::Emoji(_)
        | ipc::FontsChange::UseMyFontsInEverySkin(_) => true,
    }
}

/// The switch that says whether the wheel sounds the new volume
/// (docs/specs/widgets.md).
const BEEP: &str = "beep";

/// Whether the wheel sounds the new volume on a widget with `settings`:
/// what its `beep` switch says, and yes for a widget that has none.
fn beeps(definition: &Definition, settings: &Settings) -> bool {
    definition
        .switches
        .iter()
        .find(|switch| switch.setting == BEEP)
        .is_none_or(|switch| switch_on(switch, settings))
}

fn choice_info(looks: &zenith_render::Looks) -> ipc::ChoiceInfo {
    ipc::ChoiceInfo {
        setting: looks.setting.clone(),
        title: looks.title.clone(),
        options: looks
            .options
            .iter()
            .map(|(_, title)| title.clone())
            .collect(),
        current: looks.current as u8,
    }
}

/// What `number` is for an instance with `settings`: its own value when it
/// can have it, else the default.
pub(crate) fn number_now(number: &Number, settings: &Settings) -> i64 {
    match settings.get(&number.setting) {
        Some(Setting::Integer(n)) if (number.min..=number.max).contains(n) => *n,
        _ => number.default,
    }
}

/// What a desktop without a `layout.toml` shows: one of each built-in
/// widget but Wireframe, Uptime, the scrollers, the Console Runner and the Dock, which are the
/// user's to add, and Battery only on a PC that has one. A debug build shows the
/// Battery widget anyway with `ZENITH_DEBUG_BATTERY=1`.
fn new_desktop() -> Vec<TypeId> {
    #[allow(unused_mut, reason = "a debug build can force it")]
    let mut battery = crate::providers::has_battery();
    #[cfg(debug_assertions)]
    if std::env::var_os("ZENITH_DEBUG_BATTERY").is_some() {
        battery = true;
        tracing::warn!(target: "render", "debug: showing the Battery widget whatever this PC has");
    }
    skins::types()
        .into_iter()
        .filter(|id| {
            !matches!(
                id.name(),
                "wireframe"
                    | "animation"
                    | "world-map"
                    | "ip-addresses"
                    | "feed-ticker"
                    | "weather"
                    | "uptime"
                    | "log-scroller"
                    | "code-scroller"
                    | "console-runner"
                    | "dock"
            ) && (battery || id.name() != "battery")
        })
        .collect()
}

/// Whether a widget has the setting and `value` is one it can have.
fn can_hold(definition: &Definition, setting: &str, value: &Setting) -> bool {
    match value {
        Setting::Bool(_) => definition.switches.iter().any(|s| s.setting == setting),
        Setting::Integer(n) => definition
            .numbers
            .iter()
            .any(|s| s.setting == setting && (s.min..=s.max).contains(n)),
        Setting::Text(text) => {
            let option = |s: &zenith_render::Looks| {
                s.setting == setting && s.options.iter().any(|(v, _)| v == text)
            };
            let color = |s: &zenith_render::ColorChoice| {
                s.setting == setting && (*text == s.default || Rgb::parse(text).is_some())
            };
            let words = |s: &zenith_render::TextChoice| {
                if s.setting != setting {
                    false
                } else if s.address {
                    text.is_empty() || zenith_core::widget::is_address(text)
                } else {
                    zenith_core::widget::is_line(text)
                        && (!s.place
                            || text.is_empty()
                            || zenith_core::place::parse(text).is_some())
                }
            };
            // Its first choice is its look, which its menu has too.
            (setting == consoles::COLLECTION
                && consoles::plays(definition)
                && consoles::is_id(text))
                || (setting == network::ADAPTER
                    && network::is_network(definition)
                    && zenith_core::widget::is_line(text))
                || definition.looks.iter().any(option)
                || definition.choices.iter().any(option)
                || definition.colors.iter().any(color)
                || definition.texts.iter().any(words)
        }
        _ => false,
    }
}

/// The settings a dock's window, and how its icons are made, go by.
const DOCK_SHOWN_BY: [&str; 14] = [
    "edge",
    "offset",
    "icon_size",
    "spacing",
    "hover",
    "hover_size",
    "spread",
    "icon_style",
    "mono",
    "mono_color",
    ICON_PACK,
    "auto_hide",
    "reserve",
    "show_running",
];

/// The icon pack of a dock: what there is to choose is on the disk, so no
/// skin lists it.
const ICON_PACK: &str = "icon_pack";

/// Between a dock and its edge, in DIPs.
const DOCK_GAP: f32 = 6.0;

/// What is on the widget, if it is a dock, for its dialog.
fn dock_told(shown: &Shown) -> Option<ipc::LogsInfo> {
    dock::is_dock(&shown.definition).then(|| {
        let items = shown.placed.settings.get("items").cloned();
        let lists = items.map(|items| ("items".to_owned(), items));
        ipc::LogsInfo {
            id: shown.placed.id.to_string(),
            lists: ipc::LogLists(lists.into_iter().collect()),
            states: Vec::new(),
        }
    })
}

/// Which of a dock's items are separators.
fn separators(dock: &dock::Shared) -> Vec<bool> {
    let items = dock.items.borrow();
    items
        .iter()
        .map(|item| item.kind == dock::Kind::Separator)
        .collect()
}

fn too_many() -> String {
    format!("There can be at most {} items on a dock.", dock::MAX_ITEMS)
}

/// Where a dock of `size` pixels goes on `edge` of `work`, `offset` percent
/// along it.
fn dock_place(edge: Edge, offset: i32, size: (i32, i32), work: Rect, gap: i32) -> Rect {
    let room = (work.right - work.left, work.bottom - work.top);
    let (w, h) = (size.0.min(room.0), size.1.min(room.1));
    let along = |room: i32, long: i32| (room - long) * offset / 100;
    let (left, top) = match edge {
        Edge::Bottom => (work.left + along(room.0, w), work.bottom - h - gap),
        Edge::Top => (work.left + along(room.0, w), work.top + gap),
        Edge::Left => (work.left + gap, work.top + along(room.1, h)),
        Edge::Right => (work.right - w - gap, work.top + along(room.1, h)),
    };
    // A bar with no room for the gap does without it.
    let left = left.clamp(work.left, work.right - w);
    let top = top.clamp(work.top, work.bottom - h);
    Rect {
        left,
        top,
        right: left + w,
        bottom: top + h,
    }
}

/// The edge of `work` nearest to a bar with its middle at `middle`, and how
/// far along it that is in percent, for a bar of `bar` pixels.
fn nearest_edge(middle: (i32, i32), work: Rect, bar: (i32, i32)) -> (Edge, i32) {
    let (x, y) = middle;
    let edge = [
        (work.bottom - y, Edge::Bottom),
        (y - work.top, Edge::Top),
        (x - work.left, Edge::Left),
        (work.right - x, Edge::Right),
    ]
    .into_iter()
    .min_by_key(|(far, _)| *far)
    .map_or(Edge::Bottom, |(_, edge)| edge);
    let long = bar.0.max(bar.1);
    let (from, room) = if edge.lies() {
        (x - work.left, work.right - work.left)
    } else {
        (y - work.top, work.bottom - work.top)
    };
    let free = (room - long).max(1);
    let offset = ((from - long / 2) * 100 + free / 2) / free;
    // Near the middle is the middle.
    let offset = if (45..=55).contains(&offset) {
        50
    } else {
        offset
    };
    (edge, offset.clamp(0, 100))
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

/// Whether `definition` shows lines the user chooses the logs of.
fn follows_logs(definition: &Definition) -> bool {
    let mut sources = definition.sources.iter();
    sources.any(|s| s.kind == zenith_skin::LOG_SOURCE)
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
pub fn run(data: &Path, launch: Launch, log: &zenith_log::LogHandle) -> ExitCode {
    system::set_per_monitor_dpi_aware();
    doing::connect();
    let safe_mode = launch.safe_mode;
    let safe = safe_mode.is_some();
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
    // What went wrong with a file, for the user to see once there is a
    // tray icon to say it.
    let mut notices = Vec::new();
    let session = data.join(session::SESSION_FOLDER);
    let last_good = session.join(session::LAST_GOOD_FOLDER);
    match zenith_skin::store::migrate(data) {
        Ok(None) => {}
        Ok(Some(name)) => {
            tracing::info!(
                target: "skin",
                "the look and the layout moved into a skin of your own, {name}; the files as they were are in {}/{}",
                session::SESSION_FOLDER,
                zenith_skin::store::BEFORE_FOLDER
            );
            notices.push(format!(
                "Your colours, fonts and layout are now a skin of your own: {name}."
            ));
        }
        Err(e) => {
            tracing::error!(target: "error", "the look was not moved into a skin: {e}");
        }
    }
    migrate_file(&config_file, zenith_core::migrate::CONFIG, &mut notices);
    let (loaded, config_read) = load_config(&config_file, &last_good, &mut notices);
    let (loaded, skin_folder) = if safe {
        (loaded, None)
    } else {
        with_current_skin(loaded, data, &mut notices)
    };
    crate::startup::apply_log_levels(log, &loaded.logging, true);
    if !safe {
        skins::read_others(data);
    }
    match skins::put_back(data) {
        Ok(0) => {}
        Ok(written) => tracing::info!(
            target: "skin",
            "wrote {written} files of the built-in skin to {}/{}",
            skins::SKINS_FOLDER,
            zenith_skin::BUILT_IN_ID
        ),
        Err(e) => {
            tracing::warn!(target: "skin", "the built-in skin's files could not be written: {e}");
        }
    }
    if launch.autostart {
        let delay = loaded.startup.start_delay;
        tracing::info!(
            target: "activity",
            "started by Windows at logon; waiting {} ms first",
            delay.as_millis()
        );
        // No window exists yet, so nothing waits on this thread: the
        // widgets and the tray just appear after the delay (DESIGN §11.1).
        std::thread::sleep(delay);
    }
    let start_with_windows = StartWithWindows::start(
        config_read.then_some(loaded.startup.start_with_windows),
        launch.data_dir,
        &mut notices,
    );
    let state_file = session.join(session::STATE_FILE);
    let mut state = session::load_state(&state_file);
    state.clean_exit = false;
    if safe {
        tracing::warn!(
            target: "activity",
            "safe mode: only the built-in widgets, and nothing is saved; suspected: {}",
            safe_mode
                .as_ref()
                .and_then(|safe| safe.suspect.as_ref())
                .map_or_else(|| "no widget in particular".to_owned(), Suspect::describe)
        );
        notices.push("Zenith is in safe mode after repeated crashes.".into());
    } else if let Some(n) = std::env::var_os(crate::supervise::RESTARTED_ENV) {
        tracing::info!(target: "activity", "started again by the supervisor (restart {})", n.to_string_lossy());
        let now = unix_ms();
        let shown_lately = state
            .restart_notice_ms
            .is_some_and(|at| (0..RESTART_NOTICE_EVERY_MS).contains(&(now - at)));
        if !shown_lately {
            notices.push(
                "Zenith restarted after a problem. The report is in the crash folder.".into(),
            );
            state.restart_notice_ms = Some(now);
        }
    }
    if let Err(e) = session::save_state(&state_file, &state) {
        tracing::error!(target: "error", "{} was not written: {e}", session::STATE_FILE);
    }
    // The supervisor could not put an update in place, or took one back.
    let taken_back = std::env::var(crate::supervise::ROLLED_BACK_ENV).ok();
    match taken_back.as_deref() {
        Some("") => notices.push(
            "The update could not be put in place. Zenith runs as before; supervisor.log says why."
                .into(),
        ),
        Some(version) => notices.push(format!(
            "Version {version} did not run, so Zenith went back to {}. It will not be offered again.",
            crate::VERSION
        )),
        None => {}
    }
    let restore = loaded.startup.restore_session && !safe;
    let layout_file = skin_folder
        .as_ref()
        .map(|skin| skin.join(layout::LAYOUT_FILE));
    if let Some(file) = &layout_file {
        migrate_file(file, zenith_core::migrate::LAYOUT, &mut notices);
    }
    let (start, frozen) = if let Some(safe) = &safe_mode {
        let all = safe_mode::layout_of_current(data).unwrap_or_default();
        let shown = safe_mode::shown(all, safe.suspect.as_ref());
        (Start::Saved(shown), true)
    } else if !restore {
        // The last session stays on disk as it is (DESIGN §11.2).
        tracing::info!(
            target: "config",
            "restore_session is off: the default widgets, and {} is neither read nor written",
            layout::LAYOUT_FILE
        );
        (Start::New { save: false }, true)
    } else if let Some(layout_file) = &layout_file {
        load_layout(layout_file, &last_good, &mut notices)
    } else {
        // The built-in skin's layout, which is not a file: the first
        // change makes a skin of the user's own to keep it in.
        (Start::New { save: false }, false)
    };
    let bus = Arc::new(Bus::new(Box::new(widget::notify_dirty)));
    let values_file = restore.then(|| session.join(session::VALUES_FILE));
    // Still saved while Show Cached Values is off, so turning it on shows
    // them at the very next start.
    if let Some(file) = values_file
        .as_ref()
        .filter(|_| loaded.startup.show_cached_values)
    {
        restore_values(&bus, file);
    }
    // What is copied to last-good once the host has stayed up: only a
    // file that was read as it is, never one being worked around.
    let mut keep = Vec::new();
    if config_read && !safe {
        keep.push(config_file.clone());
    }
    if let Some(layout_file) = layout_file.filter(|_| !frozen) {
        keep.push(layout_file);
    }
    let mut appearance = loaded.appearance;
    skins::set_panel_shape(appearance.panel_shape);
    skins::set_edge_filler(appearance.edge_filler);
    if safe {
        appearance.animations = false;
    }
    // From Backdrop starts in the colours it ended in.
    appearance.found = backdrop::colours(&bus);
    let menu_theme = menu_theme(appearance.theme);
    if !appearance::set_menu_theme(menu_theme) {
        tracing::warn!(
            target: "render",
            "this Windows can't theme popup menus; the menus stay as Windows draws them"
        );
    }
    let own_saves = crate::reload::OwnSaves::default();
    let approvals =
        match zenith_skin::approvals::Approvals::load(&data.join(zenith_skin::approvals::FILE)) {
            Ok(approvals) => approvals,
            Err(e) => {
                tracing::error!(target: "error", "{e}; no skin has its approvals");
                notices.push(format!(
                    "{e}. No skin has what you allowed it until you allow it again in Settings."
                ));
                zenith_skin::approvals::Approvals::default()
            }
        };
    let current_skin = skin_folder
        .as_ref()
        .and_then(|folder| folder.file_name())
        .map_or_else(
            || zenith_skin::BUILT_IN_ID.to_owned(),
            |name| name.to_string_lossy().into_owned(),
        );
    // An imported skin is read, never written: the first change makes a
    // copy of it (docs/specs/skins-hold-the-look.md §4.3).
    let skin_from = (skin_folder.is_some()
        && zenith_skin::store::is_imported(&data.join(skins::SKINS_FOLDER), &current_skin))
    .then(|| current_skin.clone());
    let pack_cancel = Arc::new(AtomicBool::new(false));
    let (saver, saver_thread) = start_saver(SaverFiles {
        config: config_file,
        skins: data.join(skins::SKINS_FOLDER),
        skin: skin_folder.filter(|_| skin_from.is_none()),
        from: skin_from,
        cancel: Arc::clone(&pack_cancel),
        news: Arc::default(),
        values: values_file,
        last_good,
        own: own_saves.clone(),
        keep,
        bus: Arc::clone(&bus),
    });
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
    let (settings, goodbye) = SettingsPipe::start(data, !safe);
    let backdrops = Backdrops::start(Arc::clone(&bus));
    let docks = dock::Docks::start(Arc::clone(&bus), data);
    let logs_changed = Arc::new(AtomicBool::new(false));
    let logs = {
        let changed = Arc::clone(&logs_changed);
        crate::logs::Feeds::start(
            Arc::clone(&bus),
            log.clone(),
            Box::new(move || {
                changed.store(true, Ordering::Release);
                widget::notify_settings();
            }),
        )
        .inspect_err(|e| {
            tracing::error!(target: "error", "no log can be followed: its thread could not start: {e}");
        })
        .ok()
    };
    let net = Arc::new(zenith_providers::net::Net::new());
    net.set_allowed(loaded.privacy.allow_network);
    net.set_off(&loaded.privacy.off);
    let mut updater = crate::update::Updater::new(Arc::clone(&net), data, loaded.update, || {
        widget::notify_settings();
    });
    if let Some(version) = taken_back.as_deref().filter(|version| !version.is_empty()) {
        updater.taken_back(version);
    }
    let app = HostApp {
        consoles: Consoles::new(data, &bus),
        bus,
        safe_mode,
        scheduler,
        tray,
        saver,
        fonts,
        appearance,
        global: Rc::new(Cell::new(appearance)),
        shared_fonts: Rc::new(RefCell::new((0, loaded.fonts.clone()))),
        user_fonts: loaded.fonts,
        snap: loaded.snap,
        startup: loaded.startup,
        recovery: loaded.recovery,
        log: log.clone(),
        logging: loaded.logging.clone(),
        location: crate::location::Location::new(
            Arc::clone(&net),
            zenith_platform_win::location::ask,
            || {
                widget::notify_settings();
            },
        ),
        updater,
        net,
        public_ip: Arc::new(std::sync::atomic::AtomicBool::new(loaded.privacy.public_ip)),
        privacy: loaded.privacy.clone(),
        start_with_windows,
        state_file: state_file.clone(),
        volume: audio::Control::default(),
        settings,
        backdrops,
        logs,
        logs_changed,
        docks,
        docks_moved: false,
        folder: None,
        next_folder: FOLDER_WINDOWS,
        opened: Arc::default(),
        feeds: Arc::default(),
        last_saved: None,
        data: data.to_path_buf(),
        backdrop_picture: loaded.backdrop_picture,
        backdrop_note: None,
        imported: Arc::new(Mutex::new(None)),
        desktop: Arc::new(Mutex::new(None)),
        desktop_asked: 0,
        desktop_pending: false,
        subscribed: false,
        edit_pending: None,
        instances: Instances::default(),
        widgets: BTreeMap::new(),
        start,
        unshown: Vec::new(),
        reload: if safe {
            None
        } else {
            crate::reload::start(data, own_saves)
        },
        from_file: false,
        skin: current_skin,
        approvals,
        waiting: std::collections::BTreeSet::new(),
        pack_cancel,
        frozen,
        #[cfg(debug_assertions)]
        debug_first,
        arriving: Some(0),
    };
    for notice in &notices {
        app.notify(notice);
    }
    if let Err(e) = widget::start(Box::new(app)) {
        tracing::error!(target: "error", "the widgets could not start: {e}");
        return ExitCode::FAILURE;
    }
    // What is due by the day is looked at a minute from now, then hourly.
    widget::set_slow_clock();
    // Started by the supervisor: beat to it from the UI thread.
    match heartbeat::Client::from_env() {
        Some(Ok(client)) => widget::set_heartbeat(client),
        Some(Err(e)) => tracing::error!(target: "error", "the supervisor can't be reached: {e}"),
        None => {}
    }
    // The app puts the widgets on the desktop as the loop starts.
    widget::run();
    // An exit on purpose: an open settings window closes too. A crash
    // never gets here, and the window waits for the restarted host.
    goodbye.say();
    // The loop dropped the app, and with it the tray and the sender, so
    // the saver writes what is still waiting, and the values, and ends.
    if let Some(saver) = saver_thread {
        let _ = saver.join();
    }
    mark_clean_exit(&state_file);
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

/// `loaded` with the look of the skin `config.toml` names as current, and
/// that skin's folder; `None` for the built-in skin, which is not a
/// folder and is never written. A skin that is not there, or whose look
/// does not read, is said and the built-in one is shown
/// (docs/specs/skins-hold-the-look.md §8).
fn with_current_skin(
    loaded: config::Loaded,
    data: &Path,
    notices: &mut Vec<String>,
) -> (config::Loaded, Option<PathBuf>) {
    use zenith_skin::store;
    let Some(id) = loaded.skin.clone().filter(|id| !store::is_read_only(id)) else {
        return (loaded, None);
    };
    let folder = store::folder(&data.join(skins::SKINS_FOLDER), &id).filter(|f| f.is_dir());
    let problem = match &folder {
        None => format!("The skin {id} is not in the skins folder"),
        Some(folder) => match config::load(&folder.join(config::LOOK_FILE)) {
            Ok(look) => {
                for warning in &look.warnings {
                    tracing::warn!(target: "skin", "{}/{id}/{warning}", skins::SKINS_FOLDER);
                }
                tracing::info!(target: "skin", "the current skin is {id}");
                let loaded = loaded.with_look(
                    &look.appearance,
                    look.backdrop_picture.as_deref(),
                    &look.fonts,
                );
                return (loaded, Some(folder.clone()));
            }
            Err(e) => format!("{}/{id}/{e}", skins::SKINS_FOLDER),
        },
    };
    tracing::error!(target: "skin", "{problem}; showing {}", store::BUILT_IN_NAME);
    notices.push(format!(
        "{problem}. Zenith is showing {}.",
        store::BUILT_IN_NAME
    ));
    (loaded, None)
}

/// Takes `file` on to the format this version reads, if it is in an older
/// one (docs/specs/updater.md §7): a copy of it is made before it is changed.
fn migrate_file(file: &Path, steps: &[zenith_core::migrate::Step], notices: &mut Vec<String>) {
    use zenith_core::migrate::Migrated;
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    match zenith_core::migrate::migrate(file, steps, crate::VERSION) {
        Ok(Migrated::AsItIs) => {}
        Ok(Migrated::Changed { from, to, backup }) => {
            let kept = backup.file_name().unwrap_or_default().to_string_lossy();
            tracing::info!(target: "config", "{name} moved from format {from} to {to}; as it was, it is {kept}");
        }
        Ok(Migrated::Newer(format)) => {
            tracing::warn!(target: "config", "{name} is in format {format}, which a later version of Zenith wrote; it is read as far as this version can");
            notices.push(format!(
                "{name} was written by a later version of Zenith. Some of its settings may not be read."
            ));
        }
        Err(e) => {
            tracing::error!(target: "error", "{e}");
            notices.push(format!("{e}."));
        }
    }
}

/// `config.toml` and whether it was read as it is. If it can't be read,
/// the copy in `last_good` if there is one (DESIGN §11.2), or else every
/// default: the reason is logged and added to `notices` for the user to
/// see.
fn load_config(
    config_file: &Path,
    last_good: &Path,
    notices: &mut Vec<String>,
) -> (config::Loaded, bool) {
    let e = match config::load(config_file) {
        Ok(loaded) => {
            for warning in &loaded.warnings {
                tracing::warn!(target: "config", "{warning}");
            }
            return (loaded, true);
        }
        Err(e) => e,
    };
    let kept = last_good.join(config::CONFIG_FILE);
    let loaded = match kept.is_file().then(|| config::load(&kept)) {
        Some(Ok(loaded)) => {
            tracing::error!(target: "error", "{e}; using the settings kept as last good");
            notices.push(format!(
                "{e}. Zenith is using the last settings that worked."
            ));
            loaded
        }
        _ => {
            tracing::error!(target: "error", "{e}; using the default settings");
            notices.push(format!("{e}. Zenith is using its default settings."));
            config::Loaded::default()
        }
    };
    (loaded, false)
}

/// What the desktop starts with, and whether `layout.toml` is to be left
/// alone: its instances; a new desktop if there is no file; or, if the
/// file can't be read, the copy in `last_good` if there is one (DESIGN
/// §11.2) and else a new desktop. A file that can't be read is never
/// written, and the reason is logged and added to `notices`.
fn load_layout(layout_file: &Path, last_good: &Path, notices: &mut Vec<String>) -> (Start, bool) {
    let e = match layout::load(layout_file) {
        Ok(Some(loaded)) => {
            for warning in &loaded.warnings {
                tracing::warn!(target: "config", "{warning}");
            }
            return (Start::Saved(loaded.instances), false);
        }
        Ok(None) => return (Start::New { save: true }, false),
        Err(e) => e,
    };
    match layout::load(&last_good.join(layout::LAYOUT_FILE)) {
        Ok(Some(loaded)) => {
            tracing::error!(
                target: "error",
                "{e}; showing the layout kept as last good and leaving the file alone"
            );
            notices.push(format!(
                "{e}. Zenith is showing the last layout that worked and won't change the file until it is mended."
            ));
            (Start::Saved(loaded.instances), true)
        }
        _ => {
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

/// Puts the values the last run saved on the bus, for the widgets to
/// show, dimmed, until their providers have fresh ones (DESIGN §11.2). A
/// file that can't be read is logged and the widgets start empty.
fn restore_values(bus: &Bus, file: &Path) {
    match session::load_values(file) {
        Ok(Some(saved)) => {
            let age = unix_ms() - saved.saved_unix_ms;
            tracing::info!(
                target: "config",
                "{} value(s) from the last run, saved {} s ago",
                saved.values.len(),
                age / 1000
            );
            bus.preload(saved.values, (0..=CARRY_ON_WITHIN_MS).contains(&age));
        }
        Ok(None) => {}
        Err(e) => tracing::warn!(
            target: "config",
            "{} is ignored: {e}",
            session::VALUES_FILE
        ),
    }
}

/// Records in `session/state.toml` that the host is exiting on purpose.
fn mark_clean_exit(file: &Path) {
    let state = session::State {
        clean_exit: true,
        ..session::load_state(file)
    };
    if let Err(e) = session::save_state(file, &state) {
        tracing::error!(target: "error", "{} was not written: {e}", session::STATE_FILE);
    }
}

/// Now, in milliseconds since 1970-01-01 UTC.
fn unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// Whether `change` is to something the widgets draw in, so each must be
/// told to draw again: one whose values are still draws at no other time.
fn draws_again(change: &AppearanceChange) -> bool {
    // Every change is named, so a new one must be put on one side.
    match change {
        AppearanceChange::AccentMode(_)
        | AppearanceChange::Accent(_)
        | AppearanceChange::SecondaryMode(_)
        | AppearanceChange::Harmony(_)
        | AppearanceChange::WidgetIcons(_)
        | AppearanceChange::Secondary(_)
        | AppearanceChange::TextMode(_)
        | AppearanceChange::Text(_)
        | AppearanceChange::LabelMode(_)
        | AppearanceChange::Label(_)
        | AppearanceChange::Background(_)
        | AppearanceChange::Animations(..) => true,
        // A new shape makes each widget that follows it again.
        AppearanceChange::PanelShape(_) | AppearanceChange::EdgeFiller(_) => false,
        // Opacity is shown again as it is, the theme is the menus', and
        // a new backdrop makes the panels again by itself.
        AppearanceChange::Opacity(_)
        | AppearanceChange::Theme(_)
        | AppearanceChange::Backdrop(_)
        | AppearanceChange::BackdropBehindIcons(_)
        | AppearanceChange::BackdropArea(_) => false,
    }
}

fn menu_theme(theme: AppTheme) -> MenuTheme {
    match theme {
        AppTheme::Dark => MenuTheme::Dark,
        AppTheme::Light => MenuTheme::Light,
        AppTheme::System => MenuTheme::System,
    }
}

/// What the saver thread writes and where.
struct SaverFiles {
    config: PathBuf,
    /// `skins/`.
    skins: PathBuf,
    /// The current skin's folder, where the look and the layout are
    /// written; `None` while a read-only skin is current.
    skin: Option<PathBuf>,
    /// The imported skin that is current, while `skin` is `None`; the
    /// built-in one is when both are.
    from: Option<String>,
    /// Raised by the UI thread to stop an import.
    cancel: Arc<AtomicBool>,
    /// See [`LayoutSaver::news`].
    news: Arc<Mutex<Vec<SkinNews>>>,
    /// `session/values.bin`; `None` when the session is not restored.
    values: Option<PathBuf>,
    /// `session/last-good/`.
    last_good: PathBuf,
    /// Told of every write of `config`, for the watcher.
    own: crate::reload::OwnSaves,
    /// The files copied there once the host has stayed up.
    keep: Vec<PathBuf>,
    bus: Arc<Bus>,
}

/// The session's saver (DESIGN §11.2), a thread so a menu click or a drag
/// never waits for the disk. It writes the layout within a second of a
/// change, the values on show every [`VALUES_EVERY`] and at exit, the
/// theme when it is chosen, and the last-good copies once the host has
/// been up [`LAST_GOOD_AFTER`].
fn start_saver(files: SaverFiles) -> (LayoutSaver, Option<std::thread::JoinHandle<()>>) {
    let (send, rx) = sync_channel::<Save>(8);
    let saver = LayoutSaver {
        latest: Arc::default(),
        queued: Arc::default(),
        appearance: Arc::default(),
        appearance_queued: Arc::default(),
        news: Arc::clone(&files.news),
        send,
    };
    let (latest, queued) = (Arc::clone(&saver.latest), Arc::clone(&saver.queued));
    let (appearance, appearance_queued) = (
        Arc::clone(&saver.appearance),
        Arc::clone(&saver.appearance_queued),
    );
    let thread = std::thread::Builder::new()
        .name("config-save".into())
        .spawn(move || {
            let mut files = files;
            let started = Instant::now();
            let mut debounce = Debounce::new(SAVE_QUIET, SAVE_WITHIN);
            let mut look_debounce = Debounce::new(SAVE_QUIET, SAVE_WITHIN);
            let mut values_due = files.values.as_ref().map(|_| started + VALUES_EVERY);
            let mut last_good_due = (!files.keep.is_empty()).then(|| started + LAST_GOOD_AFTER);
            loop {
                // Never one long wait: whatever is due next, and the clock
                // read again on waking.
                let now = Instant::now();
                let next = [debounce.due(), look_debounce.due(), values_due, last_good_due]
                    .into_iter()
                    .flatten()
                    .min()
                    .unwrap_or(now + SAVER_IDLE);
                let asked = rx.recv_timeout(next.saturating_duration_since(now));
                // Every save but the layout's writes `config.toml`.
                let writes_config = matches!(&asked, Ok(save) if !matches!(save, Save::Layout));
                match asked {
                    Ok(Save::Animations(all, motion)) => {
                        match config::save_animations(&files.config, all, motion) {
                            Ok(()) => tracing::info!(
                                target: "config",
                                "saved [appearance] animations = {all} and those under it"
                            ),
                            Err(e) => tracing::error!(
                                target: "error",
                                "the animation switches were not saved: {e}"
                            ),
                        }
                    }
                    Ok(Save::Theme(theme)) => match config::save_theme(&files.config, theme) {
                        Ok(()) => tracing::info!(
                            target: "config",
                            "saved [appearance] theme = \"{}\"",
                            theme.as_str()
                        ),
                        Err(e) => tracing::error!(target: "error", "the theme was not saved: {e}"),
                    },
                    Ok(Save::StartWithWindows(on)) => {
                        match config::save_start_with_windows(&files.config, on) {
                            Ok(()) => tracing::info!(
                                target: "config",
                                "saved [startup] start_with_windows = {on}"
                            ),
                            Err(e) => tracing::error!(
                                target: "error",
                                "Start with Windows was not saved: {e}"
                            ),
                        }
                    }
                    Ok(Save::Appearance) => {
                        appearance_queued.store(false, Ordering::Release);
                        look_debounce.changed(Instant::now());
                    }
                    Ok(Save::Approvals(approvals)) => {
                        let file = files.config.with_file_name(zenith_skin::approvals::FILE);
                        match approvals.save(&file) {
                            Ok(()) => tracing::info!(
                                target: "config",
                                "saved {}",
                                zenith_skin::approvals::FILE
                            ),
                            Err(e) => tracing::error!(
                                target: "error",
                                "what you allowed was not saved: {e}"
                            ),
                        }
                    }
                    Ok(Save::Pack(ask)) => {
                        write_appearance(&mut files, &appearance);
                        write_layout(&mut files, &latest);
                        pack_ask(&mut files, ask);
                    }
                    Ok(Save::Skin(ask)) => {
                        // What was changed until now belongs to the skin
                        // that is current now.
                        write_appearance(&mut files, &appearance);
                        write_layout(&mut files, &latest);
                        skin_ask(&mut files, ask);
                    }
                    Ok(Save::Startup(startup)) => {
                        match config::save_startup(&files.config, &startup) {
                            Ok(()) => tracing::info!(target: "config", "saved [startup]"),
                            Err(e) => {
                                tracing::error!(target: "error", "[startup] was not saved: {e}");
                            }
                        }
                    }
                    Ok(Save::LogLevel(category, level)) => {
                        match config::save_log_level(&files.config, &category, level) {
                            Ok(()) => tracing::info!(
                                target: "config",
                                "saved [logging.categories] {category} = \"{}\"",
                                level.as_str()
                            ),
                            Err(e) => {
                                tracing::error!(target: "error", "the log level was not saved: {e}");
                            }
                        }
                    }
                    Ok(Save::Update(update)) => {
                        match config::save_update(&files.config, update) {
                            Ok(()) => tracing::info!(target: "config", "saved [update]"),
                            Err(e) => {
                                tracing::error!(target: "error", "[update] was not saved: {e}");
                            }
                        }
                    }
                    Ok(Save::Privacy(privacy)) => {
                        match config::save_privacy(&files.config, &privacy) {
                            Ok(()) => tracing::info!(target: "config", "saved [privacy]"),
                            Err(e) => {
                                tracing::error!(target: "error", "[privacy] was not saved: {e}");
                            }
                        }
                    }
                    Ok(Save::Recovery(recovery)) => {
                        match config::save_recovery(&files.config, &recovery) {
                            Ok(()) => tracing::info!(target: "config", "saved [recovery]"),
                            Err(e) => {
                                tracing::error!(target: "error", "[recovery] was not saved: {e}");
                            }
                        }
                    }
                    Ok(Save::AppFonts(fonts)) => {
                        match config::save_app_fonts(&files.config, &fonts) {
                            Ok(()) => tracing::info!(target: "config", "saved [fonts]"),
                            Err(e) => {
                                tracing::error!(target: "error", "the fonts were not saved: {e}");
                            }
                        }
                    }
                    Ok(Save::Fonts(fonts)) => match in_look(&mut files, |look| config::save_look_fonts(look, &fonts)) {
                        Ok(()) => tracing::info!(target: "config", "saved [fonts]"),
                        Err(e) => tracing::error!(target: "error", "the fonts were not saved: {e}"),
                    },
                    Ok(Save::BackdropPicture(picture)) => {
                        match in_look(&mut files, |look| config::save_backdrop_picture(look, &picture)) {
                            Ok(()) => tracing::info!(
                                target: "config",
                                "saved [appearance] backdrop_picture = \"{picture}\""
                            ),
                            Err(e) => tracing::error!(
                                target: "error",
                                "the backdrop picture was not saved: {e}"
                            ),
                        }
                    }
                    Ok(Save::Layout) => {
                        // Cleared first: a change made from here on asks
                        // again, and puts the write off a little.
                        queued.store(false, Ordering::Release);
                        debounce.changed(Instant::now());
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => break,
                }
                if writes_config {
                    files.own.wrote(&files.config);
                }
                let now = Instant::now();
                if look_debounce.take(now) {
                    write_appearance(&mut files, &appearance);
                }
                if debounce.take(now) {
                    write_layout(&mut files, &latest);
                }
                if values_due.is_some_and(|due| now >= due) {
                    write_values(&files);
                    values_due = Some(now + VALUES_EVERY);
                }
                if last_good_due.is_some_and(|due| now >= due) {
                    last_good_due = None;
                    keep_last_good(&files);
                }
            }
            // The host is closing: what was still waiting, and the values
            // as they were at the end.
            write_appearance(&mut files, &appearance);
            write_layout(&mut files, &latest);
            write_values(&files);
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

/// The folder of the current skin, to write its look or its layout in.
/// While a read-only skin is current, the user's own copy of it is made
/// first and becomes current (docs/specs/skins-hold-the-look.md §4.3).
/// `None` if that could not be done, which is logged.
fn own_skin(files: &mut SaverFiles) -> Option<PathBuf> {
    if files.skin.is_none() {
        use zenith_skin::store;
        let (of_id, of) = match &files.from {
            Some(id) => (id.clone(), skin_name(&files.skins, id)),
            None => (
                zenith_skin::BUILT_IN_ID.to_owned(),
                store::BUILT_IN_NAME.to_owned(),
            ),
        };
        match store::make_custom(&files.skins, &of_id, &of) {
            Ok((id, name)) => {
                if let Err(e) = config::save_current_skin(&files.config, &id) {
                    tracing::error!(target: "error", "the current skin was not saved: {e}");
                }
                files.own.wrote(&files.config);
                tracing::info!(
                    target: "skin",
                    "{of} is read-only: changes are saved to a new skin, {name} ({}/{id})",
                    store::SKINS_FOLDER
                );
                files
                    .news
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(SkinNews::Copied {
                        id: id.clone(),
                        name,
                        of,
                    });
                widget::notify_settings();
                files.skin = Some(files.skins.join(id));
                files.from = None;
            }
            Err(e) => {
                tracing::error!(target: "error", "a skin of your own could not be made: {e}");
            }
        }
    }
    files.skin.clone()
}

/// Writes the newest appearance, if one is waiting.
fn write_appearance(files: &mut SaverFiles, appearance: &Mutex<Option<Appearance>>) {
    let wanted = appearance.lock().unwrap_or_else(|e| e.into_inner()).take();
    let Some(wanted) = wanted else { return };
    match in_look(files, |look| config::save_look_appearance(look, &wanted)) {
        Ok(()) => tracing::info!(target: "config", "saved [appearance]"),
        Err(e) => tracing::error!(target: "error", "the appearance was not saved: {e}"),
    }
}

/// The name of the skin `id`, as its `skin.toml` gives it.
fn skin_name(skins: &Path, id: &str) -> String {
    use zenith_skin::store;
    if id == zenith_skin::BUILT_IN_ID {
        return store::BUILT_IN_NAME.to_owned();
    }
    store::folder(skins, id)
        .and_then(|folder| zenith_skin::load_folder(&folder).manifest)
        .map_or_else(|| id.to_owned(), |manifest| manifest.name)
}

/// Makes the skin `id` current: reads its look and, unless the layout is
/// kept, its layout, and names it in `config.toml`. Nothing changes if it
/// does not read.
fn switch(files: &mut SaverFiles, id: &str, keep_layout: bool) -> SkinNews {
    use zenith_skin::store;
    let folder = if store::is_read_only(id) {
        None
    } else {
        match store::folder(&files.skins, id).filter(|folder| folder.is_dir()) {
            Some(folder) => Some(folder),
            None => return SkinNews::Refused(format!("The skin {id} is not in the skins folder.")),
        }
    };
    let shown = |e: config::ConfigError| {
        SkinNews::Refused(format!(
            "{}/{id}/{e}. Nothing was changed.",
            store::SKINS_FOLDER
        ))
    };
    let look = match &folder {
        Some(folder) => match config::load(&folder.join(config::LOOK_FILE)) {
            Ok(look) => look,
            Err(e) => return shown(e),
        },
        None => config::Loaded::default(),
    };
    let layout = match &folder {
        _ if keep_layout => NewLayout::Keep,
        Some(folder) => match layout::load(&folder.join(layout::LAYOUT_FILE)) {
            Ok(Some(loaded)) => {
                for warning in &loaded.warnings {
                    tracing::warn!(target: "skin", "{}/{id}/{warning}", store::SKINS_FOLDER);
                }
                NewLayout::Saved(loaded.instances)
            }
            Ok(None) => NewLayout::New { save: true },
            Err(e) => return shown(e),
        },
        None => NewLayout::New { save: false },
    };
    if let Err(e) = config::save_current_skin(&files.config, id) {
        tracing::error!(target: "error", "the current skin was not saved: {e}");
    }
    files.own.wrote(&files.config);
    // Read from its folder, and never written there if it came in a pack.
    let imported = folder.is_some() && store::is_imported(&files.skins, id);
    files.skin = folder.filter(|_| !imported);
    files.from = imported.then(|| id.to_owned());
    tracing::info!(target: "skin", "the current skin is now {id}");
    SkinNews::Switched(Box::new(Switched {
        id: id.to_owned(),
        look,
        layout,
    }))
}

/// Does what the Skins page asked, on this thread so the UI thread never
/// waits for the disk, and leaves what came of it for the UI thread.
fn skin_ask(files: &mut SaverFiles, ask: ipc::SkinAsk) {
    use zenith_skin::store;
    let mut news = Vec::new();
    let done = match ask {
        ipc::SkinAsk::MakeCurrent { id, keep_layout } => {
            news.push(switch(files, &id, keep_layout));
            Ok(())
        }
        ipc::SkinAsk::New { name } => store::new_skin(&files.skins, &name).map(drop),
        ipc::SkinAsk::Duplicate { id } => {
            let name = skin_name(&files.skins, &id);
            store::duplicate(&files.skins, &id, &name).map(drop)
        }
        ipc::SkinAsk::Rename { id, name } => store::rename(&files.skins, &id, &name),
        // Done on the UI thread, which has the approvals.
        ipc::SkinAsk::Approve { .. } => Ok(()),
        ipc::SkinAsk::Delete { id } => {
            let is_current = files.from.as_deref() == Some(id.as_str())
                || store::folder(&files.skins, &id)
                    .is_some_and(|f| files.skin.as_ref() == Some(&f));
            if is_current {
                news.push(switch(files, zenith_skin::BUILT_IN_ID, false));
            }
            store::delete(&files.skins, &id)
        }
    };
    if let Err(e) = done {
        tracing::error!(target: "skin", "{e}");
        news.push(SkinNews::Refused(e.to_string()));
    }
    files
        .news
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .extend(news);
    widget::notify_settings();
}

/// The id of the skin that is current.
fn current_id(files: &SaverFiles) -> String {
    files
        .skin
        .as_ref()
        .and_then(|folder| folder.file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .or_else(|| files.from.clone())
        .unwrap_or_else(|| zenith_skin::BUILT_IN_ID.to_owned())
}

/// Exports or imports a pack (docs/specs/packs.md), on this thread so no
/// save runs meanwhile, and leaves what came of it for the UI thread. A
/// skin that was current and was replaced is read again; a backup that
/// brought `config.toml` makes its skin current, and the rest of that
/// file is applied as a hand edit is.
fn pack_ask(files: &mut SaverFiles, ask: ipc::PackAsk) {
    use zenith_skin::pack;
    let Some(data) = files.skins.parent().map(Path::to_path_buf) else {
        return;
    };
    let mut news = Vec::new();
    let (ok, exported, text, notes) = match ask {
        ipc::PackAsk::Cancel => return,
        ipc::PackAsk::Export {
            kind,
            skin,
            picture,
            paths,
        } => {
            let now = zenith_log::LocalTime::new(
                std::time::SystemTime::now(),
                (crate::startup::offset_source())(),
            );
            let created = now.rfc3339().chars().take(16).collect::<String>();
            let done = pack::export(&pack::ExportFrom {
                data: &data,
                kind,
                skin: (!skin.is_empty()).then_some(skin.as_str()),
                picture,
                paths,
                app: crate::VERSION,
                created: &created.replace('T', " "),
                stamp: &now.file_stamp(),
            });
            match done {
                Ok(done) => {
                    let name = done
                        .file
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    tracing::info!(target: "skin", "exported exports/{name}");
                    for left in &done.left_out {
                        tracing::warn!(target: "skin", "left out of the pack: {left}");
                    }
                    (
                        true,
                        true,
                        format!("Exported to exports/{name}."),
                        done.left_out,
                    )
                }
                Err(e) => {
                    tracing::error!(target: "error", "the pack was not exported: {e}");
                    (
                        false,
                        true,
                        format!("The pack was not exported: {e}"),
                        Vec::new(),
                    )
                }
            }
        }
        ipc::PackAsk::Import { path, replace } => {
            let choice = if replace {
                pack::Choice::Replace
            } else {
                pack::Choice::KeepBoth
            };
            let replacing = |ids: &[String]| {
                files
                    .news
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(SkinNews::Replaced(ids.to_vec()));
            };
            let done =
                pack::import_telling(Path::new(&path), &data, choice, &files.cancel, &replacing);
            match done {
                Ok(got) => {
                    let current = current_id(files);
                    let mut notes = got.notices;
                    if got.config {
                        let id = config::load(&files.config)
                            .ok()
                            .and_then(|loaded| loaded.skin)
                            .unwrap_or_else(|| zenith_skin::BUILT_IN_ID.to_owned());
                        news.push(switch(files, &id, false));
                        // The pack's file, not ours: the watcher reads the
                        // rest of it as it reads a hand edit.
                        files.own.forget();
                        notes.push(
                            "Your settings were replaced. The ones before are in session/before-import."
                                .into(),
                        );
                    } else if got.skins.iter().any(|(id, _)| *id == current) {
                        news.push(switch(files, &current, false));
                    }
                    let names: Vec<&str> =
                        got.skins.iter().map(|(_, name)| name.as_str()).collect();
                    tracing::info!(target: "skin", "imported a pack: {}", names.join(", "));
                    for note in &notes {
                        tracing::info!(target: "skin", "import: {note}");
                    }
                    (
                        true,
                        false,
                        format!(
                            "Imported: {}. Make one current under Skins.",
                            names.join(", ")
                        ),
                        notes,
                    )
                }
                Err(pack::Stopped::Cancelled) => {
                    tracing::info!(target: "skin", "the import was cancelled");
                    (
                        false,
                        false,
                        "Import cancelled. Nothing was changed.".into(),
                        Vec::new(),
                    )
                }
                Err(pack::Stopped::Refused(why)) => {
                    tracing::warn!(target: "skin", "a pack was not imported: {why}");
                    (
                        false,
                        false,
                        format!("This pack was not imported: {why}"),
                        Vec::new(),
                    )
                }
            }
        }
    };
    news.push(SkinNews::Pack {
        ok,
        exported,
        text,
        notes,
    });
    files
        .news
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .extend(news);
    widget::notify_settings();
}

/// Runs `write` on the current skin's `look.toml`.
fn in_look(
    files: &mut SaverFiles,
    write: impl FnOnce(&Path) -> Result<(), config::ConfigError>,
) -> Result<(), config::ConfigError> {
    match own_skin(files) {
        Some(skin) => write(&skin.join(config::LOOK_FILE)),
        // Said where it failed.
        None => Ok(()),
    }
}

/// Writes the newest layout, if one is waiting.
fn write_layout(files: &mut SaverFiles, latest: &Mutex<Option<Vec<Placed>>>) {
    let instances = latest.lock().unwrap_or_else(|e| e.into_inner()).take();
    let Some(instances) = instances else { return };
    let Some(skin) = own_skin(files) else { return };
    match layout::save(&skin.join(layout::LAYOUT_FILE), &instances) {
        Ok(()) => tracing::info!(
            target: "config",
            "saved {} with {} instance(s)",
            layout::LAYOUT_FILE,
            instances.len()
        ),
        Err(e) => tracing::error!(target: "error", "the layout was not saved: {e}"),
    }
}

/// Whether the next start begins with the last value of `key`. The other
/// calendars are over a thousand values, and worked out at once.
fn worth_keeping(key: &str) -> bool {
    key.strip_prefix("calendar.system.")
        .is_none_or(|rest| rest.starts_with("gregorian.") && !rest.ends_with(".with"))
}

/// Writes the values on show for the next start to begin with.
fn write_values(files: &SaverFiles) {
    let Some(file) = &files.values else { return };
    let mut values = files.bus.snapshot();
    values.retain(|(key, _)| worth_keeping(key));
    match session::save_values(file, unix_ms(), &values) {
        Ok(()) => tracing::debug!(
            target: "config",
            "saved {} with {} value(s)",
            session::VALUES_FILE,
            values.len()
        ),
        Err(e) => tracing::error!(target: "error", "the values were not saved: {e}"),
    }
}

/// The host has stayed up: copies the files it started from to
/// `session/last-good/`, each only if it still reads (a hand edit since
/// may have broken it).
fn keep_last_good(files: &SaverFiles) {
    for file in &files.keep {
        let reads = if file == &files.config {
            config::load(file).is_ok()
        } else {
            layout::load(file).is_ok()
        };
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        if !reads {
            tracing::warn!(target: "config", "{name} no longer reads; not kept as last good");
            continue;
        }
        match session::keep_last_good(file, &files.last_good) {
            Ok(()) => {
                if file != &files.config {
                    let skin = file.parent().and_then(Path::file_name);
                    safe_mode::note_layout_of(&files.last_good, skin);
                }
                tracing::info!(target: "config", "kept {name} as last good");
            }
            Err(e) => tracing::error!(target: "error", "{name} was not kept as last good: {e}"),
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
    fn the_current_skin_gives_its_look_and_one_that_does_not_read_falls_back_and_says_so() {
        let data = std::env::temp_dir().join(format!("zenith-current-skin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        let skins_folder = data.join(skins::SKINS_FOLDER);
        zenith_skin::store::make(&skins_folder, "night", "Night").expect("made");
        let look = skins_folder.join("night").join(config::LOOK_FILE);
        std::fs::write(&look, "[appearance]\nopacity = 40\n").expect("written");
        let named = |id: &str| config::Loaded {
            skin: Some(id.to_owned()),
            ..config::Loaded::default()
        };

        // A skin that reads: its look, and its folder to save into.
        let mut notices = Vec::new();
        let (loaded, folder) = with_current_skin(named("night"), &data, &mut notices);
        assert_eq!(loaded.appearance.opacity, 40);
        assert_eq!(folder, Some(skins_folder.join("night")));
        assert!(notices.is_empty(), "{notices:?}");

        // Its look is broken: the built-in skin, said with the file and
        // the line, and nowhere to save, so the file is not written over.
        std::fs::write(&look, "[appearance\n").expect("written");
        let (loaded, folder) = with_current_skin(named("night"), &data, &mut notices);
        assert_eq!(loaded.appearance, Appearance::default());
        assert_eq!(folder, None);
        assert_eq!(notices.len(), 1);
        assert!(
            notices[0].contains("skins/night/look.toml, line 1"),
            "{notices:?}"
        );
        assert!(notices[0].contains("Zenith Nova"), "{notices:?}");

        // Gone, or not a skin's id at all: the same, and never a path
        // out of the skins folder.
        for id in ["gone", "../night"] {
            notices.clear();
            let (_, folder) = with_current_skin(named(id), &data, &mut notices);
            assert_eq!(folder, None);
            assert_eq!(notices.len(), 1, "{id}");
        }

        // The built-in skin is no folder and says nothing.
        notices.clear();
        let (_, folder) = with_current_skin(named(zenith_skin::BUILT_IN_ID), &data, &mut notices);
        assert_eq!(folder, None);
        assert!(notices.is_empty());
        let _ = std::fs::remove_dir_all(data);
    }

    #[test]
    fn a_change_is_saved_to_the_current_skin_and_to_no_other() {
        let data = std::env::temp_dir().join(format!("zenith-one-skin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        let skins_folder = data.join(skins::SKINS_FOLDER);
        for (id, name) in [("day", "Day"), ("night", "Night")] {
            zenith_skin::store::make(&skins_folder, id, name).expect("made");
        }
        let look = |id: &str| skins_folder.join(id).join(config::LOOK_FILE);
        let mut files = SaverFiles {
            config: data.join(config::CONFIG_FILE),
            skins: skins_folder.clone(),
            skin: Some(skins_folder.join("day")),
            from: None,
            cancel: Arc::default(),
            news: Arc::default(),
            values: None,
            last_good: data.join("last-good"),
            own: crate::reload::OwnSaves::default(),
            keep: Vec::new(),
            bus: Arc::new(Bus::new(Box::new(|| true))),
        };
        let wanted = |opacity| {
            Mutex::new(Some(Appearance {
                opacity,
                ..Appearance::default()
            }))
        };
        let opacity_of = |id: &str| config::load(&look(id)).expect("reads").appearance.opacity;

        // Saved to the current skin's look; the other skin and
        // `config.toml` are not written.
        write_appearance(&mut files, &wanted(40));
        assert_eq!(opacity_of("day"), 40);
        assert!(!look("night").exists());
        assert!(!files.config.exists());

        // The other skin made current: the next change is its own, and
        // the first skin keeps what it had.
        assert!(matches!(
            switch(&mut files, "night", false),
            SkinNews::Switched(_)
        ));
        assert_eq!(files.skin, Some(skins_folder.join("night")));
        write_appearance(&mut files, &wanted(70));
        assert_eq!(opacity_of("night"), 70);
        assert_eq!(opacity_of("day"), 40);
        let config = std::fs::read_to_string(&files.config).expect("written");
        assert!(config.contains("current = \"night\""), "{config}");
        assert!(!config.contains("opacity"), "{config}");
        let _ = std::fs::remove_dir_all(data);
    }

    #[test]
    fn an_imported_skin_is_never_written_and_replacing_the_current_one_reads_it_again() {
        let home = std::env::temp_dir().join(format!("zenith-pack-host-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        // Somebody's data folder, with a skin exported from it.
        let theirs = home.join("theirs");
        let their_skins = theirs.join(skins::SKINS_FOLDER);
        zenith_skin::store::make(&their_skins, "night", "Night").expect("made");
        std::fs::write(
            their_skins.join("night").join(config::LOOK_FILE),
            "[appearance]\nopacity = 55\n",
        )
        .expect("written");
        let saver = |data: &Path, skin: Option<PathBuf>| SaverFiles {
            config: data.join(config::CONFIG_FILE),
            skins: data.join(skins::SKINS_FOLDER),
            skin,
            from: None,
            cancel: Arc::default(),
            news: Arc::default(),
            values: None,
            last_good: data.join("last-good"),
            own: crate::reload::OwnSaves::default(),
            keep: Vec::new(),
            bus: Arc::new(Bus::new(Box::new(|| true))),
        };
        let said = |files: &SaverFiles| -> Vec<(bool, String)> {
            let mut news = files.news.lock().expect("not poisoned");
            news.drain(..)
                .filter_map(|one| match one {
                    SkinNews::Pack { ok, text, .. } => Some((ok, text)),
                    _ => None,
                })
                .collect()
        };
        let mut from = saver(&theirs, Some(their_skins.join("night")));
        pack_ask(
            &mut from,
            ipc::PackAsk::Export {
                kind: ipc::PackKind::SkinLayout,
                skin: "night".into(),
                picture: false,
                paths: false,
            },
        );
        let exported = said(&from);
        assert!(exported[0].0, "{exported:?}");
        let pack = std::fs::read_dir(theirs.join("exports"))
            .expect("is there")
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .find(|path| path.extension().is_some_and(|e| e == "zdpack"))
            .expect("a pack was written to exports/");

        // Imported here, where no skin is the user's yet.
        let mine = home.join("mine");
        let my_skins = mine.join(skins::SKINS_FOLDER);
        let mut files = saver(&mine, None);
        let import = |files: &mut SaverFiles, replace| {
            pack_ask(
                files,
                ipc::PackAsk::Import {
                    path: pack.to_string_lossy().into_owned(),
                    replace,
                },
            );
        };
        import(&mut files, false);
        assert!(said(&files)[0].0);
        assert!(zenith_skin::store::is_imported(&my_skins, "night"));
        // Importing makes nothing current.
        assert!(files.skin.is_none() && files.from.is_none());

        // Made current, it is read from its folder and not written there:
        // the first change goes to a copy, which becomes current.
        assert!(matches!(
            switch(&mut files, "night", false),
            SkinNews::Switched(_)
        ));
        assert_eq!(
            (files.skin.clone(), files.from.as_deref()),
            (None, Some("night"))
        );
        let wanted = Mutex::new(Some(Appearance {
            opacity: 80,
            ..Appearance::default()
        }));
        write_appearance(&mut files, &wanted);
        let opacity_of = |id: &str| {
            config::load(&my_skins.join(id).join(config::LOOK_FILE))
                .expect("reads")
                .appearance
                .opacity
        };
        assert_eq!(opacity_of("night"), 55);
        assert_eq!(opacity_of("night-custom"), 80);
        assert_eq!(files.skin, Some(my_skins.join("night-custom")));
        assert_eq!(files.from, None);

        // The imported one made current again, then replaced by the pack:
        // it is read again, so the desktop does not keep the old one.
        let _ = switch(&mut files, "night", false);
        files.news.lock().expect("not poisoned").clear();
        import(&mut files, true);
        let news = std::mem::take(&mut *files.news.lock().expect("not poisoned"));
        assert!(
            news.iter()
                .any(|one| matches!(one, SkinNews::Switched(to) if to.id == "night")),
            "the replaced current skin is read again"
        );
        assert!(mine.join("session/before-import/skins/night").is_dir());
        // A cancelled import says so and changes nothing.
        files.cancel.store(true, Ordering::Release);
        import(&mut files, false);
        let cancelled = said(&files);
        assert!(
            !cancelled[0].0 && cancelled[0].1.contains("cancelled"),
            "{cancelled:?}"
        );
        assert!(!my_skins.join("night-2").exists());
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn a_refused_run_write_saves_nothing_and_says_why() {
        // No exe path: the Run value can't be written, as when the
        // registry refuses.
        let mut start = StartWithWindows {
            on: false,
            disabled_by_windows: false,
            exe: None,
            data_dir: None,
        };
        let (send, saves) = sync_channel(4);
        let refused = switch_start_with_windows(&mut start, true, &send).unwrap_err();
        assert_eq!(
            refused,
            "Start with Windows couldn't be turned on: ZenithDesklet.exe's own path is unknown."
        );
        assert!(!start.on);
        assert!(saves.try_recv().is_err(), "nothing was sent to be saved");
    }

    #[test]
    fn every_setting_a_docks_icons_are_made_by_has_them_made_again() {
        let made_by = |settings: &[(&str, &str)]| {
            let text =
                |(key, value): &(&str, &str)| (key.to_string(), Setting::Text((*value).into()));
            let dock = Dock::of(&settings.iter().map(text).collect());
            (dock.look, dock.flat)
        };
        let own = ("mono", "own");
        for (before, after) in [
            (vec![], vec![("icon_style", "neon")]),
            (vec![], vec![("mono", "black")]),
            (vec![own], vec![own, ("mono_color", "#112233")]),
        ] {
            assert_ne!(made_by(&before), made_by(&after));
            let (changed, _) = after[after.len() - 1];
            assert!(DOCK_SHOWN_BY.contains(&changed), "{changed}");
        }
    }

    #[test]
    fn a_dock_goes_on_its_edge_and_back_where_it_was_dropped() {
        let work = Rect {
            left: 100,
            top: 0,
            right: 2020,
            bottom: 1040,
        };
        for edge in [Edge::Bottom, Edge::Top, Edge::Left, Edge::Right] {
            for offset in [0, 25, 50, 100] {
                let size = if edge.lies() { (400, 98) } else { (254, 400) };
                let at = super::dock_place(edge, offset, size, work, 6);
                assert_eq!((at.right - at.left, at.bottom - at.top), size);
                assert!(at.left >= 100 && at.right <= 2020);
                assert!(at.top >= 0 && at.bottom <= 1040);
                // Its bar, against the edge.
                let middle = match edge {
                    Edge::Bottom => ((at.left + at.right) / 2, at.bottom - 32),
                    Edge::Top => ((at.left + at.right) / 2, at.top + 32),
                    Edge::Left => (at.left + 32, (at.top + at.bottom) / 2),
                    Edge::Right => (at.right - 32, (at.top + at.bottom) / 2),
                };
                let bar = if edge.lies() { (400, 64) } else { (64, 400) };
                // A corner is as near to the other edge.
                if (1..100).contains(&offset) {
                    assert_eq!(super::nearest_edge(middle, work, bar), (edge, offset));
                }
            }
        }
        // More than the screen holds is the screen.
        let wide = super::dock_place(Edge::Bottom, 50, (5000, 98), work, 6);
        assert_eq!((wide.left, wide.right), (100, 2020));
    }

    #[test]
    fn the_other_calendars_are_not_written_every_minute() {
        assert!(worth_keeping("cpu.total") && worth_keeping("calendar.title"));
        assert!(worth_keeping("calendar.system.gregorian.day.3"));
        assert!(!worth_keeping("calendar.system.maya.day.3"));
        assert!(!worth_keeping("calendar.system.gregorian.with"));
    }

    #[test]
    fn volume_beeps_unless_its_own_setting_says_no() {
        let type_id = TypeId::new("zenith-nova/volume");
        let volume = definition_of(&type_id, &Settings::new()).expect("a volume widget");
        // (After it come the two every Zenith Nova widget has.)
        assert_eq!(
            volume.switches[..1],
            [Switch {
                setting: "beep".into(),
                title: "Beep When the Wheel Changes the Volume".into(),
                default: true,
            }]
        );
        assert_eq!(
            volume.widget.defaults.get("beep"),
            Some(&Setting::Bool(true))
        );
        let mut settings = Settings::new();
        assert!(beeps(&volume, &settings));
        settings.insert("beep".into(), Setting::Bool(false));
        assert!(!beeps(&volume, &settings));
        settings.insert("beep".into(), Setting::Bool(true));
        assert!(beeps(&volume, &settings));
        // A widget with no such switch beeps.
        let clock = definition_of(&TypeId::new("zenith-nova/clock"), &settings).expect("a clock");
        assert!(beeps(
            &clock,
            &Settings::from([("beep".to_owned(), Setting::Bool(false))])
        ));
        // Something that isn't on or off is the default.
        settings.insert("beep".into(), Setting::Text("no".into()));
        assert!(beeps(&volume, &settings));
    }

    #[test]
    fn a_widget_added_later_goes_where_the_start_layout_puts_the_next_one() {
        let sizes = [(272.0, 88.0), (272.0, 236.0)];
        let all = [(272.0, 88.0), (272.0, 236.0), (240.0, 84.0)];
        assert_eq!(
            next_position(&sizes, (240.0, 84.0), (120, 120), 144),
            start_positions(&all, (120, 120), 144)[2]
        );
        // The first widget of all starts the layout.
        assert_eq!(
            next_position(&[], (240.0, 84.0), (120, 120), 96),
            (120, 120)
        );
    }

    #[test]
    fn only_a_font_widgets_draw_in_draws_them_again() {
        let georgia = FontId::System("Georgia".into());
        for role in [Role::WidgetText, Role::WidgetDisplay, Role::WidgetMono] {
            assert!(fonts_draw_again(&ipc::FontsChange::Role(
                role,
                georgia.clone()
            )));
            assert!(fonts_draw_again(&ipc::FontsChange::Role(
                role,
                FontId::Default
            )));
        }
        // The Settings window's font and the dock's labels are in no widget.
        for role in [Role::Settings, Role::DockLabels] {
            assert!(!fonts_draw_again(&ipc::FontsChange::Role(
                role,
                georgia.clone()
            )));
        }
        assert!(fonts_draw_again(&ipc::FontsChange::Emoji(
            zenith_core::fonts::EmojiStyle::Twemoji
        )));
        assert!(fonts_draw_again(&ipc::FontsChange::UseMyFontsInEverySkin(
            true
        )));
    }

    #[test]
    fn a_clock_is_made_with_the_face_its_settings_name() {
        let clock = TypeId::new("zenith-nova/clock");
        let face = |settings: &Settings| {
            let definition = definition_of(&clock, settings).expect("a clock");
            let looks = definition.looks.expect("a clock has looks");
            looks.options[looks.current].0.clone()
        };
        let mut settings = Settings::new();
        assert_eq!(face(&settings), "digital");
        for name in ["analog", "ring", "digital"] {
            settings.insert("face".into(), Setting::Text(name.into()));
            assert_eq!(face(&settings), name);
        }
        // One it doesn't have, or not a text, is the digital one.
        settings.insert("face".into(), Setting::Text("sundial".into()));
        assert_eq!(face(&settings), "digital");
        settings.insert("face".into(), Setting::Integer(2));
        assert_eq!(face(&settings), "digital");
    }

    /// Dropped on another edge the dock went back to its own (BUG-0006).
    #[test]
    fn a_dock_can_be_put_on_every_edge() {
        let dock = TypeId::new("zenith-nova/dock");
        let dock = definition_of(&dock, &Settings::new()).expect("a dock");
        let can = |setting, value| super::can_hold(&dock, setting, &value);
        for edge in [Edge::Bottom, Edge::Top, Edge::Left, Edge::Right] {
            assert!(can("edge", Setting::Text(edge.as_str().into())));
        }
        assert!(!can("edge", Setting::Text("middle".into())));
        assert!(can("offset", Setting::Integer(20)));
        assert!(!can("offset", Setting::Integer(101)));
    }

    #[test]
    fn a_clock_is_made_with_its_switches_whatever_its_face_setting() {
        let clock = TypeId::new("zenith-nova/clock");
        let high = |settings: &Settings| definition_of(&clock, settings).expect("a clock").size.1;
        // No face named, a face named, and one that isn't a face: each
        // without its date is shorter than with it.
        for face in [None, Some("analog"), Some("sundial")] {
            let mut settings = Settings::new();
            if let Some(face) = face {
                settings.insert("face".into(), Setting::Text(face.into()));
            }
            let dated = high(&settings);
            settings.insert("date".into(), Setting::Bool(false));
            assert!(high(&settings) < dated, "{face:?}");
        }
    }

    #[test]
    fn a_change_of_any_colour_a_widget_draws_in_redraws_every_widget() {
        use zenith_core::config::{Harmony, LabelMode, SecondaryMode, TextMode};
        let rgb = Rgb(1, 2, 3);
        // A widget whose values are still (a calendar, the volume) draws
        // only when told to: each of these must tell it.
        for change in [
            AppearanceChange::AccentMode(AccentMode::Windows),
            AppearanceChange::AccentMode(AccentMode::Backdrop),
            AppearanceChange::Accent(rgb),
            AppearanceChange::SecondaryMode(SecondaryMode::Custom),
            AppearanceChange::Harmony(Harmony::Triadic),
            AppearanceChange::WidgetIcons(config::WidgetIcons::Neon),
            AppearanceChange::Secondary(rgb),
            AppearanceChange::TextMode(TextMode::Custom),
            AppearanceChange::Text(rgb),
            AppearanceChange::LabelMode(LabelMode::Custom),
            AppearanceChange::Label(rgb),
            AppearanceChange::Background(Background::Mica),
        ] {
            assert!(draws_again(&change), "{change:?}");
        }
        // These are shown or remade another way and draw nothing here.
        for change in [
            AppearanceChange::Opacity(50),
            AppearanceChange::Theme(AppTheme::Light),
            AppearanceChange::Backdrop(Backdrop::Picture),
            AppearanceChange::BackdropBehindIcons(true),
            AppearanceChange::BackdropArea(BackdropArea::Screen),
        ] {
            assert!(!draws_again(&change), "{change:?}");
        }
    }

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
