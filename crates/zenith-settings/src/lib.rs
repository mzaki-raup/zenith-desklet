//! The settings window (`ZenithDesklet.exe --settings`,
//! docs/specs/settings-app.md): an egui app in its own process, talking to
//! the host over the settings pipe. No Windows code lives here: the pipe
//! and the font files come in through [`Options`], so this crate builds and
//! is linted anywhere.

mod appearance;
mod code_source;
mod color;
mod desktop;
mod dock_items;
mod fonts;
mod form;
mod link;
mod log_sources;
mod logs;
mod look;
#[cfg(test)]
mod overlaps;
mod packs;
mod pages;
mod place;
mod place_finder;
mod preview;
mod privacy;
mod skins;
mod startup;
mod updates;
mod widgets;

use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use eframe::egui;
use zenith_core::config::{AppTheme, Backdrop, BackdropArea};
use zenith_core::fonts::FontId;
use zenith_core::ipc::{AppearanceChange, Change, FontsChange, Message, StartupChange};
use zenith_core::snap::Rect;

use desktop::{Ask, DesktopPage};
use fonts::FontPicker;
use link::{Shared, Status};
use pages::Page;

use code_source::CodeSource;
use dock_items::DockItems;
pub use dock_items::{DockApps, InstalledApp, ItemPick};
pub use fonts::{ListFonts, LocateFonts};
use log_sources::LogSources;
pub use log_sources::{ListLogs, LogList};
use logs::LogsPage;
pub use logs::{ExportLogs, Folder, OpenFolder};
pub use look::settings_font;
use startup::StartupPage;
pub use startup::{ListCrashes, OpenCrash, Report};

/// The window's title; a second `--settings` finds the first by it.
/// How large the window opens: wide enough for the Widgets page side by
/// side (CR-0016).
pub const WINDOW_SIZE: [f32; 2] = [1400.0, 780.0];
pub const WINDOW_TITLE: &str = "Zenith Desklet — Settings";

/// The app icon (`assets/icon`, made from the master by
/// `scripts/generate-icons.ps1`), large enough for the taskbar at 200 %.
const APP_ICON: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/icon/png/zenithdesklet-256.png"
));

/// One connection to the host: its two directions.
pub struct Link {
    pub read: Box<dyn Read + Send>,
    pub write: Box<dyn Write + Send>,
}

/// Connects to the host's settings pipe, or says why not.
pub type Connect = Box<dyn Fn() -> io::Result<Link> + Send>;

/// Something done to the window from outside egui, which draws nothing
/// while the window is minimised and so would never act on a request.
pub type WindowCall = Box<dyn Fn() + Send>;

/// Opens Windows' Open dialog for a picture without waiting for it, and
/// calls the answer with the file chosen, or `None`, from another thread.
pub type PickPicture = Box<dyn Fn(Box<dyn FnOnce(Option<PathBuf>) + Send>)>;

/// The same for a log to follow, or with `true` for a folder of them.
pub type PickLog = Box<dyn Fn(bool, Box<dyn FnOnce(Option<PathBuf>) + Send>)>;
/// The same for something to put on a dock.
pub type PickItem = Box<dyn Fn(ItemPick, Box<dyn FnOnce(Option<PathBuf>) + Send>)>;

/// The backdrop behind each of these work areas, in order, as a small
/// picture for the Desktop page (width, height, premultiplied RGBA): the
/// backdrop picture (relative to the data folder) when there is one, else
/// Windows' wallpaper; `None` for one that can't be read. Blocks: called on
/// a thread of its own.
pub type PreviewBackdrop =
    Arc<dyn Fn(&[Rect], Option<&str>, BackdropArea) -> BackdropPictures + Send + Sync>;

/// What a preview backdrop was made for: the picture, if any, the part of
/// each monitor it fills, and the monitors' work areas.
type BackdropFor = (Option<String>, BackdropArea, Vec<Rect>);

/// Each monitor's backdrop picture, as [`PreviewBackdrop`] makes them.
type BackdropPictures = Vec<Option<(u32, u32, Vec<u8>)>>;

/// What the binary gives the window.
pub struct Options {
    /// This build's version, said to the host in `Hello`.
    pub version: String,
    /// The theme to open in, from `config.toml`, until the host says.
    pub theme: AppTheme,
    /// The text font: a name and the file's bytes ([`settings_font`]).
    pub font: (String, Vec<u8>),
    /// The font `font` was read for: `[fonts] settings`.
    pub font_id: FontId,
    /// The files of an installed family, and every installed family, for
    /// the font pickers.
    pub locate_fonts: LocateFonts,
    pub list_fonts: ListFonts,
    pub connect: Connect,
    /// Restores the window and brings it to the front (`Focus`).
    pub raise: WindowCall,
    /// Closes the window (`Exit`).
    pub close: WindowCall,
    /// Choose Picture… on the Desktop page's row and the Appearance page.
    pub pick_picture: PickPicture,
    /// Choose Pack… on the Import / Export page.
    pub pick_pack: PickPicture,
    /// Browse… in the Log Scroller's dialog, and what it lists.
    pub pick_log: PickLog,
    /// Browse… in the Code Scroller's dialog.
    pub pick_text: PickLog,
    /// The Add buttons in the dock's dialog.
    pub pick_item: PickItem,
    /// Add Installed App… and Add Command… there.
    pub dock_apps: DockApps,
    pub list_logs: ListLogs,
    /// `skins/` in the data folder, for the review of a pack.
    pub skins_dir: PathBuf,
    /// The backdrop under the Desktop page's monitors.
    pub preview_backdrop: PreviewBackdrop,
    /// The crash reports, and opening one or their folder, for the
    /// Startup & Recovery page.
    pub list_crashes: ListCrashes,
    pub open_crash: OpenCrash,
    /// `logs/` in the data folder, the export and the folders to open,
    /// for the Logs page.
    pub logs_dir: PathBuf,
    pub export_logs: ExportLogs,
    pub open_folder: OpenFolder,
    /// What is done with a Console Runner's collections of the user's.
    pub collections: Collections,
}

/// Opens the user's collection of this file name in Notepad, or with none
/// writes the commented template under a new one and opens that: its file
/// name, or why not.
pub type Collections = Box<dyn Fn(Option<&str>) -> Result<String, String>>;

/// What a picture is being chosen for.
enum Picking {
    /// A widget's own background, by instance id.
    Widget(String),
    /// The backdrop acrylic and Mica blur.
    Backdrop,
    /// A pack to import.
    Pack,
    /// A log, or a folder of them, for a Log Scroller.
    Log,
    /// What a Code Scroller plays.
    Text,
    /// Something for a dock.
    Item(ItemPick),
}

/// The files of an installed font family, from the platform layer.
pub type LocateFont = dyn Fn(&str) -> Vec<PathBuf>;

/// Opens the window and returns when it is closed.
pub fn run(options: Options) -> Result<(), String> {
    let Options {
        version,
        theme,
        font,
        font_id,
        locate_fonts,
        list_fonts,
        connect,
        raise,
        close,
        pick_picture,
        pick_pack,
        pick_log,
        pick_text,
        pick_item,
        dock_apps,
        list_logs,
        skins_dir,
        preview_backdrop,
        list_crashes,
        open_crash,
        logs_dir,
        export_logs,
        open_folder,
        collections,
    } = options;
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(WINDOW_TITLE)
        .with_inner_size(WINDOW_SIZE)
        .with_min_inner_size([860.0, 560.0]);
    // Zenith's own icon in the title bar and on the taskbar, not eframe's.
    match eframe::icon_data::from_png_bytes(APP_ICON) {
        Ok(icon) => viewport = viewport.with_icon(icon),
        Err(e) => tracing::error!(target: "error", "settings: the app icon didn't load: {e}"),
    }
    let native = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        WINDOW_TITLE,
        native,
        Box::new(move |cc| {
            look::install(&cc.egui_ctx, font);
            let shared = Arc::new(Mutex::new(Shared::default()));
            let calls = link::Calls { raise, close };
            link::start(
                connect,
                calls,
                version,
                Arc::clone(&shared),
                cc.egui_ctx.clone(),
            )
            .map_err(|e| format!("the settings pipe thread could not start: {e}"))?;
            let (picked_send, picked) = channel();
            let (backdrop_send, backdrop_made) = channel();
            Ok(Box::new(SettingsApp {
                font_picker: FontPicker::new(locate_fonts, list_fonts, font_id),
                pick_picture,
                pick_pack,
                pick_log,
                pick_text,
                pick_item,
                log_sources: LogSources::new(list_logs),
                code_source: CodeSource::default(),
                place_finder: place_finder::PlaceFinder::default(),
                dock_items: DockItems::new(dock_apps),
                packs: packs::PacksPage::new(skins_dir),
                preview_backdrop,
                backdrop_for: None,
                backdrop_send,
                backdrop_made,
                picking: false,
                picked_send,
                picked,
                page: first_page(),
                shared,
                theme: None,
                start_theme: theme,
                desktop: DesktopPage::new(),
                startup: StartupPage::new(list_crashes, open_crash),
                privacy: privacy::PrivacyPage::default(),
                updates: updates::UpdatesPage::default(),
                skins: skins::SkinsPage::default(),
                logs: LogsPage::new(logs_dir, export_logs, open_folder),
                collections,
                subscribed: None,
                gallery_for: None,
                connection: 0,
                focused: true,
            }))
        }),
    )
    .map_err(|e| e.to_string())
}

struct SettingsApp {
    /// The font pickers' list, previews and thread.
    font_picker: FontPicker,
    page: Page,
    shared: Arc<Mutex<Shared>>,
    /// The theme last applied; `None` before the first frame.
    theme: Option<AppTheme>,
    start_theme: AppTheme,
    desktop: DesktopPage,
    startup: StartupPage,
    privacy: privacy::PrivacyPage,
    updates: updates::UpdatesPage,
    skins: skins::SkinsPage,
    logs: LogsPage,
    collections: Collections,
    /// The connection the Desktop page subscribed on, while it is.
    subscribed: Option<u64>,
    /// The connection the Widgets page asked for its gallery on, while it
    /// shows.
    gallery_for: Option<(u64, Page)>,
    /// The connection the page last saw.
    connection: u64,
    /// The window had the focus last frame.
    focused: bool,
    pick_picture: PickPicture,
    pick_pack: PickPicture,
    pick_log: PickLog,
    pick_text: PickLog,
    pick_item: PickItem,
    log_sources: LogSources,
    code_source: CodeSource,
    place_finder: place_finder::PlaceFinder,
    dock_items: DockItems,
    packs: packs::PacksPage,
    /// The Open dialog is up.
    picking: bool,
    /// The dialog's answers: what it was for and the file chosen.
    picked_send: Sender<(Picking, Option<PathBuf>)>,
    picked: Receiver<(Picking, Option<PathBuf>)>,
    preview_backdrop: PreviewBackdrop,
    /// What the Desktop page's backdrop was last asked for, and the answers.
    backdrop_for: Option<BackdropFor>,
    backdrop_send: Sender<(BackdropFor, BackdropPictures)>,
    backdrop_made: Receiver<(BackdropFor, BackdropPictures)>,
}

impl SettingsApp {
    fn send(&self, message: Message) {
        self.shared
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .send(message);
    }

    /// Subscribes while the Desktop page shows and Zenith is there; again
    /// on a new connection and when the window gets the focus back (the
    /// host sends nothing while it is minimised); unsubscribes otherwise.
    fn subscribe(&mut self, ctx: &egui::Context, connected: bool) {
        let focused = ctx.input(|i| i.focused);
        let regained = focused && !self.focused;
        self.focused = focused;
        let want = connected && self.page == Page::Desktop;
        if want && (self.subscribed != Some(self.connection) || regained) {
            self.send(Message::Subscribe);
            self.subscribed = Some(self.connection);
        } else if !want && self.subscribed.take().is_some() && connected {
            self.send(Message::Unsubscribe);
        }
    }
}

/// The page the window opens on: Desktop. A debug build opens on the one
/// `ZENITH_DEBUG_PAGE` names by its title ("Widgets"), so a page can be
/// looked at without a click.
fn first_page() -> Page {
    #[cfg(debug_assertions)]
    if let Ok(wanted) = std::env::var("ZENITH_DEBUG_PAGE")
        && let Some(page) = Page::ALL
            .into_iter()
            .find(|page| page.title().eq_ignore_ascii_case(wanted.trim()))
    {
        tracing::warn!(target: "activity", "debug: opening on the {} page", page.title());
        return page;
    }
    Page::Desktop
}

impl eframe::App for SettingsApp {
    /// Everything pasted, into whatever field, passes here first.
    fn raw_input_hook(&mut self, _ctx: &egui::Context, input: &mut egui::RawInput) {
        form::clean_pasted(&mut input.events);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let (status, state, states, connection, snapshots, refused) = {
            let mut shared = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            let snapshots = std::mem::take(&mut shared.snapshots);
            // Edit in Settings: the Widgets page, with that widget selected.
            if let Some(id) = shared.edit.take() {
                self.page = Page::Widgets;
                self.desktop.select(id);
            }
            (
                shared.status.clone(),
                shared.state.clone(),
                shared.states,
                shared.connection,
                snapshots,
                shared.refused.clone(),
            )
        };
        let theme = state.as_deref().map(|s| s.theme);
        let widgets = state.as_deref().map(|s| s.instances.len());
        let ctx = ui.ctx().clone();
        if connection != self.connection {
            self.connection = connection;
            self.desktop.forget();
            self.log_sources.close();
            self.code_source.close();
            self.place_finder.close();
            self.dock_items.close();
        }
        self.desktop.take(&ctx, snapshots);
        let connected = status == Status::Connected;
        if let Some(state) = state.as_deref().filter(|_| connected) {
            self.ask_backdrop(&ctx, state);
            // The Settings role's font, read off this thread.
            self.font_picker
                .follow_window_font(&ctx, &state.fonts.settings);
        }
        if let Some(font) = self.font_picker.poll(&ctx) {
            look::install(&ctx, font);
        }
        while let Ok((made_for, pictures)) = self.backdrop_made.try_recv() {
            if self.backdrop_for.as_ref() == Some(&made_for) {
                self.desktop.set_backdrop(&ctx, pictures);
            }
        }
        self.subscribe(&ctx, connected);
        // After any Unsubscribe, which drops the pictures not yet sent. Asked
        // again each time the page opens, so the pictures have the colours
        // and fonts of now.
        // The other two preview an entrance on them.
        let pictured = matches!(self.page, Page::Widgets | Page::Desktop | Page::Appearance);
        if !pictured || !connected {
            self.gallery_for = None;
        } else if self.gallery_for != Some((self.connection, self.page)) {
            self.gallery_for = Some((self.connection, self.page));
            self.send(Message::Gallery);
        }
        let theme = theme.unwrap_or(self.start_theme);
        if self.theme != Some(theme) {
            look::apply_theme(&ctx, theme);
            self.theme = Some(theme);
        }
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.add_space(4.0);
            match &status {
                Status::Connecting => {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        "Not connected to Zenith — reconnecting…",
                    );
                }
                Status::Connected => {
                    let count = widgets.unwrap_or(0);
                    let noun = if count == 1 { "widget" } else { "widgets" };
                    ui.label(format!("Connected · {count} {noun}"));
                }
                Status::Mismatch { host } => {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        format!("Zenith was updated to {host} — close Settings and open it again"),
                    );
                }
            }
            ui.add_space(4.0);
        });
        egui::Panel::left("pages")
            .resizable(false)
            .exact_size(190.0)
            .show(ui, |ui| {
                ui.add_space(8.0);
                for page in Page::ALL {
                    if ui
                        .selectable_label(self.page == page, page.title())
                        .clicked()
                    {
                        self.page = page;
                    }
                }
            });
        while let Ok((target, path)) = self.picked.try_recv() {
            self.picking = false;
            let Some(path) = path else { continue };
            if matches!(target, Picking::Pack) {
                self.packs.chosen(path, ui.ctx());
                continue;
            }
            let path = path.to_string_lossy().into_owned();
            if matches!(target, Picking::Log) {
                self.log_sources.chosen(path);
                continue;
            }
            if matches!(target, Picking::Text) {
                self.code_source.chosen(path);
                continue;
            }
            if let Picking::Item(pick) = target {
                if let Some(message) = self.dock_items.chosen(pick, &path) {
                    self.send(message);
                }
                continue;
            }
            self.send(match target {
                Picking::Widget(id) => Message::Change {
                    id,
                    change: Change::BackgroundImage(path),
                },
                Picking::Backdrop => Message::ImportBackdrop { path },
                // Taken above.
                Picking::Pack | Picking::Log | Picking::Text | Picking::Item(_) => continue,
            });
        }
        let mut pick_backdrop = false;
        let mut pick_pack = false;
        let mut asks = Vec::new();
        let mut appearance: Vec<AppearanceChange> = Vec::new();
        let mut fonts: Vec<FontsChange> = Vec::new();
        let mut startup: Vec<Message> = Vec::new();
        egui::CentralPanel::default_margins().show(ui, |ui| {
            form::page_title(ui, self.page.title());
            if self.page == Page::Desktop {
                // Nothing to change while Zenith isn't there or is another
                // version (§4.1).
                let live = state.as_deref().filter(|_| connected);
                ui.add_enabled_ui(connected, |ui| {
                    self.desktop.ui(
                        ui,
                        live,
                        states,
                        self.picking,
                        &mut self.font_picker,
                        &mut asks,
                    );
                });
            } else if self.page == Page::Widgets {
                let live = state.as_deref().filter(|_| connected);
                ui.add_enabled_ui(connected, |ui| {
                    self.desktop.widgets_ui(
                        ui,
                        live,
                        self.picking,
                        &mut self.font_picker,
                        &mut asks,
                    );
                });
            } else if self.page == Page::Appearance {
                match state.as_deref().filter(|_| connected) {
                    Some(state) => {
                        if let Some(skin) = state.skins.iter().find(|skin| skin.current) {
                            let says = if skin.read_only {
                                format!(
                                    "{} is current and stays as it came: your first change is saved to a skin of your own.",
                                    skin.name
                                )
                            } else {
                                format!("Changes are saved to the current skin, {}.", skin.name)
                            };
                            form::hint(ui, &says);
                            ui.add_space(form::ROW_GAP);
                        }
                        pick_backdrop = appearance::ui(
                            ui,
                            state,
                            &mut self.desktop,
                            self.picking,
                            &mut appearance,
                            &mut self.font_picker,
                            &mut fonts,
                        );
                    }
                    None => {
                        ui.label(
                            "Not connected to Zenith — the appearance can be changed once it is.",
                        );
                    }
                }
            } else if self.page == Page::Skins {
                self.skins.ui(
                    ui,
                    state.as_deref().filter(|_| connected),
                    refused.as_deref(),
                    &mut startup,
                );
            } else if self.page == Page::StartupRecovery {
                self.startup.ui(
                    ui,
                    state.as_deref().filter(|_| connected),
                    refused.as_deref(),
                    &mut startup,
                );
            } else if self.page == Page::DataPrivacy {
                let arrived = self
                    .shared
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .privacy
                    .take();
                self.privacy.ui(
                    ui,
                    connected.then_some(self.connection),
                    arrived,
                    &mut startup,
                );
            } else if self.page == Page::Updates {
                let arrived = self
                    .shared
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .update
                    .take();
                self.updates.ui(
                    ui,
                    connected.then_some(self.connection),
                    arrived,
                    &mut startup,
                );
            } else if self.page == Page::ImportExport {
                let done = self
                    .shared
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .pack_done
                    .take();
                let logs = &self.logs;
                self.packs.ui(
                    ui,
                    state.as_deref().filter(|_| connected),
                    done,
                    self.picking,
                    &|| logs.open_exports(),
                    &mut startup,
                    &mut pick_pack,
                );
            } else if self.page == Page::Logs {
                self.logs
                    .ui(ui, state.as_deref().filter(|_| connected), &mut startup);
            } else {
                ui.label(self.page.note());
            }
        });
        if self.page != Page::Logs {
            self.logs.closed();
        }
        for message in startup {
            // A new try at Start with Windows: the last refusal is stale.
            if matches!(
                message,
                Message::SetStartup(StartupChange::StartWithWindows(_)) | Message::Skin(_)
            ) {
                self.shared
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .refused = None;
            }
            self.send(message);
        }
        for change in appearance {
            self.send(Message::SetAppearance(change));
        }
        for change in fonts {
            self.send(Message::SetFonts(change));
        }
        if pick_backdrop {
            self.pick(&ctx, Picking::Backdrop);
        }
        if pick_pack {
            self.pick(&ctx, Picking::Pack);
        }
        for ask in asks {
            match ask {
                Ask::Send(message) => self.send(message),
                Ask::Edit => self.page = Page::Widgets,
                Ask::PickPicture(id) => self.pick(&ctx, Picking::Widget(id)),
                Ask::EditLogs(id, name) => self.log_sources.open(id, name),
                Ask::EditDock(id, name) => self.dock_items.open(id, name),
                Ask::OpenIconPacks => {
                    if let Err(why) = self.logs.open_icon_packs() {
                        self.refuse(why);
                    }
                }
                Ask::OpenConsoles => {
                    if let Err(why) = self.logs.open_consoles() {
                        self.refuse(why);
                    }
                }
                Ask::EditCollection(file) => {
                    if let Err(why) = (self.collections)(Some(&file)) {
                        self.refuse(why);
                    }
                }
                // Written, then played by the widget it was asked for.
                Ask::NewCollection(id) => match (self.collections)(None) {
                    Ok(file) => self.send(Message::Change {
                        id,
                        change: zenith_core::ipc::Change::Words(
                            zenith_skin::pack::CONSOLE_SETTING.into(),
                            format!("{}{file}", zenith_skin::pack::USER_CONSOLE),
                        ),
                    }),
                    Err(why) => self.refuse(why),
                },
                Ask::EditCode(id, name, code) => self.code_source.open(id, name, &code),
                Ask::FindPlace(id, name, coordinates, place_name) => {
                    self.place_finder.open(id, name, coordinates, place_name);
                }
            }
        }
        if connected {
            let told = self
                .shared
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .logs
                .take();
            let (mut messages, mut browse) = (Vec::new(), None);
            self.log_sources.ui(
                &ctx,
                states,
                told.clone(),
                self.picking,
                &mut messages,
                &mut browse,
            );
            let mut item = None;
            self.dock_items
                .ui(&ctx, states, told, self.picking, &mut messages, &mut item);
            if let Some(pick) = item {
                self.pick_item(&ctx, pick);
            }
            if let Some(folder) = browse {
                self.pick_log(&ctx, folder, Picking::Log);
            }
            let mut browse = None;
            self.code_source
                .ui(&ctx, self.picking, &mut messages, &mut browse);
            // Its own search's answer, which no page is waiting for.
            let found = if self.place_finder.asking() {
                let mut shared = self.shared.lock().unwrap_or_else(|e| e.into_inner());
                shared.privacy.take()
            } else {
                None
            };
            self.place_finder.ui(&ctx, found, &mut messages);
            for message in messages {
                self.send(message);
            }
            if let Some(folder) = browse {
                self.pick_log(&ctx, folder, Picking::Text);
            }
        }
    }
}

impl SettingsApp {
    /// Says why something was not done, as the host's refusals are said.
    fn refuse(&self, why: String) {
        let mut shared = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        shared.refused = Some(why);
    }

    /// Makes the Desktop page's backdrop again, on a thread of its own,
    /// when what it shows changed: the backdrop or the monitors.
    fn ask_backdrop(&mut self, ctx: &egui::Context, state: &zenith_core::ipc::State) {
        let picture = state
            .backdrop_picture
            .clone()
            .filter(|_| state.backdrop == Backdrop::Picture);
        let want: BackdropFor = (
            picture,
            state.backdrop_area,
            state.monitors.iter().map(|m| m.work).collect(),
        );
        if self.backdrop_for.as_ref() == Some(&want) {
            return;
        }
        self.backdrop_for = Some(want.clone());
        let (make, send, wake) = (
            Arc::clone(&self.preview_backdrop),
            self.backdrop_send.clone(),
            ctx.clone(),
        );
        let started = std::thread::Builder::new()
            .name("backdrop-preview".into())
            .spawn(move || {
                let pictures = make(&want.2, want.0.as_deref(), want.1);
                // The window is gone if this fails: nothing to tell.
                let _ = send.send((want, pictures));
                wake.request_repaint();
            });
        if let Err(e) = started {
            tracing::error!(target: "error", "settings: the backdrop preview could not be made: {e}");
        }
    }

    /// Opens Windows' dialog for a log or a text, or a `folder` of them;
    /// the answer comes back on `picked`.
    fn pick_log(&mut self, ctx: &egui::Context, folder: bool, target: Picking) {
        let send = self.picked_send.clone();
        let wake = ctx.clone();
        self.picking = true;
        let dialog = if matches!(target, Picking::Text) {
            &self.pick_text
        } else {
            &self.pick_log
        };
        dialog(
            folder,
            Box::new(move |path| {
                // The window is gone if this fails: nothing to tell.
                let _ = send.send((target, path));
                wake.request_repaint();
            }),
        );
    }

    fn pick_item(&mut self, ctx: &egui::Context, pick: ItemPick) {
        let send = self.picked_send.clone();
        let wake = ctx.clone();
        self.picking = true;
        (self.pick_item)(
            pick,
            Box::new(move |path| {
                // The window is gone if this fails: nothing to tell.
                let _ = send.send((Picking::Item(pick), path));
                wake.request_repaint();
            }),
        );
    }

    /// Opens Windows' Open dialog for `target`; the answer comes back on
    /// `picked`.
    fn pick(&mut self, ctx: &egui::Context, target: Picking) {
        let send = self.picked_send.clone();
        let wake = ctx.clone();
        self.picking = true;
        let dialog = if matches!(target, Picking::Pack) {
            &self.pick_pack
        } else {
            &self.pick_picture
        };
        dialog(Box::new(move |path| {
            // The window is gone if this fails: nothing to tell.
            let _ = send.send((target, path));
            wake.request_repaint();
        }));
    }
}
