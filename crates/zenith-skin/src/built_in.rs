//! Zenith Nova, the skin inside the exe (`skins/zenith-nova/` in the
//! repository).

use crate::load::{Host, load_manifest, load_widget};
use crate::schema::{Loaded, Manifest, SkinError, Widget};

/// The built-in skin's id.
pub const BUILT_IN_ID: &str = "zenith-nova";

/// The source of the lines a Log Scroller follows: its own, by what the
/// user chose for it (docs/specs/log-scroller.md).
pub const LOG_SOURCE: &str = "log";
/// The source of a Code Scroller: the lines of the text the user chose for
/// it (docs/specs/code-scroller.md).
pub const CODE_SOURCE: &str = "code";
/// The source of a Console Runner: a round of the collection the user chose
/// for it (docs/specs/console-runner.md).
pub const TERMINAL_SOURCE: &str = "terminal";
/// The source of a Dock: the items the user put on it (docs/specs/dock.md).
pub const DOCK_SOURCE: &str = "dock";

/// The providers that come with Zenith, by name: what a `[[source]]` may
/// ask for (docs/specs/providers.md). The app checks that it has each.
pub const PROVIDERS: &[&str] = &[
    "time",
    "calendar",
    "audio",
    "battery",
    "cpu",
    "memory",
    "gpu",
    "disks",
    "diskio",
    "network",
    "uptime",
    "weather",
    "prayer",
    "place",
    "ip",
    "public_ip",
    "feed",
    LOG_SOURCE,
    CODE_SOURCE,
    TERMINAL_SOURCE,
    DOCK_SOURCE,
];

const MANIFEST: &str = include_str!("../../../skins/zenith-nova/skin.toml");

/// The widget files, in the order a new desktop shows them.
const WIDGETS: &[(&str, &str)] = &[
    (
        "widgets/clock.widget.toml",
        include_str!("../../../skins/zenith-nova/widgets/clock.widget.toml"),
    ),
    (
        "widgets/calendar.widget.toml",
        include_str!("../../../skins/zenith-nova/widgets/calendar.widget.toml"),
    ),
    (
        "widgets/volume.widget.toml",
        include_str!("../../../skins/zenith-nova/widgets/volume.widget.toml"),
    ),
    (
        "widgets/battery.widget.toml",
        include_str!("../../../skins/zenith-nova/widgets/battery.widget.toml"),
    ),
    (
        "widgets/system-monitor.widget.toml",
        include_str!("../../../skins/zenith-nova/widgets/system-monitor.widget.toml"),
    ),
    (
        "widgets/disk-space.widget.toml",
        include_str!("../../../skins/zenith-nova/widgets/disk-space.widget.toml"),
    ),
    (
        "widgets/network.widget.toml",
        include_str!("../../../skins/zenith-nova/widgets/network.widget.toml"),
    ),
    (
        "widgets/uptime.widget.toml",
        include_str!("../../../skins/zenith-nova/widgets/uptime.widget.toml"),
    ),
    (
        "widgets/prayer-times.widget.toml",
        include_str!("../../../skins/zenith-nova/widgets/prayer-times.widget.toml"),
    ),
    (
        "widgets/weather.widget.toml",
        include_str!("../../../skins/zenith-nova/widgets/weather.widget.toml"),
    ),
    (
        "widgets/animation.widget.toml",
        include_str!("../../../skins/zenith-nova/widgets/animation.widget.toml"),
    ),
    (
        "widgets/world-map.widget.toml",
        include_str!("../../../skins/zenith-nova/widgets/world-map.widget.toml"),
    ),
    (
        "widgets/ip-addresses.widget.toml",
        include_str!("../../../skins/zenith-nova/widgets/ip-addresses.widget.toml"),
    ),
    (
        "widgets/feed-ticker.widget.toml",
        include_str!("../../../skins/zenith-nova/widgets/feed-ticker.widget.toml"),
    ),
    (
        "widgets/wireframe.widget.toml",
        include_str!("../../../skins/zenith-nova/widgets/wireframe.widget.toml"),
    ),
    (
        "widgets/code-scroller.widget.toml",
        include_str!("../../../skins/zenith-nova/widgets/code-scroller.widget.toml"),
    ),
    (
        "widgets/console-runner.widget.toml",
        include_str!("../../../skins/zenith-nova/widgets/console-runner.widget.toml"),
    ),
    (
        "widgets/log-scroller.widget.toml",
        include_str!("../../../skins/zenith-nova/widgets/log-scroller.widget.toml"),
    ),
    (
        "widgets/dock.widget.toml",
        include_str!("../../../skins/zenith-nova/widgets/dock.widget.toml"),
    ),
];

/// Every file of the built-in skin, by its path inside the skin's folder,
/// with its text: what is written to `skins/zenith-nova/`.
pub fn built_in_files() -> impl Iterator<Item = (&'static str, &'static str)> {
    std::iter::once(("skin.toml", MANIFEST)).chain(WIDGETS.iter().copied())
}

/// The built-in skin, read from the copy inside the exe.
pub fn built_in() -> Result<Loaded<(Manifest, Vec<Widget>)>, SkinError> {
    let host = &Host {
        providers: PROVIDERS,
        held_back: &[],
        scripts: &[],
    };
    let manifest = load_manifest(BUILT_IN_ID, "skin.toml", MANIFEST)?;
    let mut warnings = manifest.warnings;
    let mut widgets = Vec::with_capacity(WIDGETS.len());
    for (file, text) in WIDGETS {
        let widget = load_widget(file, text, host)?;
        warnings.extend(widget.warnings);
        widgets.push(widget.value);
    }
    Ok(Loaded {
        value: (manifest.value, widgets),
        warnings,
    })
}
