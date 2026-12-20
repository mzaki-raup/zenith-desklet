//! The pages in the sidebar, in DESIGN §9's order. Each is listed from
//! M2 on; one that a later milestone builds says so (owner, 2026-12-20).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Desktop,
    Widgets,
    Skins,
    Appearance,
    DataPrivacy,
    ImportExport,
    StartupRecovery,
    Logs,
    Updates,
    About,
}

impl Page {
    pub const ALL: [Self; 10] = [
        Self::Desktop,
        Self::Widgets,
        Self::Skins,
        Self::Appearance,
        Self::DataPrivacy,
        Self::ImportExport,
        Self::StartupRecovery,
        Self::Logs,
        Self::Updates,
        Self::About,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Desktop => "Desktop",
            Self::Widgets => "Widgets",
            Self::Skins => "Skins",
            Self::Appearance => "Appearance",
            Self::DataPrivacy => "Data & Privacy",
            Self::ImportExport => "Import / Export",
            Self::StartupRecovery => "Startup & Recovery",
            Self::Logs => "Logs",
            Self::Updates => "Updates",
            Self::About => "About",
        }
    }

    /// What the page says until it is built.
    pub fn note(self) -> &'static str {
        match self {
            Self::Desktop => {
                "Coming in this version: your monitors in miniature, with every widget as it looks now, to move and resize."
            }
            Self::Widgets => {
                "Coming in this version: add, duplicate, rename and remove widgets, and each widget's own settings."
            }
            Self::Appearance => {
                "Coming in this version: accent colour, backgrounds, opacity, theme and fonts."
            }
            Self::StartupRecovery => {
                "Coming in this version: Start with Windows, session restore, restarts after a crash, and crash reports."
            }
            Self::Logs => {
                "Coming in this version: the live log, filters, log levels and Export Logs."
            }
            Self::Skins => {
                "Coming later (milestone M3): installed skins, their permissions, enable, disable and uninstall."
            }
            Self::ImportExport => {
                "Coming later (milestone M3): export a skin, a layout or all settings, and import them with a review of what they ask for."
            }
            Self::DataPrivacy => {
                "Coming later (milestone M4): network, public IP and location switches, feeds, weather units and prayer times."
            }
            Self::Updates => {
                "Coming later (milestone M4): the version you have, release notes, Check Now and Install and Restart."
            }
            Self::About => {
                "Coming later (milestone M5): versions, licences, the log folder and performance figures."
            }
        }
    }
}
