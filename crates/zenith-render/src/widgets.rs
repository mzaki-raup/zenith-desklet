//! Widget definitions (DESIGN §7, docs/specs/widgets.md). A [`Definition`]
//! is everything one instance of a widget is drawn from: its name, its
//! size, the providers it wants and its tree of elements. It is plain
//! data, made by `zenith-skin` from a skin's widget file and the
//! instance's settings (docs/specs/skin-format.md). A definition names
//! keys and tokens only: it never reads a provider and never makes a
//! colour.

use std::sync::Arc;
use std::time::Duration;

use zenith_core::value::{Key, Table, Time, Value};
use zenith_core::widget::WidgetType;

use crate::element::Element;

/// A provider a widget wants, and how often. Its values are the keys that
/// start with its kind: `cpu` publishes `cpu.total`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub kind: String,
    pub interval: Duration,
}

/// What a click or the mouse wheel on a widget does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Mute or unmute the default output device.
    ToggleMute,
    /// Turn its volume with the wheel.
    ChangeVolume,
}

/// For a widget with a few looks, one at a time (a clock's faces): which
/// they are and which this definition is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Looks {
    /// What the choice is called in a menu and in Settings: "Face".
    pub title: String,
    /// The instance setting that names the look.
    pub setting: String,
    /// Each look's value in that setting, and its name in a list.
    pub options: Vec<(String, String)>,
    /// The one of `options` this definition is.
    pub current: usize,
}

/// An on/off setting of a widget, kept per instance in
/// `[instance.settings]`: Volume's beep.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Switch {
    /// The instance setting that holds it.
    pub setting: String,
    /// Its name in Settings.
    pub title: String,
    /// What an instance that doesn't set it has.
    pub default: bool,
}

/// A whole number an instance of a widget can set, between two bounds: a
/// wireframe's speed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Number {
    /// The instance setting that holds it.
    pub setting: String,
    /// Its name in Settings.
    pub title: String,
    pub min: i64,
    pub max: i64,
    /// What an instance that doesn't set it has.
    pub default: i64,
    /// Written after it: " turns/min".
    pub unit: String,
}

/// A colour an instance of a widget can set: its icons'.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColorChoice {
    /// The instance setting that holds it: `#RRGGBB`, or a theme token.
    pub setting: String,
    /// Its name in Settings.
    pub title: String,
    /// The token an instance that doesn't set it is drawn in.
    pub default: String,
}

/// One instance's widget, ready to be drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct Definition {
    pub widget: WidgetType,
    /// Width and height in DIPs: what a new instance is made at.
    pub size: (f32, f32),
    /// The smallest an instance may be resized to, in DIPs: where nothing
    /// overlaps and no label is cut short (docs/specs/settings-app.md §4.2).
    pub min_size: (f32, f32),
    /// The panel's corner radius in DIPs.
    pub radius: f32,
    pub sources: Vec<Source>,
    pub root: Element,
    pub on_click: Option<Action>,
    pub on_scroll: Option<Action>,
    pub looks: Option<Looks>,
    /// Its other choices, for Settings alone.
    pub choices: Vec<Looks>,
    /// One line on what it shows, for the Widgets page's gallery.
    pub description: String,
    /// The on/off settings that apply to this instance.
    pub switches: Vec<Switch>,
    /// The numbers that apply to it.
    pub numbers: Vec<Number>,
    /// The colours that apply to it.
    pub colors: Vec<ColorChoice>,
    /// Every key the widget can show with any of its settings, each once:
    /// what it subscribes to, so another look has its values at once.
    pub keys: Vec<Key>,
    /// The text values the widget is made from (Disk Space's drive
    /// letters): when one changes, the widget is made again.
    pub rebuilt_on: Vec<Key>,
    /// Drawn with a halo when it has no panel: its `halo` switch, and on
    /// for a widget that has none (docs/specs/elements.md §4.20).
    pub halo: bool,
}

impl Definition {
    /// Every key the widget can show: what it subscribes to.
    pub fn keys(&self) -> &[Key] {
        &self.keys
    }
}

/// Lines as a Log Scroller has them, from two sources, one of them
/// highlighted.
fn log_lines() -> Value {
    let text = |text: &str| Value::Text(Arc::from(text));
    let rows = [
        (
            0,
            "info",
            "system",
            "accent",
            "[7036] Service Control Manager: The Windows Update service entered the running state.",
            "",
        ),
        (
            4,
            "info",
            "web",
            "accent_alt",
            "GET /status 200 in 3 ms",
            "",
        ),
        (
            9,
            "warn",
            "web",
            "accent_alt",
            "GET /report 200 in 4210 ms",
            "",
        ),
        (
            15,
            "error",
            "web",
            "accent_alt",
            "upstream timed out, trying the next one",
            "",
        ),
        (
            16,
            "info",
            "web",
            "accent_alt",
            "backup finished: 128 files",
            "accent",
        ),
        (21, "", "web", "accent_alt", "ready", ""),
    ];
    Value::Table(Arc::new(Table {
        columns: ["time", "level", "tag", "tag_color", "text", "color"]
            .into_iter()
            .map(Key::from)
            .collect(),
        rows: rows
            .into_iter()
            .map(|(second, level, tag, tag_color, line, color)| {
                vec![
                    // From 2026-12-19 14:05:00 at UTC+8.
                    Value::Time(Time {
                        unix_ms: 1_797_660_300_000 + second * 1000,
                        offset_minutes: 480,
                    }),
                    text(level),
                    text(tag),
                    text(tag_color),
                    text(line),
                    text(color),
                ]
            })
            .collect(),
    }))
}

/// Lines as a Code Scroller has them.
fn code_lines() -> Value {
    let rows = [
        ("// What a desklet dreams about.", "31c"),
        ("use std::time::Duration;", "3k12p8t1p"),
        ("", ""),
        (
            "const LISTEN: Duration = Duration::from_millis(250);",
            "5k9p8t3p8t2p11f1p3n2p",
        ),
        ("", ""),
        (
            "pub fn sweep(sky: &[f32]) -> Signal {",
            "3k1p2k1p5f8p3t6p6t2p",
        ),
        ("    let mut best = 0.0;", "4p3k1p3k8p3n1p"),
        ("    for value in sky {", "4p3k7p2k6p"),
        ("        best = value.max(best);", "21p3f7p"),
        ("    }", "5p"),
        ("    match best {", "4p5k7p"),
        (
            "        b if b < 0.05 => Signal::Silence,",
            "10p2k5p4n4p6t2p7t1p",
        ),
        (
            "        _ => Signal::Beacon(\"we are here\"),",
            "13p6t2p6f1p13s2p",
        ),
        ("    }", "5p"),
        ("}", "1p"),
        ("", ""),
        (
            "/* Nobody has answered yet, and the array goes on listening to every channel. */",
            "80c",
        ),
    ];
    let text = |text: &str| Value::Text(Arc::from(text));
    Value::Table(Arc::new(Table {
        columns: ["seq", "number", "text", "spans", "kind"]
            .into_iter()
            .map(Key::from)
            .collect(),
        rows: rows
            .into_iter()
            .enumerate()
            .map(|(n, (line, spans))| {
                vec![
                    Value::Number(n as f64),
                    Value::Number(n as f64 + 1.0),
                    text(line),
                    text(spans),
                    text(""),
                ]
            })
            .collect(),
    }))
}

/// Made-up values to draw a widget with when no provider is asked: the
/// Widgets page's gallery (`normal`) and the golden images. In `state`: `normal`, `warn`,
/// `crit` (a load, a full disk, a low battery, a loud sound) or
/// `unavailable` (every provider faulted or its hardware absent).
pub fn sample(state: &str, key: &str) -> Option<Value> {
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    if state == "unavailable" {
        return Some(Value::Unavailable(Arc::from("unavailable")));
    }
    let (load, full, charge, loud) = match state {
        "warn" => (0.8, 0.9, 0.15, 0.85),
        "crit" => (0.95, 0.97, 0.05, 0.97),
        _ => (0.32, 0.47, 0.76, 0.25),
    };
    let series = |scale: f32, speed: f32| {
        let history: Vec<f32> = (0..60)
            .map(|i| {
                let i = i as f32;
                scale * (0.5 + 0.45 * (i * speed).sin() * (i * 0.11).cos())
            })
            .collect();
        Value::Series(Arc::from(history))
    };
    let text = |text: &str| Value::Text(Arc::from(text));
    // The calendar: December 2026, which starts on a Tuesday, weeks from
    // Monday, today the 19th.
    if let Some(n) = key.strip_prefix("calendar.weekday.") {
        let n: usize = n.parse().ok()?;
        return Some(text(["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"][n]));
    }
    if let Some(n) = key.strip_prefix("calendar.day.") {
        let n: u32 = n.parse().ok()?;
        let shown = (1..=31).contains(&n) && n != 19;
        return Some(text(&if shown { n.to_string() } else { String::new() }));
    }
    if let Some(n) = key.strip_prefix("calendar.today.") {
        return Some(text(if n == "19" { "19" } else { "" }));
    }
    Some(match key {
        // 2026-12-19 14:05:09 at UTC+8.
        "time.now" => Value::Time(Time {
            unix_ms: 1_797_660_309_000,
            offset_minutes: 480,
        }),
        "time.second" => Value::Number(9.0),
        "calendar.title" => text("December 2026"),
        "cpu.total" => Value::Percent(load),
        "memory.percent" => Value::Percent(load + 0.03),
        "gpu.percent" => Value::Percent(load - 0.2),
        "cpu.history" => series(load.min(0.9), 0.37),
        "memory.used" => Value::Number(f64::from(load + 0.03) * 32.0 * GB),
        "memory.total" => Value::Number(32.0 * GB),
        "gpu.memory.used" => Value::Number(3.4 * GB),
        "gpu.memory.total" => Value::Number(12.0 * GB),
        "disks.c.label" => text("Windows"),
        "disks.d.label" => text("A long label for a data volume"),
        "disks.c.percent" => Value::Percent(full),
        "disks.d.percent" => Value::Percent(0.2),
        "disks.c.free" => Value::Number(f64::from(1.0 - full) * 1862.0 * GB),
        "disks.d.free" => Value::Number(0.8 * 931.0 * GB),
        "disks.c.total" => Value::Number(1862.0 * GB),
        "disks.d.total" => Value::Number(931.0 * GB),
        "diskio.read" => Value::Number(42.5 * 1024.0 * 1024.0),
        "diskio.write" => Value::Number(3.2 * 1024.0 * 1024.0),
        "diskio.read.history" => series(60e6, 0.41),
        "diskio.write.history" => series(20e6, 0.23),
        "network.down" => Value::Number(12.3 * 1024.0 * 1024.0),
        "network.up" => Value::Number(640.0 * 1024.0),
        "network.down.history" => series(15e6, 0.31),
        "network.up.history" => series(4e6, 0.47),
        "network.received" => Value::Number(18.4 * GB),
        "network.sent" => Value::Number(2.1 * GB),
        "network.adapters" => text("Ethernet, Intel(R) Wi-Fi 6E AX211 160MHz Network Adapter"),
        "battery.percent" => Value::Percent(charge),
        "battery.state" => text("on battery"),
        "battery.seconds" => Value::Number(f64::from(charge) * 4.0 * 3600.0),
        "audio.volume" => Value::Percent(0.4),
        "audio.peak" => Value::Percent(loud),
        "audio.state" => text(if state == "crit" { "muted" } else { "" }),
        "log.lines" => log_lines(),
        "code.lines" => code_lines(),
        _ => return None,
    })
}
