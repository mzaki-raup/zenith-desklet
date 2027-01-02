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

/// A line of text an instance of a widget can set: its title.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextChoice {
    /// The instance setting that holds it.
    pub setting: String,
    /// Its name in Settings.
    pub title: String,
    /// What an instance that doesn't set it, or set it to nothing, shows.
    pub default: String,
    /// It is a place on the earth (`zenith_core::place`), not any words.
    pub place: bool,
    /// It is a feed's address (`zenith_core::widget::is_address`).
    pub address: bool,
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
    /// The panel's corner radius in DIPs, and its shape
    /// (docs/specs/panel-shapes.md).
    pub radius: f32,
    pub shape: zenith_core::shape::Shape,
    pub flip: zenith_core::shape::Flip,
    /// What is drawn in the room the shape leaves at its edge
    /// (docs/specs/edge-fillers.md).
    pub filler: zenith_core::filler::Filler,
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
    /// The texts that apply to it.
    pub texts: Vec<TextChoice>,
    /// Which of those settings are in a section of their own in the pane,
    /// and what it is called.
    pub groups: Vec<(String, String)>,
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
/// The items of a dock no user has filled: only their letters.
fn dock_items() -> Value {
    let names = [
        ("Files", 1),
        ("Browser", 3),
        ("Mail", 0),
        ("", 0),
        ("Notes", 0),
        ("Recycle Bin", 0),
    ];
    crate::element::dock_rows(names.map(|(name, windows)| crate::element::DockRow {
        label: name.into(),
        separator: name.is_empty(),
        icon: None,
        gone: name == "Notes",
        windows,
    }))
}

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

/// A console that has done three commands, all of it there at once.
fn terminal_lines() -> Value {
    let text = |text: &str| Value::Text(Arc::from(text));
    let rows = [
        (
            "",
            "ghost@relay.example:~$ netsweep --range 192.0.2.0/24",
            "23u8f1p7k1p12i",
            "",
        ),
        ("", "9 machines answered in 3.8 s", "", "good"),
        (
            "",
            "ghost@relay.example:~$ ping -c 3 192.0.2.77",
            "23u4f1p2k1p1n1p10i",
            "",
        ),
        ("", "64 bytes from 192.0.2.77: time=14.2 ms", "", ""),
        ("", "3 packets sent, 3 received, 0% lost", "", "dim"),
        (
            "",
            "ghost@relay.example:~$ banner-grab 192.0.2.77:4444",
            "23u11f1p15i",
            "",
        ),
        ("", "Not a protocol I know", "", "warn"),
        ("banner", "ACCESS GRANTED", "", "good"),
        ("end", "", "", ""),
    ];
    let names = [
        "kind", "text", "spans", "color", "seconds", "from", "to", "label",
    ];
    let row = |(kind, words, spans, color): (&str, &str, &str, &str)| {
        let none = Value::Number(0.0);
        vec![
            text(kind),
            text(words),
            text(spans),
            text(color),
            none.clone(),
            none.clone(),
            none,
            text("ghost@relay.example:~$ "),
        ]
    };
    Value::Table(Arc::new(Table {
        columns: names.into_iter().map(Key::from).collect(),
        rows: rows.into_iter().map(row).collect(),
    }))
}

/// The weather of [`sample`]: Kuala Lumpur on an afternoon between
/// showers, the 19th of December 2026.
/// A day's prayer times in Kuala Lumpur, at five past two in the afternoon.
fn prayer_sample(name: &str) -> Option<Value> {
    let text = |text: &str| Value::Text(Arc::from(text));
    // Midnight of 2026-12-19 at UTC+8, and so many minutes into it.
    let at = |hour: i64, minute: i64| {
        Value::Time(Time {
            unix_ms: 1_797_609_600_000 + (hour * 60 + minute) * 60_000,
            offset_minutes: 480,
        })
    };
    if let Some(which) = name.strip_prefix("on.") {
        return Some(Value::Number(if which == "dhuhr" { 1.0 } else { 0.0 }));
    }
    if let Some(which) = name.strip_prefix("up.") {
        return Some(Value::Number(if which == "asr" { 1.0 } else { 0.0 }));
    }
    Some(match name {
        "imsak" => at(5, 47),
        "fajr" => at(5, 57),
        "syuruk" => at(7, 12),
        "dhuha" => at(7, 37),
        "dhuhr" => at(13, 13),
        "asr" | "next_at" => at(16, 36),
        "maghrib" => at(19, 10),
        "isha" => at(20, 25),
        "next" => text("Asr"),
        "next_in" => text("In 2 h 31 min"),
        "countdown" => text("02:31:05"),
        "progress" => Value::Number(0.26),
        "areas.0" => text("Kuala Lumpur, Putrajaya"),
        "areas.1" | "areas.2" => text(""),
        "now" => text("dhuhr"),
        "source" => text("JAKIM e-Solat"),
        "zone" => text("WLY01"),
        "hijri" => text("10 Jamadilakhir 1448 AH"),
        _ => return None,
    })
}

fn weather_sample(name: &str) -> Option<Value> {
    let text = |text: &str| Value::Text(Arc::from(text));
    let at = |unix_ms: i64| {
        Value::Time(Time {
            unix_ms,
            offset_minutes: 480,
        })
    };
    if let Some(day) = name.strip_prefix("day.") {
        let (n, what) = day.split_once('.')?;
        let days = [
            ("Sun", "rain", 32.8, 24.0, 0.98),
            ("Mon", "cloud-sun", 33.5, 23.4, 0.48),
            ("Tue", "storm", 33.0, 24.1, 0.82),
            ("Wed", "drizzle", 31.8, 24.4, 0.64),
            ("Thu", "sun", 30.3, 24.3, 0.1),
        ];
        let (day, icon, max, min, rain) = *days.get(n.parse::<usize>().ok()?)?;
        return Some(match what {
            "name" => text(day),
            "icon" => text(icon),
            "max" => Value::Number(max),
            "min" => Value::Number(min),
            "rain" => Value::Percent(rain),
            _ => return None,
        });
    }
    Some(match name {
        "place" => text("Kuala Lumpur"),
        "coords" => text("3.14° N, 101.69° E"),
        "temp" => Value::Number(29.4),
        "feels" => Value::Number(34.1),
        "temp_unit" => text("°C"),
        "wind_unit" => text("km/h"),
        "icon" => text("cloud-sun"),
        "sky" => text("Partly cloudy"),
        "humidity" => Value::Percent(0.74),
        "rain" => Value::Percent(0.6),
        "wind" => Value::Number(14.0),
        "wind_from" => text("SW"),
        // 07:11 and 19:08 on that day.
        "sunrise" => at(1_797_635_460_000),
        "sunset" => at(1_797_678_480_000),
        "aqi" => Value::Number(52.0),
        "age" => text(""),
        _ => return None,
    })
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
    // Any other calendar is drawn as the Gregorian one, but for its date.
    if let Some(rest) = key.strip_prefix("calendar.system.") {
        let (system, name) = rest.split_once('.')?;
        return match name {
            "date" if system == "gregorian" => Some(text("19 December 2026")),
            "date" => Some(text("10 Jamadilakhir 1448 AH")),
            // The Islamic month that began on the 10th.
            "with" => Some(Value::Table(Arc::new(Table {
                columns: vec![Key::from("islamic")],
                rows: (0..42)
                    .map(|cell| match cell {
                        1..=9 => vec![Value::Number(f64::from(cell + 20))],
                        10..=31 => vec![Value::Number(f64::from(cell - 9))],
                        _ => vec![text("")],
                    })
                    .collect(),
            }))),
            name => sample(state, &format!("calendar.{name}")),
        };
    }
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
    if let Some(name) = key.strip_prefix("weather.") {
        return weather_sample(name);
    }
    if let Some(name) = key.strip_prefix("prayer.") {
        return prayer_sample(name);
    }
    Some(match key {
        // 2026-12-19 14:05:09 at UTC+8.
        "time.now" => Value::Time(Time {
            unix_ms: 1_797_660_309_000,
            offset_minutes: 480,
        }),
        "place.title" => text("Kuala Lumpur"),
        "place.coords" => text("3.15° N, 101.70° E"),
        "place.point" => Value::Series(Arc::from([3.15_f32, 101.7])),
        // Addresses kept for examples, none anybody's.
        "ip.local" | "ip.local.all" => {
            let mut rows = vec![
                [
                    "Ethernet",
                    "192.0.2.24",
                    "2001:db8:85a3:8d3:1319:8a2e:370:7348",
                ],
                ["Wi-Fi", "198.51.100.107", "2001:db8::1f"],
            ];
            if key == "ip.local.all" {
                rows.push(["vEthernet (WSL)", "203.0.113.1", ""]);
            }
            Value::Table(Arc::new(Table {
                columns: ["name", "ipv4", "ipv6"].map(Key::from).to_vec(),
                rows: rows.into_iter().map(|row| row.map(text).to_vec()).collect(),
            }))
        }
        "public_ip.address" | "public_ip.shown" => text("203.0.113.42"),
        // Made-up headlines of made-up sites.
        "feed.items" => {
            let rows = [
                [
                    "Harbour bridge reopens after a year of repairs",
                    "Example News",
                    "1",
                ],
                [
                    "Rain expected across the north through Friday",
                    "Daily Sample",
                    "2",
                ],
                [
                    "City library stays open late during exam weeks",
                    "Example News",
                    "3",
                ],
                [
                    "Night market returns to the old town square",
                    "Daily Sample",
                    "4",
                ],
                [
                    "New tram line to the airport opens in March",
                    "Example News",
                    "5",
                ],
            ];
            let row = |[title, source, n]: [&str; 3]| {
                let link = format!("https://news.example/{n}");
                vec![text(title), text(source), text(&link)]
            };
            Value::Table(Arc::new(Table {
                columns: ["title", "source", "link"].map(Key::from).to_vec(),
                rows: rows.into_iter().map(row).collect(),
            }))
        }
        "feed.status" => text(""),
        "time.second" => Value::Number(9.0),
        "time.minute" => Value::Number(5.0),
        "time.hour" => Value::Number(2.0),
        "uptime.days" => Value::Number(12.0),
        "uptime.days_text" => text("12 days"),
        "uptime.hours" => Value::Number(4.0),
        "uptime.minutes" => Value::Number(33.0),
        "uptime.seconds" => Value::Number(21.0),
        "uptime.clock" => text("04:33:21"),
        "uptime.since" => Value::Time(Time {
            unix_ms: 1_796_606_908_000,
            offset_minutes: 480,
        }),
        "uptime.goal" => text("30 days"),
        "uptime.progress" => Value::Percent(0.226),
        "uptime.stage" => text("Long Run"),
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
        "battery.state" => text("On battery"),
        "battery.seconds" => Value::Number(f64::from(charge) * 4.0 * 3600.0),
        "audio.volume" => Value::Percent(0.4),
        "audio.peak" => Value::Percent(loud),
        "audio.state" => text(if state == "crit" { "Muted" } else { "" }),
        "log.lines" => log_lines(),
        "code.lines" => code_lines(),
        "terminal.lines" => terminal_lines(),
        "dock.items" => dock_items(),
        _ => return None,
    })
}
