//! Font ids, roles and the order a font choice is made in (DESIGN §13.2).
//! Which file an id means, and what happens when it is missing, is
//! `zenith-render`'s business; this is only the naming and the choosing.

use std::fmt;

/// A font compiled into the exe (`assets/fonts/`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Bundled {
    JetBrainsMonoNf,
    FiraCodeNf,
    BitstromWeraNf,
    Orbitron,
}

impl Bundled {
    /// Every bundled text font, in the order a picker lists them.
    pub const ALL: [Self; 4] = [
        Self::JetBrainsMonoNf,
        Self::FiraCodeNf,
        Self::BitstromWeraNf,
        Self::Orbitron,
    ];

    /// The name a person reads.
    pub fn name(self) -> &'static str {
        match self {
            Self::JetBrainsMonoNf => "JetBrains Mono",
            Self::FiraCodeNf => "Fira Code",
            Self::BitstromWeraNf => "Bitstrom Wera",
            Self::Orbitron => "Orbitron",
        }
    }

    /// The part after `bundled:`.
    pub fn id(self) -> &'static str {
        match self {
            Self::JetBrainsMonoNf => "jetbrains-mono-nf",
            Self::FiraCodeNf => "fira-code-nf",
            Self::BitstromWeraNf => "bitstrom-wera-nf",
            Self::Orbitron => "orbitron",
        }
    }
}

/// A font as config, layouts and skins name it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum FontId {
    /// Whatever the level below chooses; at the bottom, the role's default.
    #[default]
    Default,
    Bundled(Bundled),
    /// A file in the skin's own `assets/fonts/` (with the skin format, M3).
    Skin(String),
    /// A family installed in Windows.
    System(String),
}

impl FontId {
    /// Reads `default`, `bundled:<id>`, `skin:<file>` or
    /// `system:<Family Name>`.
    pub fn parse(text: &str) -> Option<Self> {
        if text == "default" {
            return Some(Self::Default);
        }
        let (kind, name) = text.split_once(':')?;
        if name.trim().is_empty() || name != name.trim() {
            return None;
        }
        match kind {
            "bundled" => Bundled::ALL
                .into_iter()
                .find(|b| b.id() == name)
                .map(Self::Bundled),
            "skin" => Some(Self::Skin(name.into())),
            "system" => Some(Self::System(name.into())),
            _ => None,
        }
    }
}

impl FontId {
    /// The font's name as a person reads it: the family, or the file.
    pub fn name(&self) -> &str {
        match self {
            Self::Default => "the default font",
            Self::Bundled(b) => b.name(),
            Self::Skin(file) => file,
            Self::System(family) => family,
        }
    }
}

impl fmt::Display for FontId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Default => f.write_str("default"),
            Self::Bundled(b) => write!(f, "bundled:{}", b.id()),
            Self::Skin(file) => write!(f, "skin:{file}"),
            Self::System(family) => write!(f, "system:{family}"),
        }
    }
}

/// How emoji inside any text are drawn. Never offered as a text font.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum EmojiStyle {
    /// `emoji:noto-color`
    #[default]
    NotoColor,
    /// `emoji:twemoji`
    Twemoji,
    /// `plain`: single-colour, from whatever font has the glyph.
    Plain,
}

impl EmojiStyle {
    pub const ALL: [Self; 3] = [Self::NotoColor, Self::Twemoji, Self::Plain];

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|style| style.as_str() == text)
    }

    /// The value written to `config.toml`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NotoColor => "emoji:noto-color",
            Self::Twemoji => "emoji:twemoji",
            Self::Plain => "plain",
        }
    }
}

/// A place text appears, each with its own font. Emoji is the sixth role
/// of DESIGN §13.2 and is an [`EmojiStyle`], not a text font.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    Settings,
    WidgetText,
    WidgetDisplay,
    WidgetMono,
    DockLabels,
}

impl Role {
    pub const ALL: [Self; 5] = [
        Self::Settings,
        Self::WidgetText,
        Self::WidgetDisplay,
        Self::WidgetMono,
        Self::DockLabels,
    ];

    /// Its key in `[fonts]`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Settings => "settings",
            Self::WidgetText => "widget_text",
            Self::WidgetDisplay => "widget_display",
            Self::WidgetMono => "widget_mono",
            Self::DockLabels => "dock_labels",
        }
    }

    /// The role [`Self::as_str`] names.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|role| role.as_str() == text)
    }

    /// The fonts tried for this role when nothing chose one, or when the
    /// chosen one isn't on this PC: the first that exists is used. Each
    /// list ends in a bundled font, which always exists.
    pub fn defaults(self) -> &'static [DefaultFont] {
        use DefaultFont::{Bundled as B, System as S};
        match self {
            Self::Settings | Self::WidgetText | Self::DockLabels => &[
                S("Segoe UI Variable"),
                S("Segoe UI"),
                B(Bundled::JetBrainsMonoNf),
            ],
            // Zenith Nova's display font; a skin's own comes from its theme.
            Self::WidgetDisplay => &[B(Bundled::Orbitron)],
            Self::WidgetMono => &[B(Bundled::JetBrainsMonoNf)],
        }
    }
}

/// One entry of [`Role::defaults`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DefaultFont {
    Bundled(Bundled),
    System(&'static str),
}

impl From<DefaultFont> for FontId {
    fn from(font: DefaultFont) -> Self {
        match font {
            DefaultFont::Bundled(b) => Self::Bundled(b),
            DefaultFont::System(family) => Self::System(family.into()),
        }
    }
}

/// `[fonts]` in `config.toml`: the user's font for each role.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserFonts {
    pub settings: FontId,
    pub widget_text: FontId,
    pub widget_display: FontId,
    pub widget_mono: FontId,
    pub dock_labels: FontId,
    pub emoji: EmojiStyle,
    /// The user's fonts win over a skin's theme.
    pub use_my_fonts_in_every_skin: bool,
}

impl Default for UserFonts {
    fn default() -> Self {
        Self {
            settings: FontId::Default,
            widget_text: FontId::Default,
            widget_display: FontId::Default,
            widget_mono: FontId::Default,
            dock_labels: FontId::Default,
            emoji: EmojiStyle::default(),
            use_my_fonts_in_every_skin: false,
        }
    }
}

/// A widget instance's own fonts (DESIGN §13.2): one for each role a
/// widget draws text in, `default` where it has none of its own.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InstanceFonts {
    pub text: FontId,
    pub display: FontId,
    pub mono: FontId,
}

impl InstanceFonts {
    /// The roles an instance can have a font of its own for, each with its
    /// key in an `[[instance]]`.
    pub const ROLES: [(Role, &'static str); 3] = [
        (Role::WidgetText, "font_text"),
        (Role::WidgetDisplay, "font_display"),
        (Role::WidgetMono, "font_mono"),
    ];

    /// Its font for `role`; `None` for a role a widget has no say in.
    pub fn for_role(&self, role: Role) -> Option<&FontId> {
        match role {
            Role::WidgetText => Some(&self.text),
            Role::WidgetDisplay => Some(&self.display),
            Role::WidgetMono => Some(&self.mono),
            Role::Settings | Role::DockLabels => None,
        }
    }

    /// Sets its font for `role`; `false` for a role a widget has no say in.
    pub fn set(&mut self, role: Role, id: FontId) -> bool {
        let font = match role {
            Role::WidgetText => &mut self.text,
            Role::WidgetDisplay => &mut self.display,
            Role::WidgetMono => &mut self.mono,
            Role::Settings | Role::DockLabels => return false,
        };
        *font = id;
        true
    }
}

impl UserFonts {
    /// What the user chose for `role`, as `[fonts]` has it.
    pub fn chosen(&self, role: Role) -> &FontId {
        match role {
            Role::Settings => &self.settings,
            Role::WidgetText => &self.widget_text,
            Role::WidgetDisplay => &self.widget_display,
            Role::WidgetMono => &self.widget_mono,
            Role::DockLabels => &self.dock_labels,
        }
    }

    /// Chooses `id` for `role`.
    pub fn set(&mut self, role: Role, id: FontId) {
        let font = match role {
            Role::Settings => &mut self.settings,
            Role::WidgetText => &mut self.widget_text,
            Role::WidgetDisplay => &mut self.widget_display,
            Role::WidgetMono => &mut self.widget_mono,
            Role::DockLabels => &mut self.dock_labels,
        };
        *font = id;
    }

    /// The user's choice for `role`. Dock labels left at `default` are the
    /// same as widget text.
    pub fn for_role(&self, role: Role) -> &FontId {
        match role {
            Role::Settings => &self.settings,
            Role::WidgetText => &self.widget_text,
            Role::WidgetDisplay => &self.widget_display,
            Role::WidgetMono => &self.widget_mono,
            Role::DockLabels if self.dock_labels == FontId::Default => &self.widget_text,
            Role::DockLabels => &self.dock_labels,
        }
    }

    /// The font id a piece of text in `role` is drawn with: the element's
    /// own font, then the widget instance's override, then the skin's
    /// theme, then the user's font for the role; the last two swap with
    /// "use my fonts in every skin". `default` at a level means that level
    /// has no say. `FontId::Default` comes back when nobody chose, and the
    /// role's defaults apply.
    pub fn resolve(
        &self,
        role: Role,
        element: Option<&FontId>,
        instance: Option<&FontId>,
        skin: Option<&FontId>,
    ) -> FontId {
        let user = Some(self.for_role(role));
        let (third, fourth) = if self.use_my_fonts_in_every_skin {
            (user, skin)
        } else {
            (skin, user)
        };
        [element, instance, third, fourth]
            .into_iter()
            .flatten()
            .find(|id| **id != FontId::Default)
            .cloned()
            .unwrap_or(FontId::Default)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn system(family: &str) -> FontId {
        FontId::System(family.into())
    }

    #[test]
    fn an_instances_font_beats_the_users_and_the_skins_but_not_the_elements() {
        let mut user = UserFonts::default();
        user.set(Role::WidgetText, system("Georgia"));
        let mut own = InstanceFonts::default();
        assert!(own.set(Role::WidgetText, system("Verdana")));
        // A widget has no font of its own for the settings window or the dock.
        assert!(!own.set(Role::Settings, system("Verdana")));
        assert_eq!(own.for_role(Role::DockLabels), None);
        let skin = system("Skin Sans");
        let element = system("Impact");
        for mine in [false, true] {
            user.use_my_fonts_in_every_skin = mine;
            let instance = own.for_role(Role::WidgetText);
            assert_eq!(
                user.resolve(Role::WidgetText, None, instance, Some(&skin)),
                system("Verdana")
            );
            assert_eq!(
                user.resolve(Role::WidgetText, Some(&element), instance, Some(&skin)),
                element
            );
            // A role it leaves at default follows the levels below.
            let display = own.for_role(Role::WidgetDisplay);
            assert_eq!(
                user.resolve(Role::WidgetDisplay, None, display, None),
                FontId::Default
            );
        }
        assert_eq!(user.chosen(Role::WidgetText), &system("Georgia"));
        for role in Role::ALL {
            assert_eq!(Role::parse(role.as_str()), Some(role));
        }
        for style in EmojiStyle::ALL {
            assert_eq!(EmojiStyle::parse(style.as_str()), Some(style));
        }
    }

    #[test]
    fn ids_are_read_and_written_the_same_way() {
        for text in [
            "default",
            "bundled:jetbrains-mono-nf",
            "bundled:fira-code-nf",
            "bundled:bitstrom-wera-nf",
            "bundled:orbitron",
            "skin:fonts/Neon.ttf",
            "system:Segoe UI Variable",
        ] {
            let id = FontId::parse(text).unwrap_or_else(|| panic!("{text}"));
            assert_eq!(id.to_string(), text);
        }
    }

    #[test]
    fn ids_that_name_nothing_are_refused() {
        for text in [
            "",
            "Segoe UI",
            "bundled:comic-sans",
            "system:",
            "system: Segoe UI",
            "emoji:noto-color",
            "font:Arial",
        ] {
            assert_eq!(FontId::parse(text), None, "{text}");
        }
    }

    #[test]
    fn the_emoji_styles_are_read() {
        assert_eq!(
            EmojiStyle::parse("emoji:noto-color"),
            Some(EmojiStyle::NotoColor)
        );
        assert_eq!(
            EmojiStyle::parse("emoji:twemoji"),
            Some(EmojiStyle::Twemoji)
        );
        assert_eq!(EmojiStyle::parse("plain"), Some(EmojiStyle::Plain));
        assert_eq!(EmojiStyle::parse("bundled:orbitron"), None);
    }

    #[test]
    fn the_most_specific_choice_wins() {
        let user = UserFonts {
            widget_display: system("User"),
            ..UserFonts::default()
        };
        let (element, instance, skin) = (system("Element"), system("Instance"), system("Skin"));
        let role = Role::WidgetDisplay;
        assert_eq!(
            user.resolve(role, Some(&element), Some(&instance), Some(&skin)),
            element
        );
        assert_eq!(
            user.resolve(role, None, Some(&instance), Some(&skin)),
            instance
        );
        assert_eq!(user.resolve(role, None, None, Some(&skin)), skin);
        assert_eq!(user.resolve(role, None, None, None), system("User"));
    }

    #[test]
    fn use_my_fonts_in_every_skin_puts_the_user_before_the_skin() {
        let mut user = UserFonts {
            widget_display: system("User"),
            use_my_fonts_in_every_skin: true,
            ..UserFonts::default()
        };
        let (instance, skin) = (system("Instance"), system("Skin"));
        let role = Role::WidgetDisplay;
        assert_eq!(user.resolve(role, None, None, Some(&skin)), system("User"));
        // An instance override is still more specific than either.
        assert_eq!(
            user.resolve(role, None, Some(&instance), Some(&skin)),
            instance
        );
        // With no font of the user's for the role, the skin's is used.
        user.widget_display = FontId::Default;
        assert_eq!(user.resolve(role, None, None, Some(&skin)), skin);
    }

    #[test]
    fn default_at_a_level_leaves_the_choice_to_the_next() {
        let user = UserFonts::default();
        let skin = system("Skin");
        assert_eq!(
            user.resolve(
                Role::WidgetText,
                Some(&FontId::Default),
                Some(&FontId::Default),
                Some(&skin)
            ),
            skin
        );
        assert_eq!(
            user.resolve(Role::WidgetMono, None, None, None),
            FontId::Default
        );
    }

    #[test]
    fn dock_labels_follow_widget_text_until_they_have_their_own() {
        let mut user = UserFonts {
            widget_text: system("Text"),
            ..UserFonts::default()
        };
        assert_eq!(
            user.resolve(Role::DockLabels, None, None, None),
            system("Text")
        );
        user.dock_labels = system("Dock");
        assert_eq!(
            user.resolve(Role::DockLabels, None, None, None),
            system("Dock")
        );
    }

    #[test]
    fn every_role_ends_in_a_bundled_font() {
        for role in [
            Role::Settings,
            Role::WidgetText,
            Role::WidgetDisplay,
            Role::WidgetMono,
            Role::DockLabels,
        ] {
            assert!(
                matches!(role.defaults().last(), Some(DefaultFont::Bundled(_))),
                "{role:?}"
            );
        }
    }
}
