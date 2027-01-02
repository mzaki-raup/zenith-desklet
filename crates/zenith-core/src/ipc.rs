//! The settings pipe's messages and frames (docs/specs/settings-app.md
//! §4.1). The pipe itself is Windows code and lives in
//! `zenith-platform-win`; what crosses it is defined here, so both ends and
//! the self-test agree.
//!
//! A frame is a `u32` little-endian length, a kind byte and the body. A
//! message's body is a small TOML document whose `kind` names it.

use std::collections::BTreeMap;
use std::io::{self, Read, Write};
use std::path::Path;
use std::time::{Duration, Instant};

use toml_edit::{Array, ArrayOfTables, DocumentMut, Item, Table, Value, value};

use crate::config::{
    AccentMode, AppTheme, Backdrop, BackdropArea, Background, Harmony, LabelMode, LocationSource,
    LogLevel, Motion, OPACITY, Place, Privacy, Recovery, Rgb, SecondaryMode, Startup, TextMode,
    Units, Update, UpdateChannel, UpdateCheck, WidgetIcons,
};
use crate::entrance::{Easing, Entrance};
use crate::filler::Filler;
use crate::fonts::{EmojiStyle, FontId, InstanceFonts, Role, UserFonts};
use crate::layout::ZOrder;
use crate::palette::PictureColours;
use crate::shape::{DEFAULT, Shape};
use crate::snap::{Rect, SnapSettings};
use crate::widget::{OUTLINE_WIDTH_MAX, Outline, Setting, Settings};

/// The most a frame's body may hold: a snapshot of a large widget.
pub const MAX_FRAME: usize = 16 * 1024 * 1024;
/// The most a message's body may hold.
pub const MAX_MESSAGE: usize = 64 * 1024;

const KIND_MESSAGE: u8 = 0;
const KIND_SNAPSHOT: u8 = 1;

/// Something that crossed the pipe.
#[derive(Clone, Debug, PartialEq)]
pub enum Frame {
    Message(Message),
    /// A widget's pixels, for the Desktop page.
    Snapshot(Snapshot),
}

/// What one widget last presented (docs/specs/settings-app.md §4.2).
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    /// The instance's id (`clock#1`).
    pub id: String,
    pub width: u32,
    pub height: u32,
    /// Premultiplied BGRA, row by row, top row first: as the window holds
    /// them.
    pub bgra: Vec<u8>,
}

/// A message, from the settings window (`Hello`) or from the host (the
/// rest).
#[derive(Clone, Debug, PartialEq)]
pub enum Message {
    /// The settings window's first message: its version.
    Hello {
        version: String,
    },
    /// The window shows the Desktop page: send every widget's snapshot,
    /// then each again when it changes.
    Subscribe,
    /// No more snapshots.
    Unsubscribe,
    /// Put the instance `id` at `rect` (physical pixels): the window is
    /// dragging or resizing it; `done` when the drag has ended, which saves.
    Place {
        id: String,
        rect: Rect,
        done: bool,
    },
    /// One edit to the instance `id`.
    Change {
        id: String,
        change: Change,
    },
    /// A new instance of the type `type_id`, from the Widgets page's
    /// gallery: always another one, whatever is there already.
    Add {
        type_id: String,
    },
    /// The Widgets page opened: send each type's picture, drawn with made-up
    /// values, as a snapshot named `type:<type id>`.
    Gallery,
    /// One edit on the Appearance page, for every widget that doesn't set
    /// its own.
    SetAppearance(AppearanceChange),
    /// One edit to `[fonts]`, for every widget and the settings window.
    SetFonts(FontsChange),
    /// One edit to `[startup]` on the Startup & Recovery page.
    SetStartup(StartupChange),
    /// One edit to `[recovery]` on the Startup & Recovery page.
    SetRecovery(RecoveryChange),
    /// Write the log `category` at `level` from now on, and save it
    /// (docs/specs/settings-app.md §4.8).
    SetLogLevels {
        category: String,
        level: LogLevel,
    },
    /// Copy the picture at `path` (the user chose it in Windows' Open
    /// dialog) into `wallpapers/` as the backdrop acrylic and Mica blur,
    /// replacing the one before, and use it.
    ImportBackdrop {
        path: String,
    },
    /// An action on the Skins page.
    Skin(SkinAsk),
    /// An action on the Import / Export page.
    Pack(PackAsk),
    /// What came of the last [`Message::Pack`]: `text` for the page's
    /// status line, `notes` for what was left out or renamed. `exported`
    /// tells an export's answer from an import's.
    PackDone {
        ok: bool,
        exported: bool,
        text: String,
        notes: Vec<String>,
    },
    /// The host's answer to `Hello`: its version. A different version from
    /// the window's means one side was updated.
    Welcome {
        version: String,
    },
    /// What the window shows, sent after `Welcome` and after every change.
    State(Box<State>),
    /// An edit the host could not apply, and why, for the page to show.
    Refused {
        reason: String,
    },
    /// The user asked for Settings again: come to the front.
    Focus,
    /// Edit in Settings was chosen in this widget's menu: show the Widgets
    /// page with it selected.
    Edit {
        id: String,
    },
    /// What the Log Scroller `id` follows, for its dialog: answered with
    /// [`Message::Logs`].
    AskLogs {
        id: String,
    },
    Logs(Box<LogsInfo>),
    /// One edit to `[privacy]` on the Data & Privacy page.
    SetPrivacy(PrivacyChange),
    /// The Data & Privacy page opened: answered with [`Message::Privacy`].
    AskPrivacy,
    /// Search for places called `query` (docs/specs/location.md §4.3).
    FindPlace {
        query: String,
    },
    /// Ask the location source where the PC is, again.
    Locate,
    /// What the Data & Privacy page shows, after `AskPrivacy`, a change, a
    /// search and an answer about the place.
    Privacy(Box<PrivacyInfo>),
    /// The Updates page opened: answered with [`Message::Update`].
    AskUpdate,
    /// `[update]` as the Updates page left it.
    SetUpdate(Update),
    /// Something the Updates page asks the updater to do.
    Updater(UpdateAsk),
    /// What the Updates page shows, after `AskUpdate`, a change, and
    /// whenever the updater has something new.
    Update(Box<UpdateInfo>),
    /// Zenith was exited on purpose: the window closes too.
    Exit,
}

/// What the Updates page asks of the updater (docs/specs/updater.md).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateAsk {
    /// Check Now.
    Check,
    /// Install and Restart: download, check, and hand over to the supervisor.
    Install,
    /// Stop the check or the download that is running.
    Cancel,
    /// Open the release's page in the browser.
    Notes,
}

impl UpdateAsk {
    pub const ALL: [Self; 4] = [Self::Check, Self::Install, Self::Cancel, Self::Notes];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Check => "check",
            Self::Install => "install",
            Self::Cancel => "cancel",
            Self::Notes => "notes",
        }
    }
}

/// Where the updater is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum UpdateState {
    /// Nothing was asked since the start.
    #[default]
    Idle,
    Checking,
    UpToDate,
    /// This version can be installed.
    Available(String),
    /// This version is newer, but this copy is too old to take it in place.
    ByHand(String),
    /// This version was installed here and taken back.
    TakenBack(String),
    /// This version is being downloaded.
    Downloading(String),
    /// The last check or download failed, and why.
    Failed(String),
}

/// What the Updates page shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UpdateInfo {
    pub settings: Update,
    /// This copy's version.
    pub version: String,
    /// The site this copy updates from; empty for a copy that does not
    /// update itself.
    pub source: String,
    /// How many seconds ago the last check was; `None` for never.
    pub checked: Option<u64>,
    pub state: UpdateState,
}

/// The longest words a place search takes.
pub const FIND_PLACE_MAX: usize = 80;
/// The most answers a place search shows.
pub const PLACES_MAX: usize = 10;

/// One edit on the Data & Privacy page.
#[derive(Clone, Debug, PartialEq)]
pub enum PrivacyChange {
    AllowNetwork(bool),
    PublicIp(bool),
    Location(LocationSource),
    /// The place the user set, or none.
    ManualLocation(Option<Place>),
    /// The service called this, on or off.
    Service(String, bool),
    WeatherUnits(Units),
}

/// Where the PC is, as far as Zenith knows.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Whereabouts {
    /// Manual, and no place set.
    #[default]
    NotSet,
    /// The source was asked and has not answered.
    Asking,
    Known(Place),
    /// The source could not say, and why.
    Failed(String),
}

/// One answer of a place search.
#[derive(Clone, Debug, PartialEq)]
pub struct PlaceFound {
    pub place: Place,
    /// Its region and country, as far as the service said.
    pub region: String,
}

/// The place search, as the page shows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum PlaceSearch {
    #[default]
    None,
    Asking,
    /// What was found; never empty.
    Found(Vec<PlaceFound>),
    Failed(String),
}

/// A service that asks the internet, as the page lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceInfo {
    /// Its name in `[privacy] off` and in `fetch.log`.
    pub name: String,
    pub title: String,
    pub host: String,
    pub on: bool,
    /// When it was last asked and what came of it, ready to show; empty
    /// if it was not asked since Zenith started.
    pub last: String,
}

/// What the Data & Privacy page shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PrivacyInfo {
    pub privacy: Privacy,
    pub place: Whereabouts,
    pub search: PlaceSearch,
    pub services: Vec<ServiceInfo>,
}

/// An edit to one instance, as its menu or the Desktop page's row makes it.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Lock(bool),
    ClickThrough(bool),
    ZOrder(ZOrder),
    /// Its own accent, or `None` to follow the global one.
    Accent(Option<Rgb>),
    /// Its own secondary colour, or `None` to follow the global one.
    Secondary(Option<Rgb>),
    /// Its own main text colour, or `None` to follow the global one.
    Text(Option<Rgb>),
    /// Its own label text colour, or `None` to follow the global one.
    Label(Option<Rgb>),
    /// Its own frame line, or `None` to follow the theme's.
    Outline(Option<Outline>),
    /// Flash its accent frame on the desktop.
    Identify,
    /// The option numbered so of its [`ChoiceInfo`]: a clock's face.
    Choose(u8),
    /// Its own font for a role, or `default` to follow the app's.
    Font(Role, FontId),
    Background(Background),
    /// The picture of its `image` background: a path the user chose.
    BackgroundImage(String),
    /// How much of its `solid` panel shows, in percent (0 to 100).
    BackgroundOpacity(u8),
    /// Percent, within [`OPACITY`].
    Opacity(u8),
    /// How it comes in and goes, and how that moves; `None` follows the
    /// Appearance page. It plays at once, to be seen.
    Entrance(Option<Entrance>, Option<Easing>),
    Duplicate,
    /// Already confirmed by the user.
    Remove,
    /// Its name: one [`crate::layout::valid_name`] passes.
    Rename(String),
    /// Bring back one that was closed from its menu.
    Show,
    /// One of its type's on/off settings (`SwitchInfo::setting`).
    Switch(String, bool),
    /// One of its type's numbers (`NumberInfo::setting`).
    Number(String, i64),
    /// One of its type's colours (`ColorInfo::setting`); `None` follows the
    /// theme again.
    Color(String, Option<Rgb>),
    /// One of its type's texts (`TextInfo::setting`); nothing is its
    /// default.
    Words(String, String),
    /// A Log Scroller's `sources`, `filters` and `highlights`, all of them
    /// (docs/specs/log-scroller.md). A source with `approve = true` in its
    /// table is one the user chose or approved just now.
    Logs(LogLists),
    /// What is on a dock: its `items`.
    Items(LogLists),
    /// The option numbered so of the [`ChoiceInfo`] of this setting, of
    /// [`InstanceInfo::choices`].
    Option(String, u8),
    /// What a Code Scroller plays from now on: its `source`, and a pasted
    /// text whole under `text` (docs/specs/code-scroller.md §3). The user
    /// chose or approved it just now.
    Source(LogLists),
    /// Whether a Console Runner plays a list, and which: its `plays`, `from`,
    /// `random` and `playlist` (docs/specs/console-runner.md §8).
    Plays(LogLists),
}

impl Change {
    /// What the log says of it: never what the user wrote or chose, which
    /// may be where they live, a feed's address or a folder of theirs
    /// (DESIGN §12.4).
    pub fn logged(&self) -> String {
        match self {
            Self::Words(setting, _) => format!("Words({setting:?}, ..)"),
            Self::Rename(_) => "Rename(..)".into(),
            Self::BackgroundImage(_) => "BackgroundImage(..)".into(),
            other => format!("{other:?}"),
        }
    }
}

/// The longest start delay, hang timeout and restart count a message may
/// ask for, and the shortest and fewest: what `config.toml` takes.
pub const START_DELAY_MAX: u32 = 600;
pub const HANG_TIMEOUT: std::ops::RangeInclusive<u32> = 5..=600;
pub const MAX_RESTARTS: std::ops::RangeInclusive<u32> = 1..=20;

/// An edit to `[startup]` (docs/specs/settings-app.md §4.7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartupChange {
    /// Written to the `Run` value first, as the tray's item does it.
    StartWithWindows(bool),
    /// Seconds to wait after logon, up to [`START_DELAY_MAX`].
    StartDelay(u32),
    RestoreSession(bool),
    ShowCachedValues(bool),
}

/// An edit to `[recovery]` (docs/specs/settings-app.md §4.7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecoveryChange {
    AutoRestart(bool),
    /// In [`MAX_RESTARTS`].
    MaxRestarts(u32),
    /// Seconds, in [`HANG_TIMEOUT`].
    HangTimeout(u32),
}

/// An edit to the fonts on the Appearance page
/// (docs/specs/settings-app.md §4.5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FontsChange {
    /// The font of a role; `default` is the role's own.
    Role(Role, FontId),
    Emoji(EmojiStyle),
    UseMyFontsInEverySkin(bool),
}

/// An edit on the Appearance page (docs/specs/settings-app.md §4.4).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AppearanceChange {
    AccentMode(AccentMode),
    /// The fixed accent.
    Accent(Rgb),
    SecondaryMode(SecondaryMode),
    Harmony(Harmony),
    WidgetIcons(WidgetIcons),
    /// Every widget's shape; `None` is each skin's own.
    PanelShape(Option<Shape>),
    /// What is drawn at every widget's edge (docs/specs/edge-fillers.md).
    EdgeFiller(Filler),
    /// The custom secondary colour.
    Secondary(Rgb),
    TextMode(TextMode),
    /// The custom main text colour.
    Text(Rgb),
    LabelMode(LabelMode),
    /// The custom label text colour.
    Label(Rgb),
    Background(Background),
    /// Percent, within [`OPACITY`].
    Opacity(u8),
    Theme(AppTheme),
    /// What acrylic and Mica blur.
    Backdrop(Backdrop),
    /// The switch for everything that moves, and those under it.
    Animations(bool, Motion),
    /// The backdrop picture across the desktop is behind the desktop icons.
    BackdropBehindIcons(bool),
    /// The part of each monitor the backdrop picture fills.
    BackdropArea(BackdropArea),
}

/// The host's settings as the window shows them.
#[derive(Clone, Debug, PartialEq)]
pub struct State {
    pub theme: AppTheme,
    pub accent_mode: AccentMode,
    /// The fixed accent.
    pub accent: Rgb,
    /// Windows' accent now, if it says: what Follow Windows gives.
    pub windows_accent: Option<Rgb>,
    /// The colours found in the backdrop: what From Backdrop gives.
    pub found: Option<PictureColours>,
    pub secondary_mode: SecondaryMode,
    pub harmony: Harmony,
    /// The custom secondary colour.
    pub secondary: Rgb,
    /// Widgets' main and label text: the modes and the custom colours.
    pub text_mode: TextMode,
    pub text: Rgb,
    pub label_mode: LabelMode,
    pub label: Rgb,
    /// The background and opacity of widgets that don't set their own.
    pub background: Background,
    pub opacity: u8,
    /// How the icons on widgets are drawn.
    pub widget_icons: WidgetIcons,
    pub panel_shape: Option<Shape>,
    pub edge_filler: Filler,
    /// What acrylic and Mica blur, the picture in `wallpapers/` (relative to
    /// the data folder) and why it can't be used, if it can't.
    pub backdrop: Backdrop,
    pub backdrop_behind_icons: bool,
    /// Whether anything moves, and which of the things that do.
    pub animations: bool,
    pub motion: Motion,
    pub backdrop_area: BackdropArea,
    pub backdrop_picture: Option<String>,
    pub backdrop_note: Option<String>,
    /// `[fonts]`.
    pub fonts: UserFonts,
    /// `[startup]`; `start_with_windows` is what the `Run` value says now.
    pub startup: Startup,
    /// Start with Windows is on, but Windows' startup apps have Zenith
    /// turned off.
    pub start_disabled_by_windows: bool,
    /// `[recovery]`.
    pub recovery: Recovery,
    /// Every log category there is and the level it is written at now, in
    /// the order the Logs page lists them.
    pub log_levels: Vec<(String, LogLevel)>,
    /// `[snap]`, so a drag on the Desktop page lands where one on the
    /// desktop would.
    pub snap: SnapSettings,
    /// Every monitor, the primary first, as the layout counts them.
    pub monitors: Vec<Monitor>,
    /// Every widget type that can be added, in the gallery's order.
    pub types: Vec<TypeInfo>,
    pub instances: Vec<InstanceInfo>,
    /// The skins, the built-in one first
    /// (docs/specs/skins-hold-the-look.md).
    pub skins: Vec<SkinInfo>,
}

/// A skin as the Skins page lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkinInfo {
    pub id: String,
    pub name: String,
    /// Never written to: a change while it is current goes to a copy.
    pub read_only: bool,
    /// It came from a pack: read-only, and it can be deleted.
    pub imported: bool,
    pub current: bool,
    /// What is wrong with one of its files, if something is.
    pub note: Option<String>,
    /// What it asks the user for
    /// (docs/specs/scripts-and-permissions.md §4.4).
    pub asks: SkinGrants,
    /// What of that the user approved.
    pub granted: SkinGrants,
}

/// What a skin asks for, or has been given.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SkinGrants {
    /// Its scripts may run.
    pub scripts: bool,
    /// The hosts its scripts may reach.
    pub network: Vec<String>,
    /// The sensitive providers it may use.
    pub providers: Vec<String>,
}

impl SkinGrants {
    pub fn is_empty(&self) -> bool {
        !self.scripts && self.network.is_empty() && self.providers.is_empty()
    }

    fn write(&self, table: &mut dyn toml_edit::TableLike, prefix: &str) {
        table.insert(&format!("{prefix}scripts"), value(self.scripts));
        table.insert(
            &format!("{prefix}network"),
            value(Array::from_iter(self.network.iter().map(String::as_str))),
        );
        table.insert(
            &format!("{prefix}providers"),
            value(Array::from_iter(self.providers.iter().map(String::as_str))),
        );
    }

    /// Lenient: a part that is not there is nothing asked or given.
    fn read(table: &dyn toml_edit::TableLike, prefix: &str) -> Self {
        let list = |key: &str| -> Vec<String> {
            table
                .get(&format!("{prefix}{key}"))
                .and_then(Item::as_array)
                .map(|array| {
                    array
                        .iter()
                        .filter_map(|v| v.as_str())
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default()
        };
        Self {
            scripts: table
                .get(&format!("{prefix}scripts"))
                .and_then(Item::as_bool)
                .unwrap_or(false),
            network: list("network"),
            providers: list("providers"),
        }
    }
}

/// What a pack carries (docs/specs/packs.md §4.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackKind {
    /// One skin, without where its widgets are.
    Skin,
    /// One skin with its layout.
    SkinLayout,
    /// Every skin of the user's and `config.toml`.
    Settings,
}

impl PackKind {
    pub const ALL: [Self; 3] = [Self::Skin, Self::SkinLayout, Self::Settings];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Skin => "skin",
            Self::SkinLayout => "skin-layout",
            Self::Settings => "settings",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == text)
    }
}

/// The most notes a [`Message::PackDone`] carries, and the longest one:
/// a message is at most [`MAX_MESSAGE`] bytes.
pub const PACK_NOTES: usize = 40;
pub const PACK_NOTE_MAX: usize = 300;

/// What the Import / Export page asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PackAsk {
    /// Write a pack to `exports/`. `skin` is the skin's id, empty for
    /// [`PackKind::Settings`].
    Export {
        kind: PackKind,
        skin: String,
        picture: bool,
        paths: bool,
    },
    /// Import the pack at `path`, which the user chose and reviewed.
    /// With `replace` a skin with an id the user has is replaced, and a
    /// backup's `config.toml` is taken; without, both are kept.
    Import { path: String, replace: bool },
    /// Stop the import under way.
    Cancel,
}

/// What the Skins page asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SkinAsk {
    /// With `keep_layout` the widgets stay as they are and take the
    /// skin's look; without, the desktop becomes the skin's.
    MakeCurrent {
        id: String,
        keep_layout: bool,
    },
    New {
        name: String,
    },
    Duplicate {
        id: String,
    },
    Rename {
        id: String,
        name: String,
    },
    Delete {
        id: String,
    },
    /// What the user allows the skin, whole: what is left out is taken
    /// back.
    Approve {
        id: String,
        grants: SkinGrants,
    },
}

/// A widget type as the Widgets page's gallery lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypeInfo {
    pub id: String,
    pub title: String,
    /// One line on what it shows.
    pub description: String,
}

/// The most widgets of the type `type_id` there can be, hidden ones included
/// (owner, 2026-12-23, and 2026-12-28 for Wireframe): Add and Duplicate stop
/// here.
pub fn most_of(type_id: &str) -> usize {
    // A file has its skin before it.
    let name = type_id.rsplit('/').next();
    if name == Some("wireframe") { 15 } else { 5 }
}

/// True when no more widgets of `type_id` can be added or duplicated.
pub fn type_is_full(instances: &[InstanceInfo], type_id: &str) -> bool {
    instances.iter().filter(|i| i.type_id == type_id).count() >= most_of(type_id)
}

/// What a control that can't add another widget of `type_id` says.
pub fn full_hint(type_id: &str) -> String {
    let most = most_of(type_id);
    format!("There are already {most} of this widget, the most there can be")
}

/// The id a type's gallery picture is sent under.
pub fn gallery_id(type_id: &str) -> String {
    format!("type:{type_id}")
}

/// One monitor as the Desktop page draws it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Monitor {
    /// The work area, in physical pixels.
    pub work: Rect,
    pub dpi: u32,
}

/// One widget instance as the window lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct InstanceInfo {
    pub id: String,
    pub type_id: String,
    /// The user's name for it, if they gave one.
    pub name: Option<String>,
    /// Not closed from its menu.
    pub visible: bool,
    /// Where it is on the desktop, in physical pixels, while it is shown.
    pub rect: Option<Rect>,
    /// The smallest it may be made, in DIPs.
    pub min_size: (f32, f32),
    pub locked: bool,
    pub click_through: bool,
    pub z_order: ZOrder,
    /// Its own accent, if it has one.
    pub accent: Option<Rgb>,
    /// Its own secondary colour, if it has one.
    pub secondary: Option<Rgb>,
    /// Its own main and label text colours, if it has them.
    pub text: Option<Rgb>,
    pub label: Option<Rgb>,
    /// Its own frame line, if it has one.
    pub outline: Option<Outline>,
    /// Its background, its own or the default.
    pub background: Background,
    pub background_image: Option<String>,
    /// Why its background is not what was chosen (a wallpaper or picture
    /// that could not be read), for Settings to show beside it.
    pub background_note: Option<String>,
    /// How much of its `solid` panel shows in percent, its own or the
    /// theme's.
    pub background_opacity: u8,
    /// Its opacity in percent, its own or the default.
    pub opacity: u8,
    /// Its own entrance and easing, if it has them.
    pub entrance: Option<Entrance>,
    pub easing: Option<Easing>,
    /// Its own fonts, `default` where it follows the app's.
    pub fonts: InstanceFonts,
    /// The looks it can take, if its type has more than one.
    pub choice: Option<ChoiceInfo>,
    /// Its type's on/off settings, as this instance has them.
    pub switches: Vec<SwitchInfo>,
    /// Its type's numbers, as this instance has them.
    pub numbers: Vec<NumberInfo>,
    /// Its type's colours, as this instance has them.
    pub colors: Vec<ColorInfo>,
    /// Its type's texts, as this instance has them.
    pub texts: Vec<TextInfo>,
    /// Which of its settings are in a section of their own, by their keys,
    /// and what it is called.
    pub groups: Vec<(String, String)>,
    /// What it follows, if it is a Log Scroller.
    pub logs: Option<LogsCount>,
    /// Its type's choices beside [`Self::choice`].
    pub choices: Vec<ChoiceInfo>,
    /// What it plays, if it is a Code Scroller.
    pub code: Option<CodeInfo>,
    /// What it plays and could, if it is a Console Runner.
    pub runner: Option<RunnerInfo>,
    /// How many items are on it, if it is a dock.
    pub dock: Option<u8>,
}

/// What a Code Scroller plays, for its pane.
#[derive(Clone, Debug, PartialEq)]
pub struct CodeInfo {
    /// Its `source` table.
    pub source: LogLists,
    /// The user chose it, or it needs no approval.
    pub approved: bool,
}

/// What a Console Runner plays, for its pane.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunnerInfo {
    /// The built-in collections, then the user's.
    pub collections: Vec<ConsoleInfo>,
    /// The one of them it is set to.
    pub current: u8,
    /// It plays a list of them, not that one.
    pub list: bool,
    /// Which of them the list has.
    pub from: Kinds,
    /// Mixed again for each round, not in sequence.
    pub random: bool,
    /// The list's order: each of `collections` by its number, and whether
    /// it is on.
    pub order: Vec<(u8, bool)>,
}

/// Which collections a list has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kinds {
    BuiltIn,
    /// The user's own.
    Mine,
    #[default]
    Both,
}

impl Kinds {
    pub const ALL: [Self; 3] = [Self::BuiltIn, Self::Mine, Self::Both];

    /// What a layout says for it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::BuiltIn => "built-in",
            Self::Mine => "mine",
            Self::Both => "both",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kinds| kinds.as_str() == text)
    }

    /// Whether it has a collection that is, or is not, the user's `own`.
    pub fn has(self, own: bool) -> bool {
        match self {
            Self::BuiltIn => !own,
            Self::Mine => own,
            Self::Both => true,
        }
    }
}

/// A collection a Console Runner can play.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConsoleInfo {
    /// What its widget's `collection` says: `vault`, or `user:` and the name
    /// of a file.
    pub id: String,
    pub name: String,
    pub description: String,
    /// What is wrong with its file, with the line.
    pub wrong: Option<String>,
}

/// How many logs a Log Scroller follows, for its pane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LogsCount {
    pub sources: u8,
    /// Not opened until the user approves them.
    pub waiting: u8,
    /// With something wrong.
    pub problems: u8,
}

/// A Log Scroller's `sources`, `filters` and `highlights`. Its `Debug` says
/// nothing of what is in them: paths, hosts and commands never reach a log.
/// A Code Scroller's `source` and a dock's `items` are held the same way.
#[derive(Clone, PartialEq)]
pub struct LogLists(pub Settings);

impl std::fmt::Debug for LogLists {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("LogLists(..)")
    }
}

/// How one source of a Log Scroller is doing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceState {
    Following,
    Paused,
    NeedsApproval,
    Problem(String),
}

/// What a Log Scroller follows and how each source is doing, in order; or
/// a dock's `items`, with no states.
#[derive(Clone, Debug, PartialEq)]
pub struct LogsInfo {
    /// The instance's id.
    pub id: String,
    pub lists: LogLists,
    pub states: Vec<SourceState>,
}

/// An on/off setting of a widget's type: Volume's beep.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SwitchInfo {
    /// Its key in `[instance.settings]`.
    pub setting: String,
    pub title: String,
    pub on: bool,
}

/// A number of a widget's type, between two bounds: a wireframe's speed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NumberInfo {
    /// Its key in `[instance.settings]`.
    pub setting: String,
    pub title: String,
    /// Written after it.
    pub unit: String,
    pub now: i64,
    pub min: i64,
    pub max: i64,
    /// What it is until the user sets it.
    pub default: i64,
}

/// A line of text of a widget's type: its title.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextInfo {
    /// Its key in `[instance.settings]`.
    pub setting: String,
    pub title: String,
    pub now: String,
    /// What is shown while `now` is nothing.
    pub default: String,
    /// It is a place on the earth ([`crate::place`]), not any words.
    pub place: bool,
    /// It is a feed's address ([`crate::widget::is_address`]).
    pub address: bool,
}

/// A colour of a widget's type: its icons'.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColorInfo {
    /// Its key in `[instance.settings]`.
    pub setting: String,
    pub title: String,
    /// Its own, if it has one.
    pub own: Option<Rgb>,
}

/// A few looks a widget can take, one at a time: a clock's faces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChoiceInfo {
    /// Its key in `[instance.settings]`.
    pub setting: String,
    /// What the choice is called: "Face".
    pub title: String,
    pub options: Vec<String>,
    /// The one of `options` it has now.
    pub current: u8,
}

/// Why a frame could not be read or written.
#[derive(Debug, thiserror::Error)]
pub enum IpcError {
    /// The other end closed the pipe between frames.
    #[error("the other end closed the connection")]
    Closed,
    #[error("{0}")]
    Io(#[from] io::Error),
    #[error("a frame of {0} bytes is over the limit")]
    TooLarge(usize),
    #[error("a frame of unknown kind {0}")]
    UnknownKind(u8),
    #[error("a message that can't be read: {0}")]
    Bad(String),
}

/// The pipe a host serves for the settings window: one per Windows session
/// and data folder, so two portable copies never talk to each other and a
/// window finds a restarted host without being told its process id.
pub fn pipe_name(session: u32, data_dir: &Path) -> String {
    format!(
        "ZenithDesklet.Settings.{session}.{:016x}",
        folder_hash(data_dir)
    )
}

/// FNV-1a over the folder's path, case ignored as Windows ignores it. A
/// fixed function, so every build agrees.
fn folder_hash(folder: &Path) -> u64 {
    folder
        .to_string_lossy()
        .to_lowercase()
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        })
}

/// Whether `message` is small enough to be sent.
pub fn fits(message: &Message) -> bool {
    encode(message).len() <= MAX_MESSAGE
}

/// Writes `message` as one frame.
pub fn write_message(to: &mut impl Write, message: &Message) -> Result<(), IpcError> {
    let body = encode(message);
    if body.len() > MAX_MESSAGE {
        return Err(IpcError::TooLarge(body.len()));
    }
    write_frame(to, KIND_MESSAGE, body.as_bytes())
}

/// Writes `snapshot` as one frame.
pub fn write_snapshot(to: &mut impl Write, snapshot: &Snapshot) -> Result<(), IpcError> {
    let id = snapshot.id.as_bytes();
    let id_len = u16::try_from(id.len()).map_err(|_| IpcError::Bad("an id too long".into()))?;
    let mut body = Vec::with_capacity(2 + id.len() + 8 + snapshot.bgra.len());
    body.extend_from_slice(&id_len.to_le_bytes());
    body.extend_from_slice(id);
    body.extend_from_slice(&snapshot.width.to_le_bytes());
    body.extend_from_slice(&snapshot.height.to_le_bytes());
    body.extend_from_slice(&snapshot.bgra);
    if body.len() > MAX_FRAME {
        return Err(IpcError::TooLarge(body.len()));
    }
    write_frame(to, KIND_SNAPSHOT, &body)
}

/// Reads a snapshot frame's body: the pixel count must match its size.
fn decode_snapshot(body: Vec<u8>) -> Result<Snapshot, IpcError> {
    let bad = |what: &str| IpcError::Bad(format!("a snapshot {what}"));
    let id_len = usize::from(u16::from_le_bytes(
        body.get(..2)
            .ok_or_else(|| bad("cut short"))?
            .try_into()
            .map_err(|_| bad("cut short"))?,
    ));
    let rest = body.get(2..).ok_or_else(|| bad("cut short"))?;
    let (id, rest) = rest
        .split_at_checked(id_len)
        .ok_or_else(|| bad("cut short"))?;
    let id = std::str::from_utf8(id)
        .map_err(|_| bad("id that isn't UTF-8"))?
        .to_string();
    let (size, pixels) = rest.split_at_checked(8).ok_or_else(|| bad("cut short"))?;
    let width = u32::from_le_bytes([size[0], size[1], size[2], size[3]]);
    let height = u32::from_le_bytes([size[4], size[5], size[6], size[7]]);
    let expected = u64::from(width) * u64::from(height) * 4;
    if expected != pixels.len() as u64 {
        return Err(bad("whose pixels don't match its size"));
    }
    let start = body.len() - pixels.len();
    let mut bgra = body;
    bgra.drain(..start);
    Ok(Snapshot {
        id,
        width,
        height,
        bgra,
    })
}

fn write_frame(to: &mut impl Write, kind: u8, body: &[u8]) -> Result<(), IpcError> {
    let len = u32::try_from(body.len()).map_err(|_| IpcError::TooLarge(body.len()))?;
    let mut frame = Vec::with_capacity(5 + body.len());
    frame.extend_from_slice(&len.to_le_bytes());
    frame.push(kind);
    frame.extend_from_slice(body);
    to.write_all(&frame)?;
    to.flush()?;
    Ok(())
}

/// Reads one frame. The length is checked before anything is allocated.
pub fn read_frame(from: &mut impl Read) -> Result<Frame, IpcError> {
    let mut head = [0u8; 5];
    let mut got = 0;
    while got < head.len() {
        match from.read(&mut head[got..]) {
            Ok(0) if got == 0 => return Err(IpcError::Closed),
            Ok(0) => return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into()),
            Ok(n) => got += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e.into()),
        }
    }
    let len = u32::from_le_bytes([head[0], head[1], head[2], head[3]]) as usize;
    let limit = match head[4] {
        KIND_MESSAGE => MAX_MESSAGE,
        KIND_SNAPSHOT => MAX_FRAME,
        kind => return Err(IpcError::UnknownKind(kind)),
    };
    if len > limit {
        return Err(IpcError::TooLarge(len));
    }
    let mut body = vec![0u8; len];
    from.read_exact(&mut body)?;
    if head[4] == KIND_SNAPSHOT {
        return decode_snapshot(body).map(Frame::Snapshot);
    }
    let text = String::from_utf8(body).map_err(|_| IpcError::Bad("not UTF-8".into()))?;
    decode(&text).map(Frame::Message)
}

fn encode(message: &Message) -> String {
    let mut doc = DocumentMut::new();
    let kind = match message {
        Message::Hello { version } => {
            doc["version"] = value(version.as_str());
            "hello"
        }
        Message::Welcome { version } => {
            doc["version"] = value(version.as_str());
            "welcome"
        }
        Message::Subscribe => "subscribe",
        Message::Unsubscribe => "unsubscribe",
        Message::Place { id, rect, done } => {
            doc["id"] = value(id.as_str());
            doc["rect"] = value(rect_array(*rect));
            doc["done"] = value(*done);
            "place"
        }
        Message::Change { id, change } => {
            doc["id"] = value(id.as_str());
            let (name, to) = match change {
                Change::Lock(on) => ("lock", Some(Value::from(*on))),
                Change::ClickThrough(on) => ("click-through", Some(Value::from(*on))),
                Change::ZOrder(z) => ("z-order", Some(Value::from(z.as_str()))),
                Change::Accent(accent) => ("accent", accent.map(|c| Value::from(hex(c)))),
                Change::Secondary(c) => ("secondary", c.map(|c| Value::from(hex(c)))),
                Change::Text(c) => ("text", c.map(|c| Value::from(hex(c)))),
                Change::Label(c) => ("label", c.map(|c| Value::from(hex(c)))),
                Change::Outline(outline) => {
                    if let Some(outline) = outline {
                        doc["outline_width"] = value(f64::from(outline.width));
                        doc["outline_opacity"] = value(i64::from(outline.opacity));
                    }
                    ("outline", outline.map(|o| Value::from(hex(o.color))))
                }
                Change::Identify => ("identify", None),
                Change::Choose(n) => ("choose", Some(Value::from(i64::from(*n)))),
                Change::Font(role, id) => {
                    doc["role"] = value(role.as_str());
                    ("font", Some(Value::from(id.to_string())))
                }
                Change::Background(b) => ("background", Some(Value::from(b.as_str()))),
                Change::BackgroundImage(path) => {
                    ("background-image", Some(Value::from(path.as_str())))
                }
                Change::BackgroundOpacity(n) => {
                    ("background-opacity", Some(Value::from(i64::from(*n))))
                }
                Change::Opacity(n) => ("opacity", Some(Value::from(i64::from(*n)))),
                Change::Entrance(entrance, easing) => {
                    if let Some(easing) = easing {
                        doc["easing"] = value(easing.as_str());
                    }
                    ("entrance", entrance.map(|e| Value::from(e.as_str())))
                }
                Change::Duplicate => ("duplicate", None),
                Change::Remove => ("remove", None),
                Change::Rename(name) => ("rename", Some(Value::from(name.as_str()))),
                Change::Show => ("show", None),
                Change::Switch(setting, on) => {
                    doc["setting"] = value(setting.as_str());
                    ("switch", Some(Value::from(*on)))
                }
                Change::Number(setting, n) => {
                    doc["setting"] = value(setting.as_str());
                    ("number", Some(Value::from(*n)))
                }
                Change::Color(setting, own) => {
                    doc["setting"] = value(setting.as_str());
                    ("color", own.map(|own| Value::from(hex(own))))
                }
                Change::Words(setting, words) => {
                    doc["setting"] = value(setting.as_str());
                    ("words", Some(Value::from(words.as_str())))
                }
                Change::Logs(settings) => ("logs", Some(settings_value(&settings.0))),
                Change::Items(items) => ("items", Some(settings_value(&items.0))),
                Change::Option(setting, n) => {
                    doc["setting"] = value(setting.as_str());
                    ("option", Some(Value::from(i64::from(*n))))
                }
                Change::Source(source) => ("source", Some(settings_value(&source.0))),
                Change::Plays(plays) => ("plays", Some(settings_value(&plays.0))),
            };
            doc["change"] = value(name);
            if let Some(to) = to {
                doc["to"] = value(to);
            }
            "change"
        }
        Message::Add { type_id } => {
            doc["type"] = value(type_id.as_str());
            "add"
        }
        Message::Gallery => "gallery",
        Message::SetAppearance(change) => {
            let (name, to) = match change {
                AppearanceChange::AccentMode(m) => ("accent-mode", Value::from(m.as_str())),
                AppearanceChange::Accent(c) => ("accent", Value::from(hex(*c))),
                AppearanceChange::SecondaryMode(m) => ("secondary-mode", Value::from(m.as_str())),
                AppearanceChange::Harmony(h) => ("harmony", Value::from(h.as_str())),
                AppearanceChange::WidgetIcons(l) => ("widget-icons", Value::from(l.as_str())),
                AppearanceChange::PanelShape(shape) => (
                    "panel-shape",
                    Value::from(shape.map_or(DEFAULT, Shape::as_str)),
                ),
                AppearanceChange::EdgeFiller(f) => ("edge-filler", Value::from(f.as_str())),
                AppearanceChange::Secondary(c) => ("secondary", Value::from(hex(*c))),
                AppearanceChange::TextMode(m) => ("text-mode", Value::from(m.as_str())),
                AppearanceChange::Text(c) => ("text", Value::from(hex(*c))),
                AppearanceChange::LabelMode(m) => ("label-mode", Value::from(m.as_str())),
                AppearanceChange::Label(c) => ("label", Value::from(hex(*c))),
                AppearanceChange::Background(b) => ("background", Value::from(b.as_str())),
                AppearanceChange::Opacity(n) => ("opacity", Value::from(i64::from(*n))),
                AppearanceChange::Theme(t) => ("theme", Value::from(t.as_str())),
                AppearanceChange::Backdrop(b) => ("backdrop", Value::from(b.as_str())),
                AppearanceChange::BackdropBehindIcons(on) => {
                    ("backdrop-behind-icons", Value::from(*on))
                }
                AppearanceChange::Animations(all, motion) => {
                    ("animations", Value::from(motion.bits(*all)))
                }
                AppearanceChange::BackdropArea(a) => ("backdrop-area", Value::from(a.as_str())),
            };
            doc["set"] = value(name);
            doc["to"] = value(to);
            "set-appearance"
        }
        Message::SetFonts(change) => {
            let (name, to) = match change {
                FontsChange::Role(role, id) => (role.as_str(), Value::from(id.to_string())),
                FontsChange::Emoji(style) => ("emoji", Value::from(style.as_str())),
                FontsChange::UseMyFontsInEverySkin(on) => {
                    ("use_my_fonts_in_every_skin", Value::from(*on))
                }
            };
            doc["set"] = value(name);
            doc["to"] = value(to);
            "set-fonts"
        }
        Message::SetStartup(change) => {
            let (name, to) = match change {
                StartupChange::StartWithWindows(on) => ("start_with_windows", Value::from(*on)),
                StartupChange::StartDelay(s) => ("start_delay", Value::from(i64::from(*s))),
                StartupChange::RestoreSession(on) => ("restore_session", Value::from(*on)),
                StartupChange::ShowCachedValues(on) => ("show_cached_values", Value::from(*on)),
            };
            doc["set"] = value(name);
            doc["to"] = value(to);
            "set-startup"
        }
        Message::SetRecovery(change) => {
            let (name, to) = match change {
                RecoveryChange::AutoRestart(on) => ("auto_restart", Value::from(*on)),
                RecoveryChange::MaxRestarts(n) => ("max_restarts", Value::from(i64::from(*n))),
                RecoveryChange::HangTimeout(s) => ("hang_timeout", Value::from(i64::from(*s))),
            };
            doc["set"] = value(name);
            doc["to"] = value(to);
            "set-recovery"
        }
        Message::SetLogLevels { category, level } => {
            doc["category"] = value(category.as_str());
            doc["level"] = value(level.as_str());
            "set-log-levels"
        }
        Message::ImportBackdrop { path } => {
            doc["path"] = value(path.as_str());
            "import-backdrop"
        }
        Message::State(state) => {
            doc["theme"] = value(state.theme.as_str());
            doc["accent_mode"] = value(state.accent_mode.as_str());
            doc["accent"] = value(hex(state.accent));
            doc["secondary_mode"] = value(state.secondary_mode.as_str());
            doc["harmony"] = value(state.harmony.as_str());
            doc["widget_icons"] = value(state.widget_icons.as_str());
            doc["panel_shape"] = value(state.panel_shape.map_or(DEFAULT, Shape::as_str));
            doc["edge_filler"] = value(state.edge_filler.as_str());
            doc["secondary"] = value(hex(state.secondary));
            doc["text_mode"] = value(state.text_mode.as_str());
            doc["text"] = value(hex(state.text));
            doc["label_mode"] = value(state.label_mode.as_str());
            doc["label"] = value(hex(state.label));
            if let Some(windows) = state.windows_accent {
                doc["windows_accent"] = value(hex(windows));
            }
            if let Some(found) = state.found {
                doc["backdrop_colours"] = value(found.to_text());
            }
            doc["background"] = value(state.background.as_str());
            doc["opacity"] = value(i64::from(state.opacity));
            doc["backdrop"] = value(state.backdrop.as_str());
            doc["backdrop_behind_icons"] = value(state.backdrop_behind_icons);
            doc["animations"] = value(state.motion.bits(state.animations));
            doc["backdrop_area"] = value(state.backdrop_area.as_str());
            if let Some(picture) = &state.backdrop_picture {
                doc["backdrop_picture"] = value(picture.as_str());
            }
            if let Some(note) = &state.backdrop_note {
                doc["backdrop_note"] = value(note.as_str());
            }
            let mut fonts = Table::new();
            for role in Role::ALL {
                fonts[role.as_str()] = value(state.fonts.chosen(role).to_string());
            }
            fonts["emoji"] = value(state.fonts.emoji.as_str());
            fonts["use_my_fonts_in_every_skin"] = value(state.fonts.use_my_fonts_in_every_skin);
            doc["fonts"] = Item::Table(fonts);
            let mut startup = Table::new();
            startup["start_with_windows"] = value(state.startup.start_with_windows);
            startup["disabled_by_windows"] = value(state.start_disabled_by_windows);
            startup["start_delay_ms"] = value(millis(state.startup.start_delay));
            startup["restore_session"] = value(state.startup.restore_session);
            startup["show_cached_values"] = value(state.startup.show_cached_values);
            doc["startup"] = Item::Table(startup);
            let mut recovery = Table::new();
            recovery["auto_restart"] = value(state.recovery.auto_restart);
            recovery["max_restarts"] = value(i64::from(state.recovery.max_restarts));
            recovery["crash_window_ms"] = value(millis(state.recovery.crash_window));
            recovery["hang_timeout_ms"] = value(millis(state.recovery.hang_timeout));
            recovery["write_minidump"] = value(state.recovery.write_minidump);
            doc["recovery"] = Item::Table(recovery);
            doc["log_categories"] = value(
                state
                    .log_levels
                    .iter()
                    .map(|(name, _)| name.as_str())
                    .collect::<Array>(),
            );
            doc["log_levels"] = value(
                state
                    .log_levels
                    .iter()
                    .map(|(_, level)| level.as_str())
                    .collect::<Array>(),
            );
            let snap = &state.snap;
            let mut table = Table::new();
            table["grid"] = value(snap.grid);
            table["grid_size"] = value(i64::from(snap.grid_size));
            table["edges"] = value(snap.edges);
            table["edge_gap"] = value(i64::from(snap.edge_gap));
            table["widgets"] = value(snap.widgets);
            table["widget_gap"] = value(i64::from(snap.widget_gap));
            table["threshold"] = value(i64::from(snap.threshold));
            doc["snap"] = Item::Table(table);
            let mut monitors = ArrayOfTables::new();
            for monitor in &state.monitors {
                let mut table = Table::new();
                table["work"] = value(rect_array(monitor.work));
                table["dpi"] = value(i64::from(monitor.dpi));
                monitors.push(table);
            }
            doc["monitor"] = Item::ArrayOfTables(monitors);
            let mut types = ArrayOfTables::new();
            for kind in &state.types {
                let mut table = Table::new();
                table["id"] = value(kind.id.as_str());
                table["title"] = value(kind.title.as_str());
                table["description"] = value(kind.description.as_str());
                types.push(table);
            }
            doc["type"] = Item::ArrayOfTables(types);
            let mut skins = ArrayOfTables::new();
            for skin in &state.skins {
                let mut table = Table::new();
                table["id"] = value(skin.id.as_str());
                table["name"] = value(skin.name.as_str());
                table["read_only"] = value(skin.read_only);
                table["imported"] = value(skin.imported);
                table["current"] = value(skin.current);
                if let Some(note) = &skin.note {
                    table["note"] = value(note.as_str());
                }
                skin.asks.write(&mut table, "asks_");
                skin.granted.write(&mut table, "granted_");
                skins.push(table);
            }
            doc["skin"] = Item::ArrayOfTables(skins);
            let mut list = ArrayOfTables::new();
            for instance in &state.instances {
                let mut table = Table::new();
                table["id"] = value(instance.id.as_str());
                table["type"] = value(instance.type_id.as_str());
                if let Some(name) = &instance.name {
                    table["name"] = value(name.as_str());
                }
                table["visible"] = value(instance.visible);
                if let Some(rect) = instance.rect {
                    table["rect"] = value(rect_array(rect));
                }
                let (w, h) = instance.min_size;
                table["min_size"] = value(Array::from_iter([f64::from(w), f64::from(h)]));
                table["locked"] = value(instance.locked);
                table["click_through"] = value(instance.click_through);
                table["z_order"] = value(instance.z_order.as_str());
                if let Some(accent) = instance.accent {
                    table["accent"] = value(hex(accent));
                }
                if let Some(secondary) = instance.secondary {
                    table["secondary"] = value(hex(secondary));
                }
                if let Some(text) = instance.text {
                    table["text"] = value(hex(text));
                }
                if let Some(label) = instance.label {
                    table["label"] = value(hex(label));
                }
                if let Some(outline) = instance.outline {
                    table["outline"] = value(hex(outline.color));
                    table["outline_width"] = value(f64::from(outline.width));
                    table["outline_opacity"] = value(i64::from(outline.opacity));
                }
                table["background"] = value(instance.background.as_str());
                if let Some(path) = &instance.background_image {
                    table["background_image"] = value(path.as_str());
                }
                if let Some(note) = &instance.background_note {
                    table["background_note"] = value(note.as_str());
                }
                table["background_opacity"] = value(i64::from(instance.background_opacity));
                table["opacity"] = value(i64::from(instance.opacity));
                if let Some(entrance) = instance.entrance {
                    table["entrance"] = value(entrance.as_str());
                }
                if let Some(easing) = instance.easing {
                    table["easing"] = value(easing.as_str());
                }
                for (role, key) in InstanceFonts::ROLES {
                    if let Some(id) = instance.fonts.for_role(role)
                        && *id != FontId::Default
                    {
                        table[key] = value(id.to_string());
                    }
                }
                if let Some(choice) = &instance.choice {
                    table["choice_setting"] = value(choice.setting.as_str());
                    table["choice_title"] = value(choice.title.as_str());
                    table["choice_options"] =
                        value(Array::from_iter(choice.options.iter().map(String::as_str)));
                    table["choice"] = value(i64::from(choice.current));
                }
                if !instance.switches.is_empty() {
                    let of = |text: fn(&SwitchInfo) -> &str| {
                        value(Array::from_iter(instance.switches.iter().map(text)))
                    };
                    table["switch_settings"] = of(|s| &s.setting);
                    table["switch_titles"] = of(|s| &s.title);
                    table["switch_on"] =
                        value(Array::from_iter(instance.switches.iter().map(|s| s.on)));
                }
                if !instance.choices.is_empty() {
                    let choices = instance.choices.iter().map(|choice| {
                        let mut one = toml_edit::InlineTable::new();
                        one.insert("setting", choice.setting.as_str().into());
                        one.insert("title", choice.title.as_str().into());
                        let options = choice.options.iter().map(String::as_str);
                        one.insert("options", Array::from_iter(options).into());
                        one.insert("current", i64::from(choice.current).into());
                        one
                    });
                    table["choices"] = value(Array::from_iter(choices));
                }
                if !instance.texts.is_empty() {
                    let texts = instance.texts.iter().map(|text| {
                        let mut one = toml_edit::InlineTable::new();
                        one.insert("setting", text.setting.as_str().into());
                        one.insert("title", text.title.as_str().into());
                        one.insert("now", text.now.as_str().into());
                        one.insert("default", text.default.as_str().into());
                        if text.place {
                            one.insert("place", true.into());
                        }
                        if text.address {
                            one.insert("address", true.into());
                        }
                        one
                    });
                    table["texts"] = value(Array::from_iter(texts));
                }
                if !instance.groups.is_empty() {
                    let mut groups = toml_edit::InlineTable::new();
                    for (setting, group) in &instance.groups {
                        groups.insert(setting, group.as_str().into());
                    }
                    table["groups"] = value(groups);
                }
                if let Some(code) = &instance.code {
                    table["code"] = value(settings_value(&code.source.0));
                    table["code_approved"] = value(code.approved);
                }
                if let Some(runner) = &instance.runner {
                    let all = runner.collections.iter().map(|one| {
                        let wrong = one.wrong.as_deref().unwrap_or_default();
                        Array::from_iter([&one.id, &one.name, &one.description, wrong])
                    });
                    table["runner"] = value(Array::from_iter(all));
                    table["runner_now"] = value(i64::from(runner.current));
                    table["runner_list"] = value(runner.list);
                    table["runner_from"] = value(runner.from.as_str());
                    table["runner_random"] = value(runner.random);
                    // From 1, and below nothing where it is off.
                    let order = runner.order.iter().map(|(n, on)| {
                        let n = i64::from(*n) + 1;
                        if *on { n } else { -n }
                    });
                    table["runner_order"] = value(Array::from_iter(order));
                }
                if let Some(items) = instance.dock {
                    table["dock"] = value(i64::from(items));
                }
                if let Some(logs) = instance.logs {
                    table["logs"] = value(Array::from_iter([
                        i64::from(logs.sources),
                        i64::from(logs.waiting),
                        i64::from(logs.problems),
                    ]));
                }
                if !instance.colors.is_empty() {
                    let of = |text: fn(&ColorInfo) -> String| {
                        value(Array::from_iter(instance.colors.iter().map(text)))
                    };
                    table["color_settings"] = of(|c| c.setting.clone());
                    table["color_titles"] = of(|c| c.title.clone());
                    // Empty where it follows the theme.
                    table["color_values"] = of(|c| c.own.map(hex).unwrap_or_default());
                }
                if !instance.numbers.is_empty() {
                    let of = |text: fn(&NumberInfo) -> &str| {
                        value(Array::from_iter(instance.numbers.iter().map(text)))
                    };
                    table["number_settings"] = of(|n| &n.setting);
                    table["number_titles"] = of(|n| &n.title);
                    table["number_units"] = of(|n| &n.unit);
                    // Four for each: what it is, its least, its most and
                    // its default.
                    table["number_values"] = value(Array::from_iter(
                        instance
                            .numbers
                            .iter()
                            .flat_map(|n| [n.now, n.min, n.max, n.default]),
                    ));
                }
                list.push(table);
            }
            doc["instance"] = Item::ArrayOfTables(list);
            "state"
        }
        Message::Refused { reason } => {
            doc["reason"] = value(reason.as_str());
            "refused"
        }
        Message::Focus => "focus",
        Message::Edit { id } => {
            doc["id"] = value(id.as_str());
            "edit"
        }
        Message::Pack(ask) => {
            let what = match ask {
                PackAsk::Export {
                    kind,
                    skin,
                    picture,
                    paths,
                } => {
                    doc["pack"] = value(kind.as_str());
                    doc["skin"] = value(skin.as_str());
                    doc["picture"] = value(*picture);
                    doc["paths"] = value(*paths);
                    "export"
                }
                PackAsk::Import { path, replace } => {
                    doc["path"] = value(path.as_str());
                    doc["replace"] = value(*replace);
                    "import"
                }
                PackAsk::Cancel => "cancel",
            };
            doc["do"] = value(what);
            "pack"
        }
        Message::PackDone {
            ok,
            exported,
            text,
            notes,
        } => {
            doc["ok"] = value(*ok);
            doc["exported"] = value(*exported);
            doc["text"] = value(text.as_str());
            doc["notes"] =
                value(Array::from_iter(notes.iter().take(PACK_NOTES).map(
                    |note| note.chars().take(PACK_NOTE_MAX).collect::<String>(),
                )));
            "pack-done"
        }
        Message::Skin(ask) => {
            let (what, id, name, keep) = match ask {
                SkinAsk::MakeCurrent { id, keep_layout } => {
                    ("make-current", Some(id), None, Some(*keep_layout))
                }
                SkinAsk::New { name } => ("new", None, Some(name), None),
                SkinAsk::Duplicate { id } => ("duplicate", Some(id), None, None),
                SkinAsk::Rename { id, name } => ("rename", Some(id), Some(name), None),
                SkinAsk::Delete { id } => ("delete", Some(id), None, None),
                SkinAsk::Approve { id, grants } => {
                    grants.write(doc.as_table_mut(), "");
                    ("approve", Some(id), None, None)
                }
            };
            doc["do"] = value(what);
            if let Some(id) = id {
                doc["id"] = value(id.as_str());
            }
            if let Some(name) = name {
                doc["name"] = value(name.as_str());
            }
            if let Some(keep) = keep {
                doc["keep_layout"] = value(keep);
            }
            "skin"
        }
        Message::AskLogs { id } => {
            doc["id"] = value(id.as_str());
            "ask-logs"
        }
        Message::Logs(logs) => {
            doc["id"] = value(logs.id.as_str());
            doc["lists"] = value(settings_value(&logs.lists.0));
            let state = |state: &SourceState| match state {
                SourceState::Following => ("following", String::new()),
                SourceState::Paused => ("paused", String::new()),
                SourceState::NeedsApproval => ("needs-approval", String::new()),
                SourceState::Problem(why) => ("problem", why.clone()),
            };
            let states: Vec<_> = logs.states.iter().map(state).collect();
            doc["states"] = value(states.iter().map(|(name, _)| *name).collect::<Array>());
            doc["notes"] = value(states.iter().map(|(_, why)| why).collect::<Array>());
            "logs"
        }
        Message::SetPrivacy(change) => {
            let (name, to) = match change {
                PrivacyChange::AllowNetwork(on) => ("allow_network", Value::from(*on)),
                PrivacyChange::PublicIp(on) => ("public_ip", Value::from(*on)),
                PrivacyChange::Location(source) => ("location", Value::from(source.as_str())),
                PrivacyChange::ManualLocation(Some(place)) => {
                    ("manual_location", Value::InlineTable(place_table(place)))
                }
                PrivacyChange::ManualLocation(None) => ("manual_location", Value::from(false)),
                PrivacyChange::Service(service, on) => {
                    doc["service"] = value(service.as_str());
                    ("service", Value::from(*on))
                }
                PrivacyChange::WeatherUnits(units) => {
                    ("weather_units", Value::from(units.as_str()))
                }
            };
            doc["set"] = value(name);
            doc["to"] = value(to);
            "set-privacy"
        }
        Message::AskPrivacy => "ask-privacy",
        Message::FindPlace { query } => {
            doc["query"] = value(query.chars().take(FIND_PLACE_MAX).collect::<String>());
            "find-place"
        }
        Message::Locate => "locate",
        Message::Privacy(info) => {
            doc["allow_network"] = value(info.privacy.allow_network);
            doc["public_ip"] = value(info.privacy.public_ip);
            doc["location"] = value(info.privacy.location.as_str());
            if let Some(place) = &info.privacy.manual_location {
                doc["manual_location"] = value(place_table(place));
            }
            doc["off"] = value(info.privacy.off.iter().collect::<Array>());
            doc["weather_units"] = value(info.privacy.weather_units.as_str());
            let (state, why) = match &info.place {
                Whereabouts::NotSet => ("not-set", ""),
                Whereabouts::Asking => ("asking", ""),
                Whereabouts::Known(place) => {
                    doc["place"] = value(place_table(place));
                    ("known", "")
                }
                Whereabouts::Failed(why) => ("failed", why.as_str()),
            };
            doc["place_state"] = value(state);
            doc["place_note"] = value(why);
            let (state, why) = match &info.search {
                PlaceSearch::None => ("none", ""),
                PlaceSearch::Asking => ("asking", ""),
                PlaceSearch::Found(found) => {
                    let found = found.iter().take(PLACES_MAX).map(|found| {
                        let mut one = place_table(&found.place);
                        one.insert("region", Value::from(found.region.as_str()));
                        one
                    });
                    doc["found"] = value(found.collect::<Array>());
                    ("found", "")
                }
                PlaceSearch::Failed(why) => ("failed", why.as_str()),
            };
            doc["search_state"] = value(state);
            doc["search_note"] = value(why);
            let services = info.services.iter().map(|service| {
                let mut one = toml_edit::InlineTable::new();
                one.insert("name", Value::from(service.name.as_str()));
                one.insert("title", Value::from(service.title.as_str()));
                one.insert("host", Value::from(service.host.as_str()));
                one.insert("on", Value::from(service.on));
                one.insert("last", Value::from(service.last.as_str()));
                one
            });
            doc["services"] = value(services.collect::<Array>());
            "privacy"
        }
        Message::AskUpdate => "ask-update",
        Message::SetUpdate(update) => {
            doc["check"] = value(update.check.as_str());
            doc["channel"] = value(update.channel.as_str());
            "set-update"
        }
        Message::Updater(ask) => {
            doc["ask"] = value(ask.as_str());
            "updater"
        }
        Message::Update(info) => {
            doc["check"] = value(info.settings.check.as_str());
            doc["channel"] = value(info.settings.channel.as_str());
            doc["version"] = value(info.version.as_str());
            doc["source"] = value(info.source.as_str());
            if let Some(ago) = info.checked {
                doc["checked"] = value(i64::try_from(ago).unwrap_or(i64::MAX));
            }
            let (state, note) = match &info.state {
                UpdateState::Idle => ("idle", ""),
                UpdateState::Checking => ("checking", ""),
                UpdateState::UpToDate => ("up-to-date", ""),
                UpdateState::Available(version) => ("available", version.as_str()),
                UpdateState::ByHand(version) => ("by-hand", version.as_str()),
                UpdateState::TakenBack(version) => ("taken-back", version.as_str()),
                UpdateState::Downloading(version) => ("downloading", version.as_str()),
                UpdateState::Failed(why) => ("failed", why.as_str()),
            };
            doc["state"] = value(state);
            doc["note"] = value(note);
            "update"
        }
        Message::Exit => "exit",
    };
    // `kind` first, so a message reads well in a log.
    let mut out = format!("kind = \"{kind}\"\n");
    out.push_str(&doc.to_string());
    out
}

fn settings_value(settings: &Settings) -> Value {
    crate::layout::setting_to_value(&Setting::Table(settings.clone()))
}

/// The table of settings `key` holds.
fn settings_at(table: &Table, key: &str) -> Result<Settings, IpcError> {
    table
        .get(key)
        .and_then(Item::as_table_like)
        .and_then(crate::layout::settings_of)
        .and_then(|setting| match setting {
            Setting::Table(settings) => Some(settings),
            _ => None,
        })
        .ok_or_else(|| missing(key))
}

/// A Log Scroller's sources, as [`Message::Logs`] holds them.
fn logs_of(root: &Table) -> Result<LogsInfo, IpcError> {
    let texts = |key: &str| {
        root.get(key)
            .and_then(Item::as_array)
            .ok_or_else(|| missing(key))?
            .iter()
            .map(|v| v.as_str().ok_or_else(|| missing(key)))
            .collect::<Result<Vec<&str>, IpcError>>()
    };
    let (states, notes) = (texts("states")?, texts("notes")?);
    if states.len() != notes.len() {
        return Err(missing("notes"));
    }
    let states = states
        .into_iter()
        .zip(notes)
        .map(|(state, note)| match state {
            "following" => Ok(SourceState::Following),
            "paused" => Ok(SourceState::Paused),
            "needs-approval" => Ok(SourceState::NeedsApproval),
            "problem" => Ok(SourceState::Problem(note.into())),
            _ => Err(missing("states")),
        })
        .collect::<Result<_, _>>()?;
    Ok(LogsInfo {
        id: root
            .get("id")
            .and_then(Item::as_str)
            .ok_or_else(|| missing("id"))?
            .into(),
        lists: LogLists(settings_at(root, "lists")?),
        states,
    })
}

/// A font id that is `default`, a bundled font or an installed family; a
/// skin's font is not something the settings window can choose.
fn font_id(item: Option<&Item>) -> Result<FontId, IpcError> {
    item.and_then(Item::as_str)
        .and_then(FontId::parse)
        .filter(|id| !matches!(id, FontId::Skin(_)))
        .ok_or_else(|| {
            IpcError::Bad("a font that isn't default, bundled:<id> or system:<Family>".into())
        })
}

/// A place as a message carries it.
fn place_table(place: &Place) -> toml_edit::InlineTable {
    let mut table = toml_edit::InlineTable::new();
    table.insert("name", Value::from(place.name.as_str()));
    table.insert("lat", Value::from(place.lat));
    table.insert("lon", Value::from(place.lon));
    table
}

/// The place a message carries under `item`, if it is one on the earth.
fn place_of(item: Option<&Item>) -> Option<Place> {
    let table = item?.as_inline_table()?;
    let number = |key: &str| {
        let value = table.get(key)?;
        value
            .as_float()
            .or_else(|| value.as_integer().map(|n| n as f64))
    };
    let name = table
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default();
    Place::new(name, number("lat")?, number("lon")?)
}

/// The text under `key`, empty if there is none.
fn text_or_empty(table: &Table, key: &str) -> String {
    table
        .get(key)
        .and_then(Item::as_str)
        .unwrap_or_default()
        .to_string()
}

/// What a `privacy` message carries.
fn update_settings_of(root: &Table) -> Result<Update, IpcError> {
    let word = |key: &str| root.get(key).and_then(Item::as_str);
    Ok(Update {
        check: word("check")
            .and_then(UpdateCheck::parse)
            .ok_or_else(|| missing("check"))?,
        channel: word("channel")
            .and_then(UpdateChannel::parse)
            .ok_or_else(|| missing("channel"))?,
    })
}

fn update_of(root: &Table) -> Result<UpdateInfo, IpcError> {
    let note = text_or_empty(root, "note");
    let state = match text_or_empty(root, "state").as_str() {
        "idle" => UpdateState::Idle,
        "checking" => UpdateState::Checking,
        "up-to-date" => UpdateState::UpToDate,
        "available" => UpdateState::Available(note),
        "by-hand" => UpdateState::ByHand(note),
        "taken-back" => UpdateState::TakenBack(note),
        "downloading" => UpdateState::Downloading(note),
        "failed" => UpdateState::Failed(note),
        _ => return Err(missing("state")),
    };
    let checked = root.get("checked").and_then(Item::as_integer);
    Ok(UpdateInfo {
        settings: update_settings_of(root)?,
        version: text_or_empty(root, "version"),
        source: text_or_empty(root, "source"),
        checked: checked.and_then(|ago| u64::try_from(ago).ok()),
        state,
    })
}

fn privacy_of(root: &Table) -> Result<PrivacyInfo, IpcError> {
    let names = |key: &str| -> Vec<String> {
        let array = root.get(key).and_then(Item::as_array);
        array
            .map(|array| {
                array
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    };
    let privacy = Privacy {
        allow_network: boolean(root, "allow_network")?,
        public_ip: boolean(root, "public_ip")?,
        location: root
            .get("location")
            .and_then(Item::as_str)
            .and_then(LocationSource::parse)
            .ok_or_else(|| missing("location"))?,
        manual_location: place_of(root.get("manual_location")),
        off: names("off"),
        weather_units: root
            .get("weather_units")
            .and_then(Item::as_str)
            .and_then(Units::parse)
            .ok_or_else(|| missing("weather_units"))?,
    };
    let place = match text_or_empty(root, "place_state").as_str() {
        "not-set" => Whereabouts::NotSet,
        "asking" => Whereabouts::Asking,
        "known" => Whereabouts::Known(place_of(root.get("place")).ok_or_else(|| missing("place"))?),
        "failed" => Whereabouts::Failed(text_or_empty(root, "place_note")),
        _ => return Err(missing("place_state")),
    };
    let inline = |key: &str| -> Vec<&toml_edit::InlineTable> {
        let array = root.get(key).and_then(Item::as_array);
        array
            .map(|array| array.iter().filter_map(Value::as_inline_table).collect())
            .unwrap_or_default()
    };
    let search = match text_or_empty(root, "search_state").as_str() {
        "none" => PlaceSearch::None,
        "asking" => PlaceSearch::Asking,
        "found" => {
            let found: Vec<PlaceFound> = inline("found")
                .into_iter()
                .take(PLACES_MAX)
                .filter_map(|one| {
                    let number = |key: &str| one.get(key).and_then(Value::as_float);
                    let text = |key: &str| one.get(key).and_then(Value::as_str).unwrap_or_default();
                    Some(PlaceFound {
                        place: Place::new(text("name"), number("lat")?, number("lon")?)?,
                        region: text("region").to_string(),
                    })
                })
                .collect();
            if found.is_empty() {
                return Err(missing("found"));
            }
            PlaceSearch::Found(found)
        }
        "failed" => PlaceSearch::Failed(text_or_empty(root, "search_note")),
        _ => return Err(missing("search_state")),
    };
    let services = inline("services")
        .into_iter()
        .map(|one| {
            let text = |key: &str| {
                one.get(key)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string()
            };
            ServiceInfo {
                name: text("name"),
                title: text("title"),
                host: text("host"),
                on: one.get("on").and_then(Value::as_bool).unwrap_or(true),
                last: text("last"),
            }
        })
        .collect();
    Ok(PrivacyInfo {
        privacy,
        place,
        search,
        services,
    })
}

fn missing(key: &str) -> IpcError {
    IpcError::Bad(format!("`{key}` is missing or not what it should be"))
}

/// A time in whole milliseconds, as a message holds it.
fn millis(d: Duration) -> i64 {
    i64::try_from(d.as_millis()).unwrap_or(i64::MAX)
}

/// The time `key` holds in milliseconds.
fn duration_of(table: &Table, key: &str) -> Result<Duration, IpcError> {
    whole(table.get(key), 0..=u32::MAX)
        .map(|ms| Duration::from_millis(u64::from(ms)))
        .ok_or_else(|| missing(key))
}

/// A whole number in `range`, if `item` is one.
fn whole(item: Option<&Item>, range: std::ops::RangeInclusive<u32>) -> Option<u32> {
    item.and_then(Item::as_integer)
        .and_then(|n| u32::try_from(n).ok())
        .filter(|n| range.contains(n))
}

/// The `[startup]` table of a `State`, and whether Windows has Zenith's
/// start turned off.
fn startup_of(root: &Table) -> Result<(Startup, bool), IpcError> {
    let table = root
        .get("startup")
        .and_then(Item::as_table)
        .ok_or_else(|| missing("startup"))?;
    Ok((
        Startup {
            start_with_windows: boolean(table, "start_with_windows")?,
            start_delay: duration_of(table, "start_delay_ms")?,
            restore_session: boolean(table, "restore_session")?,
            show_cached_values: boolean(table, "show_cached_values")?,
        },
        boolean(table, "disabled_by_windows")?,
    ))
}

/// The `[recovery]` table of a `State`.
fn recovery_of(root: &Table) -> Result<Recovery, IpcError> {
    let table = root
        .get("recovery")
        .and_then(Item::as_table)
        .ok_or_else(|| missing("recovery"))?;
    Ok(Recovery {
        auto_restart: boolean(table, "auto_restart")?,
        max_restarts: whole(table.get("max_restarts"), 0..=u32::MAX)
            .ok_or_else(|| missing("max_restarts"))?,
        crash_window: duration_of(table, "crash_window_ms")?,
        hang_timeout: duration_of(table, "hang_timeout_ms")?,
        write_minidump: boolean(table, "write_minidump")?,
    })
}

/// The log categories of a `State` and their levels.
fn log_levels_of(root: &Table) -> Result<Vec<(String, LogLevel)>, IpcError> {
    let strings = |key: &str| {
        root.get(key)
            .and_then(Item::as_array)
            .ok_or_else(|| missing(key))?
            .iter()
            .map(|v| v.as_str().ok_or_else(|| missing(key)))
            .collect::<Result<Vec<&str>, IpcError>>()
    };
    let (names, levels) = (strings("log_categories")?, strings("log_levels")?);
    if names.len() != levels.len() {
        return Err(missing("log_levels"));
    }
    names
        .into_iter()
        .zip(levels)
        .map(|(name, level)| {
            LogLevel::parse(level)
                .map(|level| (name.to_string(), level))
                .ok_or_else(|| missing("log_levels"))
        })
        .collect()
}

/// How many logs an instance follows, if it is a Log Scroller.
fn logs_count(table: &Table) -> Result<Option<LogsCount>, IpcError> {
    let Some(item) = table.get("logs") else {
        return Ok(None);
    };
    let numbers: Option<Vec<u8>> = item.as_array().and_then(|list| {
        list.iter()
            .map(|n| n.as_integer().and_then(|n| u8::try_from(n).ok()))
            .collect()
    });
    match numbers.as_deref() {
        Some(&[sources, waiting, problems]) => Ok(Some(LogsCount {
            sources,
            waiting,
            problems,
        })),
        _ => Err(missing("logs")),
    }
}

/// An instance's choices but the first, none if it has none.
fn choices(table: &Table) -> Result<Vec<ChoiceInfo>, IpcError> {
    let bad = || missing("choices");
    let Some(item) = table.get("choices") else {
        return Ok(Vec::new());
    };
    item.as_array()
        .ok_or_else(bad)?
        .iter()
        .map(|one| {
            let one = one.as_inline_table().ok_or_else(bad)?;
            let text = |key: &str| {
                let text = one.get(key).and_then(Value::as_str);
                text.map(str::to_owned).ok_or_else(bad)
            };
            let options = one.get("options").and_then(Value::as_array);
            let options: Vec<String> = options
                .ok_or_else(bad)?
                .iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect();
            let current = one.get("current").and_then(Value::as_integer);
            Ok(ChoiceInfo {
                setting: text("setting")?,
                title: text("title")?,
                current: current
                    .and_then(|n| u8::try_from(n).ok())
                    .filter(|n| usize::from(*n) < options.len())
                    .ok_or_else(bad)?,
                options,
            })
        })
        .collect()
}

/// What a Console Runner can play, if the instance is one.
fn runner(table: &Table) -> Result<Option<RunnerInfo>, IpcError> {
    let bad = || missing("runner");
    let Some(item) = table.get("runner") else {
        return Ok(None);
    };
    let one = |one: &Value| {
        let words: Vec<&str> = one.as_array()?.iter().filter_map(Value::as_str).collect();
        let [id, name, description, wrong] = words[..] else {
            return None;
        };
        Some(ConsoleInfo {
            id: id.to_owned(),
            name: name.to_owned(),
            description: description.to_owned(),
            wrong: (!wrong.is_empty()).then(|| wrong.to_owned()),
        })
    };
    let all = item.as_array().ok_or_else(bad)?.iter().map(one);
    let collections: Vec<ConsoleInfo> = all.collect::<Option<_>>().ok_or_else(bad)?;
    let current = table.get("runner_now").and_then(Item::as_integer);
    let is = |key: &str| table.get(key).and_then(Item::as_bool).ok_or_else(bad);
    let place = |n: &Value| {
        let n = n.as_integer()?;
        let at = u8::try_from(n.checked_abs()?.checked_sub(1)?).ok()?;
        (usize::from(at) < collections.len()).then_some((at, n > 0))
    };
    let order = table.get("runner_order").and_then(Item::as_array);
    let order = order.ok_or_else(bad)?.iter().map(place);
    let from = table.get("runner_from").and_then(Item::as_str);
    Ok(Some(RunnerInfo {
        list: is("runner_list")?,
        from: from.and_then(Kinds::parse).ok_or_else(bad)?,
        random: is("runner_random")?,
        order: order.collect::<Option<_>>().ok_or_else(bad)?,
        current: current
            .and_then(|n| u8::try_from(n).ok())
            .filter(|n| usize::from(*n) < collections.len())
            .ok_or_else(bad)?,
        collections,
    }))
}

/// An instance's numbers, none if it has none.
fn numbers(table: &Table) -> Result<Vec<NumberInfo>, IpcError> {
    let list = |key: &str| table.get(key).and_then(Item::as_array);
    let texts = |key: &str| -> Vec<&str> {
        list(key).map_or_else(Vec::new, |a| a.iter().filter_map(Value::as_str).collect())
    };
    let (settings, titles) = (texts("number_settings"), texts("number_titles"));
    let units = texts("number_units");
    let values: Vec<i64> = list("number_values").map_or_else(Vec::new, |a| {
        a.iter().filter_map(Value::as_integer).collect()
    });
    let values = values.as_chunks::<4>();
    let count = settings.len();
    if titles.len() != count || units.len() != count || values.0.len() != count {
        return Err(missing("number_values"));
    }
    settings
        .into_iter()
        .zip(titles)
        .zip(units)
        .zip(values.0)
        .map(|(((setting, title), unit), &[now, min, max, default])| {
            if min > max {
                return Err(missing("number_values"));
            }
            Ok(NumberInfo {
                setting: setting.into(),
                title: title.into(),
                unit: unit.into(),
                now,
                min,
                max,
                default,
            })
        })
        .collect()
}

/// An instance's colours, none if it has none.
fn colors(table: &Table) -> Result<Vec<ColorInfo>, IpcError> {
    let texts = |key: &str| -> Vec<&str> {
        let list = table.get(key).and_then(Item::as_array);
        list.map_or_else(Vec::new, |a| a.iter().filter_map(Value::as_str).collect())
    };
    let (settings, titles) = (texts("color_settings"), texts("color_titles"));
    let values = texts("color_values");
    if titles.len() != settings.len() || values.len() != settings.len() {
        return Err(missing("color_values"));
    }
    let named = settings.into_iter().zip(titles);
    named
        .zip(values)
        .map(|((setting, title), own)| {
            Ok(ColorInfo {
                setting: setting.into(),
                title: title.into(),
                own: match own {
                    "" => None,
                    own => Some(Rgb::parse(own).ok_or_else(|| missing("color_values"))?),
                },
            })
        })
        .collect()
}

/// An instance's texts, none if it has none.
fn texts(table: &Table) -> Result<Vec<TextInfo>, IpcError> {
    let list = table.get("texts").and_then(Item::as_array);
    let Some(list) = list else {
        return Ok(Vec::new());
    };
    let read = |one: &Value| {
        let one = one.as_inline_table()?;
        let text = |key: &str| one.get(key).and_then(Value::as_str).map(str::to_owned);
        Some(TextInfo {
            setting: text("setting")?,
            title: text("title")?,
            now: text("now")?,
            default: text("default")?,
            place: one.get("place").and_then(Value::as_bool) == Some(true),
            address: one.get("address").and_then(Value::as_bool) == Some(true),
        })
    };
    let read = |one| read(one).ok_or_else(|| missing("texts"));
    list.iter().map(read).collect()
}

/// The entrance under `key`, if there is one there.
fn entrance_of(table: &Table, key: &str) -> Result<Option<Entrance>, IpcError> {
    let read = |item: &Item| item.as_str().and_then(Entrance::parse);
    table
        .get(key)
        .map(|item| read(item).ok_or_else(|| missing(key)))
        .transpose()
}

/// The same for `easing`.
fn easing_of(table: &Table) -> Result<Option<Easing>, IpcError> {
    let read = |item: &Item| item.as_str().and_then(Easing::parse);
    table
        .get("easing")
        .map(|item| read(item).ok_or_else(|| missing("easing")))
        .transpose()
}

/// The state's animation switches, as [`Motion::bits`] wrote them.
fn moving(table: &Table) -> Result<i64, IpcError> {
    table
        .get("animations")
        .and_then(Item::as_integer)
        .ok_or_else(|| missing("animations"))
}

fn boolean(table: &Table, key: &str) -> Result<bool, IpcError> {
    table
        .get(key)
        .and_then(Item::as_bool)
        .ok_or_else(|| missing(key))
}

/// The tables of the list `key`, none if it isn't there.
fn tables<'a>(table: &'a Table, key: &str) -> Result<Vec<&'a Table>, IpcError> {
    match table.get(key) {
        None => Ok(Vec::new()),
        Some(item) => Ok(item
            .as_array_of_tables()
            .ok_or_else(|| missing(key))?
            .iter()
            .collect()),
    }
}

/// The `[snap]` table of a `State`.
fn snap_of(root: &Table) -> Result<SnapSettings, IpcError> {
    let table = root
        .get("snap")
        .and_then(Item::as_table)
        .ok_or_else(|| missing("snap"))?;
    let size = |key: &str| {
        table
            .get(key)
            .and_then(Item::as_integer)
            .and_then(|n| u32::try_from(n).ok())
            .filter(|n| *n <= 256)
            .ok_or_else(|| missing(key))
    };
    Ok(SnapSettings {
        grid: boolean(table, "grid")?,
        grid_size: size("grid_size")?.max(1),
        edges: boolean(table, "edges")?,
        edge_gap: size("edge_gap")?,
        widgets: boolean(table, "widgets")?,
        widget_gap: size("widget_gap")?,
        threshold: size("threshold")?,
    })
}

/// A percentage from 0 to 100, if `item` is one.
fn percent(item: Option<&Item>) -> Option<u8> {
    item?
        .as_integer()
        .and_then(|n| u8::try_from(n).ok())
        .filter(|n| *n <= 100)
}

/// An opacity in percent, if `item` is one.
fn opacity(item: Option<&Item>) -> Option<u8> {
    item?
        .as_integer()
        .and_then(|n| u8::try_from(n).ok())
        .filter(|n| OPACITY.contains(n))
}

/// The frame line whose colour is at `key`, if that is there, with its
/// `outline_width` and `outline_opacity` beside it.
fn outline_of(table: &Table, key: &str) -> Result<Option<Outline>, IpcError> {
    let Some(item) = table.get(key) else {
        return Ok(None);
    };
    let color = item
        .as_str()
        .and_then(Rgb::parse)
        .ok_or_else(|| IpcError::Bad("an outline colour that isn't #RRGGBB".into()))?;
    let width = table
        .get("outline_width")
        .and_then(|i| i.as_float().or_else(|| i.as_integer().map(|n| n as f64)))
        .map(|n| n as f32)
        .filter(|n| (0.0..=OUTLINE_WIDTH_MAX).contains(n))
        .ok_or_else(|| missing("outline_width"))?;
    let opacity = table
        .get("outline_opacity")
        .and_then(Item::as_integer)
        .and_then(|n| u8::try_from(n).ok())
        .filter(|n| *n <= 100)
        .ok_or_else(|| missing("outline_opacity"))?;
    Ok(Some(Outline {
        color,
        width,
        opacity,
    }))
}

/// The text of `key`, if it is there.
fn text_of(table: &Table, key: &str) -> Option<String> {
    table.get(key).and_then(Item::as_str).map(str::to_string)
}

fn rect_array(r: Rect) -> Array {
    Array::from_iter([r.left, r.top, r.right, r.bottom].map(i64::from))
}

/// `[left, top, right, bottom]`, if `key` is there.
fn rect_of(table: &Table, key: &str) -> Result<Option<Rect>, IpcError> {
    let Some(item) = table.get(key) else {
        return Ok(None);
    };
    let n: Vec<i32> = item
        .as_array()
        .ok_or_else(|| missing(key))?
        .iter()
        .map(|v| v.as_integer().and_then(|n| i32::try_from(n).ok()))
        .collect::<Option<_>>()
        .ok_or_else(|| missing(key))?;
    match n[..] {
        [left, top, right, bottom] if right >= left && bottom >= top => Ok(Some(Rect {
            left,
            top,
            right,
            bottom,
        })),
        _ => Err(missing(key)),
    }
}

fn hex(rgb: Rgb) -> String {
    rgb.hex()
}

/// The newest snapshot of each widget, let out at most once per `gap`: a
/// widget that presents faster is coalesced, never queued, and a slow
/// reader gets the latest picture rather than a backlog.
#[derive(Debug)]
pub struct Pacer {
    gap: Duration,
    slots: BTreeMap<String, Slot>,
}

#[derive(Debug, Default)]
struct Slot {
    pending: Option<Snapshot>,
    sent: Option<Instant>,
}

impl Pacer {
    /// 10 a second per widget (docs/specs/settings-app.md §4.2).
    pub const GAP: Duration = Duration::from_millis(100);

    pub fn new(gap: Duration) -> Self {
        Self {
            gap,
            slots: BTreeMap::new(),
        }
    }

    /// Keeps `snapshot`, in place of any of the same widget not yet sent.
    pub fn put(&mut self, snapshot: Snapshot) {
        let slot = self.slots.entry(snapshot.id.clone()).or_default();
        slot.pending = Some(snapshot);
    }

    /// The snapshots whose widget may send one again at `now`, taken out.
    pub fn take_due(&mut self, now: Instant) -> Vec<Snapshot> {
        let gap = self.gap;
        self.slots
            .values_mut()
            .filter(|slot| slot.sent.is_none_or(|t| now.duration_since(t) >= gap))
            .filter_map(|slot| {
                let taken = slot.pending.take()?;
                slot.sent = Some(now);
                Some(taken)
            })
            .collect()
    }

    /// How long until the next held snapshot may go; `None` if none is
    /// held.
    pub fn next_due(&self, now: Instant) -> Option<Duration> {
        self.slots
            .values()
            .filter(|slot| slot.pending.is_some())
            .map(|slot| {
                slot.sent.map_or(Duration::ZERO, |t| {
                    (t + self.gap).saturating_duration_since(now)
                })
            })
            .min()
    }

    /// Forgets everything: the page closed or the window went.
    pub fn clear(&mut self) {
        self.slots.clear();
    }
}

fn decode(text: &str) -> Result<Message, IpcError> {
    let doc: DocumentMut = text
        .parse()
        .map_err(|e: toml_edit::TomlError| IpcError::Bad(e.to_string()))?;
    let string = |table: &Table, key: &str| -> Result<String, IpcError> {
        table
            .get(key)
            .and_then(Item::as_str)
            .map(str::to_string)
            .ok_or_else(|| IpcError::Bad(format!("`{key}` is missing or not text")))
    };
    let root = doc.as_table();
    Ok(match string(root, "kind")?.as_str() {
        "hello" => Message::Hello {
            version: string(root, "version")?,
        },
        "welcome" => Message::Welcome {
            version: string(root, "version")?,
        },
        "subscribe" => Message::Subscribe,
        "ask-logs" => Message::AskLogs {
            id: string(root, "id")?,
        },
        "logs" => Message::Logs(Box::new(logs_of(root)?)),
        "unsubscribe" => Message::Unsubscribe,
        "place" => Message::Place {
            id: string(root, "id")?,
            rect: rect_of(root, "rect")?.ok_or_else(|| missing("rect"))?,
            done: boolean(root, "done")?,
        },
        "change" => {
            let to = root.get("to");
            let flag = || to.and_then(Item::as_bool).ok_or_else(|| missing("to"));
            let change = match string(root, "change")?.as_str() {
                "lock" => Change::Lock(flag()?),
                "click-through" => Change::ClickThrough(flag()?),
                "z-order" => Change::ZOrder(
                    to.and_then(Item::as_str)
                        .and_then(ZOrder::parse)
                        .ok_or_else(|| missing("to"))?,
                ),
                "accent" => Change::Accent(match to {
                    None => None,
                    Some(item) => Some(
                        item.as_str()
                            .and_then(Rgb::parse)
                            .ok_or_else(|| IpcError::Bad("an accent that isn't #RRGGBB".into()))?,
                    ),
                }),
                "secondary" => Change::Secondary(match to {
                    None => None,
                    Some(item) => Some(item.as_str().and_then(Rgb::parse).ok_or_else(|| {
                        IpcError::Bad("a secondary colour that isn't #RRGGBB".into())
                    })?),
                }),
                "text" => Change::Text(match to {
                    None => None,
                    Some(item) => {
                        Some(item.as_str().and_then(Rgb::parse).ok_or_else(|| {
                            IpcError::Bad("a text colour that isn't #RRGGBB".into())
                        })?)
                    }
                }),
                "label" => Change::Label(match to {
                    None => None,
                    Some(item) => Some(item.as_str().and_then(Rgb::parse).ok_or_else(|| {
                        IpcError::Bad("a label colour that isn't #RRGGBB".into())
                    })?),
                }),
                "outline" => Change::Outline(outline_of(root, "to")?),
                "identify" => Change::Identify,
                "font" => Change::Font(
                    Role::parse(&string(root, "role")?).ok_or_else(|| missing("role"))?,
                    font_id(to)?,
                ),
                "choose" => Change::Choose(
                    to.and_then(Item::as_integer)
                        .and_then(|n| u8::try_from(n).ok())
                        .ok_or_else(|| missing("to"))?,
                ),
                "background" => Change::Background(
                    to.and_then(Item::as_str)
                        .and_then(Background::parse)
                        .ok_or_else(|| missing("to"))?,
                ),
                "background-image" => Change::BackgroundImage(
                    to.and_then(Item::as_str)
                        .filter(|p| !p.is_empty())
                        .ok_or_else(|| missing("to"))?
                        .to_string(),
                ),
                "background-opacity" => {
                    Change::BackgroundOpacity(percent(to).ok_or_else(|| missing("to"))?)
                }
                "opacity" => Change::Opacity(opacity(to).ok_or_else(|| missing("to"))?),
                "entrance" => Change::Entrance(entrance_of(root, "to")?, easing_of(root)?),
                "duplicate" => Change::Duplicate,
                "remove" => Change::Remove,
                "rename" => Change::Rename(
                    to.and_then(Item::as_str)
                        .and_then(crate::layout::valid_name)
                        .ok_or_else(|| {
                            IpcError::Bad("a name that isn't 1 to 40 characters".into())
                        })?,
                ),
                "show" => Change::Show,
                "switch" => Change::Switch(string(root, "setting")?, flag()?),
                "number" => Change::Number(
                    string(root, "setting")?,
                    to.and_then(Item::as_integer).ok_or_else(|| missing("to"))?,
                ),
                "color" => Change::Color(
                    string(root, "setting")?,
                    to.map(|to| {
                        to.as_str()
                            .and_then(Rgb::parse)
                            .ok_or_else(|| missing("to"))
                    })
                    .transpose()?,
                ),
                "words" => Change::Words(string(root, "setting")?, string(root, "to")?),
                "logs" => Change::Logs(LogLists(settings_at(root, "to")?)),
                "items" => Change::Items(LogLists(settings_at(root, "to")?)),
                "option" => Change::Option(
                    string(root, "setting")?,
                    to.and_then(Item::as_integer)
                        .and_then(|n| u8::try_from(n).ok())
                        .ok_or_else(|| missing("to"))?,
                ),
                "source" => Change::Source(LogLists(settings_at(root, "to")?)),
                "plays" => Change::Plays(LogLists(settings_at(root, "to")?)),
                other => return Err(IpcError::Bad(format!("unknown change `{other}`"))),
            };
            Message::Change {
                id: string(root, "id")?,
                change,
            }
        }
        "set-appearance" => {
            let to = root.get("to");
            let text = || to.and_then(Item::as_str).ok_or_else(|| missing("to"));
            Message::SetAppearance(match string(root, "set")?.as_str() {
                "accent-mode" => AppearanceChange::AccentMode(
                    AccentMode::parse(text()?).ok_or_else(|| missing("to"))?,
                ),
                "accent" => AppearanceChange::Accent(
                    Rgb::parse(text()?)
                        .ok_or_else(|| IpcError::Bad("an accent that isn't #RRGGBB".into()))?,
                ),
                "secondary-mode" => AppearanceChange::SecondaryMode(
                    SecondaryMode::parse(text()?).ok_or_else(|| missing("to"))?,
                ),
                "widget-icons" => AppearanceChange::WidgetIcons(
                    WidgetIcons::parse(text()?).ok_or_else(|| missing("to"))?,
                ),
                "panel-shape" => AppearanceChange::PanelShape(match text()? {
                    DEFAULT => None,
                    name => Some(Shape::parse(name).ok_or_else(|| missing("to"))?),
                }),
                "edge-filler" => AppearanceChange::EdgeFiller(
                    Filler::parse(text()?).ok_or_else(|| missing("to"))?,
                ),
                "harmony" => {
                    AppearanceChange::Harmony(Harmony::parse(text()?).ok_or_else(|| missing("to"))?)
                }
                "secondary" => {
                    AppearanceChange::Secondary(Rgb::parse(text()?).ok_or_else(|| {
                        IpcError::Bad("a secondary colour that isn't #RRGGBB".into())
                    })?)
                }
                "text-mode" => AppearanceChange::TextMode(
                    TextMode::parse(text()?).ok_or_else(|| missing("to"))?,
                ),
                "text" => AppearanceChange::Text(
                    Rgb::parse(text()?)
                        .ok_or_else(|| IpcError::Bad("a text colour that isn't #RRGGBB".into()))?,
                ),
                "label-mode" => AppearanceChange::LabelMode(
                    LabelMode::parse(text()?).ok_or_else(|| missing("to"))?,
                ),
                "label" => AppearanceChange::Label(
                    Rgb::parse(text()?)
                        .ok_or_else(|| IpcError::Bad("a label colour that isn't #RRGGBB".into()))?,
                ),
                "background" => AppearanceChange::Background(
                    Background::parse(text()?).ok_or_else(|| missing("to"))?,
                ),
                "opacity" => AppearanceChange::Opacity(opacity(to).ok_or_else(|| missing("to"))?),
                "theme" => {
                    AppearanceChange::Theme(AppTheme::parse(text()?).ok_or_else(|| missing("to"))?)
                }
                "backdrop" => AppearanceChange::Backdrop(
                    Backdrop::parse(text()?).ok_or_else(|| missing("to"))?,
                ),
                "backdrop-behind-icons" => AppearanceChange::BackdropBehindIcons(
                    to.and_then(Item::as_bool).ok_or_else(|| missing("to"))?,
                ),
                "animations" => {
                    let bits = to.and_then(Item::as_integer).ok_or_else(|| missing("to"))?;
                    let (all, motion) = Motion::from_bits(bits);
                    AppearanceChange::Animations(all, motion)
                }
                "backdrop-area" => AppearanceChange::BackdropArea(
                    BackdropArea::parse(text()?).ok_or_else(|| missing("to"))?,
                ),
                other => return Err(IpcError::Bad(format!("unknown appearance `{other}`"))),
            })
        }
        "state" => {
            let theme = AppTheme::parse(&string(root, "theme")?)
                .ok_or_else(|| IpcError::Bad("an unknown theme".into()))?;
            let mut monitors = Vec::new();
            for table in tables(root, "monitor")? {
                let dpi = table
                    .get("dpi")
                    .and_then(Item::as_integer)
                    .and_then(|n| u32::try_from(n).ok())
                    .ok_or_else(|| missing("dpi"))?;
                monitors.push(Monitor {
                    work: rect_of(table, "work")?.ok_or_else(|| missing("work"))?,
                    dpi,
                });
            }
            let mut types = Vec::new();
            for table in tables(root, "type")? {
                types.push(TypeInfo {
                    id: string(table, "id")?,
                    title: string(table, "title")?,
                    description: string(table, "description")?,
                });
            }
            let mut skins = Vec::new();
            for table in tables(root, "skin")? {
                skins.push(SkinInfo {
                    id: string(table, "id")?,
                    name: string(table, "name")?,
                    read_only: boolean(table, "read_only")?,
                    imported: boolean(table, "imported")?,
                    current: boolean(table, "current")?,
                    note: table.get("note").and_then(Item::as_str).map(str::to_string),
                    asks: SkinGrants::read(table, "asks_"),
                    granted: SkinGrants::read(table, "granted_"),
                });
            }
            let mut instances = Vec::new();
            for table in tables(root, "instance")? {
                let min = table
                    .get("min_size")
                    .and_then(Item::as_array)
                    .map(|a| a.iter().filter_map(Value::as_float).collect::<Vec<_>>())
                    .filter(|v| v.len() == 2)
                    .ok_or_else(|| missing("min_size"))?;
                instances.push(InstanceInfo {
                    id: string(table, "id")?,
                    type_id: string(table, "type")?,
                    name: table.get("name").and_then(Item::as_str).map(str::to_string),
                    visible: boolean(table, "visible")?,
                    rect: rect_of(table, "rect")?,
                    min_size: (min[0] as f32, min[1] as f32),
                    locked: boolean(table, "locked")?,
                    click_through: boolean(table, "click_through")?,
                    z_order: ZOrder::parse(&string(table, "z_order")?)
                        .ok_or_else(|| missing("z_order"))?,
                    accent: match table.get("accent") {
                        None => None,
                        Some(item) => Some(
                            item.as_str()
                                .and_then(Rgb::parse)
                                .ok_or_else(|| missing("accent"))?,
                        ),
                    },
                    secondary: match table.get("secondary") {
                        None => None,
                        Some(item) => Some(
                            item.as_str()
                                .and_then(Rgb::parse)
                                .ok_or_else(|| missing("secondary"))?,
                        ),
                    },
                    text: match table.get("text") {
                        None => None,
                        Some(item) => Some(
                            item.as_str()
                                .and_then(Rgb::parse)
                                .ok_or_else(|| missing("text"))?,
                        ),
                    },
                    label: match table.get("label") {
                        None => None,
                        Some(item) => Some(
                            item.as_str()
                                .and_then(Rgb::parse)
                                .ok_or_else(|| missing("label"))?,
                        ),
                    },
                    outline: outline_of(table, "outline")?,
                    background: Background::parse(&string(table, "background")?)
                        .ok_or_else(|| missing("background"))?,
                    background_image: text_of(table, "background_image"),
                    background_note: text_of(table, "background_note"),
                    background_opacity: percent(table.get("background_opacity"))
                        .ok_or_else(|| missing("background_opacity"))?,
                    opacity: opacity(table.get("opacity")).ok_or_else(|| missing("opacity"))?,
                    entrance: entrance_of(table, "entrance")?,
                    easing: easing_of(table)?,
                    fonts: {
                        let mut fonts = InstanceFonts::default();
                        for (role, key) in InstanceFonts::ROLES {
                            if let Some(item) = table.get(key) {
                                fonts.set(role, font_id(Some(item))?);
                            }
                        }
                        fonts
                    },
                    choice: match text_of(table, "choice_title") {
                        None => None,
                        Some(title) => {
                            let options: Vec<String> = table
                                .get("choice_options")
                                .and_then(Item::as_array)
                                .ok_or_else(|| missing("choice_options"))?
                                .iter()
                                .filter_map(|v| v.as_str().map(str::to_string))
                                .collect();
                            let current = table
                                .get("choice")
                                .and_then(Item::as_integer)
                                .and_then(|n| u8::try_from(n).ok())
                                .filter(|n| usize::from(*n) < options.len())
                                .ok_or_else(|| missing("choice"))?;
                            Some(ChoiceInfo {
                                setting: string(table, "choice_setting")?,
                                title,
                                options,
                                current,
                            })
                        }
                    },
                    switches: {
                        let texts = |key: &str| -> Vec<String> {
                            table
                                .get(key)
                                .and_then(Item::as_array)
                                .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)))
                                .map(Iterator::collect)
                                .unwrap_or_default()
                        };
                        let on: Vec<bool> = table
                            .get("switch_on")
                            .and_then(Item::as_array)
                            .map(|a| a.iter().filter_map(Value::as_bool).collect())
                            .unwrap_or_default();
                        let (settings, titles) = (texts("switch_settings"), texts("switch_titles"));
                        if settings.len() != titles.len() || settings.len() != on.len() {
                            return Err(missing("switch_on"));
                        }
                        settings
                            .into_iter()
                            .zip(titles)
                            .zip(on)
                            .map(|((setting, title), on)| SwitchInfo { setting, title, on })
                            .collect()
                    },
                    numbers: numbers(table)?,
                    colors: colors(table)?,
                    texts: texts(table)?,
                    groups: table
                        .get("groups")
                        .and_then(Item::as_inline_table)
                        .map(|groups| {
                            let text = |(key, group): (&str, &Value)| {
                                Some((key.to_owned(), group.as_str()?.to_owned()))
                            };
                            groups.iter().filter_map(text).collect()
                        })
                        .unwrap_or_default(),
                    logs: logs_count(table)?,
                    choices: choices(table)?,
                    code: match table.get("code") {
                        None => None,
                        Some(_) => Some(CodeInfo {
                            source: LogLists(settings_at(table, "code")?),
                            approved: boolean(table, "code_approved")?,
                        }),
                    },
                    runner: runner(table)?,
                    dock: match table.get("dock") {
                        None => None,
                        Some(items) => Some(
                            items
                                .as_integer()
                                .and_then(|n| u8::try_from(n).ok())
                                .ok_or_else(|| missing("dock"))?,
                        ),
                    },
                });
            }
            let colour = |key: &str| -> Result<Option<Rgb>, IpcError> {
                match root.get(key) {
                    None => Ok(None),
                    Some(item) => item
                        .as_str()
                        .and_then(Rgb::parse)
                        .map(Some)
                        .ok_or_else(|| missing(key)),
                }
            };
            let startup = startup_of(root)?;
            Message::State(Box::new(State {
                theme,
                accent_mode: AccentMode::parse(&string(root, "accent_mode")?)
                    .ok_or_else(|| missing("accent_mode"))?,
                accent: colour("accent")?.ok_or_else(|| missing("accent"))?,
                windows_accent: colour("windows_accent")?,
                found: root
                    .get("backdrop_colours")
                    .and_then(|found| found.as_str())
                    .and_then(PictureColours::parse),
                secondary_mode: SecondaryMode::parse(&string(root, "secondary_mode")?)
                    .ok_or_else(|| missing("secondary_mode"))?,
                harmony: Harmony::parse(&string(root, "harmony")?)
                    .ok_or_else(|| missing("harmony"))?,
                widget_icons: WidgetIcons::parse(&string(root, "widget_icons")?)
                    .ok_or_else(|| missing("widget_icons"))?,
                panel_shape: match string(root, "panel_shape")?.as_str() {
                    DEFAULT => None,
                    name => Some(Shape::parse(name).ok_or_else(|| missing("panel_shape"))?),
                },
                edge_filler: Filler::parse(&string(root, "edge_filler")?)
                    .ok_or_else(|| missing("edge_filler"))?,
                secondary: colour("secondary")?.ok_or_else(|| missing("secondary"))?,
                text_mode: TextMode::parse(&string(root, "text_mode")?)
                    .ok_or_else(|| missing("text_mode"))?,
                text: colour("text")?.ok_or_else(|| missing("text"))?,
                label_mode: LabelMode::parse(&string(root, "label_mode")?)
                    .ok_or_else(|| missing("label_mode"))?,
                label: colour("label")?.ok_or_else(|| missing("label"))?,
                background: Background::parse(&string(root, "background")?)
                    .ok_or_else(|| missing("background"))?,
                opacity: opacity(root.get("opacity")).ok_or_else(|| missing("opacity"))?,
                backdrop: Backdrop::parse(&string(root, "backdrop")?)
                    .ok_or_else(|| missing("backdrop"))?,
                backdrop_behind_icons: boolean(root, "backdrop_behind_icons")?,
                animations: Motion::from_bits(moving(root)?).0,
                motion: Motion::from_bits(moving(root)?).1,
                backdrop_area: BackdropArea::parse(&string(root, "backdrop_area")?)
                    .ok_or_else(|| missing("backdrop_area"))?,
                backdrop_picture: text_of(root, "backdrop_picture"),
                backdrop_note: text_of(root, "backdrop_note"),
                fonts: {
                    let table = root
                        .get("fonts")
                        .and_then(Item::as_table)
                        .ok_or_else(|| missing("fonts"))?;
                    let mut fonts = UserFonts::default();
                    for role in Role::ALL {
                        fonts.set(role, font_id(table.get(role.as_str()))?);
                    }
                    fonts.emoji = EmojiStyle::parse(&string(table, "emoji")?)
                        .ok_or_else(|| missing("emoji"))?;
                    fonts.use_my_fonts_in_every_skin =
                        boolean(table, "use_my_fonts_in_every_skin")?;
                    fonts
                },
                startup: startup.0,
                start_disabled_by_windows: startup.1,
                recovery: recovery_of(root)?,
                log_levels: log_levels_of(root)?,
                snap: snap_of(root)?,
                monitors,
                types,
                instances,
                skins,
            }))
        }
        "set-fonts" => {
            let to = root.get("to");
            let set = string(root, "set")?;
            Message::SetFonts(match set.as_str() {
                "emoji" => FontsChange::Emoji(
                    to.and_then(Item::as_str)
                        .and_then(EmojiStyle::parse)
                        .ok_or_else(|| missing("to"))?,
                ),
                "use_my_fonts_in_every_skin" => FontsChange::UseMyFontsInEverySkin(
                    to.and_then(Item::as_bool).ok_or_else(|| missing("to"))?,
                ),
                role => FontsChange::Role(
                    Role::parse(role)
                        .ok_or_else(|| IpcError::Bad(format!("unknown font setting `{role}`")))?,
                    font_id(to)?,
                ),
            })
        }
        "set-startup" => {
            let to = root.get("to");
            let on = || to.and_then(Item::as_bool).ok_or_else(|| missing("to"));
            let set = string(root, "set")?;
            Message::SetStartup(match set.as_str() {
                "start_with_windows" => StartupChange::StartWithWindows(on()?),
                "start_delay" => StartupChange::StartDelay(
                    whole(to, 0..=START_DELAY_MAX).ok_or_else(|| missing("to"))?,
                ),
                "restore_session" => StartupChange::RestoreSession(on()?),
                "show_cached_values" => StartupChange::ShowCachedValues(on()?),
                other => {
                    return Err(IpcError::Bad(format!("unknown startup setting `{other}`")));
                }
            })
        }
        "set-recovery" => {
            let to = root.get("to");
            let set = string(root, "set")?;
            Message::SetRecovery(match set.as_str() {
                "auto_restart" => RecoveryChange::AutoRestart(
                    to.and_then(Item::as_bool).ok_or_else(|| missing("to"))?,
                ),
                "max_restarts" => RecoveryChange::MaxRestarts(
                    whole(to, MAX_RESTARTS).ok_or_else(|| missing("to"))?,
                ),
                "hang_timeout" => RecoveryChange::HangTimeout(
                    whole(to, HANG_TIMEOUT).ok_or_else(|| missing("to"))?,
                ),
                other => {
                    return Err(IpcError::Bad(format!("unknown recovery setting `{other}`")));
                }
            })
        }
        "set-log-levels" => Message::SetLogLevels {
            category: string(root, "category")?,
            level: LogLevel::parse(&string(root, "level")?).ok_or_else(|| missing("level"))?,
        },
        "add" => Message::Add {
            type_id: string(root, "type")?,
        },
        "gallery" => Message::Gallery,
        "import-backdrop" => Message::ImportBackdrop {
            path: string(root, "path")?,
        },
        "refused" => Message::Refused {
            reason: string(root, "reason")?,
        },
        "focus" => Message::Focus,
        "ask-privacy" => Message::AskPrivacy,
        "locate" => Message::Locate,
        "find-place" => Message::FindPlace {
            query: string(root, "query")?
                .chars()
                .take(FIND_PLACE_MAX)
                .collect(),
        },
        "privacy" => Message::Privacy(Box::new(privacy_of(root)?)),
        "ask-update" => Message::AskUpdate,
        "set-update" => Message::SetUpdate(update_settings_of(root)?),
        "updater" => {
            let ask = string(root, "ask")?;
            let found = UpdateAsk::ALL.into_iter().find(|a| a.as_str() == ask);
            Message::Updater(found.ok_or_else(|| missing("ask"))?)
        }
        "update" => Message::Update(Box::new(update_of(root)?)),
        "set-privacy" => {
            let to = root.get("to");
            let on = || to.and_then(Item::as_bool).ok_or_else(|| missing("to"));
            Message::SetPrivacy(match string(root, "set")?.as_str() {
                "allow_network" => PrivacyChange::AllowNetwork(on()?),
                "public_ip" => PrivacyChange::PublicIp(on()?),
                "location" => PrivacyChange::Location(
                    to.and_then(Item::as_str)
                        .and_then(LocationSource::parse)
                        .ok_or_else(|| missing("to"))?,
                ),
                "manual_location" => match to.and_then(Item::as_bool) {
                    Some(_) => PrivacyChange::ManualLocation(None),
                    None => PrivacyChange::ManualLocation(Some(
                        place_of(to).ok_or_else(|| missing("to"))?,
                    )),
                },
                "service" => PrivacyChange::Service(string(root, "service")?, on()?),
                "weather_units" => PrivacyChange::WeatherUnits(
                    to.and_then(Item::as_str)
                        .and_then(Units::parse)
                        .ok_or_else(|| missing("to"))?,
                ),
                other => {
                    return Err(IpcError::Bad(format!("unknown privacy setting `{other}`")));
                }
            })
        }
        "edit" => Message::Edit {
            id: string(root, "id")?,
        },
        "pack" => {
            let what = string(root, "do")?;
            Message::Pack(match what.as_str() {
                "export" => PackAsk::Export {
                    kind: PackKind::parse(&string(root, "pack")?)
                        .ok_or_else(|| IpcError::Bad("unknown pack kind".into()))?,
                    skin: string(root, "skin")?,
                    picture: boolean(root, "picture")?,
                    paths: boolean(root, "paths")?,
                },
                "import" => PackAsk::Import {
                    path: string(root, "path")?,
                    replace: boolean(root, "replace")?,
                },
                "cancel" => PackAsk::Cancel,
                other => return Err(IpcError::Bad(format!("unknown pack action `{other}`"))),
            })
        }
        "pack-done" => Message::PackDone {
            ok: boolean(root, "ok")?,
            exported: boolean(root, "exported")?,
            text: string(root, "text")?,
            notes: root
                .get("notes")
                .and_then(Item::as_array)
                .map(|array| {
                    array
                        .iter()
                        .filter_map(|v| v.as_str())
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default(),
        },
        "skin" => {
            let what = string(root, "do")?;
            Message::Skin(match what.as_str() {
                "make-current" => SkinAsk::MakeCurrent {
                    id: string(root, "id")?,
                    keep_layout: boolean(root, "keep_layout")?,
                },
                "new" => SkinAsk::New {
                    name: string(root, "name")?,
                },
                "duplicate" => SkinAsk::Duplicate {
                    id: string(root, "id")?,
                },
                "rename" => SkinAsk::Rename {
                    id: string(root, "id")?,
                    name: string(root, "name")?,
                },
                "delete" => SkinAsk::Delete {
                    id: string(root, "id")?,
                },
                "approve" => SkinAsk::Approve {
                    id: string(root, "id")?,
                    grants: SkinGrants::read(root, ""),
                },
                other => return Err(IpcError::Bad(format!("unknown skin action `{other}`"))),
            })
        }
        "exit" => Message::Exit,
        other => return Err(IpcError::Bad(format!("unknown message `{other}`"))),
    })
}

/// A small snapshot, for the round-trip tests and the self-test.
pub fn sample_snapshot() -> Snapshot {
    Snapshot {
        id: "clock#1".into(),
        width: 3,
        height: 2,
        bgra: (0..24).collect(),
    }
}

/// What a Log Scroller follows, for those messages.
fn sample_logs() -> LogLists {
    let text = |t: &str| Setting::Text(t.into());
    let source = Settings::from([
        ("kind".to_owned(), text("command")),
        ("command".to_owned(), text(r#"cmd /c "echo 'a'" \\ #"#)),
        ("approve".to_owned(), Setting::Bool(true)),
    ]);
    LogLists(Settings::from([
        (
            "sources".to_owned(),
            Setting::List(vec![Setting::Table(source)]),
        ),
        ("filters".to_owned(), Setting::List(Vec::new())),
    ]))
}

/// One of every message, for the round-trip tests and the self-test.
pub fn samples() -> Vec<Message> {
    vec![
        Message::Hello {
            version: "1.2.3".into(),
        },
        Message::Welcome {
            version: "1.2.3".into(),
        },
        Message::Subscribe,
        Message::Unsubscribe,
        Message::Place {
            id: "clock#1".into(),
            rect: Rect {
                left: -1920,
                top: 40,
                right: -1500,
                bottom: 180,
            },
            done: true,
        },
        Message::Change {
            id: "clock#1".into(),
            change: Change::Lock(true),
        },
        Message::Change {
            id: "clock#1".into(),
            change: Change::ClickThrough(false),
        },
        Message::Change {
            id: "clock#1".into(),
            change: Change::ZOrder(ZOrder::Topmost),
        },
        Message::Change {
            id: "clock#1".into(),
            change: Change::Accent(Some(Rgb(0x12, 0xAB, 0xEF))),
        },
        Message::Change {
            id: "clock#1".into(),
            change: Change::Accent(None),
        },
        Message::Change {
            id: "clock#1".into(),
            change: Change::Secondary(Some(Rgb(0xFF, 0x4D, 0x4D))),
        },
        Message::Change {
            id: "clock#1".into(),
            change: Change::Secondary(None),
        },
        Message::Change {
            id: "clock#1".into(),
            change: Change::Text(Some(Rgb(0xFF, 0xE9, 0xC2))),
        },
        Message::Change {
            id: "clock#1".into(),
            change: Change::Text(None),
        },
        Message::Change {
            id: "clock#1".into(),
            change: Change::Label(Some(Rgb(0x9C, 0x8A, 0x6B))),
        },
        Message::Change {
            id: "clock#1".into(),
            change: Change::Label(None),
        },
        Message::Change {
            id: "clock#1".into(),
            change: Change::Outline(Some(Outline {
                color: Rgb(0xFF, 0x4D, 0x9A),
                width: 2.5,
                opacity: 60,
            })),
        },
        Message::Change {
            id: "clock#1".into(),
            change: Change::Outline(None),
        },
        Message::Change {
            id: "clock#1".into(),
            change: Change::Identify,
        },
        Message::Change {
            id: "clock#1".into(),
            change: Change::Duplicate,
        },
        Message::Change {
            id: "clock#1".into(),
            change: Change::Remove,
        },
        Message::Change {
            id: "clock#1".into(),
            change: Change::Choose(2),
        },
        Message::Change {
            id: "clock#1".into(),
            change: Change::Background(Background::Mica),
        },
        Message::Change {
            id: "clock#1".into(),
            change: Change::BackgroundImage(r"D:\Pictures\nebula 東京.png".into()),
        },
        Message::Change {
            id: "clock#1".into(),
            change: Change::BackgroundOpacity(0),
        },
        Message::Change {
            id: "clock#1".into(),
            change: Change::Opacity(55),
        },
        Message::Change {
            id: "clock#1".into(),
            change: Change::Entrance(Some(Entrance::Rain), None),
        },
        Message::Change {
            id: "clock#1".into(),
            change: Change::Entrance(None, Some(Easing::Bounce)),
        },
        Message::SetAppearance(AppearanceChange::AccentMode(AccentMode::Windows)),
        Message::SetAppearance(AppearanceChange::Accent(Rgb(0xB4, 0x4C, 0xFF))),
        Message::SetAppearance(AppearanceChange::SecondaryMode(SecondaryMode::Custom)),
        Message::SetAppearance(AppearanceChange::Harmony(Harmony::Analogous)),
        Message::SetAppearance(AppearanceChange::WidgetIcons(WidgetIcons::Glass)),
        Message::SetAppearance(AppearanceChange::PanelShape(Some(Shape::CutCorners))),
        Message::SetAppearance(AppearanceChange::PanelShape(None)),
        Message::SetAppearance(AppearanceChange::EdgeFiller(Filler::Constellation)),
        Message::SetAppearance(AppearanceChange::Secondary(Rgb(0x2E, 0xF2, 0xA0))),
        Message::SetAppearance(AppearanceChange::TextMode(TextMode::Custom)),
        Message::SetAppearance(AppearanceChange::Text(Rgb(0xFF, 0xE9, 0xC2))),
        Message::SetAppearance(AppearanceChange::LabelMode(LabelMode::Theme)),
        Message::SetAppearance(AppearanceChange::Label(Rgb(0x9C, 0x8A, 0x6B))),
        Message::SetAppearance(AppearanceChange::Background(Background::Acrylic)),
        Message::SetAppearance(AppearanceChange::Opacity(10)),
        Message::SetAppearance(AppearanceChange::Theme(AppTheme::Light)),
        Message::SetAppearance(AppearanceChange::Backdrop(Backdrop::Picture)),
        Message::SetAppearance(AppearanceChange::BackdropBehindIcons(true)),
        Message::SetAppearance(AppearanceChange::Animations(
            false,
            Motion {
                meters: false,
                appear: true,
                effects: false,
                shapes: false,
                code: true,
                entrance: Entrance::Wipe,
                easing: Easing::Spring,
                in_turn: false,
            },
        )),
        Message::SetAppearance(AppearanceChange::BackdropArea(BackdropArea::Screen)),
        Message::SetFonts(FontsChange::Role(
            Role::WidgetDisplay,
            FontId::System("Segoe UI Variable".into()),
        )),
        Message::SetFonts(FontsChange::Role(Role::Settings, FontId::Default)),
        Message::SetFonts(FontsChange::Emoji(EmojiStyle::Plain)),
        Message::SetFonts(FontsChange::UseMyFontsInEverySkin(true)),
        Message::SetStartup(StartupChange::StartWithWindows(true)),
        Message::SetStartup(StartupChange::StartDelay(0)),
        Message::SetStartup(StartupChange::StartDelay(START_DELAY_MAX)),
        Message::SetStartup(StartupChange::RestoreSession(false)),
        Message::SetStartup(StartupChange::ShowCachedValues(false)),
        Message::SetRecovery(RecoveryChange::AutoRestart(false)),
        Message::SetRecovery(RecoveryChange::MaxRestarts(20)),
        Message::SetRecovery(RecoveryChange::HangTimeout(5)),
        Message::SetLogLevels {
            category: "animation".into(),
            level: LogLevel::Debug,
        },
        Message::SetPrivacy(PrivacyChange::AllowNetwork(false)),
        Message::SetPrivacy(PrivacyChange::PublicIp(true)),
        Message::SetPrivacy(PrivacyChange::Location(LocationSource::Windows)),
        Message::SetPrivacy(PrivacyChange::ManualLocation(Place::new(
            "Putrajaya",
            2.9228,
            101.6572,
        ))),
        Message::SetPrivacy(PrivacyChange::ManualLocation(None)),
        Message::SetPrivacy(PrivacyChange::Service("places".into(), false)),
        Message::SetPrivacy(PrivacyChange::WeatherUnits(Units::Imperial)),
        Message::AskPrivacy,
        Message::Locate,
        Message::FindPlace {
            query: "Kuala Lumpur".into(),
        },
        Message::Privacy(Box::default()),
        Message::AskUpdate,
        Message::SetUpdate(Update {
            check: UpdateCheck::Daily,
            channel: UpdateChannel::Beta,
        }),
        Message::Updater(UpdateAsk::Check),
        Message::Updater(UpdateAsk::Install),
        Message::Updater(UpdateAsk::Cancel),
        Message::Updater(UpdateAsk::Notes),
        Message::Update(Box::default()),
        Message::Update(Box::new(UpdateInfo {
            settings: Update::default(),
            version: "1.2.3".into(),
            source: "git.example".into(),
            checked: Some(3600),
            state: UpdateState::Available("1.3.0".into()),
        })),
        Message::Update(Box::new(UpdateInfo {
            state: UpdateState::Failed("the update site answered 500".into()),
            ..UpdateInfo::default()
        })),
        Message::Update(Box::new(UpdateInfo {
            state: UpdateState::TakenBack("1.3.0".into()),
            ..UpdateInfo::default()
        })),
        Message::Privacy(Box::new(PrivacyInfo {
            privacy: Privacy {
                allow_network: false,
                public_ip: true,
                location: LocationSource::Ip,
                manual_location: Place::new("Putrajaya", 2.9228, 101.6572),
                off: vec!["places".into()],
                weather_units: Units::Imperial,
            },
            place: Whereabouts::Known(Place::new("", -33.0, 151.0).expect("on the earth")),
            search: PlaceSearch::Found(vec![PlaceFound {
                place: Place::new("Kuala Lumpur", 3.1412, 101.68653).expect("on the earth"),
                region: "Kuala Lumpur, Malaysia".into(),
            }]),
            services: vec![ServiceInfo {
                name: "places".into(),
                title: "Place Search".into(),
                host: "geocoding-api.open-meteo.com".into(),
                on: false,
                last: "14:02 — answered".into(),
            }],
        })),
        Message::Privacy(Box::new(PrivacyInfo {
            place: Whereabouts::Failed("Windows has location switched off".into()),
            search: PlaceSearch::Failed("nothing was found".into()),
            ..PrivacyInfo::default()
        })),
        Message::Privacy(Box::new(PrivacyInfo {
            place: Whereabouts::Asking,
            search: PlaceSearch::Asking,
            ..PrivacyInfo::default()
        })),
        Message::Change {
            id: "clock#1".into(),
            change: Change::Font(
                Role::WidgetMono,
                FontId::Bundled(crate::fonts::Bundled::FiraCodeNf),
            ),
        },
        Message::ImportBackdrop {
            path: r"D:\Pictures\dunes 砂丘.jpg".into(),
        },
        Message::Add {
            type_id: "zenith-nova/clock".into(),
        },
        Message::Gallery,
        Message::Change {
            id: "clock#1".into(),
            change: Change::Rename("Kuala Lumpur ساعة".into()),
        },
        Message::Change {
            id: "clock#1".into(),
            change: Change::Show,
        },
        Message::Change {
            id: "volume#1".into(),
            change: Change::Switch("beep".into(), false),
        },
        Message::Change {
            id: "wireframe#1".into(),
            change: Change::Number("globe_speed".into(), 12),
        },
        Message::Change {
            id: "clock#1".into(),
            change: Change::Color("icon_color".into(), Some(Rgb(1, 2, 3))),
        },
        Message::Change {
            id: "clock#1".into(),
            change: Change::Color("icon_color".into(), None),
        },
        Message::Change {
            id: "log-scroller#1".into(),
            change: Change::Words("title".into(), "My {logs}".into()),
        },
        Message::Change {
            id: "log-scroller#1".into(),
            change: Change::Logs(sample_logs()),
        },
        Message::Change {
            id: "dock#1".into(),
            change: Change::Items(sample_logs()),
        },
        Message::Change {
            id: "console-runner#1".into(),
            change: Change::Plays(sample_logs()),
        },
        Message::Change {
            id: "code-scroller#1".into(),
            change: Change::Option("language".into(), 14),
        },
        Message::Change {
            id: "code-scroller#1".into(),
            change: Change::Source(LogLists(Settings::from([
                ("kind".to_owned(), Setting::Text("text".into())),
                (
                    "text".to_owned(),
                    Setting::Text("let a = \"\"\"b\\\"\"\";\r\n\t'c' '''d'''\n".into()),
                ),
            ]))),
        },
        Message::AskLogs {
            id: "log-scroller#1".into(),
        },
        Message::Logs(Box::new(LogsInfo {
            id: "log-scroller#1".into(),
            lists: sample_logs(),
            states: vec![
                SourceState::Following,
                SourceState::Paused,
                SourceState::NeedsApproval,
                SourceState::Problem("\"D:\\a.log\" is not there".into()),
            ],
        })),
        Message::State(Box::new(State {
            theme: AppTheme::Light,
            accent_mode: AccentMode::Windows,
            accent: Rgb(0xFF, 0xB0, 0x20),
            windows_accent: Some(Rgb(0x00, 0x78, 0xD4)),
            found: Some(PictureColours {
                accent: Rgb(0x20, 0xC0, 0x40),
                second: Some(Rgb(0xE0, 0x60, 0x10)),
            }),
            secondary_mode: SecondaryMode::Custom,
            harmony: Harmony::Triadic,
            widget_icons: WidgetIcons::Metal,
            panel_shape: Some(Shape::Oval),
            edge_filler: Filler::Honeycomb,
            secondary: Rgb(0x2E, 0xF2, 0xA0),
            text_mode: TextMode::Custom,
            text: Rgb(0xFF, 0xE9, 0xC2),
            label_mode: LabelMode::Custom,
            label: Rgb(0x9C, 0x8A, 0x6B),
            background: Background::Mica,
            opacity: 80,
            backdrop: Backdrop::Picture,
            backdrop_behind_icons: true,
            animations: true,
            motion: Motion {
                appear: false,
                ..Motion::default()
            },
            backdrop_area: BackdropArea::Screen,
            backdrop_picture: Some("wallpapers/dunes.jpg".into()),
            backdrop_note: Some("The picture could not be read".into()),
            fonts: UserFonts {
                settings: FontId::System("Segoe UI".into()),
                widget_text: FontId::System("Yu Gothic UI 游ゴシック".into()),
                widget_display: FontId::Bundled(crate::fonts::Bundled::Orbitron),
                widget_mono: FontId::Default,
                dock_labels: FontId::Default,
                emoji: EmojiStyle::Twemoji,
                use_my_fonts_in_every_skin: true,
            },
            startup: Startup {
                start_with_windows: true,
                start_delay: Duration::from_millis(1500),
                restore_session: false,
                show_cached_values: false,
            },
            start_disabled_by_windows: true,
            recovery: Recovery {
                auto_restart: false,
                max_restarts: 7,
                crash_window: Duration::from_secs(300),
                hang_timeout: Duration::from_secs(45),
                write_minidump: true,
            },
            log_levels: vec![
                ("activity".into(), LogLevel::Info),
                ("animation".into(), LogLevel::Off),
                ("render".into(), LogLevel::Trace),
            ],
            snap: SnapSettings {
                grid: false,
                grid_size: 16,
                edges: true,
                edge_gap: 0,
                widgets: true,
                widget_gap: 12,
                threshold: 10,
            },
            monitors: vec![
                Monitor {
                    work: Rect {
                        left: 0,
                        top: 0,
                        right: 2560,
                        bottom: 1400,
                    },
                    dpi: 144,
                },
                Monitor {
                    work: Rect {
                        left: -1920,
                        top: 0,
                        right: 0,
                        bottom: 1040,
                    },
                    dpi: 96,
                },
            ],
            types: vec![TypeInfo {
                id: "zenith-nova/clock".into(),
                title: "Clock".into(),
                description: "The time and date".into(),
            }],
            skins: vec![
                SkinInfo {
                    id: "zenith-nova".into(),
                    name: "Zenith Nova".into(),
                    read_only: true,
                    imported: false,
                    current: false,
                    note: None,
                    asks: SkinGrants::default(),
                    granted: SkinGrants::default(),
                },
                SkinInfo {
                    id: "night".into(),
                    name: "Night".into(),
                    read_only: false,
                    imported: true,
                    current: true,
                    note: Some("skins/night/look.toml, line 2: not a colour".into()),
                    asks: SkinGrants {
                        scripts: true,
                        network: vec!["api.example.com".into()],
                        providers: vec!["location".into(), "clipboard".into()],
                    },
                    granted: SkinGrants {
                        scripts: true,
                        network: Vec::new(),
                        providers: vec!["location".into()],
                    },
                },
            ],
            instances: vec![
                InstanceInfo {
                    id: "clock#1".into(),
                    type_id: "zenith-nova/clock".into(),
                    name: Some("Tokyo \"東京\"".into()),
                    visible: true,
                    rect: Some(Rect {
                        left: 100,
                        top: 50,
                        right: 508,
                        bottom: 182,
                    }),
                    min_size: (180.0, 88.5),
                    locked: true,
                    click_through: true,
                    z_order: ZOrder::Normal,
                    accent: Some(Rgb(0xFF, 0x00, 0x80)),
                    secondary: Some(Rgb(0x00, 0xFF, 0x80)),
                    text: Some(Rgb(0xFF, 0xE9, 0xC2)),
                    label: Some(Rgb(0x9C, 0x8A, 0x6B)),
                    outline: Some(Outline {
                        color: Rgb(0xFF, 0x4D, 0x9A),
                        width: 0.0,
                        opacity: 100,
                    }),
                    background: Background::Image,
                    background_image: Some(r"C:\Users\me\Pictures\a.png".into()),
                    background_note: Some("The picture could not be read".into()),
                    background_opacity: 85,
                    opacity: 40,
                    entrance: Some(Entrance::None),
                    easing: Some(Easing::Steady),
                    fonts: InstanceFonts {
                        text: FontId::System("Georgia".into()),
                        display: FontId::Default,
                        mono: FontId::Bundled(crate::fonts::Bundled::FiraCodeNf),
                    },
                    choice: Some(ChoiceInfo {
                        setting: "face".into(),
                        title: "Face".into(),
                        options: vec!["Digital".into(), "Analog".into(), "Neon Ring".into()],
                        current: 2,
                    }),
                    switches: Vec::new(),
                    colors: vec![
                        ColorInfo {
                            setting: "icon_color".into(),
                            title: "Icon Colour".into(),
                            own: Some(Rgb(1, 2, 3)),
                        },
                        ColorInfo {
                            setting: "other".into(),
                            title: "Other".into(),
                            own: None,
                        },
                    ],
                    numbers: vec![
                        NumberInfo {
                            setting: "globe_speed".into(),
                            title: "Speed".into(),
                            unit: " turns/min".into(),
                            now: 4,
                            min: 1,
                            max: 12,
                            default: 6,
                        },
                        NumberInfo {
                            setting: "lines".into(),
                            title: "Lines".into(),
                            unit: String::new(),
                            now: -3,
                            min: -5,
                            max: 0,
                            default: -1,
                        },
                    ],
                    logs: Some(LogsCount {
                        sources: 8,
                        waiting: 2,
                        problems: 1,
                    }),
                    choices: Vec::new(),
                    code: None,
                    runner: Some(RunnerInfo {
                        collections: vec![
                            ConsoleInfo {
                                id: "vault".into(),
                                name: "Vault \"One\"".into(),
                                description: "A key".into(),
                                wrong: None,
                            },
                            ConsoleInfo {
                                id: "user:a.toml".into(),
                                name: "a".into(),
                                description: String::new(),
                                wrong: Some("Line 3: no".into()),
                            },
                        ],
                        current: 1,
                        list: true,
                        from: Kinds::Mine,
                        random: true,
                        order: vec![(1, true), (0, false)],
                    }),
                    dock: Some(12),
                    texts: vec![
                        TextInfo {
                            setting: "title".into(),
                            title: "Title Text".into(),
                            now: String::new(),
                            default: "Logs \"all\"".into(),
                            place: false,
                            address: false,
                        },
                        TextInfo {
                            setting: "coordinates".into(),
                            title: "Coordinates".into(),
                            now: "2°55'22\" N, 101.6572° E".into(),
                            default: "0, 0".into(),
                            place: true,
                            address: false,
                        },
                        TextInfo {
                            setting: "feed_1".into(),
                            title: "Feed 1".into(),
                            now: String::new(),
                            default: "https://news.example/rss".into(),
                            place: false,
                            address: true,
                        },
                    ],
                    groups: vec![
                        ("edge".into(), "Place".into()),
                        ("size".into(), "Icons".into()),
                    ],
                },
                InstanceInfo {
                    id: "volume#1".into(),
                    type_id: "zenith-nova/volume".into(),
                    name: None,
                    visible: false,
                    rect: None,
                    min_size: (160.0, 84.0),
                    locked: false,
                    click_through: false,
                    z_order: ZOrder::OnDesktop,
                    accent: None,
                    secondary: None,
                    text: None,
                    label: None,
                    outline: None,
                    background: Background::Solid,
                    background_image: None,
                    background_note: None,
                    background_opacity: 85,
                    opacity: 100,
                    entrance: None,
                    easing: None,
                    fonts: InstanceFonts::default(),
                    choice: None,
                    switches: vec![SwitchInfo {
                        setting: "beep".into(),
                        title: "Beep When the Wheel Changes the Volume".into(),
                        on: false,
                    }],
                    numbers: Vec::new(),
                    colors: Vec::new(),
                    logs: None,
                    choices: vec![
                        ChoiceInfo {
                            setting: "language".into(),
                            title: "Language".into(),
                            options: vec!["Detect".into(), "C and \"C++\"".into()],
                            current: 1,
                        },
                        ChoiceInfo {
                            setting: "hex".into(),
                            title: "Hex View".into(),
                            options: vec!["Never".into()],
                            current: 0,
                        },
                    ],
                    code: Some(CodeInfo {
                        source: LogLists(Settings::from([
                            ("kind".to_owned(), Setting::Text("file".into())),
                            ("path".to_owned(), Setting::Text(r"C:\a\b.rs".into())),
                            ("recursive".to_owned(), Setting::Bool(true)),
                        ])),
                        approved: false,
                    }),
                    runner: None,
                    dock: None,
                    texts: Vec::new(),
                    groups: Vec::new(),
                },
            ],
        })),
        Message::State(Box::new(State {
            theme: AppTheme::System,
            accent_mode: AccentMode::Fixed,
            accent: Rgb(0x00, 0xE5, 0xFF),
            windows_accent: None,
            found: None,
            secondary_mode: SecondaryMode::Auto,
            harmony: Harmony::Nova,
            widget_icons: WidgetIcons::Simple,
            panel_shape: None,
            edge_filler: Filler::None,
            secondary: Rgb(0xB4, 0x4C, 0xFF),
            text_mode: TextMode::Theme,
            text: Rgb(0xE6, 0xF1, 0xFF),
            label_mode: LabelMode::Auto,
            label: Rgb(0x7A, 0x8B, 0xA8),
            background: Background::Solid,
            opacity: 100,
            backdrop: Backdrop::Windows,
            backdrop_behind_icons: false,
            animations: false,
            motion: Motion::default(),
            backdrop_area: BackdropArea::Work,
            backdrop_picture: None,
            backdrop_note: None,
            fonts: UserFonts::default(),
            startup: Startup::default(),
            start_disabled_by_windows: false,
            recovery: Recovery::default(),
            log_levels: Vec::new(),
            snap: SnapSettings::default(),
            monitors: Vec::new(),
            types: Vec::new(),
            instances: Vec::new(),
            skins: Vec::new(),
        })),
        Message::Refused {
            reason: "the Run value could not be written".into(),
        },
        Message::Focus,
        Message::Edit {
            id: "clock#2".into(),
        },
        Message::Skin(SkinAsk::MakeCurrent {
            id: "night".into(),
            keep_layout: true,
        }),
        Message::Skin(SkinAsk::New {
            name: "My \"Skin\"".into(),
        }),
        Message::Skin(SkinAsk::Duplicate {
            id: "zenith-nova".into(),
        }),
        Message::Skin(SkinAsk::Rename {
            id: "night".into(),
            name: "Night".into(),
        }),
        Message::Skin(SkinAsk::Delete { id: "night".into() }),
        Message::Skin(SkinAsk::Approve {
            id: "night".into(),
            grants: SkinGrants {
                scripts: true,
                network: vec!["api.example.com".into()],
                providers: Vec::new(),
            },
        }),
        Message::Pack(PackAsk::Export {
            kind: PackKind::SkinLayout,
            skin: "night".into(),
            picture: true,
            paths: false,
        }),
        Message::Pack(PackAsk::Import {
            path: r"D:\Downloads\night.zdpack".into(),
            replace: true,
        }),
        Message::Pack(PackAsk::Cancel),
        Message::PackDone {
            ok: true,
            exported: false,
            text: "Imported: Night.".into(),
            notes: vec!["pic.bmp is not a PNG or JPEG picture and was left out.".into()],
        },
        Message::Exit,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn frame(kind: u8, body: &[u8]) -> Vec<u8> {
        let mut out = (body.len() as u32).to_le_bytes().to_vec();
        out.push(kind);
        out.extend_from_slice(body);
        out
    }

    #[test]
    fn every_message_comes_back_as_it_was_sent() {
        let mut wire = Vec::new();
        for message in samples() {
            write_message(&mut wire, &message).unwrap();
        }
        let mut from = Cursor::new(wire);
        for message in samples() {
            assert_eq!(read_frame(&mut from).unwrap(), Frame::Message(message));
        }
        assert!(matches!(read_frame(&mut from), Err(IpcError::Closed)));
    }

    #[test]
    fn a_frame_over_its_limit_is_refused_before_anything_is_read() {
        let mut head = ((MAX_MESSAGE + 1) as u32).to_le_bytes().to_vec();
        head.push(KIND_MESSAGE);
        assert!(matches!(
            read_frame(&mut Cursor::new(head)),
            Err(IpcError::TooLarge(n)) if n == MAX_MESSAGE + 1
        ));
        let mut head = ((MAX_FRAME + 1) as u32).to_le_bytes().to_vec();
        head.push(KIND_SNAPSHOT);
        assert!(matches!(
            read_frame(&mut Cursor::new(head)),
            Err(IpcError::TooLarge(_))
        ));
    }

    #[test]
    fn an_unknown_kind_or_a_bad_body_is_an_error_not_a_panic() {
        let cases: [(Vec<u8>, &str); 5] = [
            (frame(7, b"x"), "unknown kind"),
            (frame(KIND_MESSAGE, &[0xff, 0xfe]), "not UTF-8"),
            (frame(KIND_MESSAGE, b"kind = "), "not TOML"),
            (frame(KIND_MESSAGE, b"kind = \"launch\""), "unknown message"),
            (frame(KIND_MESSAGE, b"kind = \"hello\""), "no version"),
        ];
        for (bytes, case) in cases {
            assert!(read_frame(&mut Cursor::new(bytes)).is_err(), "{case}");
        }
        // Cut short inside a frame: an error, not a clean close.
        let mut short = frame(KIND_MESSAGE, b"kind = \"focus\"");
        short.truncate(8);
        assert!(matches!(
            read_frame(&mut Cursor::new(short)),
            Err(IpcError::Io(_))
        ));
    }

    #[test]
    fn a_snapshot_comes_back_as_it_was_sent() {
        let mut wire = Vec::new();
        write_snapshot(&mut wire, &sample_snapshot()).unwrap();
        assert_eq!(
            read_frame(&mut Cursor::new(wire)).unwrap(),
            Frame::Snapshot(sample_snapshot())
        );
    }

    #[test]
    fn a_snapshot_whose_pixels_dont_match_its_size_is_refused() {
        let mut wire = Vec::new();
        write_snapshot(&mut wire, &sample_snapshot()).unwrap();
        // One pixel short: the length in the head says so too.
        let mut body = wire[5..wire.len() - 4].to_vec();
        assert!(read_frame(&mut Cursor::new(frame(KIND_SNAPSHOT, &body))).is_err());
        // An id longer than the body.
        body.truncate(4);
        assert!(read_frame(&mut Cursor::new(frame(KIND_SNAPSHOT, &body))).is_err());
        assert!(read_frame(&mut Cursor::new(frame(KIND_SNAPSHOT, &[]))).is_err());
    }

    #[test]
    fn a_rect_or_accent_that_doesnt_read_is_an_error() {
        for body in [
            "kind = \"place\"\nid = \"a\"\nrect = [1, 2, 0, 4]\ndone = true",
            "kind = \"place\"\nid = \"a\"\nrect = [1, 2, 3]\ndone = true",
            "kind = \"change\"\nid = \"a\"\nchange = \"accent\"\nto = \"red\"",
            "kind = \"change\"\nid = \"a\"\nchange = \"lock\"",
            "kind = \"change\"\nid = \"a\"\nchange = \"launch\"",
            "kind = \"change\"\nid = \"a\"\nchange = \"opacity\"\nto = 5",
            "kind = \"change\"\nid = \"a\"\nchange = \"background-opacity\"\nto = 101",
            "kind = \"change\"\nid = \"a\"\nchange = \"background-opacity\"",
            "kind = \"change\"\nid = \"a\"\nchange = \"background\"\nto = \"glass\"",
            "kind = \"change\"\nid = \"a\"\nchange = \"background-image\"\nto = \"\"",
            // A bad hex from the Appearance page is refused, not applied.
            "kind = \"set-appearance\"\nset = \"accent\"\nto = \"#00E5F\"",
            "kind = \"set-appearance\"\nset = \"accent\"\nto = \"#GGE5FF\"",
            "kind = \"set-appearance\"\nset = \"accent-mode\"\nto = \"gradient\"",
            "kind = \"set-appearance\"\nset = \"opacity\"\nto = 101",
            "kind = \"set-appearance\"\nset = \"glow\"\nto = 1",
            "kind = \"set-appearance\"\nset = \"secondary\"\nto = \"violet\"",
            "kind = \"set-appearance\"\nset = \"harmony\"\nto = \"tetradic\"",
            "kind = \"set-appearance\"\nset = \"secondary-mode\"\nto = \"palette\"",
            "kind = \"set-appearance\"\nset = \"backdrop\"\nto = \"slideshow\"",
            "kind = \"import-backdrop\"",
            "kind = \"set-appearance\"\nset = \"backdrop-area\"\nto = \"monitor\"",
            "kind = \"change\"\nid = \"a\"\nchange = \"secondary\"\nto = \"#12\"",
            "kind = \"change\"\nid = \"a\"\nchange = \"text\"\nto = \"white\"",
            "kind = \"change\"\nid = \"a\"\nchange = \"label\"\nto = 7",
            // An outline needs a colour, a width within 8 and a percentage.
            "kind = \"change\"\nid = \"a\"\nchange = \"outline\"\nto = \"pink\"\noutline_width = 1.0\noutline_opacity = 50",
            "kind = \"change\"\nid = \"a\"\nchange = \"outline\"\nto = \"#FF4D9A\"\noutline_width = 8.5\noutline_opacity = 50",
            "kind = \"change\"\nid = \"a\"\nchange = \"outline\"\nto = \"#FF4D9A\"\noutline_width = 1.0\noutline_opacity = 101",
            "kind = \"change\"\nid = \"a\"\nchange = \"outline\"\nto = \"#FF4D9A\"",
            "kind = \"set-appearance\"\nset = \"text\"\nto = \"#FFF\"",
            "kind = \"set-appearance\"\nset = \"text-mode\"\nto = \"auto\"",
            "kind = \"set-appearance\"\nset = \"label-mode\"\nto = \"dim\"",
        ] {
            assert!(
                read_frame(&mut Cursor::new(frame(KIND_MESSAGE, body.as_bytes()))).is_err(),
                "{body}"
            );
        }
    }

    fn snapshot(id: &str, n: u8) -> Snapshot {
        Snapshot {
            id: id.into(),
            width: 1,
            height: 1,
            bgra: vec![n; 4],
        }
    }

    #[test]
    fn the_pacer_lets_one_snapshot_a_tenth_of_a_second_through_and_keeps_the_newest() {
        let mut pacer = Pacer::new(Pacer::GAP);
        let t = Instant::now();
        assert_eq!(pacer.next_due(t), None);
        pacer.put(snapshot("clock#1", 1));
        assert_eq!(pacer.next_due(t), Some(Duration::ZERO));
        assert_eq!(pacer.take_due(t), [snapshot("clock#1", 1)]);
        // Faster than ten a second: held, and each newer one replaces it.
        for n in 2..=5 {
            pacer.put(snapshot("clock#1", n));
        }
        pacer.put(snapshot("volume#1", 9));
        let soon = t + Duration::from_millis(40);
        assert_eq!(pacer.take_due(soon), [snapshot("volume#1", 9)]);
        assert_eq!(pacer.next_due(soon), Some(Duration::from_millis(60)));
        assert!(pacer.take_due(t + Duration::from_millis(99)).is_empty());
        let later = t + Duration::from_millis(100);
        assert_eq!(pacer.take_due(later), [snapshot("clock#1", 5)]);
        assert_eq!(pacer.next_due(later), None);
        pacer.put(snapshot("clock#1", 6));
        pacer.clear();
        assert_eq!(pacer.next_due(later), None);
        assert!(pacer.take_due(later + Duration::from_secs(1)).is_empty());
    }

    #[test]
    fn the_pipe_name_is_per_session_and_folder_whatever_the_case() {
        let a = pipe_name(1, Path::new(r"D:\Apps\Zenith\ZenithDeskletData"));
        assert_eq!(
            a,
            pipe_name(1, Path::new(r"d:\apps\zenith\zenithdeskletdata"))
        );
        assert_ne!(
            a,
            pipe_name(2, Path::new(r"D:\Apps\Zenith\ZenithDeskletData"))
        );
        assert_ne!(a, pipe_name(1, Path::new(r"D:\Other\ZenithDeskletData")));
        assert!(a.starts_with("ZenithDesklet.Settings.1."));
    }

    #[test]
    fn what_the_user_wrote_is_not_in_what_the_log_says_of_a_change() {
        let place = Change::Words("coordinates".into(), "3.139, 101.687".into());
        assert_eq!(place.logged(), "Words(\"coordinates\", ..)");
        let feed = Change::Words("feed_1".into(), "https://news.example/rss".into());
        assert!(!feed.logged().contains("example"));
        assert_eq!(Change::Rename("Home".into()).logged(), "Rename(..)");
        let picture = Change::BackgroundImage(r"D:\Mine\sea.png".into());
        assert_eq!(picture.logged(), "BackgroundImage(..)");
        // Everything else is said as it is.
        assert_eq!(Change::Lock(true).logged(), "Lock(true)");
        let switch = Change::Switch("halo".into(), false);
        assert_eq!(switch.logged(), "Switch(\"halo\", false)");
    }
}
