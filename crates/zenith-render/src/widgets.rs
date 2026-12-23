//! Widget definitions and the seven built-in ones (DESIGN §7,
//! docs/specs/widgets.md). A [`Definition`] is everything a widget type is:
//! its name, its size, the providers it wants and its tree of elements. The
//! built-in ones are written here in Rust; M3's TOML loader makes the same
//! thing from a `.widget.toml`. A definition names keys and tokens only: it
//! never reads a provider and never makes a colour.

use std::sync::Arc;
use std::time::Duration;

use zenith_core::fonts::Role;
use zenith_core::value::{Key, Time, Value};
use zenith_core::widget::{Setting, Settings, TypeId, WidgetType};

use crate::element::{
    Align, Animate, ArcMeter, Area, Bar, Dial, Ease, Element, Glow, Graph, GraphStyle, Group, Kind,
    Layout, Length, Text,
};
use crate::theme::{Thresholds, Token};

/// A provider a widget wants, and how often. Its values are the keys that
/// start with its kind: `cpu` publishes `cpu.total`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Source {
    pub kind: &'static str,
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

/// For a widget whose elements depend on a value: when the text under
/// `key` changes, the widget becomes `build(text)`.
#[derive(Clone, Copy, Debug)]
pub struct Shape {
    pub key: &'static str,
    pub build: fn(&str) -> Definition,
    /// A text whose definition shows every key any other text's can.
    pub widest: &'static str,
}

/// For a widget with a few looks, one at a time (a clock's faces): which
/// they are, which this definition is, and how to make another.
#[derive(Clone, Copy, Debug)]
pub struct Looks {
    /// What the choice is called in a menu and in Settings: "Face".
    pub title: &'static str,
    /// The instance setting that names the look.
    pub setting: &'static str,
    /// Each look's value in that setting, and its name in a list.
    pub options: &'static [(&'static str, &'static str)],
    /// The one of `options` this definition is.
    pub current: usize,
    /// The definition with the look numbered `option`.
    pub build: fn(usize) -> Definition,
}

/// An on/off setting of a widget type, kept per instance in
/// `[instance.settings]`: Volume's beep.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Switch {
    /// The instance setting that holds it.
    pub setting: &'static str,
    /// Its name in Settings.
    pub title: &'static str,
    /// What an instance that doesn't set it has.
    pub default: bool,
}

/// A widget type, ready to be drawn.
#[derive(Clone, Debug)]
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
    pub shape: Option<Shape>,
    pub looks: Option<Looks>,
    /// One line on what it shows, for the Widgets page's gallery.
    pub description: &'static str,
    /// Its on/off settings.
    pub switches: &'static [Switch],
    /// The definition an instance with these settings is drawn from, for a
    /// type whose settings change what it is made of: a clock's face and
    /// its switches. `None` is this definition for every instance.
    pub configure: Option<fn(&Settings) -> Definition>,
}

impl Definition {
    /// Every key the widget can show, each once: what it subscribes to.
    pub fn keys(&self) -> Vec<Key> {
        let mut keys = self.root.keys();
        if let Some(shape) = &self.shape {
            keys.push(Key::from(shape.key));
            keys.extend((shape.build)(shape.widest).root.keys());
            keys.sort();
            keys.dedup();
        }
        if let Some(looks) = &self.looks {
            // Every look's, so another look has its values at once.
            for option in 0..looks.options.len() {
                keys.extend((looks.build)(option).root.keys());
            }
            keys.sort();
            keys.dedup();
        }
        keys
    }
}

const SECOND: Duration = Duration::from_secs(1);
/// Space inside a panel's edge, and its corner radius.
const PAD: f32 = 12.0;
const RADIUS: f32 = 10.0;
/// The skin's glow and move (DESIGN §6.4).
const GLOW: Option<Glow> = Some(Glow {
    radius: 6.0,
    strength: 0.6,
});
const MOVE: Option<Animate> = Some(Animate {
    ease: Ease::OutCubic,
    ms: 400,
});
/// A load that is getting high, and one that is nearly all of it.
const LOAD: Thresholds = Thresholds {
    warn_at: Some(0.75),
    crit_at: Some(0.9),
};

/// The seven built-in widgets, in the order a new desktop shows them.
pub fn built_in() -> Vec<Definition> {
    vec![
        clock(),
        calendar(),
        volume(),
        battery(),
        system_monitor(),
        disk_space("c"),
        network(),
    ]
}

fn definition(name: &str, title: &str, size: (f32, f32), root: Element) -> Definition {
    Definition {
        widget: WidgetType {
            id: TypeId::new(&format!("zenith-nova/{name}")),
            title: title.into(),
            defaults: Settings::new(),
        },
        size,
        min_size: size,
        radius: RADIUS,
        sources: Vec::new(),
        root,
        on_click: None,
        on_scroll: None,
        shape: None,
        looks: None,
        description: match name {
            "clock" => "The time and date, as digits, a dial or a ring of seconds",
            "calendar" => "This month, with today marked",
            "volume" => "The volume and what is playing; the wheel changes it, a click mutes",
            "battery" => "The charge left and the time it will last",
            "system-monitor" => "Processor, memory and graphics load, with a history",
            "disk-space" => "How full each drive is, and how fast they read and write",
            "network" => "Download and upload speed, and the totals since Windows started",
            _ => "",
        },
        switches: &[],
        configure: None,
    }
}

fn source(kind: &'static str, interval: Duration) -> Source {
    Source { kind, interval }
}

/// A text of `size` DIPs in `color`. The formats in this file are written
/// in this file, and a test builds every one of them.
fn text(format: &str, size: f32, color: Token) -> Text {
    let mut text = Text::new(format).expect("a built-in format is valid");
    text.size = size;
    text.color = color;
    text
}

fn el(text: Text) -> Element {
    Element::new(Kind::Text(text))
}

fn key(name: &str) -> Option<Key> {
    Some(Key::from(name))
}

fn group(layout: Layout, padding: f32, gap: f32, children: Vec<Element>) -> Element {
    Element::new(Kind::Group(Group {
        layout,
        padding,
        gap,
        children,
    }))
}

fn column(padding: f32, gap: f32, children: Vec<Element>) -> Element {
    group(Layout::Column, padding, gap, children)
}

fn row(children: Vec<Element>) -> Element {
    group(Layout::Row, 0.0, 0.0, children)
}

/// Children one over another, each filling the group unless it says where
/// it is.
fn layers(children: Vec<Element>) -> Element {
    group(Layout::Absolute, 0.0, 0.0, children)
}

fn high(element: Element, dips: f32) -> Element {
    let w = element.area.w;
    element.at(Area::size(w, Some(Length::Dip(dips))))
}

/// As wide as `percent` of the row it is in.
fn wide(element: Element, percent: f32) -> Element {
    let h = element.area.h;
    element.at(Area::size(Some(Length::Percent(percent)), h))
}

/// The whole of an absolute group, for a text to be centred in.
fn whole() -> Area {
    part(0.0, 100.0)
}

/// The full width of an absolute group, from `y` percent down for
/// `h` percent.
fn part(y: f32, h: f32) -> Area {
    Area::new(
        Length::Percent(0.0),
        Length::Percent(y),
        Length::Percent(100.0),
        Length::Percent(h),
    )
}

fn centred(mut text: Text) -> Text {
    text.align = Align::Center;
    text
}

fn at_end(mut text: Text) -> Text {
    text.align = Align::End;
    text
}

fn display(mut text: Text) -> Text {
    text.role = Role::WidgetDisplay;
    text
}

fn bound(mut text: Text, bind: &str) -> Text {
    text.bind = key(bind);
    text
}

/// The faces a clock can show (DESIGN §7), chosen per instance by its
/// `face` setting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ClockFace {
    /// The time in the display font.
    #[default]
    Digital,
    /// A dial with hour marks and three hands.
    Analog,
    /// The time inside a ring that fills as the minute's seconds pass.
    Ring,
}

impl ClockFace {
    pub const ALL: [Self; 3] = [Self::Digital, Self::Analog, Self::Ring];
    /// The instance setting that names the face.
    pub const SETTING: &'static str = "face";
    /// [`Self::ALL`] as a widget's looks: each face's value and name.
    const OPTIONS: &'static [(&'static str, &'static str)] = &[
        ("digital", "Digital"),
        ("analog", "Analog"),
        ("ring", "Neon Ring"),
    ];

    /// The value written to `layout.toml`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Digital => "digital",
            Self::Analog => "analog",
            Self::Ring => "ring",
        }
    }

    /// The face [`Self::as_str`] names.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|face| face.as_str() == text)
    }

    /// Its name in a menu or a list.
    pub fn title(self) -> &'static str {
        match self {
            Self::Digital => "Digital",
            Self::Analog => "Analog",
            Self::Ring => "Neon Ring",
        }
    }
}

/// A clock's on/off settings (DESIGN §7): the date under every face, and
/// the analog face's hour numbers, hour marks and second hand.
pub const CLOCK_DATE: Switch = Switch {
    setting: "date",
    title: "Show the Date",
    default: true,
};
pub const CLOCK_NUMBERS: Switch = Switch {
    setting: "numbers",
    title: "Hour Numbers",
    default: false,
};
pub const CLOCK_MARKS: Switch = Switch {
    setting: "marks",
    title: "Hour Marks",
    default: true,
};
pub const CLOCK_SECOND_HAND: Switch = Switch {
    setting: "second_hand",
    title: "Second Hand",
    default: true,
};

/// What one clock shows besides its face.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClockOptions {
    pub date: bool,
    pub numbers: bool,
    pub marks: bool,
    pub second_hand: bool,
}

impl Default for ClockOptions {
    fn default() -> Self {
        Self {
            date: CLOCK_DATE.default,
            numbers: CLOCK_NUMBERS.default,
            marks: CLOCK_MARKS.default,
            second_hand: CLOCK_SECOND_HAND.default,
        }
    }
}

/// How much shorter a clock is without its date, in DIPs: the date's
/// line and the gap over it.
const CLOCK_DATE_HIGH: f32 = 24.0;

/// The digital clock: the time in the display font over Windows' short
/// date.
pub fn clock() -> Definition {
    clock_face(ClockFace::Digital)
}

/// The clock with `face`, each over Windows' short date.
pub fn clock_face(face: ClockFace) -> Definition {
    clock_with(face, ClockOptions::default())
}

/// The clock an instance's settings ask for: its `face`, Digital for none
/// or one that isn't a face, and each switch it sets.
pub fn clock_from(settings: &Settings) -> Definition {
    let face = match settings.get(ClockFace::SETTING) {
        Some(Setting::Text(name)) => ClockFace::parse(name).unwrap_or_default(),
        _ => ClockFace::default(),
    };
    let on = |switch: Switch| match settings.get(switch.setting) {
        Some(Setting::Bool(on)) => *on,
        _ => switch.default,
    };
    clock_with(
        face,
        ClockOptions {
            date: on(CLOCK_DATE),
            numbers: on(CLOCK_NUMBERS),
            marks: on(CLOCK_MARKS),
            second_hand: on(CLOCK_SECOND_HAND),
        },
    )
}

/// The clock with `face` and `options`.
pub fn clock_with(face: ClockFace, options: ClockOptions) -> Definition {
    let date = bound(centred(text("{:date}", 13.0, Token::TextDim)), "time.now");
    // Under the face, or nothing.
    let under = |face: Element| {
        let mut rows = vec![face];
        if options.date {
            rows.push(el(date.clone()));
        }
        rows
    };
    let (root, size, min_size) = match face {
        ClockFace::Digital => {
            let time = bound(
                centred(display(text("{:time}", 24.0, Token::Accent))),
                "time.now",
            );
            (
                column(PAD, 4.0, under(high(el(time), 36.0))),
                (272.0, 88.0),
                (170.0, 84.0),
            )
        }
        ClockFace::Analog => {
            let dial = Element::new(Kind::Dial(Dial {
                bind: key("time.now"),
                seconds: options.second_hand,
                numbers: options.numbers,
                marks: options.marks,
                ..Dial::default()
            }));
            (
                column(PAD, 6.0, under(dial)),
                (200.0, 216.0),
                (120.0, 136.0),
            )
        }
        ClockFace::Ring => {
            // A segment a second, from twelve o'clock; it empties as the
            // minute turns over.
            let seconds = Element::new(Kind::Arc(ArcMeter {
                bind: key("time.second"),
                min: 0.0,
                max: 60.0,
                start_angle: -90.0,
                sweep: 360.0,
                thickness: 5.0,
                segments: 60,
                color: Token::AccentAlt,
                glow: GLOW,
                ..ArcMeter::default()
            }));
            let time = bound(
                centred(display(text("{:time}", 15.0, Token::Accent))),
                "time.now",
            );
            let ring = layers(vec![seconds, el(time).at(whole())]);
            (
                column(PAD, 6.0, under(ring)),
                (200.0, 216.0),
                (170.0, 186.0),
            )
        }
    };
    // Without the date it is that much shorter, at every size.
    let less = if options.date { 0.0 } else { CLOCK_DATE_HIGH };
    let mut definition = definition("clock", "Clock", (size.0, size.1 - less), root);
    definition.min_size = (min_size.0, min_size.1 - less);
    definition.switches = match face {
        ClockFace::Analog => &[CLOCK_DATE, CLOCK_NUMBERS, CLOCK_MARKS, CLOCK_SECOND_HAND],
        ClockFace::Digital | ClockFace::Ring => &[CLOCK_DATE],
    };
    definition.configure = Some(clock_from);
    definition.widget.defaults.insert(
        ClockFace::SETTING.into(),
        Setting::Text(face.as_str().into()),
    );
    definition.sources = vec![source("time", SECOND)];
    definition.looks = Some(Looks {
        title: "Face",
        setting: ClockFace::SETTING,
        options: ClockFace::OPTIONS,
        current: ClockFace::ALL
            .iter()
            .position(|&f| f == face)
            .unwrap_or_default(),
        build: |option| clock_face(ClockFace::ALL.get(option).copied().unwrap_or_default()),
    });
    definition
}

/// This month as a grid, today in the accent colour.
pub fn calendar() -> Definition {
    let title = centred(display(text("{calendar.title}", 14.0, Token::Accent)));
    let heads = (0..7)
        .map(|n| {
            el(centred(text(
                &format!("{{calendar.weekday.{n}}}"),
                11.0,
                Token::TextDim,
            )))
        })
        .collect();
    // Each cell holds two texts, of which one is empty: the day as any
    // other, or as today.
    let cells = (0..42)
        .map(|n| {
            layers(vec![
                el(centred(text(
                    &format!("{{calendar.day.{n}}}"),
                    12.0,
                    Token::Text,
                )))
                .at(whole()),
                el(centred(display(text(
                    &format!("{{calendar.today.{n}}}"),
                    12.0,
                    Token::Accent,
                ))))
                .at(whole()),
            ])
        })
        .collect();
    let root = column(
        PAD,
        6.0,
        vec![
            high(el(title), 22.0),
            high(group(Layout::Grid { columns: 7 }, 0.0, 2.0, heads), 16.0),
            group(Layout::Grid { columns: 7 }, 0.0, 2.0, cells),
        ],
    );
    let mut definition = definition("calendar", "Calendar", (272.0, 236.0), root);
    definition.min_size = (190.0, 180.0);
    definition.sources = vec![source("calendar", Duration::from_secs(3600))];
    definition
}

/// A segmented ring for `bind` with its figure in the middle and `name`
/// in the ring's gap.
fn ring(name: &str, bind: &str) -> Element {
    let arc = Element::new(Kind::Arc(ArcMeter {
        bind: key(bind),
        thickness: 6.0,
        segments: 32,
        thresholds: LOAD,
        glow: GLOW,
        animate: MOVE,
        ..ArcMeter::default()
    }));
    let mut figure = bound(centred(display(text("{:.0}%", 16.0, Token::Text))), bind);
    figure.thresholds = LOAD;
    layers(vec![
        arc,
        el(figure).at(whole()),
        el(centred(text(name, 10.0, Token::TextDim))).at(part(80.0, 20.0)),
    ])
}

/// Processor, memory and graphics load as rings, the processor's last
/// minute as a graph, and the memory in use.
pub fn system_monitor() -> Definition {
    let rings = group(
        Layout::Row,
        0.0,
        8.0,
        vec![
            ring("CPU", "cpu.total"),
            ring("RAM", "memory.percent"),
            ring("GPU", "gpu.percent"),
        ],
    );
    let history = Element::new(Kind::Graph(Graph {
        bind: key("cpu.history"),
        style: GraphStyle::Area,
        min: Some(0.0),
        max: Some(1.0),
        color: Token::Accent,
        ..Graph::default()
    }));
    let memory = text(
        "RAM {memory.used:bytes} / {memory.total:bytes}",
        11.0,
        Token::TextDim,
    );
    let graphics = at_end(text(
        "GPU {gpu.memory.used:bytes} / {gpu.memory.total:bytes}",
        11.0,
        Token::TextDim,
    ));
    let root = column(
        PAD,
        8.0,
        vec![
            high(rings, 92.0),
            history,
            high(
                row(vec![wide(el(memory), 50.0), wide(el(graphics), 50.0)]),
                14.0,
            ),
        ],
    );
    let mut definition = definition("system-monitor", "System Monitor", (320.0, 200.0), root);
    definition.min_size = (310.0, 155.0);
    definition.sources = vec![
        source("cpu", SECOND),
        source("memory", SECOND),
        source("gpu", SECOND),
    ];
    definition
}

/// The drive letters in `letters` (`C D E`, as `disks.letters` holds
/// them), lower case, each once and in order.
fn drive_letters(letters: &str) -> Vec<char> {
    let mut found: Vec<char> = letters
        .chars()
        .filter(char::is_ascii_alphabetic)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    found.sort_unstable();
    found.dedup();
    found
}

/// A bar for each volume in `letters` (`C D E`, as `disks.letters` holds
/// them) with what is free on it, and all disks' reading and writing. The
/// widget is as tall as its volumes need, and becomes another when the
/// set of volumes changes.
pub fn disk_space(letters: &str) -> Definition {
    const VOLUME: f32 = 26.0;
    const GAP: f32 = 8.0;
    const RATES: f32 = 14.0;
    const GRAPH: f32 = 30.0;
    let letters = drive_letters(letters);
    let mut children: Vec<Element> = letters
        .iter()
        .map(|&l| {
            let name = text(
                &format!("{}: {{disks.{l}.label}}", l.to_ascii_uppercase()),
                12.0,
                Token::Text,
            );
            let free = at_end(text(
                &format!("{{disks.{l}.free:bytes}} free of {{disks.{l}.total:bytes}}"),
                11.0,
                Token::TextDim,
            ));
            let bar = Element::new(Kind::Bar(Bar {
                bind: key(&format!("disks.{l}.percent")),
                thresholds: Thresholds {
                    warn_at: Some(0.85),
                    crit_at: Some(0.95),
                },
                glow: GLOW,
                animate: MOVE,
                ..Bar::default()
            }));
            high(
                column(
                    0.0,
                    4.0,
                    vec![
                        high(row(vec![wide(el(name), 40.0), wide(el(free), 60.0)]), 16.0),
                        high(bar, 6.0),
                    ],
                ),
                VOLUME,
            )
        })
        .collect();
    let graph = |bind: &str, style, color| {
        Element::new(Kind::Graph(Graph {
            bind: key(bind),
            style,
            color,
            ..Graph::default()
        }))
    };
    children.push(high(
        row(vec![
            wide(
                el(text("Read {diskio.read:rate}", 11.0, Token::Accent)),
                50.0,
            ),
            wide(
                el(at_end(text(
                    "Write {diskio.write:rate}",
                    11.0,
                    Token::AccentAlt,
                ))),
                50.0,
            ),
        ]),
        RATES,
    ));
    children.push(high(
        layers(vec![
            graph("diskio.read.history", GraphStyle::Area, Token::Accent),
            graph("diskio.write.history", GraphStyle::Line, Token::AccentAlt),
        ]),
        GRAPH,
    ));
    let volumes = letters.len() as f32;
    let height = 2.0 * PAD + volumes * (VOLUME + GAP) + RATES + GAP + GRAPH;
    let mut definition = definition(
        "disk-space",
        "Disk Space",
        (300.0, height),
        column(PAD, GAP, children),
    );
    // Every part but the graph has a fixed height: the volumes set it.
    definition.min_size = (280.0, height);
    definition.sources = vec![
        source("disks", Duration::from_secs(30)),
        source("diskio", SECOND),
    ];
    definition.shape = Some(Shape {
        key: "disks.letters",
        build: disk_space,
        widest: "A B C D E F G H I J K L M N O P Q R S T U V W X Y Z",
    });
    definition
}

/// What is coming in and going out, the last minute of both as graphs,
/// and the totals since the start.
pub fn network() -> Definition {
    let graph = |bind: &str, style, color| {
        Element::new(Kind::Graph(Graph {
            bind: key(bind),
            style,
            color,
            ..Graph::default()
        }))
    };
    let root = column(
        PAD,
        6.0,
        vec![
            high(
                row(vec![
                    wide(
                        el(text("Down {network.down:rate}", 12.0, Token::Accent)),
                        50.0,
                    ),
                    wide(
                        el(at_end(text("Up {network.up:rate}", 12.0, Token::AccentAlt))),
                        50.0,
                    ),
                ]),
                16.0,
            ),
            layers(vec![
                graph("network.down.history", GraphStyle::Area, Token::Accent),
                graph("network.up.history", GraphStyle::Line, Token::AccentAlt),
            ]),
            high(
                row(vec![
                    wide(
                        el(text(
                            "Received {network.received:bytes}",
                            11.0,
                            Token::TextDim,
                        )),
                        50.0,
                    ),
                    wide(
                        el(at_end(text(
                            "Sent {network.sent:bytes}",
                            11.0,
                            Token::TextDim,
                        ))),
                        50.0,
                    ),
                ]),
                14.0,
            ),
            high(el(text("{network.adapters}", 11.0, Token::TextDim)), 14.0),
        ],
    );
    let mut definition = definition("network", "Network", (300.0, 160.0), root);
    definition.min_size = (250.0, 96.0);
    definition.sources = vec![source("network", SECOND)];
    definition
}

/// The charge as a ring that warns as it runs low, what the battery is
/// doing and how long it will last.
pub fn battery() -> Definition {
    // Low is what warns: `crit_at` under `warn_at`.
    let low = Thresholds {
        warn_at: Some(0.2),
        crit_at: Some(0.1),
    };
    let arc = Element::new(Kind::Arc(ArcMeter {
        bind: key("battery.percent"),
        thickness: 8.0,
        thresholds: low,
        glow: GLOW,
        animate: MOVE,
        ..ArcMeter::default()
    }));
    let mut figure = bound(
        centred(display(text("{:.0}%", 22.0, Token::Text))),
        "battery.percent",
    );
    figure.thresholds = low;
    let parts = vec![
        arc,
        el(figure).at(part(28.0, 30.0)),
        el(centred(text("{battery.state}", 11.0, Token::TextDim))).at(part(56.0, 14.0)),
        el(centred(text(
            "{battery.seconds:duration}",
            11.0,
            Token::TextDim,
        )))
        .at(part(82.0, 14.0)),
    ];
    let root = group(Layout::Absolute, PAD, 0.0, parts);
    let mut definition = definition("battery", "Battery", (160.0, 160.0), root);
    definition.min_size = (100.0, 124.0);
    // Sampled when Windows reports a change; the interval is not used.
    definition.sources = vec![source("battery", Duration::from_secs(60))];
    definition
}

/// The volume as a bar, with what is playing as a level under it. The
/// wheel turns the volume and a click mutes.
pub fn volume() -> Definition {
    let bar = |bind: &str, color, thresholds, animate| {
        Element::new(Kind::Bar(Bar {
            bind: key(bind),
            color,
            thresholds,
            glow: GLOW,
            animate,
            ..Bar::default()
        }))
    };
    let figure = bound(
        at_end(display(text("{:.0}%", 16.0, Token::Accent))),
        "audio.volume",
    );
    let root = column(
        PAD,
        8.0,
        vec![
            high(
                row(vec![
                    wide(el(text("Volume", 12.0, Token::TextDim)), 34.0),
                    wide(el(centred(text("{audio.state}", 12.0, Token::Warn))), 32.0),
                    wide(el(figure), 34.0),
                ]),
                22.0,
            ),
            high(
                bar(
                    "audio.volume",
                    Token::Accent,
                    Thresholds::default(),
                    Some(Animate {
                        ease: Ease::OutCubic,
                        ms: 150,
                    }),
                ),
                8.0,
            ),
            // What is playing: it jumps with the sound, as a level meter
            // does.
            high(
                bar(
                    "audio.peak",
                    Token::AccentAlt,
                    Thresholds {
                        warn_at: Some(0.8),
                        crit_at: Some(0.95),
                    },
                    None,
                ),
                4.0,
            ),
        ],
    );
    let mut definition = definition("volume", "Volume", (240.0, 84.0), root);
    definition.min_size = (165.0, 80.0);
    definition.sources = vec![source("audio", Duration::from_millis(66))];
    definition.on_click = Some(Action::ToggleMute);
    definition.on_scroll = Some(Action::ChangeVolume);
    definition.switches = &[BEEP];
    definition
        .widget
        .defaults
        .insert(BEEP.setting.into(), Setting::Bool(BEEP.default));
    definition
}

/// Whether Volume sounds the new volume once the wheel has rested
/// (docs/specs/widgets.md).
pub const BEEP: Switch = Switch {
    setting: "beep",
    title: "Beep When the Wheel Changes the Volume",
    default: true,
};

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
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_are_seven_built_in_widgets_each_with_its_own_type() {
        let all = built_in();
        let mut ids: Vec<&str> = all.iter().map(|d| d.widget.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "zenith-nova/clock",
                "zenith-nova/calendar",
                "zenith-nova/volume",
                "zenith-nova/battery",
                "zenith-nova/system-monitor",
                "zenith-nova/disk-space",
                "zenith-nova/network",
            ]
        );
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 7);
        for definition in &all {
            assert!(!definition.widget.title.is_empty());
            assert!(definition.size.0 > 0.0 && definition.size.1 > 0.0);
            let (min, size) = (definition.min_size, definition.size);
            assert!(min.0 > 0.0 && min.1 > 0.0, "{}", definition.widget.id);
            assert!(
                min.0 <= size.0 && min.1 <= size.1,
                "{}",
                definition.widget.id
            );
        }
    }

    /// A widget subscribes to its values through its sources, so a key no
    /// source of its own publishes would never arrive.
    #[test]
    fn every_key_a_widget_shows_comes_from_one_of_its_sources() {
        for definition in built_in() {
            let keys = definition.keys();
            assert!(!keys.is_empty(), "{}", definition.widget.id);
            for key in keys {
                let kind = key.split('.').next().unwrap_or("");
                assert!(
                    definition.sources.iter().any(|s| s.kind == kind),
                    "{}: {key} has no source",
                    definition.widget.id
                );
            }
        }
    }

    #[test]
    fn a_clocks_settings_choose_its_date_its_numbers_and_its_second_hand() {
        fn find(element: &Element, wanted: &dyn Fn(&Kind) -> bool) -> bool {
            wanted(&element.kind)
                || matches!(&element.kind, Kind::Group(g) if g.children.iter().any(|c| find(c, wanted)))
        }
        let dated = |d: &Definition| {
            find(&d.root, &|k| {
                // The date is the one text in label colour at its size.
                matches!(k, Kind::Text(t) if t.size == 13.0 && t.color == Token::TextDim)
            })
        };
        let dial = |d: &Definition, wanted: fn(&Dial) -> bool| {
            find(&d.root, &|k| matches!(k, Kind::Dial(dial) if wanted(dial)))
        };
        // Nothing set is the clock as it always was, whatever the face.
        for face in ClockFace::ALL {
            let settings = Settings::from([(
                ClockFace::SETTING.to_owned(),
                Setting::Text(face.as_str().into()),
            )]);
            let plain = clock_from(&settings);
            assert_eq!(plain.root, clock_face(face).root, "{face:?}");
            assert_eq!(plain.size, clock_face(face).size);
            assert!(dated(&plain));
            // Only the dial has numbers and a second hand to switch.
            let names: Vec<_> = plain.switches.iter().map(|s| s.setting).collect();
            match face {
                ClockFace::Analog => {
                    assert_eq!(names, ["date", "numbers", "marks", "second_hand"]);
                }
                _ => assert_eq!(names, ["date"]),
            }
            // Without the date it is shorter by the date's line, at its
            // minimum too, and the date is gone.
            let mut off = settings.clone();
            off.insert("date".into(), Setting::Bool(false));
            let bare = clock_from(&off);
            assert!(!dated(&bare), "{face:?}");
            assert_eq!(bare.size, (plain.size.0, plain.size.1 - CLOCK_DATE_HIGH));
            assert_eq!(
                bare.min_size,
                (plain.min_size.0, plain.min_size.1 - CLOCK_DATE_HIGH)
            );
            assert!(bare.configure.is_some());
        }
        let analog = |pairs: &[(&str, bool)]| {
            let mut settings =
                Settings::from([("face".to_owned(), Setting::Text("analog".into()))]);
            for (name, on) in pairs {
                settings.insert((*name).to_owned(), Setting::Bool(*on));
            }
            clock_from(&settings)
        };
        assert!(dial(&analog(&[]), |d| !d.numbers && d.seconds && d.marks));
        assert!(dial(&analog(&[("marks", false)]), |d| !d.marks));
        assert!(dial(&analog(&[("numbers", true)]), |d| d.numbers && d.seconds));
        assert!(dial(&analog(&[("second_hand", false)]), |d| !d.seconds));
        // A face that isn't one, and a switch that isn't on or off, are
        // the defaults.
        let odd = Settings::from([
            ("face".to_owned(), Setting::Text("sundial".into())),
            ("date".to_owned(), Setting::Text("no".into())),
        ]);
        assert_eq!(clock_from(&odd).root, clock().root);
    }

    #[test]
    fn a_clock_has_three_faces_each_named_in_its_defaults() {
        assert_eq!(clock().root, clock_face(ClockFace::Digital).root);
        for (i, face) in ClockFace::ALL.into_iter().enumerate() {
            assert_eq!(ClockFace::parse(face.as_str()), Some(face));
            let definition = clock_face(face);
            // Its looks are the faces, in order, and it is the one it says.
            let looks = definition.looks.expect("a clock has looks");
            assert_eq!(looks.options[i], (face.as_str(), face.title()));
            assert_eq!(looks.options.len(), ClockFace::ALL.len());
            assert_eq!((looks.current, looks.setting), (i, "face"));
            assert_eq!((looks.build)(i).root, definition.root);
            assert_eq!(definition.widget.id.as_str(), "zenith-nova/clock");
            assert_eq!(
                definition.widget.defaults.get(ClockFace::SETTING),
                Some(&Setting::Text(face.as_str().into()))
            );
            // Every face shows the time; all its keys come from `time`.
            let keys = definition.keys();
            assert!(keys.iter().any(|k| &**k == "time.now"), "{face:?}");
            assert!(keys.iter().all(|k| k.starts_with("time.")), "{face:?}");
            // And every other face's too: the ring's seconds are there
            // the moment it is chosen.
            assert!(keys.iter().any(|k| &**k == "time.second"), "{face:?}");
        }
        assert_eq!(ClockFace::parse("sundial"), None);
        let has = |face, wanted: fn(&Kind) -> bool| {
            fn any(element: &Element, wanted: fn(&Kind) -> bool) -> bool {
                wanted(&element.kind)
                    || matches!(&element.kind, Kind::Group(g) if g.children.iter().any(|c| any(c, wanted)))
            }
            any(&clock_face(face).root, wanted)
        };
        assert!(has(ClockFace::Analog, |k| matches!(k, Kind::Dial(_))));
        assert!(has(ClockFace::Ring, |k| matches!(k, Kind::Arc(_))));
        assert!(!has(ClockFace::Digital, |k| matches!(
            k,
            Kind::Dial(_) | Kind::Arc(_)
        )));
    }

    #[test]
    fn the_calendar_has_a_title_seven_heads_and_forty_two_days() {
        let keys = calendar().keys();
        assert_eq!(keys.len(), 1 + 7 + 42 * 2);
        for name in [
            "calendar.title",
            "calendar.weekday.6",
            "calendar.day.0",
            "calendar.today.41",
        ] {
            assert!(keys.iter().any(|k| &**k == name), "{name}");
        }
    }

    #[test]
    fn disk_space_has_a_bar_for_each_volume_and_grows_with_them() {
        let one = disk_space("C");
        let three = disk_space("C D E");
        assert!(one.root.keys().iter().any(|k| &**k == "disks.c.percent"));
        assert!(!one.root.keys().iter().any(|k| &**k == "disks.d.percent"));
        assert!(three.root.keys().iter().any(|k| &**k == "disks.e.free"));
        assert!(three.size.1 > one.size.1);
        assert_eq!(three.size.0, one.size.0);
        // Whatever the text holds, a volume is shown once.
        assert_eq!(disk_space("c C, c").size, one.size);
        // It subscribes to every volume it may come to show.
        let shape = one.shape.expect("it follows the volumes");
        assert_eq!(shape.key, "disks.letters");
        let keys = disk_space("C").keys();
        assert!(keys.iter().any(|k| &**k == "disks.z.label"));
        assert!(keys.iter().any(|k| &**k == "disks.letters"));
    }

    #[test]
    fn only_the_volume_widget_acts_on_a_click_or_the_wheel() {
        for definition in built_in() {
            let acts = definition.widget.id.name() == "volume";
            assert_eq!(
                definition.on_click.is_some(),
                acts,
                "{}",
                definition.widget.id
            );
            assert_eq!(
                definition.on_scroll.is_some(),
                acts,
                "{}",
                definition.widget.id
            );
        }
        assert_eq!(volume().on_click, Some(Action::ToggleMute));
        assert_eq!(volume().on_scroll, Some(Action::ChangeVolume));
    }

    #[test]
    fn the_battery_warns_as_it_runs_low() {
        let Kind::Group(group) = battery().root.kind else {
            panic!("a group");
        };
        let Kind::Arc(arc) = &group.children[0].kind else {
            panic!("an arc first");
        };
        assert_eq!(arc.thresholds.token(0.5, Token::Accent), Token::Accent);
        assert_eq!(arc.thresholds.token(0.15, Token::Accent), Token::Warn);
        assert_eq!(arc.thresholds.token(0.05, Token::Accent), Token::Crit);
    }
}
