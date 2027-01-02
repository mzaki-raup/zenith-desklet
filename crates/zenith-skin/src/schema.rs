//! What a skin's files hold once read.

use std::time::Duration;

use zenith_core::config::Rgb;
use zenith_core::shape::Shape;
use zenith_core::widget::Setting;
use zenith_render::{Action, Area, Kind, Layout, Token};

/// What is wrong with a skin's file, and where.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{file}:{line}: {message}")]
pub struct SkinError {
    /// The file, as it was given to the loader.
    pub file: String,
    /// The 1-based line.
    pub line: usize,
    pub message: String,
}

/// Something read, and what the file said that Zenith does not read.
#[derive(Clone, Debug)]
pub struct Loaded<T> {
    pub value: T,
    pub warnings: Vec<String>,
}

/// `skin.toml`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: Option<String>,
    pub author: Option<String>,
    /// It came from a pack: read-only, a change goes to a copy
    /// (docs/specs/skins-hold-the-look.md §4.2).
    pub imported: bool,
    pub permissions: Permissions,
    /// The scripted providers it brings (`[[provider]]`).
    pub providers: Vec<ProviderSpec>,
}

/// What a skin asks to be allowed (docs/specs/scripts-and-permissions.md
/// §4.4). Asking is not having: the user approves each.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Permissions {
    /// The hosts `http_get` may reach.
    pub network: Vec<String>,
    /// The sensitive providers set `true`, such as `location`.
    pub sensitive: Vec<String>,
    /// The built-in providers whose values a script may read.
    pub providers: Vec<String>,
}

/// A scripted provider a skin brings, as `skin.toml` names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderSpec {
    /// Widgets ask for it as `<skin id>/<id>`.
    pub id: String,
    /// The script's file, inside the skin: `scripts/<name>.rhai`.
    pub script: String,
    /// The shortest interval it may be sampled at.
    pub interval: Duration,
}

/// A provider a widget wants, and how often.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceSpec {
    pub kind: String,
    pub interval: Duration,
}

/// Settings and the values each may have, one of which it must; all of them
/// must hold.
pub(crate) type When = Vec<(String, Vec<Setting>)>;

/// The setting every widget has whose content has a padding to set, unless
/// its file has a setting of that name of its own.
pub const PADDING: &str = "padding";

/// The most it can be set to, in DIPs, if the file's own is not more.
pub(crate) const PADDING_MAX: i64 = 32;

/// The name a `when` asks by whether the panel is any shape but a rounded
/// rectangle.
pub(crate) const SHAPED: &str = "shaped";

/// The setting the app gives every widget: the shape chosen for all of
/// them. No file can have it, for its dot.
pub const APP_SHAPE: &str = "app.panel_shape";

/// The same for what is drawn at every widget's edge
/// (docs/specs/edge-fillers.md §3).
pub const APP_FILLER: &str = "app.edge_filler";

/// Something each instance of a widget can set.
#[derive(Clone, Debug, PartialEq)]
pub struct SettingSpec {
    /// Its name in `[instance.settings]`.
    pub key: String,
    /// Its label in Settings and in the widget's menu.
    pub title: String,
    pub kind: SettingKind,
    /// The section of the pane it is in, with the others of that name.
    pub group: Option<String>,
    /// When it applies; empty is always.
    pub(crate) when: When,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SettingKind {
    Switch {
        default: bool,
    },
    /// One of a few, each with its value in the file and its name in a
    /// list.
    Choice {
        options: Vec<(String, String)>,
        default: String,
    },
    /// A whole number between two bounds.
    Number {
        min: i64,
        max: i64,
        default: i64,
        /// Written after it.
        unit: String,
    },
    /// `#RRGGBB`, or a theme token by name.
    Color {
        default: String,
    },
    /// A line of the user's own words; none is the default's.
    Text {
        default: String,
    },
    /// A place on the earth as `zenith_core::place` reads one; none is the
    /// default's.
    Place {
        default: String,
    },
    /// The `https://` address of a feed (`zenith_core::widget::is_address`);
    /// the default may be none.
    Address {
        default: String,
    },
}

impl SettingSpec {
    /// What an instance that doesn't set it has.
    pub fn default(&self) -> Setting {
        match &self.kind {
            SettingKind::Switch { default } => Setting::Bool(*default),
            SettingKind::Choice { default, .. } => Setting::Text(default.clone()),
            SettingKind::Number { default, .. } => Setting::Integer(*default),
            SettingKind::Color { default }
            | SettingKind::Text { default }
            | SettingKind::Place { default }
            | SettingKind::Address { default } => Setting::Text(default.clone()),
        }
    }
}

/// A size for the instances a `when` holds for.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SizeRule {
    pub when: When,
    pub size: (f32, f32),
    pub min_size: (f32, f32),
}

/// DIPs added to a widget's size: once when `when` holds, or once per
/// item of `each`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Resize {
    pub when: When,
    pub each: Option<String>,
    pub add: (f32, f32),
}

/// A text value whose words are the items of a `repeat`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Each {
    pub key: String,
    /// Every word that can appear.
    pub among: Vec<String>,
    /// The words used until the value is known.
    pub default: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Repeat {
    Count(u32),
    Each(Each),
}

/// An element as written: what it is, with the strings a `repeat` fills
/// in still to be filled.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Node {
    pub area: Area,
    /// The widget's title, icon and all.
    pub title: bool,
    pub when: When,
    pub repeat: Option<Repeat>,
    pub body: Body,
    pub line: usize,
}

impl Node {
    fn is(&self, what: fn(&Kind) -> bool) -> bool {
        matches!(&self.body, Body::Leaf(leaf) if what(&leaf.kind))
    }

    /// Whether this root is a frame: brackets at the panel's edge round
    /// the groups that hold the content, whose padding is the panel's then.
    pub(crate) fn is_frame(&self) -> bool {
        matches!(&self.body, Body::Group { children, .. }
            if children.iter().any(|c| c.is(|kind| matches!(kind, Kind::Brackets(_)))))
    }

    /// The padding between the panel's edge and what this root holds;
    /// `None` for a dock, whose bar is measured without one.
    pub(crate) fn panel_padding(&self) -> Option<f32> {
        let Body::Group {
            padding, children, ..
        } = &self.body
        else {
            return None;
        };
        if children
            .iter()
            .any(|c| c.is(|kind| matches!(kind, Kind::Dock(_))))
        {
            return None;
        }
        if !self.is_frame() {
            return Some(*padding);
        }
        children.iter().find_map(|child| match &child.body {
            Body::Group { padding, .. } => Some(*padding),
            Body::Leaf(_) => None,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Body {
    Leaf(Box<Leaf>),
    Group {
        layout: Layout,
        padding: f32,
        gap: f32,
        children: Vec<Node>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Leaf {
    /// The element with every field but its key and its format.
    pub kind: Kind,
    pub bind: Option<String>,
    pub format: Option<String>,
    /// A dial's or a wireframe's on/off fields that follow a switch: the
    /// field, the setting.
    pub flags: Vec<(&'static str, String)>,
    /// What a console writes before its line, each with the switch that
    /// shows it, if it has one.
    pub prefix: Vec<(String, Option<String>)>,
    /// The number setting a wireframe's speed follows, if it follows one.
    pub speed: Option<String>,
    /// The place setting a planet's dot follows, if it follows one.
    pub place: Option<String>,
    /// The choice a wireframe's colours follow, if they follow one.
    pub colors: Option<String>,
    /// The colour setting an icon's or an arc's colour follows, if it
    /// follows one.
    pub color: Option<String>,
    /// The text setting a text shows, if it shows one.
    pub text: Option<String>,
    /// The choice an icon's look follows, if it follows one.
    pub look: Option<String>,
    /// A map's fields that follow a setting: the field, the setting.
    pub names: Vec<(&'static str, String)>,
    /// A map's other places: the settings of each one's place, dot
    /// colour, ring colour and reach.
    pub pins: Vec<[String; 4]>,
}

/// The theme tokens by the names a skin writes.
pub(crate) const TOKENS: &[(&str, Token)] = &[
    ("bg", Token::Bg),
    ("panel_line", Token::PanelLine),
    ("accent", Token::Accent),
    ("accent_alt", Token::AccentAlt),
    ("text", Token::Text),
    ("text_dim", Token::TextDim),
    ("warn", Token::Warn),
    ("crit", Token::Crit),
    ("code_keyword", Token::CodeKeyword),
    ("code_type", Token::CodeType),
    ("code_function", Token::CodeFunction),
    ("code_string", Token::CodeString),
    ("code_number", Token::CodeNumber),
    ("code_comment", Token::CodeComment),
    ("console_green", Token::ConsoleGreen),
    ("console_amber", Token::ConsoleAmber),
    ("info", Token::Info),
];

/// A colour as a setting holds it.
pub(crate) enum Picked {
    Token(Token),
    Own(Rgb),
}

impl Picked {
    pub fn parse(text: &str) -> Option<Self> {
        let named = TOKENS.iter().find(|(name, _)| *name == text);
        named
            .map(|(_, token)| Self::Token(*token))
            .or_else(|| Rgb::parse(text).map(Self::Own))
    }
}

/// One widget of a skin.
#[derive(Clone, Debug, PartialEq)]
pub struct Widget {
    /// Its id inside its skin: the file's name.
    pub id: String,
    pub name: String,
    /// One line on what it shows, for the gallery.
    pub description: String,
    pub(crate) size: (f32, f32),
    pub(crate) min_size: (f32, f32),
    /// The panel's corner radius in DIPs.
    pub radius: f32,
    /// Its shape, unless the app or the instance has another.
    pub shape: Shape,
    /// Whether its panel can have a shape at all: a dock is only a bar.
    pub(crate) shapeable: bool,
    pub on_click: Option<Action>,
    pub on_scroll: Option<Action>,
    pub sources: Vec<SourceSpec>,
    /// The sensitive providers it asked for and does not get.
    pub held_back: Vec<String>,
    pub settings: Vec<SettingSpec>,
    pub(crate) sizes: Vec<SizeRule>,
    pub(crate) resizes: Vec<Resize>,
    pub(crate) eaches: Vec<Each>,
    /// The roots, in the file's order; the first whose `when` holds is
    /// the widget's.
    pub(crate) roots: Vec<Node>,
    /// Whether each instance can set its panel's padding ([`PADDING`]).
    pub(crate) padded: bool,
}
