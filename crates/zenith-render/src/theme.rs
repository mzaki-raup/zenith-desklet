//! Theme tokens (DESIGN §4.4): every colour a widget draws comes from here.

use tiny_skia::Color;
use zenith_core::config::{Rgb, WidgetIcons};

/// The name of a colour in the theme. An element says which token it draws
/// with, never a colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Token {
    /// Widget background tint.
    Bg,
    /// Frame lines.
    PanelLine,
    /// Primary meters and text highlights.
    Accent,
    /// Secondary series.
    AccentAlt,
    /// Primary text.
    Text,
    /// Labels and units.
    TextDim,
    /// A value past `warn_at`.
    Warn,
    /// A value past `crit_at`.
    Crit,
    /// The word of an information line in a log: a blue, since the accent
    /// can be any colour.
    Info,
    /// The parts of source code, as an editor colours them: they do not
    /// follow the accent (docs/specs/code-scroller.md §5).
    CodeKeyword,
    CodeType,
    CodeFunction,
    CodeString,
    CodeNumber,
    CodeComment,
    /// An old screen's light, for a `terminal` of one colour.
    ConsoleGreen,
    ConsoleAmber,
}

/// The colours of the `code_*` tokens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CodeColors {
    pub keyword: Color,
    pub kind: Color,
    pub function: Color,
    pub string: Color,
    pub number: Color,
    pub comment: Color,
}

/// A colour for every token.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub bg: Color,
    pub panel_line: Color,
    pub accent: Color,
    pub accent_alt: Color,
    pub text: Color,
    pub text_dim: Color,
    pub warn: Color,
    pub crit: Color,
    pub info: Color,
    pub code: CodeColors,
    pub console_green: Color,
    pub console_amber: Color,
    /// A widget's own frame line: its colour, with how much of it shows
    /// as the alpha, and how thick it is in DIPs. `None` is the theme's
    /// hairline in `panel_line`. Not a token: no element draws with it.
    pub outline: Option<(Color, f32)>,
    /// How every `icon` element is drawn. The user's, so no skin's theme
    /// overrides it.
    pub icons: WidgetIcons,
}

/// The tokens one level sets: an element's style, a widget's overrides or a
/// skin's theme. A token left `None` comes from the level below.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Overrides {
    pub bg: Option<Color>,
    pub panel_line: Option<Color>,
    pub accent: Option<Color>,
    pub accent_alt: Option<Color>,
    pub text: Option<Color>,
    pub text_dim: Option<Color>,
    pub warn: Option<Color>,
    pub crit: Option<Color>,
    pub info: Option<Color>,
    pub code: Option<CodeColors>,
}

impl Theme {
    /// The built-in skin Zenith Nova, dark (DESIGN §13.1): the global theme
    /// until the user changes it.
    pub fn nova() -> Self {
        Self {
            bg: rgb(0x0A0E1A, 0.55),
            panel_line: rgb(0x1E2A44, 1.0),
            accent: rgb(0x00E5FF, 1.0),
            accent_alt: rgb(0xB44CFF, 1.0),
            text: rgb(0xE6F1FF, 1.0),
            text_dim: rgb(0x7A8BA8, 1.0),
            warn: rgb(0xFFB020, 1.0),
            crit: rgb(0xFF4D4D, 1.0),
            info: rgb(0x4FA3F7, 1.0),
            code: CodeColors {
                keyword: rgb(0xC792EA, 1.0),
                kind: rgb(0x4EC9B0, 1.0),
                function: rgb(0x82AAFF, 1.0),
                string: rgb(0xA5D66F, 1.0),
                number: rgb(0xF78C6C, 1.0),
                comment: rgb(0x6F7F9C, 1.0),
            },
            console_green: rgb(0x4DF58A, 1.0),
            console_amber: rgb(0xFFA534, 1.0),
            outline: None,
            icons: WidgetIcons::Simple,
        }
    }

    /// Zenith Nova's light palette, for the settings window in the Light
    /// app theme (DESIGN §13.1, docs/specs/settings-app.md §3). Widgets
    /// keep the dark one. The accent is a deeper cyan, readable on white.
    pub fn nova_light() -> Self {
        Self {
            bg: rgb(0xF3F6FB, 1.0),
            panel_line: rgb(0xC8D2E1, 1.0),
            accent: rgb(0x0089A8, 1.0),
            accent_alt: rgb(0x8A2BE2, 1.0),
            text: rgb(0x0E1626, 1.0),
            text_dim: rgb(0x56637A, 1.0),
            warn: rgb(0xB86E00, 1.0),
            crit: rgb(0xD12C2C, 1.0),
            info: rgb(0x1A66C2, 1.0),
            code: CodeColors {
                keyword: rgb(0x8E24AA, 1.0),
                kind: rgb(0x00796B, 1.0),
                function: rgb(0x1E5BC6, 1.0),
                string: rgb(0x3E7B1F, 1.0),
                number: rgb(0xB5490B, 1.0),
                comment: rgb(0x68758B, 1.0),
            },
            console_green: rgb(0x1B7A3D, 1.0),
            console_amber: rgb(0x9A5A00, 1.0),
            outline: None,
            icons: WidgetIcons::Simple,
        }
    }

    /// This theme with the user's accent (fixed, or Windows').
    pub fn with_accent(mut self, r: u8, g: u8, b: u8) -> Self {
        self.accent = Color::from_rgba8(r, g, b, 255);
        self
    }

    /// This theme with the user's secondary colour (`accent_alt`).
    pub fn with_accent_alt(mut self, r: u8, g: u8, b: u8) -> Self {
        self.accent_alt = Color::from_rgba8(r, g, b, 255);
        self
    }

    /// This theme with the user's main text colour.
    pub fn with_text(mut self, r: u8, g: u8, b: u8) -> Self {
        self.text = Color::from_rgba8(r, g, b, 255);
        self
    }

    /// This theme with the user's label text colour (`text_dim`).
    pub fn with_text_dim(mut self, r: u8, g: u8, b: u8) -> Self {
        self.text_dim = Color::from_rgba8(r, g, b, 255);
        self
    }

    /// This theme with a widget's own frame line: its colour, how much of
    /// it shows (0 to 1) and how thick it is in DIPs.
    pub fn with_outline(mut self, r: u8, g: u8, b: u8, opacity: f32, width: f32) -> Self {
        let alpha = (opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
        self.outline = Some((Color::from_rgba8(r, g, b, alpha), width.max(0.0)));
        self
    }

    /// The theme one element draws with: the global theme, then the skin's
    /// theme, the widget's overrides and the element's own style, each over
    /// the one before (DESIGN §4.4).
    pub fn resolve(
        global: &Theme,
        skin: &Overrides,
        widget: &Overrides,
        element: &Overrides,
    ) -> Self {
        global.over(skin).over(widget).over(element)
    }

    /// The colour of `token`.
    pub fn color(&self, token: Token) -> Color {
        match token {
            Token::Bg => self.bg,
            Token::PanelLine => self.panel_line,
            Token::Accent => self.accent,
            Token::AccentAlt => self.accent_alt,
            Token::Text => self.text,
            Token::TextDim => self.text_dim,
            Token::Warn => self.warn,
            Token::Crit => self.crit,
            Token::Info => self.info,
            Token::CodeKeyword => self.code.keyword,
            Token::CodeType => self.code.kind,
            Token::CodeFunction => self.code.function,
            Token::CodeString => self.code.string,
            Token::CodeNumber => self.code.number,
            Token::CodeComment => self.code.comment,
            Token::ConsoleGreen => self.console_green,
            Token::ConsoleAmber => self.console_amber,
        }
    }

    fn over(&self, o: &Overrides) -> Self {
        Self {
            bg: o.bg.unwrap_or(self.bg),
            panel_line: o.panel_line.unwrap_or(self.panel_line),
            accent: o.accent.unwrap_or(self.accent),
            accent_alt: o.accent_alt.unwrap_or(self.accent_alt),
            text: o.text.unwrap_or(self.text),
            text_dim: o.text_dim.unwrap_or(self.text_dim),
            warn: o.warn.unwrap_or(self.warn),
            crit: o.crit.unwrap_or(self.crit),
            info: o.info.unwrap_or(self.info),
            code: o.code.unwrap_or(self.code),
            console_green: self.console_green,
            console_amber: self.console_amber,
            outline: self.outline,
            icons: self.icons,
        }
    }
}

/// `warn_at` and `crit_at` on an element (DESIGN §4.4): a value at or past
/// one switches the element to the `warn` or `crit` token. With `crit_at`
/// below `warn_at` it is a falling value that warns (a battery): one at or
/// under a threshold switches.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Thresholds {
    pub warn_at: Option<f32>,
    pub crit_at: Option<f32>,
}

impl Thresholds {
    /// The token an element whose own token is `normal` draws `value` with.
    pub fn token(&self, value: f32, normal: Token) -> Token {
        let falling = matches!((self.warn_at, self.crit_at), (Some(w), Some(c)) if c < w);
        let past = |at: f32| if falling { value <= at } else { value >= at };
        if self.crit_at.is_some_and(past) {
            Token::Crit
        } else if self.warn_at.is_some_and(past) {
            Token::Warn
        } else {
            normal
        }
    }
}

fn rgb(hex: u32, alpha: f32) -> Color {
    let [_, r, g, b] = hex.to_be_bytes();
    Color::from_rgba8(r, g, b, (alpha * 255.0).round() as u8)
}

/// The colours that make an icon look what it is, whatever the accent
/// (docs/specs/dock.md §4.9), red, green and blue from 0 to 1.
pub(crate) mod pigment {
    /// The bright middle of a line, and a symbol on glass.
    pub const LIGHT: [f32; 3] = [1.0, 1.0, 1.0];
    /// What a dark tone of a colour goes towards.
    pub const DARK: [f32; 3] = [0.04, 0.05, 0.09];
    pub const BLUEPRINT: [f32; 3] = [0.086, 0.26, 0.55];
    pub const CHALK: [f32; 3] = [0.88, 0.94, 1.0];
    pub const IRON: [f32; 3] = [0.15, 0.17, 0.23];
    pub const STEEL: [f32; 3] = [0.91, 0.94, 0.98];
    /// Monochrome's White and Black.
    pub const FLAT_WHITE: [u8; 3] = [240, 246, 252];
    pub const FLAT_BLACK: [u8; 3] = [12, 14, 18];

    /// What the weather's drawings are painted with in their own colours
    /// (docs/specs/elements.md §4.25).
    pub mod sky {
        /// One thing's colours: where the light falls on it, the thing
        /// itself, and its shaded side.
        #[derive(Clone, Copy, PartialEq)]
        pub struct Tint {
            pub light: [f32; 3],
            pub base: [f32; 3],
            pub dark: [f32; 3],
        }

        const fn hex(rgb: u32) -> [f32; 3] {
            [
                ((rgb >> 16) & 255) as f32 / 255.0,
                ((rgb >> 8) & 255) as f32 / 255.0,
                (rgb & 255) as f32 / 255.0,
            ]
        }

        const fn tint(light: u32, base: u32, dark: u32) -> Tint {
            Tint {
                light: hex(light),
                base: hex(base),
                dark: hex(dark),
            }
        }

        pub const SUN: Tint = tint(0xFFF0A0, 0xFFC02E, 0xF58A12);
        pub const MOON: Tint = tint(0xFFF8D6, 0xF3DD8E, 0xC9A64E);
        pub const CLOUD: Tint = tint(0xFFFFFF, 0xE4ECF6, 0xA7B8CE);
        /// A cloud that rains.
        pub const GLOOM: Tint = tint(0xC9D5E4, 0x93A5BD, 0x5C6F89);
        pub const RAIN: Tint = tint(0x9AD6FF, 0x3BA0FF, 0x1B63D6);
        pub const SNOW: Tint = tint(0xFFFFFF, 0xC4E6FF, 0x8FBFE8);
        pub const BOLT: Tint = tint(0xFFF5A8, 0xFFD323, 0xF08A0C);
        /// Fog, wind, and what is neither warm nor wet.
        pub const MIST: Tint = tint(0xEEF3F9, 0xBFCBDB, 0x8C9CB3);
        /// What has risen in a thermometer.
        pub const HEAT: Tint = tint(0xFF9C8C, 0xFF5446, 0xC9281F);
        /// Dust in the air.
        pub const DUST: Tint = tint(0xF6E3C0, 0xD9B07A, 0xA67C45);
        /// An umbrella.
        pub const SHADE: Tint = tint(0xDDB0FF, 0xA55EFF, 0x6A2FC9);
    }
}

/// What a part of a real thing is painted with, whatever the accent
/// (docs/specs/elements.md §4.22).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(test, derive(Hash))]
pub(crate) enum Ink {
    White,
    Silver,
    Grey,
    Dark,
    Red,
    Rose,
    Orange,
    Yellow,
    Gold,
    Leaf,
    Forest,
    Teal,
    Sky,
    Sea,
    Blue,
    Stone,
    Sand,
    Rust,
    Brown,
    Skin,
    Bone,
}

/// The least a real colour stands out from what is behind it, as WCAG
/// counts it for something that is no text.
const LEAST_CONTRAST: f32 = 3.0;

impl Ink {
    fn color(self) -> Color {
        let hex = match self {
            Self::White => 0xF4F7FA,
            Self::Silver => 0xB9C6D3,
            Self::Grey => 0x8793A1,
            Self::Dark => 0x23272E,
            Self::Red => 0xE0262E,
            Self::Rose => 0xD9626C,
            Self::Orange => 0xF0862B,
            Self::Yellow => 0xFFCC00,
            Self::Gold => 0xD9A93A,
            Self::Leaf => 0x43B04E,
            Self::Forest => 0x2F7D47,
            Self::Teal => 0x35B8B0,
            Self::Sky => 0x74C3F0,
            Self::Sea => 0x2F86D1,
            Self::Blue => 0x2A55C4,
            Self::Stone => 0xB3A184,
            Self::Sand => 0xE3CFA2,
            Self::Rust => 0xB9583A,
            Self::Brown => 0x9A6233,
            Self::Skin => 0xDDA27F,
            Self::Bone => 0xE8DFC8,
        };
        rgb(hex, 1.0)
    }

    /// Itself on `behind`, or as much lighter or darker as it takes to be
    /// seen there.
    pub(crate) fn on(self, behind: Color) -> Color {
        let light = |c: Color| {
            let c = c.to_color_u8();
            zenith_core::palette::luminance(Rgb(c.red(), c.green(), c.blue()))
        };
        let back = light(behind);
        // Which way has more room.
        let to = if (back + 0.05).powi(2) > 0.05 * 1.05 {
            0.0
        } else {
            1.0
        };
        let own = self.color();
        let mixed = |part: f32| {
            let mix = |c: f32| (c + (to - c) * part).clamp(0.0, 1.0);
            let mut color = own;
            color.set_red(mix(own.red()));
            color.set_green(mix(own.green()));
            color.set_blue(mix(own.blue()));
            color
        };
        let seen = |c: &Color| {
            let c = light(*c);
            (c.max(back) + 0.05) / (c.min(back) + 0.05) >= LEAST_CONTRAST
        };
        (0..20)
            .map(|n| mixed(n as f32 / 20.0))
            .find(seen)
            .unwrap_or_else(|| mixed(1.0))
    }
}

/// A colour the user picked for one element, as it is drawn.
pub(crate) fn own_colour(Rgb(r, g, b): Rgb) -> Color {
    Color::from_rgba8(r, g, b, 255)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(n: u8) -> Color {
        Color::from_rgba8(n, n, n, 255)
    }

    #[test]
    fn an_element_beats_the_widget_which_beats_the_skin_which_beats_the_global_theme() {
        let global = Theme::nova();
        let skin = Overrides {
            accent: Some(c(1)),
            text: Some(c(1)),
            warn: Some(c(1)),
            ..Overrides::default()
        };
        let widget = Overrides {
            accent: Some(c(2)),
            text: Some(c(2)),
            ..Overrides::default()
        };
        let element = Overrides {
            accent: Some(c(3)),
            ..Overrides::default()
        };
        let theme = Theme::resolve(&global, &skin, &widget, &element);
        assert_eq!(theme.accent, c(3));
        assert_eq!(theme.text, c(2));
        assert_eq!(theme.warn, c(1));
        // Nobody set these, so they are the global theme's.
        assert_eq!(theme.crit, global.crit);
        assert_eq!(theme.bg, global.bg);
    }

    #[test]
    fn with_no_overrides_the_global_theme_is_drawn() {
        let global = Theme::nova().with_accent(0x12, 0x34, 0x56);
        let none = Overrides::default();
        assert_eq!(Theme::resolve(&global, &none, &none, &none), global);
        assert_eq!(
            global.color(Token::Accent),
            Color::from_rgba8(0x12, 0x34, 0x56, 255)
        );
    }

    #[test]
    fn every_token_has_its_own_colour_in_nova() {
        let theme = Theme::nova();
        let tokens = [
            Token::Bg,
            Token::PanelLine,
            Token::Accent,
            Token::AccentAlt,
            Token::Text,
            Token::TextDim,
            Token::Warn,
            Token::Crit,
            Token::Info,
            Token::CodeKeyword,
            Token::CodeType,
            Token::CodeFunction,
            Token::CodeString,
            Token::CodeNumber,
            Token::CodeComment,
            Token::ConsoleGreen,
            Token::ConsoleAmber,
        ];
        for (i, a) in tokens.iter().enumerate() {
            for b in &tokens[i + 1..] {
                assert_ne!(theme.color(*a), theme.color(*b), "{a:?} {b:?}");
            }
        }
    }

    #[test]
    fn a_value_at_or_past_a_threshold_switches_the_token() {
        let t = Thresholds {
            warn_at: Some(0.75),
            crit_at: Some(0.9),
        };
        assert_eq!(t.token(0.5, Token::Accent), Token::Accent);
        assert_eq!(t.token(0.749, Token::Accent), Token::Accent);
        assert_eq!(t.token(0.75, Token::Accent), Token::Warn);
        assert_eq!(t.token(0.89, Token::Text), Token::Warn);
        assert_eq!(t.token(0.9, Token::Accent), Token::Crit);
        assert_eq!(t.token(1.0, Token::Accent), Token::Crit);
    }

    #[test]
    fn with_crit_below_warn_a_falling_value_switches_the_token() {
        let t = Thresholds {
            warn_at: Some(0.2),
            crit_at: Some(0.1),
        };
        assert_eq!(t.token(0.8, Token::Accent), Token::Accent);
        assert_eq!(t.token(0.21, Token::Accent), Token::Accent);
        assert_eq!(t.token(0.2, Token::Accent), Token::Warn);
        assert_eq!(t.token(0.11, Token::Accent), Token::Warn);
        assert_eq!(t.token(0.1, Token::Accent), Token::Crit);
        assert_eq!(t.token(0.0, Token::Accent), Token::Crit);
    }

    #[test]
    fn an_element_without_thresholds_keeps_its_token() {
        let none = Thresholds::default();
        assert_eq!(none.token(1.0, Token::AccentAlt), Token::AccentAlt);
        let crit_only = Thresholds {
            warn_at: None,
            crit_at: Some(0.9),
        };
        assert_eq!(crit_only.token(0.8, Token::Accent), Token::Accent);
        assert_eq!(crit_only.token(0.95, Token::Accent), Token::Crit);
    }

    #[test]
    fn a_real_colour_can_be_seen_on_any_panel_and_is_itself_where_it_can() {
        let light = |c: Color| {
            let c = c.to_color_u8();
            zenith_core::palette::luminance(Rgb(c.red(), c.green(), c.blue()))
        };
        let inks = [
            Ink::White,
            Ink::Silver,
            Ink::Grey,
            Ink::Dark,
            Ink::Red,
            Ink::Rose,
            Ink::Orange,
            Ink::Yellow,
            Ink::Gold,
            Ink::Leaf,
            Ink::Forest,
            Ink::Teal,
            Ink::Sky,
            Ink::Sea,
            Ink::Blue,
            Ink::Stone,
            Ink::Sand,
            Ink::Rust,
            Ink::Brown,
            Ink::Skin,
            Ink::Bone,
        ];
        for ink in inks {
            let mut panels = vec![Theme::nova().bg, Theme::nova_light().bg];
            panels.extend((0..=255).step_by(15).map(|n| c(n as u8)));
            for panel in panels {
                let (a, b) = (light(ink.on(panel)) + 0.05, light(panel) + 0.05);
                assert!(a.max(b) / a.min(b) >= 2.99, "{ink:?} on {panel:?}");
            }
        }
        let dark = Theme::nova().bg;
        for ink in [Ink::White, Ink::Red, Ink::Yellow, Ink::Orange, Ink::Leaf] {
            assert_eq!(ink.on(dark), ink.color(), "{ink:?}");
        }
        assert_ne!(Ink::Dark.on(dark), Ink::Dark.color());
        assert_ne!(Ink::White.on(Theme::nova_light().bg), Ink::White.color());
    }

    /// The built-in widgets are definitions written in Rust in this crate
    /// (`widgets.rs`), so the check reads the sources: a colour is made in
    /// this file only.
    #[test]
    fn no_built_in_widget_makes_a_colour_of_its_own() {
        let src = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src"));
        let mut checked = 0;
        for entry in std::fs::read_dir(src).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            if name == "theme.rs" || !name.ends_with(".rs") {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            // A test may paint with any colour; what is drawn on the
            // desktop comes before the test module.
            let drawing = text.split("#[cfg(test)]").next().unwrap_or("");
            for (n, line) in drawing.lines().enumerate() {
                let code = line.split("//").next().unwrap_or("");
                for maker in ["from_rgba8", "Color::WHITE", "Color::BLACK", "0x"] {
                    assert!(
                        !code.contains(maker),
                        "{name}:{}: a colour made outside the theme: {}",
                        n + 1,
                        line.trim()
                    );
                }
            }
            checked += 1;
        }
        assert!(checked >= 2, "only {checked} source files were read");
    }
}
