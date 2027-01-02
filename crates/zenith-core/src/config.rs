//! `config.toml` in the data folder (DESIGN §8.3): `[fonts]`,
//! `[appearance]`, `[snap]`, `[startup]`, `[recovery]`, `[logging]` and
//! `[privacy]` are read and checked; `[appearance]` (from the tray and the settings
//! window) and `[startup] start_with_windows` are written. `[behaviour]`
//! and `[update]` arrive with what uses them.
//!
//! The file is the user's: it is edited in place with `toml_edit`, so a
//! comment or a key this code doesn't know stays where it was.

use std::collections::BTreeMap;
use std::ops::RangeInclusive;
use std::path::Path;
use std::time::Duration;

use toml_edit::{Document, DocumentMut, Item, Table, TableLike, Value};

use crate::entrance::{Easing, Entrance};
use crate::filler::{EDGE_FILLER, Filler};
use crate::fonts::{EmojiStyle, FontId, Role, UserFonts};
use crate::palette::PictureColours;
use crate::shape::{DEFAULT, PANEL_SHAPE, Shape};
use crate::snap::SnapSettings;

/// The file's name inside the data folder.
pub const CONFIG_FILE: &str = "config.toml";

/// A skin's look, in its folder: the `[appearance]` and `[fonts]` keys
/// that are the skin's (docs/specs/skins-hold-the-look.md §4.1), in the
/// format they have in [`CONFIG_FILE`].
pub const LOOK_FILE: &str = "look.toml";

/// A colour as `config.toml` writes it: `#RRGGBB`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    /// Reads `#RRGGBB`.
    pub fn parse(text: &str) -> Option<Self> {
        let hex = text.strip_prefix('#')?;
        if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let n = u32::from_str_radix(hex, 16).ok()?;
        let [_, r, g, b] = n.to_be_bytes();
        Some(Self(r, g, b))
    }

    /// `#RRGGBB`, as [`Self::parse`] reads it.
    pub fn hex(self) -> String {
        let Self(r, g, b) = self;
        format!("#{r:02X}{g:02X}{b:02X}")
    }

    /// Hue, saturation and value, each 0–1.
    pub fn to_hsv(self) -> [f32; 3] {
        let Self(r, g, b) = self;
        let [r, g, b] = [r, g, b].map(|c| f32::from(c) / 255.0);
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let d = max - min;
        let h = if d == 0.0 {
            0.0
        } else if max == r {
            ((g - b) / d).rem_euclid(6.0) / 6.0
        } else if max == g {
            ((b - r) / d + 2.0) / 6.0
        } else {
            ((r - g) / d + 4.0) / 6.0
        };
        let s = if max == 0.0 { 0.0 } else { d / max };
        [h, s, max]
    }

    /// The colour of hue, saturation and value, each 0–1; the hue wraps.
    pub fn from_hsv([h, s, v]: [f32; 3]) -> Self {
        let h6 = h.rem_euclid(1.0) * 6.0;
        let c = v * s;
        let x = c * (1.0 - (h6.rem_euclid(2.0) - 1.0).abs());
        let (r, g, b) = match h6 as u32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        let m = v - c;
        let byte = |f: f32| ((f + m) * 255.0).round().clamp(0.0, 255.0) as u8;
        Self(byte(r), byte(g), byte(b))
    }
}

/// Zenith Nova's accent and secondary (DESIGN §13.1): the pair
/// [`Harmony::Nova`] keeps.
pub const NOVA_ACCENT: Rgb = Rgb(0x00, 0xE5, 0xFF);
pub const NOVA_SECONDARY: Rgb = Rgb(0xB4, 0x4C, 0xFF);

/// Where the `accent_alt` token, the secondary colour, comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SecondaryMode {
    /// Worked out from the accent by a [`Harmony`].
    Auto,
    /// The colour the user picked.
    Custom,
}

impl SecondaryMode {
    /// The value written to `config.toml`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Custom => "custom",
        }
    }

    /// The mode [`Self::as_str`] names.
    pub fn parse(text: &str) -> Option<Self> {
        [Self::Auto, Self::Custom]
            .into_iter()
            .find(|mode| mode.as_str() == text)
    }
}

/// How an automatic secondary colour is worked out from the accent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Harmony {
    /// The step from Nova's cyan to its violet, in hue, saturation and
    /// value: the default accent gives exactly Nova's secondary.
    Nova,
    /// The opposite hue.
    Complementary,
    /// One of the two hues beside the opposite one.
    Split,
    /// A third of the way round.
    Triadic,
    /// A neighbouring hue.
    Analogous,
}

impl Harmony {
    pub const ALL: [Self; 5] = [
        Self::Nova,
        Self::Complementary,
        Self::Split,
        Self::Triadic,
        Self::Analogous,
    ];

    /// The value written to `config.toml`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Nova => "nova",
            Self::Complementary => "complementary",
            Self::Split => "split",
            Self::Triadic => "triadic",
            Self::Analogous => "analogous",
        }
    }

    /// The harmony [`Self::as_str`] names.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|h| h.as_str() == text)
    }

    /// The secondary colour this harmony gives `accent`.
    pub fn apply(self, accent: Rgb) -> Rgb {
        let [h, s, v] = accent.to_hsv();
        let turn = match self {
            Self::Nova => {
                let [ha, sa, va] = NOVA_ACCENT.to_hsv();
                let [hs, ss, vs] = NOVA_SECONDARY.to_hsv();
                let ratio = |to: f32, from: f32| if from > 0.0 { to / from } else { 1.0 };
                return Rgb::from_hsv([
                    h + hs - ha,
                    (s * ratio(ss, sa)).clamp(0.0, 1.0),
                    (v * ratio(vs, va)).clamp(0.0, 1.0),
                ]);
            }
            Self::Complementary => 0.5,
            Self::Split => 150.0 / 360.0,
            Self::Triadic => 1.0 / 3.0,
            Self::Analogous => 30.0 / 360.0,
        };
        Rgb::from_hsv([h + turn, s, v])
    }
}

/// The secondary colour drawn beside `accent`: the custom one, or the one
/// `harmony` works out from `accent`.
pub fn secondary(mode: SecondaryMode, harmony: Harmony, custom: Rgb, accent: Rgb) -> Rgb {
    match mode {
        SecondaryMode::Auto => harmony.apply(accent),
        SecondaryMode::Custom => custom,
    }
}

/// Zenith Nova's main and label text colours (DESIGN §13.1): where the
/// custom ones start.
pub const NOVA_TEXT: Rgb = Rgb(0xE6, 0xF1, 0xFF);
pub const NOVA_LABEL: Rgb = Rgb(0x7A, 0x8B, 0xA8);

/// How the icons on every widget are drawn (docs/specs/elements.md §4.25).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WidgetIcons {
    /// Thin lines.
    #[default]
    Simple,
    /// More of each thing, over a soft fill.
    Detailed,
    Shaded,
    Neon,
    Hologram,
    Duotone,
    Glass,
    Metal,
    /// One solid colour.
    Mono,
}

impl WidgetIcons {
    pub const ALL: [Self; 9] = [
        Self::Simple,
        Self::Detailed,
        Self::Shaded,
        Self::Neon,
        Self::Hologram,
        Self::Duotone,
        Self::Glass,
        Self::Metal,
        Self::Mono,
    ];

    /// The value written to `config.toml`: the Dock's name for a look it
    /// has too.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Simple => "simple",
            Self::Detailed => "detailed",
            Self::Shaded => "shaded",
            Self::Neon => "neon",
            Self::Hologram => "hologram",
            Self::Duotone => "duotone",
            Self::Glass => "glass",
            Self::Metal => "metal",
            Self::Mono => "mono",
        }
    }

    /// The look [`Self::as_str`] names.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|look| look.as_str() == text)
    }
}

/// Where the `text` token, a widget's main text, comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextMode {
    /// The theme's.
    Theme,
    /// The colour the user picked.
    Custom,
}

impl TextMode {
    /// The value written to `config.toml`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Theme => "theme",
            Self::Custom => "custom",
        }
    }

    /// The mode [`Self::as_str`] names.
    pub fn parse(text: &str) -> Option<Self> {
        [Self::Theme, Self::Custom]
            .into_iter()
            .find(|mode| mode.as_str() == text)
    }
}

/// Where the `text_dim` token — labels, units and captions — comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LabelMode {
    /// The main text colour dimmed; the theme's while the main text is.
    Auto,
    /// The theme's.
    Theme,
    /// The colour the user picked.
    Custom,
}

impl LabelMode {
    /// The value written to `config.toml`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Theme => "theme",
            Self::Custom => "custom",
        }
    }

    /// The mode [`Self::as_str`] names.
    pub fn parse(text: &str) -> Option<Self> {
        [Self::Auto, Self::Theme, Self::Custom]
            .into_iter()
            .find(|mode| mode.as_str() == text)
    }
}

/// `text` as a label beside it: 55 % of it over Zenith Nova's dark panel,
/// about what the theme's own label colour is to its text.
pub fn dimmed(text: Rgb) -> Rgb {
    let mix = |c: u8, panel: u8| ((u16::from(c) * 55 + u16::from(panel) * 45 + 50) / 100) as u8;
    Rgb(mix(text.0, 0x0A), mix(text.1, 0x0E), mix(text.2, 0x1A))
}

/// The main and label text colours one widget is drawn in, `None` for the
/// theme's: its own (`own_text`, `own_label`), else `appearance`'s. An
/// automatic label follows the main text the widget is drawn in.
pub fn text_colours(
    appearance: &Appearance,
    own_text: Option<Rgb>,
    own_label: Option<Rgb>,
) -> (Option<Rgb>, Option<Rgb>) {
    let text = own_text.or(match appearance.text_mode {
        TextMode::Theme => None,
        TextMode::Custom => Some(appearance.text),
    });
    let label = own_label.or(match appearance.label_mode {
        LabelMode::Auto => text.map(dimmed),
        LabelMode::Theme => None,
        LabelMode::Custom => Some(appearance.label),
    });
    (text, label)
}

/// The accent presets (DESIGN §13.1), each a colour of the Zenith Nova
/// palette; Follow Windows is the other mode, not a preset.
pub const ACCENT_PRESETS: [(&str, Rgb); 6] = [
    ("Cyan", Rgb(0x00, 0xE5, 0xFF)),
    ("Plasma Violet", Rgb(0xB4, 0x4C, 0xFF)),
    ("Solar Amber", Rgb(0xFF, 0xB0, 0x20)),
    ("Matrix Green", Rgb(0x2E, 0xF2, 0xA0)),
    ("Crimson", Rgb(0xFF, 0x4D, 0x4D)),
    ("Ice White", Rgb(0xE6, 0xF1, 0xFF)),
];

/// Where the `accent` token comes from (DESIGN §4.4). Gradient and palette
/// arrive with the skin format (M3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccentMode {
    /// `[appearance] accent`.
    Fixed,
    /// Windows' accent colour, followed live.
    Windows,
    /// The main colour of the user's backdrop picture, or of Windows'
    /// wallpaper without one, followed live ([`Appearance::found`]).
    Backdrop,
}

impl AccentMode {
    /// The value written to `config.toml`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fixed => "fixed",
            Self::Windows => "windows",
            Self::Backdrop => "backdrop",
        }
    }

    /// The mode [`Self::as_str`] names.
    pub fn parse(text: &str) -> Option<Self> {
        [Self::Fixed, Self::Windows, Self::Backdrop]
            .into_iter()
            .find(|mode| mode.as_str() == text)
    }
}

/// The theme of Zenith's own menus and, from M2, its settings window.
/// Widgets keep their skin's palette.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppTheme {
    Dark,
    Light,
    /// Windows' app mode, followed live.
    System,
}

impl AppTheme {
    /// The value written to `config.toml`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Light => "light",
            Self::System => "system",
        }
    }

    /// The theme [`Self::as_str`] names.
    pub fn parse(text: &str) -> Option<Self> {
        [Self::Dark, Self::Light, Self::System]
            .into_iter()
            .find(|theme| theme.as_str() == text)
    }
}

/// How a widget's panel is drawn (DESIGN §5.1, docs/specs/settings-app.md
/// §4.3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Background {
    /// The `bg` token's panel.
    #[default]
    Solid,
    /// No panel.
    Transparent,
    /// A picture the user chose.
    Image,
    /// The wallpaper behind it, blurred and tinted, with a fine noise.
    Acrylic,
    /// The wallpaper behind it, blurred more and tinted more lightly.
    Mica,
}

impl Background {
    pub const ALL: [Self; 5] = [
        Self::Solid,
        Self::Transparent,
        Self::Image,
        Self::Acrylic,
        Self::Mica,
    ];

    /// The value written to the files.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Solid => "solid",
            Self::Transparent => "transparent",
            Self::Image => "image",
            Self::Acrylic => "acrylic",
            Self::Mica => "mica",
        }
    }

    /// Reads what [`Background::as_str`] writes.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|b| b.as_str() == text)
    }

    /// Goes by the wallpaper behind the widget: made from it, or as
    /// see-through as it allows.
    pub fn follows_wallpaper(self) -> bool {
        matches!(self, Self::Acrylic | Self::Mica | Self::Solid)
    }
}

/// What acrylic and Mica blur (docs/specs/settings-app.md §4.4).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Backdrop {
    /// Windows' own wallpaper, as Windows shows it.
    #[default]
    Windows,
    /// The user's picture in [`WALLPAPERS`], filling each monitor's
    /// [`BackdropArea`]. Windows' wallpaper is never changed.
    Picture,
}

/// The part of each monitor the user's backdrop picture fills.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BackdropArea {
    /// The work area: what no taskbar or other bar reserves, as a
    /// maximised window takes.
    #[default]
    Work,
    /// The whole monitor, under any bar.
    Screen,
}

impl BackdropArea {
    /// The value written to `config.toml`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Work => "work",
            Self::Screen => "screen",
        }
    }

    /// Reads what [`BackdropArea::as_str`] writes.
    pub fn parse(text: &str) -> Option<Self> {
        [Self::Work, Self::Screen]
            .into_iter()
            .find(|a| a.as_str() == text)
    }
}

impl Backdrop {
    /// The value written to `config.toml`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Windows => "windows",
            Self::Picture => "picture",
        }
    }

    /// Reads what [`Backdrop::as_str`] writes.
    pub fn parse(text: &str) -> Option<Self> {
        [Self::Windows, Self::Picture]
            .into_iter()
            .find(|b| b.as_str() == text)
    }
}

/// The folder in the data folder that holds the backdrop picture, one at a
/// time.
pub const WALLPAPERS: &str = "wallpapers";

/// Whether `text` names a file directly in [`WALLPAPERS`], relative to the
/// data folder: the only place `backdrop_picture` may point, so a hand-edited
/// file can't send Zenith reading elsewhere.
pub fn is_backdrop_picture(text: &str) -> bool {
    let mut parts = text.split(['/', '\\']);
    parts.next() == Some(WALLPAPERS)
        && parts.next().is_some_and(|name| {
            !name.is_empty() && name != "." && name != ".." && !name.contains(':')
        })
        && parts.next().is_none()
}

/// The opacities a widget may have, in percent.
pub const OPACITY: RangeInclusive<u8> = 10..=100;

/// Which of the things that move are on, each under the one switch for
/// all of them (`animations`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Motion {
    /// Meters move to a new value instead of jumping to it.
    pub meters: bool,
    /// A widget plays in when it first appears.
    pub appear: bool,
    /// The scanline on a change and a skin's other one-shot effects.
    pub effects: bool,
    /// Outline shapes turn, for as long as they are shown.
    pub shapes: bool,
    /// Code Scrollers glide and type; otherwise they turn pages.
    pub code: bool,
    /// How a widget with no choice of its own comes in and goes, while
    /// `appear` is on.
    pub entrance: Entrance,
    pub easing: Easing,
    /// Widgets that come together do so one after another.
    pub in_turn: bool,
}

impl Default for Motion {
    fn default() -> Self {
        Self {
            meters: true,
            appear: true,
            effects: true,
            shapes: true,
            code: true,
            entrance: Entrance::default(),
            easing: Easing::default(),
            in_turn: true,
        }
    }
}

impl Motion {
    /// All of it as one number: the switches from the lowest bit, the one
    /// for all first, then the entrance's and the easing's places in their
    /// lists.
    pub fn bits(self, all: bool) -> i64 {
        i64::from(all)
            | i64::from(self.meters) << 1
            | i64::from(self.appear) << 2
            | i64::from(self.effects) << 3
            | i64::from(self.shapes) << 4
            | i64::from(self.code) << 5
            | i64::from(self.in_turn) << 6
            | (self.entrance as i64) << 8
            | (self.easing as i64) << 16
    }

    /// What [`Self::bits`] wrote.
    pub fn from_bits(bits: i64) -> (bool, Self) {
        let on = |n: u32| bits >> n & 1 == 1;
        let place = |n: u32| (bits >> n & 0xFF) as usize;
        (
            on(0),
            Self {
                meters: on(1),
                appear: on(2),
                effects: on(3),
                shapes: on(4),
                code: on(5),
                entrance: Entrance::ALL.get(place(8)).copied().unwrap_or_default(),
                easing: Easing::ALL.get(place(16)).copied().unwrap_or_default(),
                in_turn: on(6),
            },
        )
    }
}

/// `[appearance]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Appearance {
    pub accent_mode: AccentMode,
    /// The accent in fixed mode.
    pub accent: Rgb,
    /// Where the secondary colour comes from, the harmony Auto uses and
    /// the colour Custom uses.
    pub secondary_mode: SecondaryMode,
    pub harmony: Harmony,
    pub secondary: Rgb,
    /// Where widgets' main text colour comes from, and the colour Custom
    /// uses.
    pub text_mode: TextMode,
    pub text: Rgb,
    /// The same for labels, units and captions.
    pub label_mode: LabelMode,
    pub label: Rgb,
    /// How the icons on widgets are drawn.
    pub widget_icons: WidgetIcons,
    /// The shape of every widget's panel; `None` leaves each its skin's.
    pub panel_shape: Option<Shape>,
    /// What is drawn in the room a shape leaves at every widget's edge
    /// (docs/specs/edge-fillers.md).
    pub edge_filler: Filler,
    pub theme: AppTheme,
    /// Off, and nothing moves: meters jump to their values, a widget is
    /// complete when it appears, no effect plays and no shape turns.
    pub animations: bool,
    /// The same, one by one.
    pub motion: Motion,
    /// Each widget's background unless it has its own.
    pub background: Background,
    /// Each widget's opacity in percent ([`OPACITY`]) unless it has its own.
    pub opacity: u8,
    /// What acrylic and Mica blur; the picture's path is
    /// [`Loaded::backdrop_picture`].
    pub backdrop: Backdrop,
    /// The backdrop picture across the desktop goes behind the desktop
    /// icons rather than in front of them.
    pub backdrop_behind_icons: bool,
    /// The part of each monitor the backdrop picture fills.
    pub backdrop_area: BackdropArea,
    /// The colours last found in the backdrop, for `accent_mode`
    /// [`AccentMode::Backdrop`]. Worked out while running: never in a file.
    pub found: Option<PictureColours>,
}

impl Appearance {
    /// The secondary colour beside the backdrop's main one, when the
    /// picture has a second and the user leaves it to Auto.
    pub fn found_second(&self) -> Option<Rgb> {
        let auto = self.secondary_mode == SecondaryMode::Auto;
        self.found
            .filter(|_| auto && self.accent_mode == AccentMode::Backdrop)?
            .second
    }
}

impl Default for Appearance {
    /// Zenith Nova's cyan, fixed, the dark app theme, animations on, and a
    /// solid, opaque panel.
    fn default() -> Self {
        Self {
            accent_mode: AccentMode::Fixed,
            accent: NOVA_ACCENT,
            secondary_mode: SecondaryMode::Auto,
            harmony: Harmony::Nova,
            secondary: NOVA_SECONDARY,
            text_mode: TextMode::Theme,
            text: NOVA_TEXT,
            label_mode: LabelMode::Auto,
            label: NOVA_LABEL,
            widget_icons: WidgetIcons::Simple,
            panel_shape: None,
            edge_filler: Filler::None,
            theme: AppTheme::Dark,
            animations: true,
            motion: Motion::default(),
            background: Background::Solid,
            opacity: 100,
            backdrop: Backdrop::Windows,
            backdrop_behind_icons: false,
            backdrop_area: BackdropArea::Work,
            found: None,
        }
    }
}

/// `[startup]` (DESIGN §11).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Startup {
    pub start_with_windows: bool,
    /// The wait after logon before the widgets appear.
    pub start_delay: Duration,
    pub restore_session: bool,
    pub show_cached_values: bool,
}

impl Default for Startup {
    fn default() -> Self {
        Self {
            start_with_windows: false,
            start_delay: Duration::from_secs(5),
            restore_session: true,
            show_cached_values: true,
        }
    }
}

/// `[recovery]`: what the supervisor does about a crash or a hang
/// (DESIGN §11.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Recovery {
    pub auto_restart: bool,
    /// Restarts inside `crash_window` before safe mode.
    pub max_restarts: u32,
    pub crash_window: Duration,
    /// No heartbeat for this long is a hang.
    pub hang_timeout: Duration,
    pub write_minidump: bool,
}

impl Default for Recovery {
    fn default() -> Self {
        Self {
            auto_restart: true,
            max_restarts: 3,
            crash_window: Duration::from_secs(120),
            hang_timeout: Duration::from_secs(30),
            write_minidump: false,
        }
    }
}

/// How much a log category writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogLevel {
    Off,
    Error,
    Warn,
    Info,
    Debug,
    Trace,
}

impl LogLevel {
    /// Every level, quietest first, as a dropdown lists them.
    pub const ALL: [Self; 6] = [
        Self::Off,
        Self::Error,
        Self::Warn,
        Self::Info,
        Self::Debug,
        Self::Trace,
    ];

    /// As `config.toml` holds it.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Error => "error",
            Self::Warn => "warn",
            Self::Info => "info",
            Self::Debug => "debug",
            Self::Trace => "trace",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "off" => Self::Off,
            "error" => Self::Error,
            "warn" => Self::Warn,
            "info" => Self::Info,
            "debug" => Self::Debug,
            "trace" => Self::Trace,
            _ => return None,
        })
    }
}

/// Who says where the user is (docs/specs/location.md §4.2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LocationSource {
    /// The place the user typed or picked: nobody is asked.
    #[default]
    Manual,
    /// Windows' Location API.
    Windows,
    /// A service that places the PC's public address.
    Ip,
}

impl LocationSource {
    pub const ALL: [Self; 3] = [Self::Manual, Self::Windows, Self::Ip];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::Windows => "windows",
            Self::Ip => "ip",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|source| source.as_str() == text)
    }
}

/// `[update] check`: when a check for a newer version is due
/// (docs/specs/updater.md §3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UpdateCheck {
    Never,
    /// A minute after each start.
    Startup,
    Daily,
    #[default]
    Weekly,
}

impl UpdateCheck {
    pub const ALL: [Self; 4] = [Self::Never, Self::Startup, Self::Daily, Self::Weekly];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Never => "never",
            Self::Startup => "startup",
            Self::Daily => "daily",
            Self::Weekly => "weekly",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|check| check.as_str() == text)
    }
}

/// `[update] channel`: whether betas are offered too.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UpdateChannel {
    #[default]
    Stable,
    Beta,
}

impl UpdateChannel {
    pub const ALL: [Self; 2] = [Self::Stable, Self::Beta];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Stable => "stable",
            Self::Beta => "beta",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|channel| channel.as_str() == text)
    }
}

/// `[update]`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Update {
    pub check: UpdateCheck,
    pub channel: UpdateChannel,
}

/// The units every Weather widget shows (docs/specs/weather.md §3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Units {
    /// °C and km/h.
    #[default]
    Metric,
    /// °F and mph.
    Imperial,
}

impl Units {
    pub const ALL: [Self; 2] = [Self::Metric, Self::Imperial];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Metric => "metric",
            Self::Imperial => "imperial",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|units| units.as_str() == text)
    }
}

/// The longest name a place has.
pub const PLACE_NAME_MAX: usize = 80;

/// A place on the earth and what it is called. Its `Debug` says nothing
/// of where it is, so that no log line can carry it by accident
/// (docs/specs/location.md §7).
#[derive(Clone, PartialEq)]
pub struct Place {
    /// Empty when nobody said.
    pub name: String,
    /// Degrees; north and east are more than 0.
    pub lat: f64,
    pub lon: f64,
}

impl Place {
    /// The place, if it is on the earth; its name cut to
    /// [`PLACE_NAME_MAX`] characters.
    pub fn new(name: &str, lat: f64, lon: f64) -> Option<Self> {
        let on_earth =
            lat.is_finite() && lon.is_finite() && lat.abs() <= 90.0 && lon.abs() <= 180.0;
        on_earth.then(|| Self {
            name: name.trim().chars().take(PLACE_NAME_MAX).collect(),
            lat,
            lon,
        })
    }

    /// `3.139° N, 101.687° E`: what a person reads, and what
    /// [`crate::place::parse`] reads back.
    pub fn coordinates(&self) -> String {
        let (ns, ew) = (
            if self.lat < 0.0 { 'S' } else { 'N' },
            if self.lon < 0.0 { 'W' } else { 'E' },
        );
        format!("{:.4}° {ns}, {:.4}° {ew}", self.lat.abs(), self.lon.abs())
    }
}

// Never NaN: `new` takes only numbers on the earth.
impl Eq for Place {}

impl std::fmt::Debug for Place {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Place(..)")
    }
}

/// `[privacy]` (DESIGN §8.3, docs/specs/location.md §4.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Privacy {
    /// Off: nothing is sent to the internet, by anything
    /// (docs/specs/network.md).
    pub allow_network: bool,
    /// On: the public address may be looked up (FEAT-0106).
    pub public_ip: bool,
    pub location: LocationSource,
    /// The place the user set, if any.
    pub manual_location: Option<Place>,
    /// The services switched off, by name, in the order of the file.
    pub off: Vec<String>,
    pub weather_units: Units,
}

impl Default for Privacy {
    fn default() -> Self {
        Self {
            allow_network: true,
            public_ip: false,
            location: LocationSource::Manual,
            manual_location: None,
            off: Vec::new(),
            weather_units: Units::Metric,
        }
    }
}

/// `[logging]` and `[logging.categories]` (DESIGN §12).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Logging {
    /// For every category that has no level of its own, when written;
    /// unwritten, each keeps its default (DESIGN §12.1).
    pub level: Option<LogLevel>,
    /// Bytes before a file rolls over.
    pub max_file: u64,
    pub keep_files: u32,
    pub keep_days: u32,
    pub redact: bool,
    /// By category name, as written; the log setup knows which exist.
    pub categories: BTreeMap<String, LogLevel>,
}

impl Default for Logging {
    fn default() -> Self {
        Self {
            level: None,
            max_file: 2 * 1024 * 1024,
            keep_files: 5,
            keep_days: 14,
            redact: true,
            categories: BTreeMap::new(),
        }
    }
}

/// What [`load`] read, and what it had to say about values it did not take.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Loaded {
    pub appearance: Appearance,
    /// `[appearance] backdrop_picture`: the backdrop picture, relative to the
    /// data folder, always in [`WALLPAPERS`].
    pub backdrop_picture: Option<String>,
    pub fonts: UserFonts,
    pub snap: SnapSettings,
    pub startup: Startup,
    pub recovery: Recovery,
    pub logging: Logging,
    pub privacy: Privacy,
    pub update: Update,
    /// `[skin] current`: the id of the current skin; unwritten, the
    /// built-in one.
    pub skin: Option<String>,
    /// One line per value that was replaced by its default.
    pub warnings: Vec<String>,
}

/// `config.toml` could not be used.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("{file} could not be read: {source}")]
    Read {
        file: String,
        source: std::io::Error,
    },
    #[error("{file}, line {line}: {message}")]
    Malformed {
        file: String,
        line: usize,
        message: String,
    },
    #[error("{file} could not be written: {source}")]
    Write {
        file: String,
        source: std::io::Error,
    },
}

/// Reads `path`. A missing file is every default; a value that can't be
/// used is its default and a warning; a file that isn't TOML is an error
/// naming the file and the line.
pub fn load(path: &Path) -> Result<Loaded, ConfigError> {
    let Some(text) = read(path)? else {
        return Ok(Loaded::default());
    };
    let file = file_name(path);
    let doc = Document::parse(text.as_str()).map_err(|e| malformed(&file, &text, &e))?;
    let mut warnings = Vec::new();
    let (appearance, backdrop_picture) =
        match section(&doc, "appearance", &file, &text, &mut warnings) {
            Some(table) => read_appearance(table, &file, &text, &mut warnings),
            None => (Appearance::default(), None),
        };
    let fonts = match section(&doc, "fonts", &file, &text, &mut warnings) {
        Some(table) => read_fonts(table, &file, &text, &mut warnings),
        None => UserFonts::default(),
    };
    let mut snap = SnapSettings::default();
    let mut startup = Startup::default();
    let mut recovery = Recovery::default();
    let mut logging = Logging::default();
    let mut privacy = Privacy::default();
    if let Some(table) = section(&doc, "snap", &file, &text, &mut warnings) {
        let mut s = Reader::new(table, "snap", &file, &text, &mut warnings);
        s.bool("grid", &mut snap.grid);
        s.int("grid_size", 1..=256, &mut snap.grid_size);
        s.bool("edges", &mut snap.edges);
        s.int("edge_gap", 0..=256, &mut snap.edge_gap);
        s.bool("widgets", &mut snap.widgets);
        s.int("widget_gap", 0..=256, &mut snap.widget_gap);
        s.int("threshold", 0..=256, &mut snap.threshold);
        s.unknown();
    }
    if let Some(table) = section(&doc, "startup", &file, &text, &mut warnings) {
        let mut s = Reader::new(table, "startup", &file, &text, &mut warnings);
        s.bool("start_with_windows", &mut startup.start_with_windows);
        s.duration("start_delay", 0..=600, &mut startup.start_delay);
        s.bool("restore_session", &mut startup.restore_session);
        s.bool("show_cached_values", &mut startup.show_cached_values);
        s.unknown();
    }
    if let Some(table) = section(&doc, "recovery", &file, &text, &mut warnings) {
        let mut s = Reader::new(table, "recovery", &file, &text, &mut warnings);
        s.bool("auto_restart", &mut recovery.auto_restart);
        s.int("max_restarts", 1..=20, &mut recovery.max_restarts);
        s.duration("crash_window", 10..=3600, &mut recovery.crash_window);
        s.duration("hang_timeout", 5..=600, &mut recovery.hang_timeout);
        s.bool("write_minidump", &mut recovery.write_minidump);
        s.unknown();
    }
    if let Some(table) = section(&doc, "logging", &file, &text, &mut warnings) {
        let mut s = Reader::new(table, "logging", &file, &text, &mut warnings);
        s.level("level", &mut logging.level);
        s.size(
            "max_file",
            64 * 1024..=100 * 1024 * 1024,
            &mut logging.max_file,
        );
        s.int("keep_files", 1..=50, &mut logging.keep_files);
        s.int("keep_days", 1..=365, &mut logging.keep_days);
        s.bool("redact", &mut logging.redact);
        s.categories(&mut logging.categories);
        s.unknown();
    }
    if let Some(table) = section(&doc, "privacy", &file, &text, &mut warnings) {
        let mut s = Reader::new(table, "privacy", &file, &text, &mut warnings);
        s.bool("allow_network", &mut privacy.allow_network);
        s.bool("public_ip", &mut privacy.public_ip);
        s.location(&mut privacy.location);
        s.manual_location(&mut privacy.manual_location);
        s.names("off", &mut privacy.off);
        s.weather_units(&mut privacy.weather_units);
        s.unknown();
    }
    let mut update = Update::default();
    if let Some(table) = section(&doc, "update", &file, &text, &mut warnings) {
        let mut s = Reader::new(table, "update", &file, &text, &mut warnings);
        s.update(&mut update);
        s.unknown();
    }
    let mut skin = None;
    if let Some(table) = section(&doc, "skin", &file, &text, &mut warnings) {
        let mut s = Reader::new(table, "skin", &file, &text, &mut warnings);
        if let Some(item) = s.get("current") {
            match item.as_str().filter(|id| !id.is_empty()) {
                Some(id) => skin = Some(id.to_owned()),
                None => s.warn(
                    item,
                    "current must be a skin's id; using the built-in skin".into(),
                ),
            }
        }
        s.unknown();
    }
    for (name, item) in doc.iter() {
        if !TABLES.contains(&name) && name != crate::migrate::KEY {
            warnings.push(format!(
                "{file}, line {}: {name} is not something Zenith reads; ignored",
                line_of(&text, item.span())
            ));
        }
    }
    Ok(Loaded {
        appearance,
        backdrop_picture,
        fonts,
        snap,
        startup,
        recovery,
        logging,
        privacy,
        update,
        skin,
        warnings,
    })
}

/// Every table `config.toml` may hold (DESIGN §8.3), read yet or not.
const TABLES: [&str; 10] = [
    "skin",
    "fonts",
    "appearance",
    "behaviour",
    "snap",
    "startup",
    "recovery",
    "logging",
    "privacy",
    "update",
];

/// Reads one table key by key: a value that can't be used keeps its
/// default and leaves a warning, and so does a key nothing asked for.
struct Reader<'a> {
    table: &'a dyn TableLike,
    name: &'a str,
    file: &'a str,
    text: &'a str,
    warnings: &'a mut Vec<String>,
    asked: Vec<&'static str>,
}

impl<'a> Reader<'a> {
    fn new(
        table: &'a dyn TableLike,
        name: &'a str,
        file: &'a str,
        text: &'a str,
        warnings: &'a mut Vec<String>,
    ) -> Self {
        Self {
            table,
            name,
            file,
            text,
            warnings,
            asked: Vec::new(),
        }
    }

    fn get(&mut self, key: &'static str) -> Option<&'a Item> {
        self.asked.push(key);
        self.table.get(key)
    }

    fn warn(&mut self, item: &Item, message: String) {
        self.warnings.push(format!(
            "{}, line {}: [{}] {message}",
            self.file,
            line_of(self.text, item.span()),
            self.name
        ));
    }

    fn bool(&mut self, key: &'static str, into: &mut bool) {
        let Some(item) = self.get(key) else { return };
        match item.as_bool() {
            Some(on) => *into = on,
            None => self.warn(item, format!("{key} is not true or false; using {into}")),
        }
    }

    /// `weather_units`: metric or imperial.
    fn weather_units(&mut self, into: &mut Units) {
        let Some(item) = self.get("weather_units") else {
            return;
        };
        match item.as_str().and_then(Units::parse) {
            Some(units) => *into = units,
            None => self.warn(
                item,
                format!(
                    "weather_units is not metric or imperial; using {}",
                    into.as_str()
                ),
            ),
        }
    }

    /// `check` and `channel` of `[update]`.
    fn update(&mut self, into: &mut Update) {
        if let Some(item) = self.get("check") {
            match item.as_str().and_then(UpdateCheck::parse) {
                Some(check) => into.check = check,
                None => self.warn(
                    item,
                    format!(
                        "check is not never, startup, daily or weekly; using {}",
                        into.check.as_str()
                    ),
                ),
            }
        }
        if let Some(item) = self.get("channel") {
            match item.as_str().and_then(UpdateChannel::parse) {
                Some(channel) => into.channel = channel,
                None => self.warn(
                    item,
                    format!(
                        "channel is not stable or beta; using {}",
                        into.channel.as_str()
                    ),
                ),
            }
        }
    }

    /// `location`: who says where the user is.
    fn location(&mut self, into: &mut LocationSource) {
        let Some(item) = self.get("location") else {
            return;
        };
        match item.as_str().and_then(LocationSource::parse) {
            Some(source) => *into = source,
            None => self.warn(
                item,
                format!(
                    "location is not manual, windows or ip; using {}",
                    into.as_str()
                ),
            ),
        }
    }

    /// `manual_location = { name, lat, lon }`. What is wrong with it is
    /// said without the numbers, which may be where the user lives.
    fn manual_location(&mut self, into: &mut Option<Place>) {
        let Some(item) = self.get("manual_location") else {
            return;
        };
        let number = |key: &str| {
            let value = item.get(key)?;
            value
                .as_float()
                .or_else(|| value.as_integer().map(|n| n as f64))
        };
        let name = item.get("name").and_then(Item::as_str).unwrap_or_default();
        match (number("lat"), number("lon")) {
            (Some(lat), Some(lon)) => match Place::new(name, lat, lon) {
                Some(place) => *into = Some(place),
                None => self.warn(
                    item,
                    "manual_location is not on the earth (lat within 90, lon within 180); no place is set".into(),
                ),
            },
            _ => self.warn(
                item,
                "manual_location needs lat and lon as numbers; no place is set".into(),
            ),
        }
    }

    /// A list of names, such as `off = ["places"]`.
    fn names(&mut self, key: &'static str, into: &mut Vec<String>) {
        let Some(item) = self.get(key) else { return };
        let names = item.as_array().map(|array| {
            array
                .iter()
                .map(|value| value.as_str().map(str::to_string))
                .collect::<Option<Vec<String>>>()
        });
        match names {
            Some(Some(names)) => *into = names,
            _ => self.warn(item, format!("{key} is not a list of names; using none")),
        }
    }

    fn int(&mut self, key: &'static str, range: RangeInclusive<u32>, into: &mut u32) {
        let Some(item) = self.get(key) else { return };
        match item
            .as_integer()
            .and_then(|n| u32::try_from(n).ok())
            .filter(|n| range.contains(n))
        {
            Some(n) => *into = n,
            None => self.warn(
                item,
                format!(
                    "{key} is not a whole number from {} to {}; using {into}",
                    range.start(),
                    range.end()
                ),
            ),
        }
    }

    /// A time like `"5s"`, between `seconds`.
    fn duration(&mut self, key: &'static str, seconds: RangeInclusive<u64>, into: &mut Duration) {
        let Some(item) = self.get(key) else { return };
        let limits = Duration::from_secs(*seconds.start())..=Duration::from_secs(*seconds.end());
        match item
            .as_str()
            .and_then(parse_duration)
            .filter(|d| limits.contains(d))
        {
            Some(d) => *into = d,
            None => self.warn(
                item,
                format!(
                    "{key} is not a time like \"30s\" or \"2m\" from {} to {}; using {}",
                    show_duration(*limits.start()),
                    show_duration(*limits.end()),
                    show_duration(*into)
                ),
            ),
        }
    }

    /// A size like `"2MB"`, between `bytes`.
    fn size(&mut self, key: &'static str, bytes: RangeInclusive<u64>, into: &mut u64) {
        let Some(item) = self.get(key) else { return };
        match item
            .as_str()
            .and_then(parse_size)
            .filter(|n| bytes.contains(n))
        {
            Some(n) => *into = n,
            None => self.warn(
                item,
                format!(
                    "{key} is not a size like \"2MB\" from {} KB to {} MB; using {} KB",
                    bytes.start() / 1024,
                    bytes.end() / (1024 * 1024),
                    *into / 1024
                ),
            ),
        }
    }

    fn level(&mut self, key: &'static str, into: &mut Option<LogLevel>) {
        let Some(item) = self.get(key) else { return };
        match item.as_str().and_then(LogLevel::parse) {
            Some(level) => *into = Some(level),
            None => self.warn(item, format!("{key} {NOT_A_LEVEL}; using the default")),
        }
    }

    /// `[logging.categories]`: a level for each category named.
    fn categories(&mut self, into: &mut BTreeMap<String, LogLevel>) {
        let Some(item) = self.get("categories") else {
            return;
        };
        let Some(table) = item.as_table_like() else {
            self.warn(item, "categories is not a table; ignored".into());
            return;
        };
        for (category, item) in table.iter() {
            match item.as_str().and_then(LogLevel::parse) {
                Some(level) => {
                    into.insert(category.to_owned(), level);
                }
                None => self.warn(
                    item,
                    format!("categories: {category} {NOT_A_LEVEL}; using the default"),
                ),
            }
        }
    }

    /// A warning for every key in the table that nothing asked for.
    fn unknown(&mut self) {
        for (key, item) in self.table.iter() {
            if !self.asked.contains(&key) {
                self.warn(
                    item,
                    format!("{key} is not a setting Zenith knows; ignored"),
                );
            }
        }
    }
}

const NOT_A_LEVEL: &str = "is not off, error, warn, info, debug or trace";

/// `"500ms"`, `"5s"`, `"2m"` or `"1h"`.
fn parse_duration(text: &str) -> Option<Duration> {
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    let n: u64 = text[..digits].parse().ok()?;
    Some(match &text[digits..] {
        "ms" => Duration::from_millis(n),
        "s" => Duration::from_secs(n),
        "m" => Duration::from_secs(n.checked_mul(60)?),
        "h" => Duration::from_secs(n.checked_mul(3600)?),
        _ => return None,
    })
}

fn show_duration(d: Duration) -> String {
    let s = d.as_secs();
    match s {
        0 => format!("{}ms", d.as_millis()),
        s if s % 3600 == 0 => format!("{}h", s / 3600),
        s if s % 60 == 0 => format!("{}m", s / 60),
        s => format!("{s}s"),
    }
}

/// `"512KB"`, `"2MB"` or `"1GB"`, in bytes.
fn parse_size(text: &str) -> Option<u64> {
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    let n: u64 = text[..digits].parse().ok()?;
    let unit: u64 = match &text[digits..] {
        "KB" => 1024,
        "MB" => 1024 * 1024,
        "GB" => 1024 * 1024 * 1024,
        _ => return None,
    };
    n.checked_mul(unit)
}

/// A warning for every key of `table` that is not in `known`.
fn warn_unknown(
    table: &dyn TableLike,
    name: &str,
    known: &[&str],
    file: &str,
    text: &str,
    warnings: &mut Vec<String>,
) {
    for (key, item) in table.iter() {
        if !known.contains(&key) {
            warnings.push(format!(
                "{file}, line {}: [{name}] {key} is not a setting Zenith knows; ignored",
                line_of(text, item.span())
            ));
        }
    }
}

/// The table `name`, if the file has one. Something else under that name
/// is a warning, and the table's defaults.
fn section<'a>(
    doc: &'a Document<&str>,
    name: &str,
    file: &str,
    text: &str,
    warnings: &mut Vec<String>,
) -> Option<&'a dyn TableLike> {
    let item = doc.get(name)?;
    let table = item.as_table_like();
    if table.is_none() {
        warnings.push(format!(
            "{file}, line {}: {name} is not a table; using the defaults",
            line_of(text, item.span())
        ));
    }
    table
}

fn read_appearance(
    table: &dyn TableLike,
    file: &str,
    text: &str,
    warnings: &mut Vec<String>,
) -> (Appearance, Option<String>) {
    let mut warn = |item: &Item, message: String| {
        warnings.push(format!(
            "{file}, line {}: [appearance] {message}",
            line_of(text, item.span())
        ));
    };
    let mut appearance = Appearance::default();
    if let Some(item) = table.get("accent_mode") {
        match item.as_str() {
            Some("fixed") => appearance.accent_mode = AccentMode::Fixed,
            Some("windows") => appearance.accent_mode = AccentMode::Windows,
            Some("backdrop") => appearance.accent_mode = AccentMode::Backdrop,
            Some(mode @ ("gradient" | "palette")) => warn(
                item,
                format!("accent_mode = \"{mode}\" arrives with the skin format; using fixed"),
            ),
            _ => warn(
                item,
                "accent_mode is not fixed, windows or backdrop; using fixed".into(),
            ),
        }
    }
    if let Some(item) = table.get("accent") {
        match item.as_str().and_then(Rgb::parse) {
            Some(rgb) => appearance.accent = rgb,
            None => warn(
                item,
                "accent is not a colour like \"#00E5FF\"; using #00E5FF".into(),
            ),
        }
    }
    if let Some(item) = table.get("secondary_mode") {
        match item.as_str().and_then(SecondaryMode::parse) {
            Some(mode) => appearance.secondary_mode = mode,
            None => warn(
                item,
                "secondary_mode is not auto or custom; using auto".into(),
            ),
        }
    }
    if let Some(item) = table.get("widget_icons") {
        match item.as_str().and_then(WidgetIcons::parse) {
            Some(look) => appearance.widget_icons = look,
            None => warn(
                item,
                "widget_icons is not simple, detailed, shaded, neon, hologram, duotone, glass, metal or mono; using simple"
                    .into(),
            ),
        }
    }
    if let Some(item) = table.get(PANEL_SHAPE) {
        match item.as_str() {
            Some(DEFAULT) => {}
            name => match name.and_then(Shape::parse) {
                Some(shape) => appearance.panel_shape = Some(shape),
                None => warn(
                    item,
                    "panel_shape is not a shape a panel can have; using each skin's own".into(),
                ),
            },
        }
    }
    if let Some(item) = table.get(EDGE_FILLER) {
        match item.as_str().and_then(Filler::parse) {
            Some(filler) => appearance.edge_filler = filler,
            None => warn(
                item,
                "edge_filler is not a filler there is; drawing none".into(),
            ),
        }
    }
    if let Some(item) = table.get("harmony") {
        match item.as_str().and_then(Harmony::parse) {
            Some(harmony) => appearance.harmony = harmony,
            None => warn(
                item,
                "harmony is not nova, complementary, split, triadic or analogous; using nova"
                    .into(),
            ),
        }
    }
    if let Some(item) = table.get("secondary") {
        match item.as_str().and_then(Rgb::parse) {
            Some(rgb) => appearance.secondary = rgb,
            None => warn(
                item,
                "secondary is not a colour like \"#B44CFF\"; using #B44CFF".into(),
            ),
        }
    }
    if let Some(item) = table.get("theme") {
        match item.as_str() {
            Some("dark") => appearance.theme = AppTheme::Dark,
            Some("light") => appearance.theme = AppTheme::Light,
            Some("system") => appearance.theme = AppTheme::System,
            _ => warn(
                item,
                "theme is not dark, light or system; using dark".into(),
            ),
        }
    }
    if let Some(item) = table.get("text_mode") {
        match item.as_str().and_then(TextMode::parse) {
            Some(mode) => appearance.text_mode = mode,
            None => warn(item, "text_mode is not theme or custom; using theme".into()),
        }
    }
    if let Some(item) = table.get("text") {
        match item.as_str().and_then(Rgb::parse) {
            Some(rgb) => appearance.text = rgb,
            None => warn(
                item,
                "text is not a colour like \"#E6F1FF\"; using #E6F1FF".into(),
            ),
        }
    }
    if let Some(item) = table.get("label_mode") {
        match item.as_str().and_then(LabelMode::parse) {
            Some(mode) => appearance.label_mode = mode,
            None => warn(
                item,
                "label_mode is not auto, theme or custom; using auto".into(),
            ),
        }
    }
    if let Some(item) = table.get("label") {
        match item.as_str().and_then(Rgb::parse) {
            Some(rgb) => appearance.label = rgb,
            None => warn(
                item,
                "label is not a colour like \"#7A8BA8\"; using #7A8BA8".into(),
            ),
        }
    }
    if let Some(item) = table.get("animations") {
        match item.as_bool() {
            Some(on) => appearance.animations = on,
            None => warn(item, "animations is not true or false; using true".into()),
        }
    }
    for (key, part) in [
        ("animate_meters", &mut appearance.motion.meters),
        ("animate_appear", &mut appearance.motion.appear),
        ("animate_effects", &mut appearance.motion.effects),
        ("animate_shapes", &mut appearance.motion.shapes),
        ("animate_code", &mut appearance.motion.code),
        ("entrance_in_turn", &mut appearance.motion.in_turn),
    ] {
        if let Some(item) = table.get(key) {
            match item.as_bool() {
                Some(on) => *part = on,
                None => warn(item, format!("{key} is not true or false; using true")),
            }
        }
    }
    if let Some(item) = table.get("entrance") {
        match item.as_str().and_then(Entrance::parse) {
            Some(entrance) => appearance.motion.entrance = entrance,
            None => warn(
                item,
                format!(
                    "entrance is not one Zenith has; using {}",
                    Entrance::default().as_str()
                ),
            ),
        }
    }
    if let Some(item) = table.get("entrance_easing") {
        match item.as_str().and_then(Easing::parse) {
            Some(easing) => appearance.motion.easing = easing,
            None => warn(
                item,
                format!(
                    "entrance_easing is not one Zenith has; using {}",
                    Easing::default().as_str()
                ),
            ),
        }
    }
    if let Some(item) = table.get("background") {
        match item.as_str().and_then(Background::parse) {
            Some(background) => appearance.background = background,
            None => warn(
                item,
                "background is not solid, transparent, image, acrylic or mica; using solid".into(),
            ),
        }
    }
    if let Some(item) = table.get("opacity") {
        match item
            .as_integer()
            .and_then(|n| u8::try_from(n).ok())
            .filter(|n| OPACITY.contains(n))
        {
            Some(n) => appearance.opacity = n,
            None => warn(
                item,
                "opacity is not a percentage from 10 to 100; using 100".into(),
            ),
        }
    }
    if let Some(item) = table.get("backdrop") {
        match item.as_str().and_then(Backdrop::parse) {
            Some(backdrop) => appearance.backdrop = backdrop,
            None => warn(
                item,
                "backdrop is not windows or picture; using windows".into(),
            ),
        }
    }
    if let Some(item) = table.get("backdrop_behind_icons") {
        match item.as_bool() {
            Some(behind) => appearance.backdrop_behind_icons = behind,
            None => warn(
                item,
                "backdrop_behind_icons is not true or false; using false".into(),
            ),
        }
    }
    if let Some(item) = table.get("backdrop_area") {
        match item.as_str().and_then(BackdropArea::parse) {
            Some(area) => appearance.backdrop_area = area,
            None => warn(
                item,
                "backdrop_area is not work or screen; using work".into(),
            ),
        }
    }
    let mut backdrop_picture = None;
    if let Some(item) = table.get("backdrop_picture") {
        match item.as_str().filter(|path| is_backdrop_picture(path)) {
            Some(path) => backdrop_picture = Some(path.to_owned()),
            None => warn(
                item,
                format!("backdrop_picture is not a file in {WALLPAPERS}/; ignored"),
            ),
        }
    }
    warn_unknown(
        table,
        "appearance",
        &[
            "accent_mode",
            "accent",
            "secondary_mode",
            "harmony",
            "secondary",
            "text_mode",
            "text",
            "label_mode",
            "label",
            "widget_icons",
            PANEL_SHAPE,
            EDGE_FILLER,
            "theme",
            "animations",
            "animate_meters",
            "animate_appear",
            "animate_effects",
            "animate_shapes",
            "animate_code",
            "entrance",
            "entrance_easing",
            "entrance_in_turn",
            "background",
            "opacity",
            "backdrop",
            "backdrop_behind_icons",
            "backdrop_area",
            "backdrop_picture",
        ],
        file,
        text,
        warnings,
    );
    (appearance, backdrop_picture)
}

fn read_fonts(
    table: &dyn TableLike,
    file: &str,
    text: &str,
    warnings: &mut Vec<String>,
) -> UserFonts {
    let mut warn = |item: &Item, message: String| {
        warnings.push(format!(
            "{file}, line {}: [fonts] {message}",
            line_of(text, item.span())
        ));
    };
    let mut fonts = UserFonts::default();
    for role in Role::ALL {
        let key = role.as_str();
        let Some(item) = table.get(key) else { continue };
        match item.as_str().and_then(FontId::parse) {
            // A skin's font belongs to that skin; there is no skin to look in here.
            Some(FontId::Skin(_)) => warn(
                item,
                format!("{key} names a skin's font, which only a skin can use; using default"),
            ),
            Some(id) => fonts.set(role, id),
            None => warn(
                item,
                format!(
                    "{key} is not default, bundled:<id> or system:<Family Name>; using default"
                ),
            ),
        }
    }
    if let Some(item) = table.get("emoji") {
        match item.as_str().and_then(EmojiStyle::parse) {
            Some(style) => fonts.emoji = style,
            None => warn(
                item,
                "emoji is not emoji:noto-color, emoji:twemoji or plain; using emoji:noto-color"
                    .into(),
            ),
        }
    }
    if let Some(item) = table.get("use_my_fonts_in_every_skin") {
        match item.as_bool() {
            Some(on) => fonts.use_my_fonts_in_every_skin = on,
            None => warn(
                item,
                "use_my_fonts_in_every_skin is not true or false; using false".into(),
            ),
        }
    }
    warn_unknown(
        table,
        "fonts",
        &[
            "settings",
            "widget_text",
            "widget_display",
            "widget_mono",
            "dock_labels",
            "emoji",
            "use_my_fonts_in_every_skin",
        ],
        file,
        text,
        warnings,
    );
    fonts
}

/// Writes `[appearance] theme` into `path` and leaves the rest of the file
/// as it was. A file that isn't TOML is left alone and reported.
pub fn save_theme(path: &Path, theme: AppTheme) -> Result<(), ConfigError> {
    save_value(path, "appearance", "theme", Value::from(theme.as_str()))
}

/// Writes the switch for everything that moves and those under it
/// into `[appearance]` in `path`, and leaves the rest of the file as it
/// was.
pub fn save_animations(path: &Path, all: bool, motion: Motion) -> Result<(), ConfigError> {
    save_values(
        path,
        "appearance",
        vec![
            ("animations", Value::from(all)),
            ("animate_meters", Value::from(motion.meters)),
            ("animate_appear", Value::from(motion.appear)),
            ("animate_effects", Value::from(motion.effects)),
            ("animate_shapes", Value::from(motion.shapes)),
            ("animate_code", Value::from(motion.code)),
            ("entrance", Value::from(motion.entrance.as_str())),
            ("entrance_easing", Value::from(motion.easing.as_str())),
            ("entrance_in_turn", Value::from(motion.in_turn)),
        ],
    )
}

/// Writes what the Appearance page sets in `[appearance]` — the accent mode
/// and colour, the secondary colour's mode, harmony and colour, the default
/// background and opacity, and the theme — into
/// `path`, and leaves the rest of the file (`animations`, comments, keys
/// this code doesn't know) as it was.
pub fn save_appearance(path: &Path, appearance: &Appearance) -> Result<(), ConfigError> {
    save_values(path, "appearance", appearance_values(appearance))
}

/// `[appearance]` as [`save_appearance`] writes it.
fn appearance_values(appearance: &Appearance) -> Vec<(&'static str, Value)> {
    vec![
        ("accent_mode", Value::from(appearance.accent_mode.as_str())),
        ("accent", Value::from(appearance.accent.hex())),
        (
            "secondary_mode",
            Value::from(appearance.secondary_mode.as_str()),
        ),
        ("harmony", Value::from(appearance.harmony.as_str())),
        ("secondary", Value::from(appearance.secondary.hex())),
        ("text_mode", Value::from(appearance.text_mode.as_str())),
        ("text", Value::from(appearance.text.hex())),
        ("label_mode", Value::from(appearance.label_mode.as_str())),
        ("label", Value::from(appearance.label.hex())),
        (
            "widget_icons",
            Value::from(appearance.widget_icons.as_str()),
        ),
        (
            PANEL_SHAPE,
            Value::from(appearance.panel_shape.map_or(DEFAULT, Shape::as_str)),
        ),
        (EDGE_FILLER, Value::from(appearance.edge_filler.as_str())),
        ("background", Value::from(appearance.background.as_str())),
        ("opacity", Value::from(i64::from(appearance.opacity))),
        ("theme", Value::from(appearance.theme.as_str())),
        ("backdrop", Value::from(appearance.backdrop.as_str())),
        (
            "backdrop_behind_icons",
            Value::from(appearance.backdrop_behind_icons),
        ),
        (
            "backdrop_area",
            Value::from(appearance.backdrop_area.as_str()),
        ),
    ]
}

/// Writes the skin's part of `[appearance]` (everything
/// [`save_appearance`] writes but the theme, which is the app's) into a
/// skin's [`LOOK_FILE`] at `path`, keeping the rest of the file.
pub fn save_look_appearance(path: &Path, appearance: &Appearance) -> Result<(), ConfigError> {
    let mut values = appearance_values(appearance);
    values.retain(|(key, _)| !APP_APPEARANCE.contains(key));
    save_values(path, "appearance", values)
}

/// The keys of `[appearance]` and of `[fonts]` that stay the app's when
/// the rest is a skin's.
const APP_APPEARANCE: [&str; 10] = [
    "theme",
    "animations",
    "animate_meters",
    "animate_appear",
    "animate_effects",
    "animate_shapes",
    "animate_code",
    "entrance",
    "entrance_easing",
    "entrance_in_turn",
];
const APP_FONTS: [&str; 2] = ["settings", "use_my_fonts_in_every_skin"];

/// Writes the skin's part of `[fonts]` — the widget and dock roles and
/// the emoji style — into a skin's [`LOOK_FILE`] at `path`.
pub fn save_look_fonts(path: &Path, fonts: &UserFonts) -> Result<(), ConfigError> {
    let mut values: Vec<(&str, Value)> = Role::ALL
        .into_iter()
        .filter(|role| *role != Role::Settings)
        .map(|role| (role.as_str(), Value::from(fonts.chosen(role).to_string())))
        .collect();
    values.push(("emoji", Value::from(fonts.emoji.as_str())));
    save_values(path, "fonts", values)
}

/// Writes the app's part of `[fonts]` — the Settings window's font and
/// whether the user's fonts win over a skin's — into `config.toml`.
pub fn save_app_fonts(path: &Path, fonts: &UserFonts) -> Result<(), ConfigError> {
    save_values(
        path,
        "fonts",
        vec![
            (
                Role::Settings.as_str(),
                Value::from(fonts.settings.to_string()),
            ),
            (
                "use_my_fonts_in_every_skin",
                Value::from(fonts.use_my_fonts_in_every_skin),
            ),
        ],
    )
}

/// Writes `[skin] current` into `config.toml`.
pub fn save_current_skin(path: &Path, id: &str) -> Result<(), ConfigError> {
    save_value(path, "skin", "current", Value::from(id))
}

/// Takes the skin's keys out of `[appearance]` and `[fonts]` in
/// `config.toml`, once they are in a skin's [`LOOK_FILE`], and leaves the
/// rest of the file as it was.
pub fn remove_look(path: &Path) -> Result<(), ConfigError> {
    let file = file_name(path);
    let Some(text) = read(path)? else {
        return Ok(());
    };
    let mut doc: DocumentMut = text.parse().map_err(|e| malformed(&file, &text, &e))?;
    for (section, kept) in [
        ("appearance", &APP_APPEARANCE[..]),
        ("fonts", &APP_FONTS[..]),
    ] {
        let Some(table) = doc.get_mut(section).and_then(Item::as_table_like_mut) else {
            continue;
        };
        let gone: Vec<String> = table
            .iter()
            .map(|(key, _)| key.to_owned())
            .filter(|key| !kept.contains(&key.as_str()))
            .collect();
        for key in gone {
            table.remove(&key);
        }
    }
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, doc.to_string())
        .and_then(|()| std::fs::rename(&tmp, path))
        .map_err(|source| ConfigError::Write { file, source })
}

impl Loaded {
    /// These settings with the look of a skin: its colours, backgrounds,
    /// backdrop, widget fonts and emoji style, in place of whatever was
    /// here. The app's own stay: the theme, the animation switch, the
    /// Settings font and the rest of the file
    /// (docs/specs/skins-hold-the-look.md §4.1).
    #[must_use]
    pub fn with_look(
        mut self,
        appearance: &Appearance,
        backdrop_picture: Option<&str>,
        fonts: &UserFonts,
    ) -> Self {
        let (theme, animations) = (self.appearance.theme, self.appearance.animations);
        let motion = self.appearance.motion;
        self.appearance = Appearance {
            theme,
            animations,
            motion,
            ..*appearance
        };
        self.backdrop_picture = backdrop_picture.map(str::to_owned);
        self.fonts = UserFonts {
            settings: std::mem::take(&mut self.fonts.settings),
            use_my_fonts_in_every_skin: self.fonts.use_my_fonts_in_every_skin,
            ..fonts.clone()
        };
        self
    }

    /// Whether this holds anything of a skin's look that is not the
    /// default.
    pub fn has_look(&self) -> bool {
        let look = Self::default().with_look(
            &self.appearance,
            self.backdrop_picture.as_deref(),
            &self.fonts,
        );
        look != Self::default()
    }
}

/// Writes `[fonts]` — the font of each role, the emoji style and whether the
/// user's fonts win over a skin's — into `path`, and leaves the rest of the
/// file as it was.
pub fn save_fonts(path: &Path, fonts: &UserFonts) -> Result<(), ConfigError> {
    let mut values: Vec<(&str, Value)> = Role::ALL
        .into_iter()
        .map(|role| (role.as_str(), Value::from(fonts.chosen(role).to_string())))
        .collect();
    values.push(("emoji", Value::from(fonts.emoji.as_str())));
    values.push((
        "use_my_fonts_in_every_skin",
        Value::from(fonts.use_my_fonts_in_every_skin),
    ));
    save_values(path, "fonts", values)
}

/// Writes `[appearance] backdrop_picture` (a path in [`WALLPAPERS`],
/// relative to the data folder) into `path` and leaves the rest of the file
/// as it was.
pub fn save_backdrop_picture(path: &Path, picture: &str) -> Result<(), ConfigError> {
    save_value(path, "appearance", "backdrop_picture", Value::from(picture))
}

/// Writes `[startup] start_with_windows` into `path` and leaves the rest of
/// the file as it was. A file that isn't TOML is left alone and reported.
pub fn save_start_with_windows(path: &Path, on: bool) -> Result<(), ConfigError> {
    save_value(path, "startup", "start_with_windows", Value::from(on))
}

/// Writes `[startup]` as the Startup & Recovery page left it — the start
/// delay, Restore Last Session and Show Cached Values — into `path`, and
/// leaves the rest of the file as it was. `start_with_windows` is not
/// written here: it follows the `Run` value
/// ([`save_start_with_windows`]).
pub fn save_startup(path: &Path, startup: &Startup) -> Result<(), ConfigError> {
    save_values(
        path,
        "startup",
        vec![
            (
                "start_delay",
                Value::from(duration_text(startup.start_delay)),
            ),
            ("restore_session", Value::from(startup.restore_session)),
            (
                "show_cached_values",
                Value::from(startup.show_cached_values),
            ),
        ],
    )
}

/// Writes `[privacy]` as the Data & Privacy page left it into `path`, and
/// leaves the rest of the file as it was. No place set takes
/// `manual_location` out of the file.
pub fn save_privacy(path: &Path, privacy: &Privacy) -> Result<(), ConfigError> {
    let mut off = toml_edit::Array::new();
    off.extend(privacy.off.iter().map(String::as_str));
    let mut values = vec![
        ("allow_network", Value::from(privacy.allow_network)),
        ("public_ip", Value::from(privacy.public_ip)),
        ("location", Value::from(privacy.location.as_str())),
        ("off", Value::Array(off)),
        ("weather_units", Value::from(privacy.weather_units.as_str())),
    ];
    if let Some(place) = &privacy.manual_location {
        let mut table = toml_edit::InlineTable::new();
        table.insert("name", Value::from(place.name.as_str()));
        table.insert("lat", Value::from(place.lat));
        table.insert("lon", Value::from(place.lon));
        values.push(("manual_location", Value::InlineTable(table)));
    }
    save_values(path, "privacy", values)?;
    if privacy.manual_location.is_none() {
        remove_value(path, "privacy", "manual_location")?;
    }
    Ok(())
}

/// Writes `[update]` as the Updates page left it, and leaves the rest of
/// the file as it was.
pub fn save_update(path: &Path, update: Update) -> Result<(), ConfigError> {
    let values = vec![
        ("check", Value::from(update.check.as_str())),
        ("channel", Value::from(update.channel.as_str())),
    ];
    save_values(path, "update", values)
}

/// Writes `[recovery]` as the Startup & Recovery page left it — Auto-Restart,
/// the restarts before giving up and the hang timeout — into `path`, and
/// leaves the rest of the file as it was.
pub fn save_recovery(path: &Path, recovery: &Recovery) -> Result<(), ConfigError> {
    save_values(
        path,
        "recovery",
        vec![
            ("auto_restart", Value::from(recovery.auto_restart)),
            (
                "max_restarts",
                Value::from(i64::from(recovery.max_restarts)),
            ),
            (
                "hang_timeout",
                Value::from(duration_text(recovery.hang_timeout)),
            ),
        ],
    )
}

/// A time as `config.toml` holds it and [`parse_duration`] reads it back:
/// whole seconds as `"30s"`, anything finer as `"500ms"`.
fn duration_text(d: Duration) -> String {
    if d.subsec_millis() == 0 {
        format!("{}s", d.as_secs())
    } else {
        format!("{}ms", d.as_millis())
    }
}

/// Writes `[logging.categories] <category> = "<level>"` into `path` and
/// leaves the rest of the file as it was.
pub fn save_log_level(path: &Path, category: &str, level: LogLevel) -> Result<(), ConfigError> {
    let file = file_name(path);
    let text = read(path)?.unwrap_or_default();
    let mut doc: DocumentMut = text.parse().map_err(|e| malformed(&file, &text, &e))?;
    let not_a_table = |what: &str| ConfigError::Malformed {
        file: file.clone(),
        line: 1,
        message: format!("{what} is not a table"),
    };
    let logging = doc
        .entry("logging")
        .or_insert_with(|| Item::Table(Table::new()))
        .as_table_like_mut()
        .ok_or_else(|| not_a_table("logging"))?;
    let categories = logging
        .entry("categories")
        .or_insert_with(|| Item::Table(Table::new()))
        .as_table_like_mut()
        .ok_or_else(|| not_a_table("logging.categories"))?;
    set_value(categories, category, Value::from(level.as_str()));
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, doc.to_string())
        .and_then(|()| std::fs::rename(&tmp, path))
        .map_err(|source| ConfigError::Write { file, source })
}

/// Sets `[section] key` in `path` to `new`, keeping everything else.
fn save_value(path: &Path, section: &str, key: &str, new: Value) -> Result<(), ConfigError> {
    save_values(path, section, vec![(key, new)])
}

/// Sets each `[section] key` in `path` to its value in one write, keeping
/// everything else.
fn save_values(path: &Path, section: &str, values: Vec<(&str, Value)>) -> Result<(), ConfigError> {
    let file = file_name(path);
    let text = read(path)?.unwrap_or_default();
    let mut doc: DocumentMut = text.parse().map_err(|e| malformed(&file, &text, &e))?;
    let item = doc
        .entry(section)
        .or_insert_with(|| Item::Table(Table::new()));
    let Some(table) = item.as_table_like_mut() else {
        return Err(ConfigError::Malformed {
            file,
            line: 1,
            message: format!("{section} is not a table"),
        });
    };
    for (key, new) in values {
        set_value(table, key, new);
    }
    // Written beside the file and renamed over it, so a crash mid-write
    // leaves the old file whole.
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, doc.to_string())
        .and_then(|()| std::fs::rename(&tmp, path))
        .map_err(|source| ConfigError::Write { file, source })
}

/// Takes `[section] key` out of `path`, if it is there.
fn remove_value(path: &Path, section: &str, key: &str) -> Result<(), ConfigError> {
    let file = file_name(path);
    let Some(text) = read(path)? else {
        return Ok(());
    };
    let mut doc: DocumentMut = text.parse().map_err(|e| malformed(&file, &text, &e))?;
    let had = doc
        .get_mut(section)
        .and_then(Item::as_table_like_mut)
        .is_some_and(|table| table.remove(key).is_some());
    if !had {
        return Ok(());
    }
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, doc.to_string())
        .and_then(|()| std::fs::rename(&tmp, path))
        .map_err(|source| ConfigError::Write { file, source })
}

/// Sets `key` to `new`, keeping a comment that follows the old value.
fn set_value(table: &mut dyn TableLike, key: &str, new: Value) {
    match table.get_mut(key).and_then(Item::as_value_mut) {
        Some(old) => {
            let decor = old.decor().clone();
            *old = new;
            *old.decor_mut() = decor;
        }
        None => {
            table.insert(key, Item::Value(new));
        }
    }
}

/// The file's text, or `None` if there is no file.
pub(crate) fn read(path: &Path) -> Result<Option<String>, ConfigError> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(ConfigError::Read {
            file: file_name(path),
            source,
        }),
    }
}

/// The name only: the folder is the user's path, which messages and logs
/// don't need.
pub(crate) fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| CONFIG_FILE.into())
}

pub(crate) fn malformed(file: &str, text: &str, e: &toml_edit::TomlError) -> ConfigError {
    ConfigError::Malformed {
        file: file.into(),
        line: line_of(text, e.span()),
        message: e.message().into(),
    }
}

/// The 1-based line `span` starts on.
pub fn line_of(text: &str, span: Option<std::ops::Range<usize>>) -> usize {
    let start = span.map_or(0, |s| s.start).min(text.len());
    text.as_bytes()[..start]
        .iter()
        .filter(|&&b| b == b'\n')
        .count()
        + 1
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_look_is_the_skins_and_the_rest_stays_the_apps() {
        let dir = std::env::temp_dir().join(format!("zenith-look-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (file, look_file) = (dir.join(CONFIG_FILE), dir.join(LOOK_FILE));
        std::fs::write(
            &file,
            "# mine\n[appearance]\ntheme = \"light\"\nopacity = 60\naccent = \"#112233\"\n\n[fonts]\nsettings = \"bundled:orbitron\"\nwidget_text = \"bundled:fira-code-nf\"\nemoji = \"emoji:twemoji\"\n\n[startup]\nrestore_session = false\n",
        )
        .unwrap();
        let before = load(&file).unwrap();
        assert!(before.has_look());
        assert!(!Loaded::default().has_look());
        // The look goes to the skin's file, without the app's keys.
        save_look_appearance(&look_file, &before.appearance).unwrap();
        save_look_fonts(&look_file, &before.fonts).unwrap();
        let written = std::fs::read_to_string(&look_file).unwrap();
        assert!(!written.contains("\ntheme ="), "{written}");
        assert!(!written.contains("settings"), "{written}");
        assert!(!written.contains("use_my_fonts"), "{written}");
        // And leaves config.toml, which keeps the app's and its comment.
        remove_look(&file).unwrap();
        save_current_skin(&file, "mine").unwrap();
        let left = std::fs::read_to_string(&file).unwrap();
        assert!(left.starts_with("# mine"), "{left}");
        assert!(
            !left.contains("opacity") && !left.contains("widget_text"),
            "{left}"
        );
        let app = load(&file).unwrap();
        assert!(app.warnings.is_empty(), "{:?}", app.warnings);
        assert!(!app.has_look());
        assert_eq!(app.skin.as_deref(), Some("mine"));
        assert_eq!(app.appearance.theme, before.appearance.theme);
        assert_eq!(app.fonts.settings, before.fonts.settings);
        assert!(!app.startup.restore_session);
        // Together they are what the one file was.
        let look = load(&look_file).unwrap();
        assert!(look.warnings.is_empty(), "{:?}", look.warnings);
        let both = app.with_look(
            &look.appearance,
            look.backdrop_picture.as_deref(),
            &look.fonts,
        );
        assert_eq!(both.appearance, before.appearance);
        assert_eq!(both.fonts, before.fonts);
        // A skin's file cannot set what is the app's.
        std::fs::write(&look_file, "[appearance]\ntheme = \"dark\"\nopacity = 40\n").unwrap();
        let look = load(&look_file).unwrap();
        let both = load(&file)
            .unwrap()
            .with_look(&look.appearance, None, &look.fonts);
        assert_eq!(both.appearance.theme, before.appearance.theme);
        assert_eq!(both.appearance.opacity, 40);
        let _ = std::fs::remove_dir_all(dir);
    }

    use super::*;
    use std::fs;
    use std::path::PathBuf;

    const SCRATCH: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/test-scratch");

    /// A fresh scratch folder for one test, and the config file's path in it.
    fn scratch(name: &str) -> (PathBuf, PathBuf) {
        let dir = std::path::absolute(Path::new(SCRATCH))
            .unwrap()
            .join(format!("config-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join(CONFIG_FILE);
        (dir, file)
    }

    fn load_text(name: &str, text: &str) -> Result<Loaded, ConfigError> {
        let (dir, file) = scratch(name);
        fs::write(&file, text).unwrap();
        let loaded = load(&file);
        fs::remove_dir_all(&dir).unwrap();
        loaded
    }

    #[test]
    fn a_missing_file_is_the_defaults() {
        let (dir, file) = scratch("missing");
        let loaded = load(&file).unwrap();
        assert_eq!(
            loaded.appearance,
            Appearance {
                accent_mode: AccentMode::Fixed,
                accent: Rgb(0x00, 0xE5, 0xFF),
                secondary_mode: SecondaryMode::Auto,
                harmony: Harmony::Nova,
                secondary: Rgb(0xB4, 0x4C, 0xFF),
                text_mode: TextMode::Theme,
                text: Rgb(0xE6, 0xF1, 0xFF),
                label_mode: LabelMode::Auto,
                label: Rgb(0x7A, 0x8B, 0xA8),
                theme: AppTheme::Dark,
                animations: true,
                motion: Motion::default(),
                background: Background::Solid,
                opacity: 100,
                backdrop: Backdrop::Windows,
                backdrop_behind_icons: false,
                backdrop_area: BackdropArea::Work,
                widget_icons: WidgetIcons::Simple,
                panel_shape: None,
                edge_filler: Filler::None,
                found: None,
            }
        );
        assert_eq!(loaded.backdrop_picture, None);
        assert!(loaded.warnings.is_empty());
        // Reading never creates the file.
        assert!(!file.exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn snap_startup_recovery_and_logging_are_read() {
        let loaded = load_text(
            "tables",
            r#"
[snap]
grid = false
grid_size = 16
edges = false
edge_gap = 0
widgets = false
widget_gap = 4
threshold = 12

[startup]
start_with_windows = true
start_delay = "500ms"
restore_session = false
show_cached_values = false

[recovery]
auto_restart = false
max_restarts = 5
crash_window = "5m"
hang_timeout = "45s"
write_minidump = true

[logging]
level = "debug"
max_file = "512KB"
keep_files = 3
keep_days = 7
redact = false

[logging.categories]
animation = "off"
perf = "trace"

[privacy]
allow_network = false
public_ip = true
location = "ip"
manual_location = { name = "Kuala Lumpur", lat = 3.139, lon = 101.687 }
off = ["places"]

[behaviour]
pause_fullscreen = true
"#,
        )
        .unwrap();
        assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
        assert_eq!(
            loaded.snap,
            SnapSettings {
                grid: false,
                grid_size: 16,
                edges: false,
                edge_gap: 0,
                widgets: false,
                widget_gap: 4,
                threshold: 12,
            }
        );
        assert_eq!(
            loaded.startup,
            Startup {
                start_with_windows: true,
                start_delay: Duration::from_millis(500),
                restore_session: false,
                show_cached_values: false,
            }
        );
        assert_eq!(
            loaded.recovery,
            Recovery {
                auto_restart: false,
                max_restarts: 5,
                crash_window: Duration::from_secs(300),
                hang_timeout: Duration::from_secs(45),
                write_minidump: true,
            }
        );
        assert_eq!(
            loaded.logging,
            Logging {
                level: Some(LogLevel::Debug),
                max_file: 512 * 1024,
                keep_files: 3,
                keep_days: 7,
                redact: false,
                categories: BTreeMap::from([
                    ("animation".to_owned(), LogLevel::Off),
                    ("perf".to_owned(), LogLevel::Trace),
                ]),
            }
        );
        assert!(!loaded.privacy.allow_network);
        assert!(loaded.privacy.public_ip);
        assert_eq!(loaded.privacy.location, LocationSource::Ip);
        assert_eq!(
            loaded.privacy.manual_location,
            Place::new("Kuala Lumpur", 3.139, 101.687)
        );
        assert_eq!(loaded.privacy.off, ["places"]);
        // A key of `[privacy]` that is not read yet is no mistake.
        assert!(
            !loaded.warnings.iter().any(|w| w.contains("public_ip")),
            "{:?}",
            loaded.warnings
        );
        assert!(Loaded::default().privacy.allow_network);
    }

    #[test]
    fn a_value_that_cannot_be_used_keeps_its_default_and_names_its_line() {
        let loaded = load_text(
            "bad-tables",
            "[snap]\ngrid_size = 0\ngrid = \"yes\"\n[recovery]\nhang_timeout = \"1s\"\ncrash_window = 120\n[logging]\nlevel = \"loud\"\nmax_file = \"2 MB\"\n[logging.categories]\nperf = 3\n",
        )
        .unwrap();
        assert_eq!(loaded.snap, SnapSettings::default());
        assert_eq!(loaded.recovery, Recovery::default());
        assert_eq!(loaded.logging, Logging::default());
        assert_eq!(
            loaded.warnings,
            [
                "config.toml, line 3: [snap] grid is not true or false; using true",
                "config.toml, line 2: [snap] grid_size is not a whole number from 1 to 256; using 8",
                "config.toml, line 6: [recovery] crash_window is not a time like \"30s\" or \"2m\" from 10s to 1h; using 2m",
                "config.toml, line 5: [recovery] hang_timeout is not a time like \"30s\" or \"2m\" from 5s to 10m; using 30s",
                "config.toml, line 8: [logging] level is not off, error, warn, info, debug or trace; using the default",
                "config.toml, line 9: [logging] max_file is not a size like \"2MB\" from 64 KB to 100 MB; using 2048 KB",
                "config.toml, line 11: [logging] categories: perf is not off, error, warn, info, debug or trace; using the default",
            ]
        );
    }

    #[test]
    fn update_is_read_saved_and_a_wrong_word_keeps_the_default() {
        assert_eq!(
            Update::default(),
            Update {
                check: UpdateCheck::Weekly,
                channel: UpdateChannel::Stable
            }
        );
        let loaded = load_text(
            "update",
            "[update]\ncheck = \"daily\"\nchannel = \"beta\"\n",
        )
        .unwrap();
        let wanted = Update {
            check: UpdateCheck::Daily,
            channel: UpdateChannel::Beta,
        };
        assert_eq!((loaded.update, loaded.warnings.len()), (wanted, 0));
        let loaded =
            load_text("update-bad", "[update]\ncheck = \"hourly\"\nchannel = 3\n").unwrap();
        assert_eq!(loaded.update, Update::default());
        assert_eq!(loaded.warnings.len(), 2, "{:?}", loaded.warnings);
        assert!(loaded.warnings[0].contains("line 2: [update] check is not never"));

        let (dir, file) = scratch("update-save");
        std::fs::write(&file, "# mine\n[startup]\nstart_with_windows = true\n").unwrap();
        save_update(&file, wanted).unwrap();
        let loaded = load(&file).unwrap();
        assert_eq!(loaded.update, wanted);
        assert!(loaded.startup.start_with_windows);
        assert!(
            std::fs::read_to_string(&file)
                .unwrap()
                .starts_with("# mine\n")
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_key_or_a_table_zenith_does_not_know_is_a_warning() {
        let loaded = load_text(
            "unknown",
            "colour = \"red\"\n[appearance]\naccent_colour = \"#112233\"\n[fonts]\nheadings = \"default\"\n[snap]\nmagnet = true\n[startup]\nfast = true\n[recovery]\nretries = 2\n[logging]\nverbose = true\n[plugins]\nx = 1\n",
        )
        .unwrap();
        // Nothing known was touched.
        assert_eq!(loaded.appearance, Appearance::default());
        assert_eq!(loaded.snap, SnapSettings::default());
        assert_eq!(
            loaded.warnings,
            [
                "config.toml, line 3: [appearance] accent_colour is not a setting Zenith knows; ignored",
                "config.toml, line 5: [fonts] headings is not a setting Zenith knows; ignored",
                "config.toml, line 7: [snap] magnet is not a setting Zenith knows; ignored",
                "config.toml, line 9: [startup] fast is not a setting Zenith knows; ignored",
                "config.toml, line 11: [recovery] retries is not a setting Zenith knows; ignored",
                "config.toml, line 13: [logging] verbose is not a setting Zenith knows; ignored",
                "config.toml, line 1: colour is not something Zenith reads; ignored",
                "config.toml, line 14: plugins is not something Zenith reads; ignored",
            ]
        );
    }

    #[test]
    fn times_and_sizes_are_read_in_their_units() {
        assert_eq!(parse_duration("500ms"), Some(Duration::from_millis(500)));
        assert_eq!(parse_duration("5s"), Some(Duration::from_secs(5)));
        assert_eq!(parse_duration("2m"), Some(Duration::from_secs(120)));
        assert_eq!(parse_duration("1h"), Some(Duration::from_secs(3600)));
        for bad in ["", "s", "5", "5 s", "-5s", "5sec", "1.5s"] {
            assert_eq!(parse_duration(bad), None, "{bad}");
        }
        assert_eq!(parse_size("2MB"), Some(2 * 1024 * 1024));
        assert_eq!(parse_size("64KB"), Some(64 * 1024));
        for bad in ["2", "2mb", "2 MB", "MB"] {
            assert_eq!(parse_size(bad), None, "{bad}");
        }
        for (d, text) in [
            (500, "500ms"),
            (5_000, "5s"),
            (120_000, "2m"),
            (3_600_000, "1h"),
        ] {
            assert_eq!(show_duration(Duration::from_millis(d)), text);
        }
    }

    #[test]
    fn appearance_is_read() {
        let loaded = load_text(
            "read",
            "[appearance]\naccent_mode = \"windows\"\naccent = \"#ffb020\"\nsecondary_mode = \"custom\"\nharmony = \"split\"\nsecondary = \"#2ef2a0\"\ntext_mode = \"custom\"\ntext = \"#ffe9c2\"\nlabel_mode = \"custom\"\nlabel = \"#9c8a6b\"\nwidget_icons = \"glass\"\npanel_shape = \"leaf\"\nedge_filler = \"wire-cubes\"\ntheme = \"system\"\nanimations = false\nbackground = \"mica\"\nopacity = 80\nbackdrop = \"picture\"\nbackdrop_behind_icons = true\nbackdrop_area = \"screen\"\nbackdrop_picture = \"wallpapers/dunes.jpg\"\n",
        )
        .unwrap();
        assert_eq!(
            loaded.appearance,
            Appearance {
                accent_mode: AccentMode::Windows,
                accent: Rgb(0xFF, 0xB0, 0x20),
                secondary_mode: SecondaryMode::Custom,
                harmony: Harmony::Split,
                secondary: Rgb(0x2E, 0xF2, 0xA0),
                text_mode: TextMode::Custom,
                text: Rgb(0xFF, 0xE9, 0xC2),
                label_mode: LabelMode::Custom,
                label: Rgb(0x9C, 0x8A, 0x6B),
                widget_icons: WidgetIcons::Glass,
                panel_shape: Some(Shape::Leaf),
                edge_filler: Filler::WireCubes,
                theme: AppTheme::System,
                animations: false,
                motion: Motion::default(),
                background: Background::Mica,
                opacity: 80,
                backdrop: Backdrop::Picture,
                backdrop_behind_icons: true,
                backdrop_area: BackdropArea::Screen,
                found: None,
            }
        );
        assert_eq!(
            loaded.backdrop_picture.as_deref(),
            Some("wallpapers/dunes.jpg")
        );
        assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    }

    #[test]
    fn a_value_that_cannot_be_used_is_its_default_and_a_warning_with_its_line() {
        let loaded = load_text(
            "bad-values",
            "# mine\n[appearance]\naccent_mode = \"gradient\"\naccent = \"cyan\"\ntheme = 3\nanimations = \"no\"\nbackground = \"glass\"\nopacity = 5\n",
        )
        .unwrap();
        assert_eq!(loaded.appearance, Appearance::default());
        assert_eq!(loaded.warnings.len(), 6, "{:?}", loaded.warnings);
        assert!(loaded.warnings[4].starts_with("config.toml, line 7: [appearance] background"));
        assert!(loaded.warnings[5].starts_with("config.toml, line 8: [appearance] opacity"));
        assert!(loaded.warnings[0].starts_with("config.toml, line 3: [appearance] accent_mode"));
        assert!(loaded.warnings[1].starts_with("config.toml, line 4: [appearance] accent"));
        assert!(loaded.warnings[2].starts_with("config.toml, line 5: [appearance] theme"));
        assert!(loaded.warnings[3].starts_with("config.toml, line 6: [appearance] animations"));
    }

    #[test]
    fn fonts_are_read() {
        let loaded = load_text(
            "fonts",
            "[fonts]\nwidget_text = \"system:Segoe UI\"\nwidget_display = \"bundled:fira-code-nf\"\nwidget_mono = \"default\"\nemoji = \"emoji:twemoji\"\nuse_my_fonts_in_every_skin = true\n",
        )
        .unwrap();
        assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
        assert_eq!(
            loaded.fonts,
            UserFonts {
                widget_text: FontId::System("Segoe UI".into()),
                widget_display: FontId::Bundled(crate::fonts::Bundled::FiraCodeNf),
                emoji: EmojiStyle::Twemoji,
                use_my_fonts_in_every_skin: true,
                ..UserFonts::default()
            }
        );
        // The other table is untouched by this one.
        assert_eq!(loaded.appearance, Appearance::default());
    }

    #[test]
    fn a_font_that_cannot_be_used_is_default_and_a_warning_with_its_line() {
        let loaded = load_text(
            "bad-fonts",
            "[fonts]\nwidget_text = \"Segoe UI\"\nwidget_mono = \"skin:fonts/a.ttf\"\nemoji = \"bundled:orbitron\"\nuse_my_fonts_in_every_skin = \"yes\"\n",
        )
        .unwrap();
        assert_eq!(loaded.fonts, UserFonts::default());
        assert_eq!(loaded.warnings.len(), 4, "{:?}", loaded.warnings);
        assert!(loaded.warnings[0].starts_with("config.toml, line 2: [fonts] widget_text"));
        assert!(loaded.warnings[1].starts_with("config.toml, line 3: [fonts] widget_mono"));
        assert!(loaded.warnings[2].starts_with("config.toml, line 4: [fonts] emoji"));
        assert!(loaded.warnings[3].starts_with("config.toml, line 5: [fonts] use_my_fonts"));
    }

    #[test]
    fn a_table_that_is_not_a_table_is_its_defaults_and_a_warning() {
        let loaded = load_text("not-a-table", "fonts = 3\nappearance = \"dark\"\n").unwrap();
        assert_eq!(loaded.fonts, UserFonts::default());
        assert_eq!(loaded.appearance, Appearance::default());
        assert_eq!(loaded.warnings.len(), 2, "{:?}", loaded.warnings);
    }

    #[test]
    fn a_malformed_file_names_the_file_and_the_line() {
        let e = load_text("malformed", "[appearance]\ntheme = \"dark\"\naccent = \n").unwrap_err();
        let message = e.to_string();
        assert!(message.starts_with("config.toml, line 3: "), "{message}");
    }

    #[test]
    fn colours_are_six_hex_digits_after_a_hash() {
        assert_eq!(Rgb::parse("#00E5FF"), Some(Rgb(0, 0xE5, 0xFF)));
        assert_eq!(Rgb::parse("00E5FF"), None);
        assert_eq!(Rgb::parse("#0EF"), None);
        assert_eq!(Rgb::parse("#00E5FG"), None);
        assert_eq!(Rgb::parse("#+0E5FF"), None);
    }

    #[test]
    fn the_theme_is_saved_in_the_file_asked_for_and_read_back() {
        let (dir, file) = scratch("save-new");
        save_theme(&file, AppTheme::Light).unwrap();
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            "[appearance]\ntheme = \"light\"\n"
        );
        assert_eq!(load(&file).unwrap().appearance.theme, AppTheme::Light);
        // Nothing else was left in the folder.
        let names: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, [CONFIG_FILE]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_entrance_zenith_does_not_have_is_the_default_with_a_warning() {
        let (dir, file) = scratch("entrance");
        let text = "[appearance]\nentrance = \"explode\"\nentrance_easing = \"none\"\n";
        fs::write(&file, text).unwrap();
        let loaded = load(&file).unwrap();
        assert_eq!(loaded.appearance.motion, Motion::default());
        assert_eq!(
            loaded.warnings,
            [
                "config.toml, line 2: [appearance] entrance is not one Zenith has; using tv-horizontal",
                "config.toml, line 3: [appearance] entrance_easing is not one Zenith has; using braking",
            ]
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_animation_switches_are_saved_together_and_stay_the_apps() {
        let (dir, file) = scratch("save-motion");
        let before = "[appearance]\naccent = \"#B44CFF\"\nanimate_appear = \"yes\"\n";
        fs::write(&file, before).unwrap();
        let loaded = load(&file).unwrap();
        assert_eq!(loaded.appearance.motion, Motion::default());
        assert_eq!(
            loaded.warnings,
            ["config.toml, line 3: [appearance] animate_appear is not true or false; using true"]
        );
        let motion = Motion {
            meters: true,
            appear: false,
            effects: false,
            shapes: true,
            code: false,
            entrance: Entrance::Random,
            easing: Easing::Ticking,
            in_turn: false,
        };
        save_animations(&file, true, motion).unwrap();
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            "[appearance]\naccent = \"#B44CFF\"\nanimate_appear = false\nanimations = true\nanimate_meters = true\nanimate_effects = false\nanimate_shapes = true\nanimate_code = false\nentrance = \"random\"\nentrance_easing = \"ticking\"\nentrance_in_turn = false\n"
        );
        let loaded = load(&file).unwrap();
        assert_eq!(
            (loaded.appearance.animations, loaded.appearance.motion),
            (true, motion)
        );
        // A skin's look replaces neither, and none of them goes into one.
        let kept = loaded
            .clone()
            .with_look(&Appearance::default(), None, &UserFonts::default());
        assert_eq!(kept.appearance.motion, motion);
        for all in [false, true] {
            assert_eq!(Motion::from_bits(motion.bits(all)), (all, motion));
        }
        assert!(
            appearance_values(&loaded.appearance)
                .iter()
                .all(|(key, _)| !key.starts_with("animat") && !key.starts_with("entrance"))
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn saving_the_theme_keeps_the_rest_of_the_file() {
        let (dir, file) = scratch("save-keep");
        let before = "# my settings\n[snap]\ngrid = false\n\n[appearance]\naccent = \"#B44CFF\" # violet\ntheme = \"dark\"   # menus\n\n[future]\nkey = 1\n";
        fs::write(&file, before).unwrap();
        save_theme(&file, AppTheme::System).unwrap();
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            before.replace("theme = \"dark\"", "theme = \"system\"")
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_malformed_file_is_not_written_over() {
        let (dir, file) = scratch("save-malformed");
        let before = "[appearance\ntheme = \"dark\"\n";
        fs::write(&file, before).unwrap();
        let e = save_theme(&file, AppTheme::Light).unwrap_err();
        assert!(e.to_string().starts_with("config.toml, line 1: "), "{e}");
        assert_eq!(fs::read_to_string(&file).unwrap(), before);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn each_appearance_field_is_saved_keeping_the_rest_and_read_back() {
        let (dir, file) = scratch("save-appearance");
        let before = "# mine\n[appearance]\naccent = \"#00E5FF\" # cyan\nanimations = false\n\n[future]\nkey = 1\n";
        fs::write(&file, before).unwrap();
        let start = load(&file).unwrap().appearance;
        let changes: [fn(&mut Appearance); 18] = [
            |a| a.accent_mode = AccentMode::Windows,
            |a| a.accent = Rgb(0xB4, 0x4C, 0xFF),
            |a| a.secondary_mode = SecondaryMode::Custom,
            |a| a.harmony = Harmony::Triadic,
            |a| a.secondary = Rgb(0x2E, 0xF2, 0xA0),
            |a| a.text_mode = TextMode::Custom,
            |a| a.text = Rgb(0xFF, 0xE9, 0xC2),
            |a| a.label_mode = LabelMode::Theme,
            |a| a.label = Rgb(0x9C, 0x8A, 0x6B),
            |a| a.widget_icons = WidgetIcons::Neon,
            |a| a.panel_shape = Some(Shape::Hexagon),
            |a| a.edge_filler = Filler::Circuit,
            |a| a.background = Background::Mica,
            |a| a.opacity = 35,
            |a| a.theme = AppTheme::System,
            |a| a.backdrop = Backdrop::Picture,
            |a| a.backdrop_behind_icons = true,
            |a| a.backdrop_area = BackdropArea::Screen,
        ];
        let mut wanted = start;
        for change in changes {
            change(&mut wanted);
            save_appearance(&file, &wanted).unwrap();
            assert_eq!(load(&file).unwrap().appearance, wanted);
        }
        let text = fs::read_to_string(&file).unwrap();
        // The comment, the key it doesn't set and the other table stay.
        assert!(
            text.starts_with(
                "# mine\n[appearance]\naccent = \"#B44CFF\" # cyan\nanimations = false\n"
            ),
            "{text}"
        );
        assert!(text.contains("[future]\nkey = 1\n"), "{text}");
        assert!(!wanted.animations);
        save_backdrop_picture(&file, "wallpapers/dunes.jpg").unwrap();
        let loaded = load(&file).unwrap();
        assert_eq!(loaded.appearance, wanted);
        assert_eq!(
            loaded.backdrop_picture.as_deref(),
            Some("wallpapers/dunes.jpg")
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_backdrop_picture_outside_wallpapers_is_ignored_with_a_warning() {
        for path in ["wallpapers/dunes.jpg", "wallpapers\\dunes.jpg"] {
            assert!(is_backdrop_picture(path), "{path}");
        }
        for path in [
            "dunes.jpg",
            "wallpapers/",
            "wallpapers/../config.toml",
            "wallpapers/a/b.jpg",
            "C:/wallpapers/a.jpg",
            "wallpapers/C:a.jpg",
            "/wallpapers/a.jpg",
            "skins/a.jpg",
        ] {
            assert!(!is_backdrop_picture(path), "{path}");
        }
        let loaded = load_text(
            "bad-backdrop",
            "[appearance]\nbackdrop = \"slideshow\"\nbackdrop_picture = 'C:\\Users\\me\\a.jpg'\n",
        )
        .unwrap();
        assert_eq!(loaded.appearance.backdrop, Backdrop::Windows);
        assert_eq!(loaded.backdrop_picture, None);
        assert_eq!(loaded.warnings.len(), 2, "{:?}", loaded.warnings);
        assert!(
            loaded.warnings[1].contains("line 3"),
            "{:?}",
            loaded.warnings
        );
    }

    #[test]
    fn every_preset_and_a_grey_survive_hsv_and_back() {
        let greys = [Rgb(0, 0, 0), Rgb(128, 128, 128), Rgb(255, 255, 255)];
        for rgb in ACCENT_PRESETS.map(|(_, c)| c).into_iter().chain(greys) {
            assert_eq!(Rgb::from_hsv(rgb.to_hsv()), rgb);
        }
        assert_eq!(Rgb::from_hsv([0.0, 1.0, 1.0]), Rgb(255, 0, 0));
        assert_eq!(Rgb::from_hsv([1.0 / 3.0, 1.0, 1.0]), Rgb(0, 255, 0));
        // Hue 1 is hue 0, all the way round.
        assert_eq!(Rgb::from_hsv([1.0, 1.0, 1.0]), Rgb(255, 0, 0));
    }

    #[test]
    fn each_harmony_turns_the_hue_and_nova_gives_novas_own_pair() {
        // The default accent and the default harmony give Nova's violet.
        assert_eq!(Harmony::Nova.apply(NOVA_ACCENT), NOVA_SECONDARY);
        let red = Rgb(255, 0, 0);
        assert_eq!(Harmony::Complementary.apply(red), Rgb(0, 255, 255));
        assert_eq!(Harmony::Triadic.apply(red), Rgb(0, 255, 0));
        assert_eq!(Harmony::Split.apply(red), Rgb(0, 255, 128));
        assert_eq!(Harmony::Analogous.apply(red), Rgb(255, 128, 0));
        // A grey has no hue to turn: it stays a grey.
        let grey = Rgb(128, 128, 128);
        for harmony in Harmony::ALL {
            assert_eq!(harmony.apply(grey), grey, "{harmony:?}");
            assert_eq!(Harmony::parse(harmony.as_str()), Some(harmony));
        }
        assert_eq!(
            secondary(SecondaryMode::Custom, Harmony::Nova, red, NOVA_ACCENT),
            red
        );
        assert_eq!(
            secondary(SecondaryMode::Auto, Harmony::Complementary, red, red),
            Rgb(0, 255, 255)
        );
    }

    #[test]
    fn saved_fonts_are_read_back_and_the_rest_of_the_file_is_kept() {
        let (dir, path) = scratch("save-fonts");
        fs::write(
            &path,
            "# mine\n[appearance]\nopacity = 80\n\n[fonts]\nwidget_mono = \"bundled:fira-code-nf\" # kept\n",
        )
        .unwrap();
        let mut fonts = UserFonts::default();
        fonts.set(Role::Settings, FontId::System("Segoe UI".into()));
        fonts.set(Role::WidgetText, FontId::System("Georgia".into()));
        fonts.set(
            Role::WidgetDisplay,
            FontId::Bundled(crate::fonts::Bundled::Orbitron),
        );
        fonts.set(Role::DockLabels, FontId::System("Verdana".into()));
        fonts.emoji = EmojiStyle::Twemoji;
        fonts.use_my_fonts_in_every_skin = true;
        save_fonts(&path, &fonts).unwrap();
        // Written to the file asked for, with nothing left beside it.
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1, "only {CONFIG_FILE}");
        let loaded = load(&path).unwrap();
        assert_eq!(loaded.warnings, Vec::<String>::new());
        assert_eq!(loaded.fonts, fonts);
        assert_eq!(loaded.appearance.opacity, 80);
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("# mine\n"), "{text}");
        assert!(text.contains("widget_mono = \"default\" # kept"), "{text}");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_bad_text_colour_warns_and_keeps_the_default() {
        let (dir, file) = scratch("bad-text");
        fs::write(
            &file,
            "[appearance]\ntext_mode = \"own\"\ntext = \"white\"\nlabel_mode = \"dim\"\nlabel = 7\n",
        )
        .unwrap();
        let loaded = load(&file).unwrap();
        assert_eq!(loaded.appearance, Appearance::default());
        assert_eq!(loaded.warnings.len(), 4, "{:?}", loaded.warnings);
        assert!(loaded.warnings[0].starts_with("config.toml, line 2: [appearance] text_mode"));
        assert!(loaded.warnings[3].starts_with("config.toml, line 5: [appearance] label"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_widgets_text_colours_are_its_own_then_the_apps_then_the_themes() {
        let (cream, grey, pink, teal) = (
            Rgb(0xFF, 0xE9, 0xC2),
            Rgb(0x9C, 0x8A, 0x6B),
            Rgb(0xFF, 0x80, 0xC0),
            Rgb(0x20, 0xC0, 0xB0),
        );
        // Out of the box both are the theme's.
        let mut app = Appearance::default();
        assert_eq!(text_colours(&app, None, None), (None, None));
        // An automatic label follows the main text the widget is drawn in:
        // the app's custom one, or the widget's own.
        app.text_mode = TextMode::Custom;
        app.text = cream;
        assert_eq!(
            text_colours(&app, None, None),
            (Some(cream), Some(dimmed(cream)))
        );
        assert_eq!(
            text_colours(&app, Some(pink), None),
            (Some(pink), Some(dimmed(pink)))
        );
        // Theme keeps the theme's label under a custom main text.
        app.label_mode = LabelMode::Theme;
        assert_eq!(text_colours(&app, None, None), (Some(cream), None));
        // Custom is the picked one, and a widget's own beats it.
        app.label_mode = LabelMode::Custom;
        app.label = grey;
        assert_eq!(text_colours(&app, None, None), (Some(cream), Some(grey)));
        assert_eq!(
            text_colours(&app, Some(pink), Some(teal)),
            (Some(pink), Some(teal))
        );
        // A colour not in use is kept but not drawn.
        app.text_mode = TextMode::Theme;
        assert_eq!(text_colours(&app, None, None), (None, Some(grey)));
        // Dimmed is darker, towards the panel, and keeps the colour's cast.
        let Rgb(r, g, b) = dimmed(cream);
        assert!(r < cream.0 && g < cream.1 && b < cream.2 && r > g && g > b);
        assert_eq!(dimmed(Rgb(0x0A, 0x0E, 0x1A)), Rgb(0x0A, 0x0E, 0x1A));
    }

    #[test]
    fn a_bad_secondary_or_icon_look_warns_and_keeps_the_default() {
        let (dir, file) = scratch("bad-secondary");
        fs::write(
            &file,
            "[appearance]\nsecondary_mode = \"palette\"\nharmony = \"tetradic\"\nsecondary = \"violet\"\nwidget_icons = \"pixel\"\npanel_shape = \"blob\"\n",
        )
        .unwrap();
        let loaded = load(&file).unwrap();
        assert_eq!(loaded.appearance, Appearance::default());
        let said = |line: &str| loaded.warnings.iter().any(|w| w.starts_with(line));
        assert_eq!(loaded.warnings.len(), 5, "{:?}", loaded.warnings);
        assert!(said("config.toml, line 4: [appearance] secondary"));
        assert!(said("config.toml, line 6: [appearance] panel_shape"));
        assert!(said("config.toml, line 5: [appearance] widget_icons"));
        for look in WidgetIcons::ALL {
            assert_eq!(WidgetIcons::parse(look.as_str()), Some(look));
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_presets_are_the_palettes_colours_and_hex_reads_back() {
        for (name, rgb) in ACCENT_PRESETS {
            assert_eq!(Rgb::parse(&rgb.hex()), Some(rgb), "{name}");
        }
        assert_eq!(ACCENT_PRESETS[0].1, Appearance::default().accent);
        assert_eq!(AccentMode::parse("windows"), Some(AccentMode::Windows));
        assert_eq!(AccentMode::parse("gradient"), None);
    }

    #[test]
    fn a_log_level_is_saved_keeping_the_rest_and_read_back() {
        // No [logging] at all, then one with a level of its own and a
        // comment.
        let (_dir, file) = scratch("log-level");
        fs::write(&file, "[startup]\nstart_delay = \"5s\"\n").unwrap();
        save_log_level(&file, "animation", LogLevel::Debug).unwrap();
        save_log_level(&file, "render", LogLevel::Info).unwrap();
        save_log_level(&file, "animation", LogLevel::Off).unwrap();
        let loaded = load(&file).unwrap();
        assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
        assert_eq!(
            loaded.logging.categories,
            BTreeMap::from([
                ("animation".to_string(), LogLevel::Off),
                ("render".to_string(), LogLevel::Info),
            ])
        );
        assert_eq!(loaded.startup.start_delay, Duration::from_secs(5));

        let before = "[logging]\nlevel = \"warn\" # quiet\n\n[logging.categories]\nperf = \"off\" # too chatty\n";
        fs::write(&file, before).unwrap();
        save_log_level(&file, "perf", LogLevel::Trace).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.contains("level = \"warn\" # quiet"), "{text}");
        assert!(text.contains("perf = \"trace\" # too chatty"), "{text}");
        for level in LogLevel::ALL {
            assert_eq!(LogLevel::parse(level.as_str()), Some(level));
        }
    }

    #[test]
    fn startup_and_recovery_are_saved_keeping_the_rest_and_read_back() {
        let (_dir, file) = scratch("startup-recovery");
        let before = "[startup]\nstart_with_windows = true # Run value\nstart_delay = \"5s\"\n\n[recovery]\ncrash_window = \"3m\"\n";
        fs::write(&file, before).unwrap();
        let startup = Startup {
            start_with_windows: false,
            start_delay: Duration::from_millis(1500),
            restore_session: false,
            show_cached_values: false,
        };
        save_startup(&file, &startup).unwrap();
        let recovery = Recovery {
            auto_restart: false,
            max_restarts: 7,
            hang_timeout: Duration::from_secs(90),
            ..Recovery::default()
        };
        save_recovery(&file, &recovery).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        // Start with Windows follows the Run value: not this save's to write.
        assert!(
            text.contains("start_with_windows = true # Run value"),
            "{text}"
        );
        assert!(text.contains("start_delay = \"1500ms\""), "{text}");
        assert!(text.contains("hang_timeout = \"90s\""), "{text}");
        let loaded = load(&file).unwrap();
        assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
        assert_eq!(
            loaded.startup,
            Startup {
                start_with_windows: true,
                ..startup
            }
        );
        assert_eq!(
            loaded.recovery,
            Recovery {
                crash_window: Duration::from_secs(180),
                ..recovery
            }
        );
    }

    #[test]
    fn privacy_is_saved_keeping_the_rest_and_read_back() {
        let (_dir, file) = scratch("privacy");
        fs::write(
            &file,
            "[privacy]\nallow_network = true # the switch\n\n[startup]\nstart_delay = \"5s\"\n",
        )
        .unwrap();
        let privacy = Privacy {
            allow_network: false,
            public_ip: true,
            location: LocationSource::Windows,
            manual_location: Place::new("  Putrajaya ", 2.9228, 101.6572),
            off: vec!["places".into()],
            weather_units: Units::Imperial,
        };
        save_privacy(&file, &privacy).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert!(
            text.contains("allow_network = false # the switch"),
            "{text}"
        );
        assert!(text.contains("start_delay = \"5s\""), "{text}");
        let loaded = load(&file).unwrap();
        assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
        assert_eq!(loaded.privacy, privacy);
        assert_eq!(
            loaded.privacy.manual_location.as_ref().unwrap().name,
            "Putrajaya"
        );
        // No place set: the key leaves the file.
        let cleared = Privacy {
            manual_location: None,
            ..privacy
        };
        save_privacy(&file, &cleared).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert!(!text.contains("manual_location"), "{text}");
        assert_eq!(load(&file).unwrap().privacy, cleared);
    }

    #[test]
    fn a_place_off_the_earth_is_not_set_and_the_warning_does_not_say_where() {
        let loaded = load_text(
            "bad-place",
            "[privacy]\nlocation = \"moon\"\nmanual_location = { name = \"X\", lat = 91.5, lon = 101.6572 }\noff = \"places\"\n",
        )
        .unwrap();
        assert_eq!(loaded.privacy, Privacy::default());
        assert_eq!(loaded.warnings.len(), 3, "{:?}", loaded.warnings);
        assert!(
            loaded
                .warnings
                .iter()
                .all(|w| !w.contains("101.6572") && !w.contains("91.5")),
            "{:?}",
            loaded.warnings
        );
        let place = Place::new("Home", -2.5, -101.25).unwrap();
        assert_eq!(format!("{place:?}"), "Place(..)");
        assert_eq!(place.coordinates(), "2.5000° S, 101.2500° W");
        assert_eq!(
            crate::place::parse(&place.coordinates()),
            Some((-2.5, -101.25))
        );
    }

    #[test]
    fn start_with_windows_is_saved_keeping_the_rest_and_read_back() {
        let (dir, file) = scratch("save-startup");
        let before = "[startup]\nstart_with_windows = false # Run value\nstart_delay = \"5s\"\n";
        fs::write(&file, before).unwrap();
        save_start_with_windows(&file, true).unwrap();
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            before.replace("= false", "= true")
        );
        assert!(load(&file).unwrap().startup.start_with_windows);
        fs::remove_dir_all(&dir).unwrap();
    }
}
