//! Skins: folders of TOML that say what each of their widgets is made of
//! (docs/specs/skin-format.md, ADR-033). This crate reads them, says what
//! is wrong with one by file and line, and resolves a widget, for an
//! instance's settings, into the elements `zenith-render` draws. No
//! Windows dependencies.

mod built_in;
mod folder;
mod load;
mod resolve;
mod schema;

pub mod approvals;
pub mod pack;
pub mod script;
pub mod store;

pub use built_in::{
    BUILT_IN_ID, CODE_SOURCE, DOCK_SOURCE, LOG_SOURCE, PROVIDERS, TERMINAL_SOURCE, built_in,
    built_in_files,
};
pub use folder::{Folder, MAX_WIDGETS, SENSITIVE, ScriptFile, load_folder};
pub use load::{Host, load_manifest, load_widget};
pub use resolve::Resolved;
pub use schema::{APP_FILLER, APP_SHAPE, PADDING};
pub use schema::{
    Loaded, Manifest, Permissions, ProviderSpec, SettingKind, SettingSpec, SkinError, SourceSpec,
    Widget,
};
