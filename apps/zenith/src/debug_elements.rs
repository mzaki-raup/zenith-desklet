//! Debug builds only: `ZENITH_DEBUG_ELEMENTS=1` shows a widget holding
//! every element (docs/specs/elements.md §3) in place of the clock, to look
//! at them on the desktop before widget instances exist (FEAT-0022).
//! `=transparent` leaves out the panel behind them. The values are made
//! here from the bus's time, so the meters move once a second, and the
//! frame clock (DESIGN §13.4) runs while they do.

use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use zenith_core::bus::Bus;
use zenith_core::config::Appearance;
use zenith_core::fonts::{Role, UserFonts};
use zenith_core::format::{Format, Locale};
use zenith_core::value::{ImageRef, Key, Table, Value};
use zenith_platform_win::widget::{Frame, PxRect, Tick, WidgetContent};
use zenith_platform_win::{image, system, widget};
use zenith_render::{
    Align, Anim, Animate, ArcMeter, Area, Bar, Chart, ChartStyle, Column, Console, DataTable,
    Direction, Ease, Effect, Element, Fit, Fonts, FrameClock, Glow, Graph, GraphStyle, Group,
    Histogram, Image, Kind, Layout, Length, Scene, Slice, Text, Theme, Thresholds, Token,
};

use crate::definition_widget::{global_theme, log_animation, windows_time_format};

const GB: f64 = 1024.0 * 1024.0 * 1024.0;
/// The widget's size in DIPs.
const SIZE: (f32, f32) = (440.0, 520.0);
/// The picture the image elements show.
const PICTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../assets/icon/png/zenithdesklet-256.png"
);
/// DESIGN §13.4.
const FRAMES_PER_SECOND: u32 = 60;

pub struct DebugElements {
    bus: Arc<Bus>,
    fonts: Fonts,
    scene: Scene,
    appearance: Appearance,
    theme: Theme,
    locale: Locale,
    /// Without the panel, to see the elements over the wallpaper.
    transparent: bool,
    /// The user's setting and Windows' "Animation effects", both on.
    animations: bool,
    /// Filled by the decoding thread.
    picture: Arc<Mutex<Option<Value>>>,
    history: VecDeque<f32>,
    /// The second the history was last added to.
    second: Option<i64>,
    /// What the scene's time and the frame clock's are counted from.
    started: Instant,
    clock: FrameClock,
}

/// The debug widget, if the variable asks for it.
pub fn from_env(
    bus: &Arc<Bus>,
    appearance: Appearance,
    user_fonts: &UserFonts,
) -> Option<DebugElements> {
    let mode = std::env::var("ZENITH_DEBUG_ELEMENTS").ok()?;
    tracing::warn!(target: "render", "debug: showing every element in place of the clock");
    let mut fonts = Fonts::new(
        Box::new(zenith_platform_win::fonts::family_files),
        user_fonts.emoji,
    );
    let scene = Scene::new(elements(), &mut fonts, user_fonts);
    let picture = Arc::new(Mutex::new(None));
    decode_picture(Arc::clone(&picture));
    Some(DebugElements {
        bus: Arc::clone(bus),
        fonts,
        scene,
        appearance,
        theme: global_theme(&appearance),
        locale: windows_locale(),
        transparent: mode == "transparent",
        animations: appearance.animations && system::animations_enabled(),
        picture,
        history: VecDeque::with_capacity(60),
        second: None,
        started: Instant::now(),
        clock: FrameClock::new(FRAMES_PER_SECOND),
    })
}

fn windows_locale() -> Locale {
    Locale {
        time: windows_time_format(),
        short_date: system::short_date_format().unwrap_or_else(|| Locale::fallback().short_date),
    }
}

/// Decodes the picture on a thread of its own and tells the widget when
/// it is there: the UI thread never decodes (docs/specs/elements.md §6).
fn decode_picture(slot: Arc<Mutex<Option<Value>>>) {
    let spawned = std::thread::Builder::new()
        .name("image-decode".into())
        .spawn(move || {
            let value = match image::decode(Path::new(PICTURE)) {
                Ok(decoded) => {
                    ImageRef::new(decoded.width, decoded.height, Arc::from(decoded.rgba))
                        .map(|picture| Value::Image(Arc::new(picture)))
                }
                Err(e) => {
                    tracing::warn!(target: "render", "debug: the picture was not decoded: {e}");
                    Some(Value::Unavailable(Arc::from(e.to_string())))
                }
            };
            *slot.lock().unwrap_or_else(|e| e.into_inner()) = value;
            widget::notify_dirty();
        });
    if let Err(e) = spawned {
        tracing::warn!(target: "render", "debug: no thread to decode the picture on: {e}");
    }
}

fn key(name: &str) -> Option<Key> {
    Some(Key::from(name))
}

fn text(format: &str, bind: &str, change: impl FnOnce(&mut Text)) -> Element {
    // The formats are written here, a few lines down.
    let mut text = Text::new(format).expect("a valid format");
    text.bind = (!bind.is_empty()).then(|| Key::from(bind));
    change(&mut text);
    Element::new(Kind::Text(text))
}

fn group(layout: Layout, gap: f32, children: Vec<Element>) -> Element {
    Element::new(Kind::Group(Group {
        layout,
        padding: 0.0,
        gap,
        children,
    }))
}

fn high(element: Element, dips: f32) -> Element {
    element.at(Area::size(None, Some(Length::Dip(dips))))
}

fn wide(element: Element, dips: f32) -> Element {
    element.at(Area::size(Some(Length::Dip(dips)), None))
}

/// The rows the table and the console show: a new one each second, the
/// newest last, with every level among them.
fn rows(second: i64) -> Value {
    const LEVELS: [&str; 5] = ["info", "info", "warn", "debug", "error"];
    let text = |text: String| Value::Text(Arc::from(text));
    Value::Table(Arc::new(Table {
        columns: vec![Key::from("text"), Key::from("level"), Key::from("load")],
        rows: (second - 11..=second)
            .map(|at| {
                let n = at.rem_euclid(1000);
                vec![
                    text(format!(
                        "Line {n} of a log that runs past the edge of its panel"
                    )),
                    text(LEVELS[at.rem_euclid(5) as usize].to_owned()),
                    Value::Percent(at.rem_euclid(7) as f32 / 7.0),
                ]
            })
            .collect(),
    }))
}

/// `table`, `console`, `chart` and `anim` (FEAT-0050), side by side.
fn lists_and_shapes() -> Vec<Element> {
    let column = |key: &str, title: &str, format: &str| Column {
        key: Key::from(key),
        title: title.to_owned(),
        width: None,
        align: Align::Start,
        // Written here, a few lines down.
        format: Format::parse(format).expect("a valid format"),
        color: None,
    };
    let table = Element::new(Kind::Table(DataTable {
        bind: key("debug.rows"),
        columns: vec![
            column("text", "Line", "{}"),
            Column {
                width: Some(Length::Dip(44.0)),
                color: Some(Token::TextDim),
                ..column("level", "Level", "{}")
            },
            Column {
                width: Some(Length::Dip(40.0)),
                align: Align::End,
                color: Some(Token::Accent),
                ..column("load", "Load", "{:.0}%")
            },
        ],
        ..DataTable::default()
    }));
    let mut console = Console::new("{level} {text}").expect("a valid format");
    console.bind = key("debug.rows");
    let slices = || {
        [
            ("debug.part", Token::Accent),
            ("debug.rest", Token::AccentAlt),
            ("debug.fixed", Token::Warn),
        ]
        .map(|(bind, color)| Slice {
            bind: Key::from(bind),
            color,
        })
        .to_vec()
    };
    let chart = |style| {
        Element::new(Kind::Chart(Chart {
            slices: slices(),
            style,
            ..Chart::default()
        }))
    };
    let anim = |effect| {
        Element::new(Kind::Anim(Anim {
            bind: key("debug.part"),
            ..Anim::new(effect)
        }))
    };
    vec![
        high(
            group(
                Layout::Row,
                10.0,
                vec![table, Element::new(Kind::Console(console))],
            ),
            96.0,
        ),
        high(
            group(
                Layout::Row,
                10.0,
                vec![
                    wide(chart(ChartStyle::Pie), 56.0),
                    wide(chart(ChartStyle::Donut), 56.0),
                    high(chart(ChartStyle::Bar), 10.0),
                    wide(anim(Effect::Pulse), 40.0),
                    wide(anim(Effect::Sweep), 40.0),
                    wide(anim(Effect::Scanline), 40.0),
                    wide(anim(Effect::Rotate), 40.0),
                ],
            ),
            56.0,
        ),
    ]
}

/// Every element, each in more than one form.
fn elements() -> Element {
    let thresholds = Thresholds {
        warn_at: Some(1.0 / 3.0),
        crit_at: Some(2.0 / 3.0),
    };
    // The skin example's (DESIGN §6.4).
    let glow = Some(Glow {
        radius: 6.0,
        strength: 0.6,
    });
    let animate = Some(Animate {
        ease: Ease::OutCubic,
        ms: 400,
    });
    let arc = |segments, thickness| {
        Element::new(Kind::Arc(ArcMeter {
            bind: key("debug.part"),
            segments,
            thickness,
            thresholds,
            glow,
            animate,
            ..ArcMeter::default()
        }))
    };
    let bar = |bind: &str, direction| {
        Element::new(Kind::Bar(Bar {
            bind: key(bind),
            direction,
            thresholds,
            glow,
            animate,
            ..Bar::default()
        }))
    };
    let image = |fit, tint| {
        Element::new(Kind::Image(Image {
            bind: key("debug.picture"),
            fit,
            tint,
        }))
    };
    let history = |kind: Kind| Element::new(kind);
    let mut root = group(
        Layout::Column,
        8.0,
        vec![
            high(
                group(
                    Layout::Row,
                    8.0,
                    vec![
                        text("{}", "time.now", |t| {
                            t.role = Role::WidgetDisplay;
                            t.size = 26.0;
                            t.color = Token::Accent;
                        }),
                        text("{:date}", "time.now", |t| {
                            t.color = Token::TextDim;
                            t.align = Align::End;
                            t.size = 16.0;
                        })
                        .at(Area::size(Some(Length::Percent(40.0)), None)),
                    ],
                ),
                36.0,
            ),
            high(
                group(
                    Layout::Row,
                    10.0,
                    vec![
                        wide(arc(0, 8.0), 72.0),
                        wide(arc(24, 6.0), 72.0),
                        group(
                            Layout::Column,
                            4.0,
                            vec![
                                text("Minute {:.0}%", "debug.part", |t| t.thresholds = thresholds),
                                high(bar("debug.part", Direction::Right), 8.0),
                                text("{debug.used:bytes} / {debug.total:bytes}", "", |t| {
                                    t.color = Token::TextDim;
                                    t.size = 12.0;
                                }),
                                high(
                                    Element::new(Kind::Bar(Bar {
                                        bind: key("debug.used"),
                                        max: 16.0 * GB,
                                        direction: Direction::Left,
                                        color: Token::AccentAlt,
                                        ..Bar::default()
                                    })),
                                    8.0,
                                ),
                            ],
                        ),
                        wide(bar("debug.part", Direction::Up), 10.0),
                        wide(image(Fit::Contain, None), 56.0),
                        wide(image(Fit::Contain, Some(Token::Accent)), 32.0),
                    ],
                ),
                72.0,
            ),
            history(Kind::Graph(Graph {
                bind: key("debug.history"),
                ..Graph::default()
            })),
            history(Kind::Graph(Graph {
                bind: key("debug.history"),
                style: GraphStyle::Area,
                color: Token::Accent,
                ..Graph::default()
            })),
            history(Kind::Histogram(Histogram {
                bind: key("debug.history"),
                ..Histogram::default()
            })),
            group(
                Layout::Grid { columns: 2 },
                8.0,
                vec![
                    text("{}", "debug.name", |t| t.role = Role::WidgetMono),
                    text("Up {debug.up:duration}  {debug.rate:rate}", "", |t| {
                        t.align = Align::End;
                    }),
                    text("Sensor {:.1} \u{00B0}C", "debug.gone", |_| {}),
                    text("Glowing Label", "", |t| {
                        t.align = Align::End;
                        t.color = Token::Accent;
                        t.glow = glow;
                    }),
                ],
            ),
        ],
    );
    if let Kind::Group(group) = &mut root.kind {
        group.padding = 14.0;
        group.children.extend(lists_and_shapes());
    }
    root
}

impl WidgetContent for DebugElements {
    fn tick(&mut self, dpi: u32, redraw: bool) -> Tick<'_> {
        let began = self.started.elapsed();
        let scale = dpi as f32 / 96.0;
        let now = self.bus.get(zenith_providers::time::NOW);
        // How far through the minute it is, and a history that grows by
        // one sample a second.
        let seconds = match &now {
            Some(Value::Time(time)) => Some(time.unix_ms.div_euclid(1000)),
            _ => None,
        };
        if let Some(seconds) = seconds
            && self.second != Some(seconds)
        {
            self.second = Some(seconds);
            if self.history.len() == 60 {
                self.history.pop_front();
            }
            // The second of the hour: an f32 can't tell one second since
            // 1970 from the next.
            let t = seconds.rem_euclid(3600) as f32;
            self.history
                .push_back(0.5 + 0.3 * (t * 0.35).sin() + 0.2 * (t * 1.3).cos());
        }
        let part = seconds.map(|s| s.rem_euclid(60) as f32 / 60.0);
        let history: Arc<[f32]> = self.history.iter().copied().collect();
        let picture = self
            .picture
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let values = |key: &str| -> Option<Value> {
            match key {
                "time.now" => now.clone(),
                "debug.part" => part.map(Value::Percent),
                "debug.history" => Some(Value::Series(Arc::clone(&history))),
                "debug.picture" => picture.clone(),
                "debug.used" => Some(Value::Number(6.5 * GB)),
                "debug.total" => Some(Value::Number(16.0 * GB)),
                "debug.up" => seconds.map(|s| Value::Number(s.rem_euclid(200_000) as f64)),
                "debug.rate" => part.map(|p| Value::Number(f64::from(p) * 5_000_000.0)),
                "debug.name" => Some(Value::Text(Arc::from(
                    "Intel(R) Wi-Fi 6E AX211 160MHz Network Adapter #2",
                ))),
                "debug.gone" => Some(Value::Unavailable(Arc::from("no sensor"))),
                "debug.rows" => seconds.map(rows),
                "debug.rest" => part.map(|p| Value::Percent(1.0 - p)),
                "debug.fixed" => Some(Value::Percent(0.25)),
                _ => None,
            }
        };
        // A solid panel is the background token, opaque.
        let mut background = self.theme.color(Token::Bg);
        background.set_alpha(if self.transparent { 0.0 } else { 1.0 });
        let drawn = self.scene.render(
            &mut self.fonts,
            &zenith_render::Frame {
                theme: &self.theme,
                locale: &self.locale,
                values: &values,
                scale,
                background,
                radius: 0.0,
                now: began,
                animations: self.animations,
                picture: None,
                halo: self.transparent,
                effects: self.animations,
                turning: false,
                scrolling: false,
            },
            (SIZE.0 * scale).round() as u32,
            (SIZE.1 * scale).round() as u32,
        );
        let Some(drawn) = drawn else {
            return Tick {
                frame: None,
                next: None,
            };
        };
        let ended = self.started.elapsed();
        let (next, event) = self.clock.drawn(began, ended, drawn.animating);
        log_animation(
            "debug elements",
            self.clock.is_running(),
            event,
            ended - began,
        );
        Tick {
            frame: (redraw || drawn.changed.is_some()).then(|| Frame {
                width: drawn.pixmap.width(),
                height: drawn.pixmap.height(),
                rgba: drawn.pixmap.data(),
            }),
            next,
        }
    }

    fn snap(
        &mut self,
        proposed: PxRect,
        _work_area: PxRect,
        _others: &[PxRect],
        _dpi: u32,
    ) -> PxRect {
        proposed
    }

    fn locale_changed(&mut self) {
        self.locale = windows_locale();
    }

    fn colors_changed(&mut self) {
        self.theme = global_theme(&self.appearance);
    }

    fn animations_changed(&mut self) {
        let animations = self.appearance.animations && system::animations_enabled();
        if animations != self.animations {
            self.animations = animations;
            tracing::info!(
                target: "activity",
                "animations are {}", if animations { "on" } else { "off" }
            );
        }
    }
}
