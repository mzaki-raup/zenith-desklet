//! Golden images of every element, and of every built-in widget in each
//! of its states, at 1.0, 1.5 and 2.0 scale with fixed values
//! (docs/specs/elements.md §9, docs/specs/widgets.md). Only bundled fonts
//! are used, so every machine draws the same pixels.
//!
//! After a deliberate change to how something is drawn, look at the new
//! pictures and rewrite the goldens:
//!
//! ```text
//! ZENITH_UPDATE_GOLDEN=1 cargo test -p zenith-render --test golden
//! ```

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use tiny_skia::Pixmap;
use zenith_core::filler::{EDGE_FILLER, Filler};
use zenith_core::fonts::{Role, UserFonts};
use zenith_core::format::Format;
use zenith_core::format::Locale;
use zenith_core::shape::{FLIP_ACROSS, FLIP_DOWN, Flip, Shape as PanelShape};
use zenith_core::value::{ImageRef, Key, Table, Value};
use zenith_core::widget::{Setting, Settings};
use zenith_render::{
    Align, Anim, ArcMeter, Area, Bar, Chart, ChartStyle, Column, Console, DataTable, Definition,
    Direction, Dock, Edge, Effect, Element, Fit, FolderCards, FolderEntry, FolderHit, FolderView,
    Fonts, Frame, Glyph, Graph, GraphStyle, Group, Histogram, Icon, Image, Kind, Layout, Length,
    LetGo, Opening, Scene, Shape, Slice, Spread, Text, Theme, Thresholds, Token, Wireframe,
    widgets,
};

/// The canvas, in DIPs.
const W: f32 = 200.0;
const H: f32 = 100.0;
const SCALES: [(f32, &str); 3] = [(1.0, "1.0"), (1.5, "1.5"), (2.0, "2.0")];

/// A channel may differ by this much, for the last bit of a blend.
const TOLERANCE: u8 = 2;
/// And this part of the pixels may differ by more.
const MAY_DIFFER: f64 = 0.001;

fn golden_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden")
}

fn key(name: &str) -> Option<Key> {
    Some(Key::from(name))
}

/// The fixed values every golden is drawn with.
fn value(key: &str) -> Option<Value> {
    let history: Vec<f32> = (0..40)
        .map(|i| 0.5 + 0.45 * (i as f32 * 0.37).sin() * (i as f32 * 0.11).cos())
        .collect();
    Some(match key {
        "low" => Value::Percent(0.3),
        "warn" => Value::Percent(0.8),
        "crit" => Value::Percent(0.95),
        "used" => Value::Number(6.5 * 1024.0 * 1024.0 * 1024.0),
        "total" => Value::Number(16.0 * 1024.0 * 1024.0 * 1024.0),
        "name" => Value::Text(Arc::from("A long adapter name that will not fit")),
        "gone" => Value::Unavailable(Arc::from("no sensor")),
        "history" => Value::Series(Arc::from(history)),
        "picture" => picture(),
        "rows" => rows(),
        "part.a" => Value::Number(5.0),
        "part.b" => Value::Number(3.0),
        "part.c" => Value::Number(2.0),
        _ => return None,
    })
}

/// Seven rows of a name, a level and a load: more than the canvas holds.
fn rows() -> Value {
    let of = [
        ("System Idle Process", "info", 0.62),
        ("A process whose name is far too long to fit", "warn", 0.21),
        ("explorer.exe", "error", 0.09),
        ("svchost.exe", "debug", 0.04),
        ("audiodg.exe", "info", 0.02),
        ("dwm.exe", "WARNING", 0.01),
        ("ZenithDesklet.exe", "", 0.0),
    ];
    Value::Table(Arc::new(Table {
        columns: vec![Key::from("name"), Key::from("level"), Key::from("load")],
        rows: of
            .iter()
            .map(|(name, level, load)| {
                vec![
                    Value::Text(Arc::from(*name)),
                    Value::Text(Arc::from(*level)),
                    Value::Percent(*load),
                ]
            })
            .collect(),
    }))
}

/// A 16 by 16 picture: colours across, fading out downwards.
fn picture() -> Value {
    let mut rgba = Vec::with_capacity(16 * 16 * 4);
    for y in 0..16u32 {
        for x in 0..16u32 {
            let alpha = 255 - y * 12;
            let (r, g, b) = (x * 17, 255 - x * 17, 128);
            // Premultiplied.
            rgba.extend([r, g, b].map(|c| (c * alpha / 255) as u8));
            rgba.push(alpha as u8);
        }
    }
    Value::Image(Arc::new(
        ImageRef::new(16, 16, Arc::from(rgba)).expect("16 by 16 pixels"),
    ))
}

fn thresholds() -> Thresholds {
    Thresholds {
        warn_at: Some(0.75),
        crit_at: Some(0.9),
    }
}

fn group(layout: Layout, children: Vec<Element>) -> Element {
    Element::new(Kind::Group(Group {
        layout,
        padding: 10.0,
        gap: 8.0,
        children,
    }))
}

fn text(format: &str, bind: &str, change: impl FnOnce(&mut Text)) -> Element {
    let mut text = Text::new(format).expect("a valid format");
    text.bind = (!bind.is_empty()).then(|| Key::from(bind));
    change(&mut text);
    Element::new(Kind::Text(text))
}

fn text_scene() -> Element {
    let mut lines = text_lines();
    // Four lines need most of the canvas.
    if let Kind::Group(group) = &mut lines.kind {
        group.padding = 6.0;
        group.gap = 2.0;
    }
    lines
}

fn text_lines() -> Element {
    group(
        Layout::Column,
        vec![
            text("{:.0}%", "crit", |t| {
                t.role = Role::WidgetDisplay;
                t.size = 26.0;
                t.color = Token::Accent;
                t.thresholds = thresholds();
                t.align = Align::Center;
            }),
            text("{used:bytes} / {total:bytes}", "", |t| t.align = Align::End),
            text("{}", "name", |t| t.color = Token::TextDim),
            text("{:.1} °C", "gone", |t| t.role = Role::WidgetMono),
        ],
    )
}

fn bar_scene() -> Element {
    let bar = |bind: &str, direction, radius| {
        Element::new(Kind::Bar(Bar {
            bind: key(bind),
            direction,
            radius,
            thresholds: thresholds(),
            ..Bar::default()
        }))
    };
    group(
        Layout::Row,
        vec![
            group(
                Layout::Column,
                vec![
                    bar("low", Direction::Right, None),
                    bar("warn", Direction::Left, Some(2.0)),
                    bar("crit", Direction::Right, Some(0.0)),
                    bar("gone", Direction::Right, None),
                ],
            ),
            bar("low", Direction::Up, None).at(Area::size(Some(Length::Dip(12.0)), None)),
            bar("warn", Direction::Down, Some(0.0)).at(Area::size(Some(Length::Dip(12.0)), None)),
        ],
    )
}

fn arc_scene() -> Element {
    let arc = |bind: &str, segments, thickness| {
        Element::new(Kind::Arc(ArcMeter {
            bind: key(bind),
            segments,
            thickness,
            thresholds: thresholds(),
            ..ArcMeter::default()
        }))
    };
    group(
        Layout::Row,
        vec![
            arc("low", 0, 8.0),
            arc("warn", 24, 6.0),
            arc("crit", 0, 3.0),
            arc("gone", 12, 8.0),
        ],
    )
}

fn graph_scene() -> Element {
    let graph = |bind: &str, style| {
        Element::new(Kind::Graph(Graph {
            bind: key(bind),
            style,
            ..Graph::default()
        }))
    };
    group(
        Layout::Column,
        vec![
            graph("history", GraphStyle::Line),
            graph("history", GraphStyle::Area),
            graph("gone", GraphStyle::Line).at(Area::size(None, Some(Length::Dip(8.0)))),
        ],
    )
}

fn histogram_scene() -> Element {
    let histogram = |bind: &str, gap, color| {
        Element::new(Kind::Histogram(Histogram {
            bind: key(bind),
            gap,
            color,
            ..Histogram::default()
        }))
    };
    group(
        Layout::Column,
        vec![
            histogram("history", 1.0, Token::AccentAlt),
            histogram("history", 0.0, Token::Accent),
            histogram("gone", 1.0, Token::AccentAlt).at(Area::size(None, Some(Length::Dip(8.0)))),
        ],
    )
}

fn image_scene() -> Element {
    let image = |fit, tint| {
        Element::new(Kind::Image(Image {
            bind: key("picture"),
            fit,
            tint,
        }))
    };
    group(
        Layout::Grid { columns: 2 },
        vec![
            image(Fit::Contain, None),
            image(Fit::Cover, None),
            image(Fit::Stretch, None),
            image(Fit::Contain, Some(Token::Accent)),
        ],
    )
}

/// A group of each layout inside an absolute one.
fn table_scene() -> Element {
    let column = |key: &str, title: &str, format: &str| Column {
        key: Key::from(key),
        title: title.to_owned(),
        width: None,
        align: Align::Start,
        format: Format::parse(format).expect("a valid format"),
        color: None,
    };
    let mut table = Element::new(Kind::Table(DataTable {
        bind: key("rows"),
        columns: vec![
            column("name", "Process", "{}"),
            Column {
                width: Some(Length::Dip(40.0)),
                align: Align::Center,
                color: Some(Token::TextDim),
                ..column("level", "Level", "{}")
            },
            Column {
                width: Some(Length::Percent(20.0)),
                align: Align::End,
                color: Some(Token::Accent),
                ..column("load", "Load", "{:.0}%")
            },
        ],
        ..DataTable::default()
    }));
    table.area = Area::new(
        Length::Dip(8.0),
        Length::Dip(6.0),
        Length::Dip(184.0),
        Length::Dip(88.0),
    );
    Element::new(Kind::Group(Group {
        children: vec![table],
        ..Group::default()
    }))
}

fn console_scene() -> Element {
    let mut console = Console::new("{level} {name} {load:.0}%").expect("a valid format");
    console.bind = key("rows");
    let mut gone = Console::new("{text}").expect("a valid format");
    gone.bind = key("gone");
    group(
        Layout::Column,
        vec![
            Element::new(Kind::Console(console)),
            Element::new(Kind::Console(gone)).at(Area::size(None, Some(Length::Dip(10.0)))),
        ],
    )
}

fn chart_scene() -> Element {
    let slices = || {
        [
            ("part.a", Token::Accent),
            ("part.b", Token::AccentAlt),
            ("part.c", Token::Warn),
        ]
        .map(|(bind, color)| Slice {
            bind: Key::from(bind),
            color,
        })
        .to_vec()
    };
    let chart = |style, slices| {
        Element::new(Kind::Chart(Chart {
            slices,
            style,
            ..Chart::default()
        }))
    };
    let bar = |direction, radius| {
        Element::new(Kind::Chart(Chart {
            slices: slices(),
            style: ChartStyle::Bar,
            direction,
            radius,
            ..Chart::default()
        }))
        .at(Area::size(None, Some(Length::Dip(10.0))))
    };
    // The last has nothing to show: its track alone.
    let nothing = vec![Slice {
        bind: Key::from("gone"),
        color: Token::Accent,
    }];
    group(
        Layout::Row,
        vec![
            chart(ChartStyle::Pie, slices()),
            chart(ChartStyle::Donut, slices()),
            chart(ChartStyle::Donut, nothing),
            group(
                Layout::Column,
                vec![
                    bar(Direction::Right, None),
                    bar(Direction::Left, Some(2.0)),
                    bar(Direction::Right, Some(0.0)),
                ],
            ),
        ],
    )
}

/// Every effect, each to be drawn part of the way through.
fn anim_scene() -> Element {
    let effects = [
        Effect::Pulse,
        Effect::Sweep,
        Effect::Scanline,
        Effect::Rotate,
    ];
    group(
        Layout::Row,
        effects
            .map(|effect| {
                Element::new(Kind::Anim(Anim {
                    appear: true,
                    ms: 1000,
                    ..Anim::new(effect)
                }))
            })
            .to_vec(),
    )
}

/// `root` as it is `ms` after it first appeared.
fn render_after(root: Element, scale: f32, ms: u64) -> Pixmap {
    let mut fonts = Fonts::bundled();
    let mut scene = Scene::new(root, &mut fonts, &UserFonts::default());
    let theme = Theme::nova();
    let locale = Locale::fallback();
    let mut at = |ms: u64| {
        scene
            .render(
                &mut fonts,
                &Frame {
                    theme: &theme,
                    locale: &locale,
                    values: &value,
                    scale,
                    background: theme.color(Token::Bg),
                    radius: 0.0,
                    now: Duration::from_millis(ms),
                    animations: true,
                    picture: None,
                    halo: false,
                    effects: true,
                    turning: false,
                    scrolling: false,
                },
                (W * scale).round() as u32,
                (H * scale).round() as u32,
            )
            .expect("a non-zero size")
            .pixmap
            .clone()
    };
    at(0);
    at(ms)
}

fn group_scene() -> Element {
    let block = |color| {
        Element::new(Kind::Bar(Bar {
            bind: key("crit"),
            radius: Some(2.0),
            color,
            ..Bar::default()
        }))
    };
    let part = |layout, x: f32, y: f32| {
        let mut inner = group(
            layout,
            vec![
                block(Token::Accent),
                block(Token::AccentAlt),
                block(Token::Warn),
            ],
        );
        if let Kind::Group(group) = &mut inner.kind {
            group.padding = 4.0;
            group.gap = 4.0;
        }
        inner.at(Area::new(
            Length::Percent(x),
            Length::Percent(y),
            Length::Percent(50.0),
            Length::Percent(50.0),
        ))
    };
    Element::new(Kind::Group(Group {
        children: vec![
            part(Layout::Row, 0.0, 0.0),
            part(Layout::Column, 50.0, 0.0),
            part(Layout::Grid { columns: 2 }, 0.0, 50.0),
            block(Token::TextDim).at(Area::new(
                Length::Percent(60.0),
                Length::Percent(65.0),
                Length::Dip(40.0),
                Length::Dip(12.0),
            )),
        ],
        ..Group::default()
    }))
}

fn render(root: Element, scale: f32) -> Pixmap {
    render_sized(root, scale, (W, H), 0.0, &value)
}

/// `root` on a canvas of `size` DIPs with corners of `radius`, drawn with
/// what `values` gives.
fn render_sized(
    root: Element,
    scale: f32,
    size: (f32, f32),
    radius: f32,
    values: &dyn Fn(&str) -> Option<Value>,
) -> Pixmap {
    render_shaped(
        root,
        scale,
        size,
        ((PanelShape::Rounded, Flip::default()), radius),
        values,
    )
}

fn render_shaped(
    root: Element,
    scale: f32,
    size: (f32, f32),
    (shape, radius): ((PanelShape, Flip), f32),
    values: &dyn Fn(&str) -> Option<Value>,
) -> Pixmap {
    let mut fonts = Fonts::bundled();
    let mut scene = Scene::new(root, &mut fonts, &UserFonts::default()).shaped(shape, radius);
    render_scene(&mut scene, &mut fonts, scale, size, radius, values).0
}

fn render_scene(
    scene: &mut Scene,
    fonts: &mut Fonts,
    scale: f32,
    size: (f32, f32),
    radius: f32,
    values: &dyn Fn(&str) -> Option<Value>,
) -> (Pixmap, Option<zenith_core::shape::Raised>) {
    let theme = Theme::nova();
    let locale = Locale::fallback();
    let drawn = scene
        .render(
            fonts,
            &Frame {
                theme: &theme,
                locale: &locale,
                values,
                scale,
                background: theme.color(Token::Bg),
                radius,
                now: Duration::ZERO,
                animations: true,
                picture: None,
                halo: false,
                effects: true,
                turning: false,
                scrolling: false,
            },
            (size.0 * scale).round() as u32,
            (size.1 * scale).round() as u32,
        )
        .expect("a non-zero size");
    (drawn.pixmap.clone(), drawn.raised)
}

/// Compares `root` at each scale with its golden; with
/// `ZENITH_UPDATE_GOLDEN` set, writes the goldens instead.
fn check(name: &str, root: Element) {
    check_with(name, &|scale| render(root.clone(), scale));
}

/// A built-in widget in one of its states, as the host draws it.
fn check_widget(definition: &Definition, state: &str) {
    let name = format!("widget-{}-{state}", definition.widget.id.name());
    check_definition(&name, definition, state);
}

fn check_definition(name: &str, definition: &Definition, state: &str) {
    check_with(name, &|scale| {
        render_sized(
            definition.root.clone(),
            scale,
            definition.size,
            definition.radius,
            &|key| widgets::sample(state, key),
        )
    });
}

fn check_with(name: &str, draw: &dyn Fn(f32) -> Pixmap) {
    let update = std::env::var_os("ZENITH_UPDATE_GOLDEN").is_some();
    let mut failures = Vec::new();
    for (scale, label) in SCALES {
        let actual = draw(scale);
        let file = golden_dir().join(format!("{name}@{label}.png"));
        if update {
            actual.save_png(&file).expect("the golden is written");
            assert!(file.starts_with(golden_dir()) && file.is_file());
            continue;
        }
        let problem = match Pixmap::load_png(&file) {
            Err(e) => Some(format!("no golden ({e})")),
            Ok(golden) => differs(&golden, &actual),
        };
        if let Some(problem) = problem {
            // What was drawn, to look at beside the golden.
            let seen = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}@{label}.png"));
            actual.save_png(&seen).expect("the actual image is written");
            failures.push(format!(
                "{}: {problem}; drawn: {}",
                file.display(),
                seen.display()
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Why `actual` is not the golden, if it isn't.
fn differs(golden: &Pixmap, actual: &Pixmap) -> Option<String> {
    if (golden.width(), golden.height()) != (actual.width(), actual.height()) {
        return Some(format!(
            "the golden is {}x{} and the drawing {}x{}",
            golden.width(),
            golden.height(),
            actual.width(),
            actual.height()
        ));
    }
    let over = golden
        .data()
        .as_chunks::<4>()
        .0
        .iter()
        .zip(actual.data().as_chunks::<4>().0)
        .filter(|(g, a)| g.iter().zip(*a).any(|(g, a)| g.abs_diff(*a) > TOLERANCE))
        .count();
    let pixels = (golden.width() * golden.height()) as usize;
    (over as f64 > pixels as f64 * MAY_DIFFER)
        .then(|| format!("{over} of {pixels} pixels differ by more than {TOLERANCE}"))
}

#[test]
fn texts() {
    check("text", text_scene());
}

#[test]
fn bars() {
    check("bar", bar_scene());
}

#[test]
fn arcs() {
    check("arc", arc_scene());
}

#[test]
fn graphs() {
    check("graph", graph_scene());
}

#[test]
fn histograms() {
    check("histogram", histogram_scene());
}

#[test]
fn images() {
    check("image", image_scene());
}

#[test]
fn tables() {
    check("table", table_scene());
}

#[test]
fn consoles() {
    check("console", console_scene());
}

#[test]
fn charts() {
    check("chart", chart_scene());
}

#[test]
fn anims() {
    // A third of the way: every effect is on its way and none has faded.
    check_with("anim", &|scale| render_after(anim_scene(), scale, 333));
}

/// Up to eight of the shapes, each `angle` degrees round.
fn wireframe_scene(shapes: std::ops::Range<usize>, angle: f32) -> Element {
    let shapes = Shape::ALL[shapes].iter().map(|(_, shape)| *shape);
    let cell = 50.0;
    let children = shapes
        .enumerate()
        .map(|(n, shape)| {
            let mut wireframe = Wireframe::new(shape);
            wireframe.angle = angle;
            // In sight, on the two that have one.
            wireframe.dot = true;
            wireframe.latitude = 20.0;
            wireframe.longitude = 10.0 - angle;
            Element::new(Kind::Wireframe(wireframe)).at(Area {
                x: Length::Dip(2.0 + (n % 4) as f32 * cell),
                y: Length::Dip(2.0 + (n / 4) as f32 * cell),
                w: Some(Length::Dip(cell - 4.0)),
                h: Some(Length::Dip(cell - 4.0)),
            })
        })
        .collect();
    Element::new(Kind::Group(Group {
        children,
        ..Group::default()
    }))
}

#[test]
fn wireframes() {
    check("wireframe", wireframe_scene(0..7, 30.0));
    check("wireframe-turned", wireframe_scene(0..7, 170.0));
    check("wireframe-sky", wireframe_scene(7..14, 30.0));
    check("wireframe-city", wireframe_scene(14..20, 30.0));
    check("wireframe-figures", wireframe_scene(20..28, 30.0));
    check("wireframe-landmarks", wireframe_scene(28..36, 30.0));
    check("wireframe-aerials", wireframe_scene(36..40, 30.0));
    check("wireframe-emblems", wireframe_scene(40..45, 30.0));
    check("wireframe-racer", wireframe_scene(45..46, 30.0));
    check("wireframe-flower", wireframe_scene(46..47, 30.0));
}

/// The first of them, a solid, keeps the accent.
#[test]
fn wireframes_in_their_real_colours() {
    for (name, shapes) in [
        ("sky", 6..14),
        ("city", 14..20),
        ("figures", 20..28),
        ("landmarks", 28..36),
        ("emblems", 36..44),
        ("racer", 44..46),
        ("flower", 46..47),
    ] {
        let mut scene = wireframe_scene(shapes, 30.0);
        if let Kind::Group(group) = &mut scene.kind {
            for child in &mut group.children {
                if let Kind::Wireframe(wireframe) = &mut child.kind {
                    wireframe.real = true;
                }
            }
        }
        check(&format!("wireframe-real-{name}"), scene);
    }
}

/// A title under a shape: a short one, and one too long for the widget.
/// IP Addresses with every connected adapter and without IPv6 (FEAT-0106).
#[test]
fn the_ip_addresses_of_every_adapter_and_without_ipv6() {
    let all = Settings::from([("adapters".to_owned(), Setting::Text("all".into()))]);
    check_definition(
        "widget-ip-addresses-all",
        &made("ip-addresses", &all),
        "normal",
    );
    let short = Settings::from([
        ("ipv6".to_owned(), Setting::Bool(false)),
        ("public".to_owned(), Setting::Bool(false)),
    ]);
    let short = made("ip-addresses", &short);
    check_definition("widget-ip-addresses-v4", &short, "normal");
}

/// The Feed Ticker as a list, with and without its feeds' names
/// (FEAT-0107).
#[test]
fn the_feed_ticker_as_a_list() {
    let list = Settings::from([("style".to_owned(), Setting::Text("list".into()))]);
    check_definition(
        "widget-feed-ticker-list",
        &made("feed-ticker", &list),
        "normal",
    );
    let bare = Settings::from([
        ("style".to_owned(), Setting::Text("list".into())),
        ("sources".to_owned(), Setting::Bool(false)),
        ("cards".to_owned(), Setting::Bool(false)),
    ]);
    check_definition(
        "widget-feed-ticker-list-bare",
        &made("feed-ticker", &bare),
        "normal",
    );
}

/// The Weather's sky in words is never cut short: the longest of them
/// fits its line (the owner, 2027-01-01).
#[test]
fn the_weathers_longest_sky_is_shown_whole() {
    let definition = made("weather", &Settings::new());
    let value = |key: &str| {
        (key == "weather.sky")
            .then(|| Value::Text("Thunderstorm with slight hail".into()))
            .or_else(|| zenith_render::widgets::sample("normal", key))
    };
    check_with("widget-weather-long-sky", &|scale| {
        render_sized(
            definition.root.clone(),
            scale,
            definition.size,
            definition.radius,
            &value,
        )
    });
}

#[test]
fn a_world_map_with_other_places() {
    let settings = Settings::from([
        ("places".to_owned(), Setting::Text("4".into())),
        ("dot_2".to_owned(), Setting::Text("#FFD400".into())),
        ("ring_2".to_owned(), Setting::Text("accent".into())),
        ("size_2".to_owned(), Setting::Integer(10)),
        ("size_3".to_owned(), Setting::Integer(1)),
        ("ring_size".to_owned(), Setting::Integer(8)),
    ]);
    let definition = made("world-map", &settings);
    check_definition("widget-world-map-places", &definition, "normal");
}

#[test]
fn a_wireframe_with_a_title() {
    for (name, title) in [
        ("title", "Cyberjaya"),
        ("title-long", "The Federal Territory Mosque off Jalan Duta"),
    ] {
        let settings = Settings::from([
            ("shape".to_owned(), Setting::Text("earth".into())),
            ("show_title".to_owned(), Setting::Bool(true)),
            ("title".to_owned(), Setting::Text(title.into())),
        ]);
        let definition = made("wireframe", &settings);
        // The host gives it its title, and no place to follow.
        check_with(&format!("wireframe-{name}"), &|scale| {
            render_sized(
                definition.root.clone(),
                scale,
                definition.size,
                definition.radius,
                &|key| match key {
                    "place.title" => Some(Value::Text(Arc::from(title))),
                    _ => None,
                },
            )
        });
    }
}

#[test]
fn group_layouts() {
    check("group", group_scene());
}

/// The built-in skin's widget `id` as an instance with `settings` is
/// drawn, Disk Space with two volumes.
fn made(id: &str, settings: &Settings) -> Definition {
    let skin = zenith_skin::built_in().expect("the built-in skin loads");
    let widget = skin
        .value
        .1
        .iter()
        .find(|widget| widget.id == id)
        .expect("the widget is in the skin");
    widget.definition(zenith_skin::BUILT_IN_ID, settings, &|key| {
        (key == "disks.letters").then(|| "C D".to_owned())
    })
}

/// The nine built-in widgets, Disk Space with two volumes.
fn built_in() -> Vec<Definition> {
    let skin = zenith_skin::built_in().expect("the built-in skin loads");
    skin.value
        .1
        .iter()
        .map(|widget| made(&widget.id, &Settings::new()))
        .collect()
}

/// A clock with `face` and its switches as `switches` has them.
fn clock(face: &str, switches: &[(&str, bool)]) -> Definition {
    let mut settings = Settings::from([("face".to_owned(), Setting::Text(face.into()))]);
    for (name, on) in switches {
        settings.insert((*name).to_owned(), Setting::Bool(*on));
    }
    made("clock", &settings)
}

/// The clock's faces other than the digital one `built_in` has.
fn other_clock_faces() -> Vec<(&'static str, Definition)> {
    ["analog", "ring", "analog-digital", "digital-ring"]
        .into_iter()
        .map(|face| (face, clock(face, &[])))
        .collect()
}

/// Every definition a built-in widget can be.
fn every_definition() -> Vec<Definition> {
    let mut all = built_in();
    all.extend(
        other_clock_faces()
            .into_iter()
            .map(|(_, definition)| definition),
    );
    all
}

/// A clock with its switches the other way: no date under each face, the
/// dial numbered without its second hand, and a title.
fn clocks_with_other_switches() -> Vec<Definition> {
    let mut all = Vec::new();
    for face in [
        "digital",
        "analog",
        "ring",
        "analog-digital",
        "digital-ring",
    ] {
        for numbers in [false, true] {
            all.push(clock(
                face,
                &[
                    ("date", false),
                    ("numbers", numbers),
                    ("marks", !numbers),
                    ("second_hand", !numbers),
                ],
            ));
        }
        for (icons, date) in [(true, true), (false, false)] {
            let switches = [("show_title", true), ("icons", icons), ("date", date)];
            all.push(clock(face, &switches));
        }
    }
    all.push(clock("analog", &[("numbers", true)]));
    all
}

/// Every icon at three sizes, the last in a colour of its own.
#[test]
fn icons() {
    let across = Glyph::ALL.len() as f32;
    let children = Glyph::ALL
        .into_iter()
        .enumerate()
        .flat_map(|(n, glyph)| {
            [(4.0, 14.0), (22.0, 16.0), (42.0, 30.0)].map(|(y, side)| {
                let mut icon = Icon::new(glyph);
                if side == 30.0 {
                    icon.own = Some(zenith_core::config::Rgb(255, 170, 0));
                }
                Element::new(Kind::Icon(icon)).at(Area {
                    x: Length::Percent(100.0 * n as f32 / across),
                    y: Length::Dip(y),
                    w: Some(Length::Percent(100.0 / across)),
                    h: Some(Length::Dip(side)),
                })
            })
        })
        .collect();
    let sheet = Definition {
        root: Element::new(Kind::Group(Group {
            layout: Layout::Absolute,
            children,
            ..Group::default()
        })),
        size: (26.0 * across, 78.0),
        ..clock("digital", &[])
    };
    check_definition("icons", &sheet, "normal");
}

/// The weather's drawings in each look of their own, as small as a day's
/// and as large as now's.
#[test]
fn sky_looks() {
    use zenith_render::SkyLook;
    let glyphs: Vec<Glyph> = Glyph::ALL
        .into_iter()
        .skip_while(|glyph| *glyph != Glyph::Sun)
        .collect();
    let across = glyphs.len() as f32;
    let row = 90.0;
    let children = SkyLook::NAMES
        .into_iter()
        .enumerate()
        .flat_map(|(line, (_, look))| {
            let top = line as f32 * row;
            glyphs.iter().enumerate().flat_map(move |(n, glyph)| {
                [(4.0, 24.0), (30.0, 56.0)].map(|(y, side)| {
                    let mut icon = Icon::new(*glyph);
                    icon.sky = Some(look);
                    Element::new(Kind::Icon(icon)).at(Area {
                        x: Length::Percent(100.0 * n as f32 / across),
                        y: Length::Dip(top + y),
                        w: Some(Length::Percent(100.0 / across)),
                        h: Some(Length::Dip(side)),
                    })
                })
            })
        })
        .collect();
    let sheet = Definition {
        root: Element::new(Kind::Group(Group {
            layout: Layout::Absolute,
            children,
            ..Group::default()
        })),
        size: (64.0 * across, row * SkyLook::NAMES.len() as f32),
        ..clock("digital", &[])
    };
    check_definition("sky-looks", &sheet, "normal");
}

/// Every icon in every look, as small as a widget has it and larger.
#[test]
fn icon_looks() {
    use zenith_core::config::WidgetIcons;
    let across = Glyph::ALL.len() as f32;
    let (row, looks) = (52.0, WidgetIcons::ALL.len() as f32);
    let children = Glyph::ALL
        .into_iter()
        .enumerate()
        .flat_map(|(n, glyph)| {
            [(2.0, 14.0), (20.0, 28.0)].map(|(y, side)| {
                Element::new(Kind::Icon(Icon::new(glyph))).at(Area {
                    x: Length::Percent(100.0 * n as f32 / across),
                    y: Length::Dip(y),
                    w: Some(Length::Percent(100.0 / across)),
                    h: Some(Length::Dip(side)),
                })
            })
        })
        .collect();
    let root = Element::new(Kind::Group(Group {
        layout: Layout::Absolute,
        children,
        ..Group::default()
    }));
    let width = 32.0 * across;
    check_with("icon-looks", &|scale| {
        let px = |dips: f32| (dips * scale).round() as u32;
        let mut sheet = Pixmap::new(px(width), px(row) * looks as u32).expect("a size");
        let mut fonts = Fonts::bundled();
        // One scene for all of them: a new look alone draws it again.
        let mut scene = Scene::new(root.clone(), &mut fonts, &UserFonts::default());
        for (n, look) in WidgetIcons::ALL.into_iter().enumerate() {
            let mut theme = Theme::nova();
            theme.icons = look;
            let locale = Locale::fallback();
            let frame = Frame {
                theme: &theme,
                locale: &locale,
                values: &value,
                scale,
                background: theme.color(Token::Bg),
                radius: 0.0,
                now: Duration::ZERO,
                animations: false,
                picture: None,
                halo: false,
                effects: false,
                turning: false,
                scrolling: false,
            };
            let mut draw = || {
                let drawn = scene.render(&mut fonts, &frame, px(width), px(row));
                let drawn = drawn.expect("a size");
                (drawn.changed.is_some(), drawn.pixmap.clone())
            };
            let (changed, picture) = draw();
            assert!(changed, "{look:?} drew nothing");
            assert!(!draw().0, "{look:?} was drawn again without a change");
            sheet.draw_pixmap(
                0,
                (px(row) * n as u32) as i32,
                picture.as_ref(),
                &tiny_skia::PixmapPaint::default(),
                tiny_skia::Transform::identity(),
                None,
            );
        }
        sheet
    });
}

/// Draws `all` below each other.
fn sheet(all: &[Pixmap]) -> Pixmap {
    let wide = all.iter().map(Pixmap::width).max().unwrap_or(1);
    let high = all.iter().map(Pixmap::height).sum();
    let mut sheet = Pixmap::new(wide, high).expect("a size");
    let mut y = 0;
    for one in all {
        let paint = tiny_skia::PixmapPaint::default();
        let none = tiny_skia::Transform::identity();
        sheet.draw_pixmap(0, y, one.as_ref(), &paint, none, None);
        y += one.height() as i32;
    }
    sheet
}

/// A folder of a dock as a grid, empty, half open and as a fan each way.
#[test]
fn a_docks_folder() {
    use zenith_core::fonts::FontId;
    // A green disc: what is not covered is not the plate of an icon that
    // has not come yet.
    let disc = (0..64 * 64).flat_map(|n| {
        let (x, y) = (n % 64 - 32, n / 64 - 32);
        let on = x * x + y * y < 900;
        if on { [40u8, 160, 90, 255] } else { [0; 4] }
    });
    let icon = ImageRef::new(64, 64, disc.collect()).map(Arc::new);
    let entry = |n: usize| FolderEntry {
        name: match n {
            0 => "Pictures".into(),
            4 => "A very long name of a file.txt".into(),
            _ => format!("File {n}.txt").into(),
        },
        icon: icon.clone().filter(|_| n != 3),
        picture: None,
    };
    let folder = |count: usize, spread: Spread, edge: Edge| FolderView {
        title: "Downloads".into(),
        entries: (0..count).map(entry).collect(),
        left_out: "12 more".into(),
        spread,
        edge,
        ..FolderView::default()
    };
    let mut grid = folder(23, Spread::Grid, Edge::Bottom);
    grid.over = Some(FolderHit::Entry(9));
    assert!(grid.scroll(1));
    let empty = FolderView {
        over: Some(FolderHit::Explorer),
        left_out: String::new(),
        ..folder(0, Spread::Grid, Edge::Bottom)
    };
    let mut fan = folder(5, Spread::Fan, Edge::Bottom);
    fan.over = Some(FolderHit::Entry(1));
    let views = [
        (grid.clone(), 1.0),
        (grid, 0.4),
        (empty, 1.0),
        (fan, 1.0),
        (folder(4, Spread::Fan, Edge::Top), 0.7),
    ];
    check_with("dock-folder", &|scale| {
        let mut fonts = Fonts::bundled();
        let face = fonts.face(&FontId::Default, Role::DockLabels);
        let theme = Theme::nova();
        let mut draw = |(view, through): &(FolderView, f32)| {
            let mut cards = FolderCards::default();
            let drawn = view.draw(&face, &mut fonts, &theme, scale, *through, &mut cards);
            drawn.expect("a size")
        };
        sheet(&views.iter().map(&mut draw).collect::<Vec<_>>())
    });
}

/// `count` entries of a folder, or windows of an app with a picture each but
/// the fourth.
fn spread_out(spread: Spread, windows: bool, count: usize) -> FolderView {
    let disc = (0..64 * 64).flat_map(|n| {
        let (x, y) = (n % 64 - 32, n / 64 - 32);
        let on = x * x + y * y < 900;
        if on { [40u8, 160, 90, 255] } else { [0; 4] }
    });
    let icon = ImageRef::new(64, 64, disc.collect()).map(Arc::new);
    // A window: a bar over lines of text.
    let window = |n: usize| {
        let pixels = (0..320 * 200).flat_map(|at| {
            let (x, y) = (at % 320, at / 320);
            let bar = [60 + 20 * n as u8, 90, 200 - 20 * n as u8, 255];
            let line = y % 16 < 5 && x > 16 && x < 120 + (y / 16 * 37 + n * 50) % 180;
            match y {
                0..24 => bar,
                _ if line => [90, 90, 90, 255],
                _ => [235, 235, 235, 255],
            }
        });
        ImageRef::new(320, 200, pixels.collect()).map(Arc::new)
    };
    let entry = |n: usize| FolderEntry {
        name: match n {
            1 => "A very long name of a file.txt".into(),
            _ => format!("File {n}.txt").into(),
        },
        icon: icon.clone(),
        picture: window(n).filter(|_| windows && n != 3),
    };
    FolderView {
        title: "Downloads".into(),
        entries: (0..count).map(entry).collect(),
        left_out: if windows { "" } else { "12 more" }.into(),
        spread,
        windows,
        over: Some(FolderHit::Entry(2)),
        front: 2.0,
        ..FolderView::default()
    }
}

fn draw_spreads(name: &str, views: &[(FolderView, f32)]) {
    use zenith_core::fonts::FontId;
    check_with(name, &|scale| {
        let mut fonts = Fonts::bundled();
        let face = fonts.face(&FontId::Default, Role::DockLabels);
        let theme = Theme::nova();
        let mut draw = |(view, through): &(FolderView, f32)| {
            let mut cards = FolderCards::default();
            let through = view.opening.at(*through);
            let drawn = view.draw(&face, &mut fonts, &theme, scale, through, &mut cards);
            drawn.expect("a size")
        };
        sheet(&views.iter().map(&mut draw).collect::<Vec<_>>())
    });
}

const CARDS: [Spread; 6] = [
    Spread::Carousel,
    Spread::CoverFlow,
    Spread::Orbit,
    Spread::Spiral,
    Spread::Cards,
    Spread::Honeycomb,
];

/// What is in a folder in each view that has cards.
#[test]
fn a_folder_in_every_view() {
    draw_spreads(
        "dock-views",
        &CARDS.map(|spread| (spread_out(spread, false, 10), 1.0)),
    );
}

/// The windows of an app in every view.
#[test]
fn an_apps_windows_in_every_view() {
    let all = [Spread::Grid, Spread::Fan].into_iter().chain(CARDS);
    let views = all.map(|spread| (spread_out(spread, true, 5), 1.0));
    draw_spreads("dock-windows", &views.collect::<Vec<_>>());
}

/// Files with a preview in every view, one without; and the larger one of a
/// file and of a window.
#[test]
fn files_with_previews() {
    let all = [Spread::Grid, Spread::Fan].into_iter().chain(CARDS);
    let views = all.map(|spread| {
        let mut view = spread_out(spread, true, 9);
        view.windows = false;
        (view, 1.0)
    });
    draw_spreads("dock-previews", &views.collect::<Vec<_>>());
}

#[test]
fn the_larger_preview() {
    use zenith_core::fonts::FontId;
    use zenith_render::Larger;
    check_with("dock-larger", &|scale| {
        let mut fonts = Fonts::bundled();
        let face = fonts.face(&FontId::Default, Role::DockLabels);
        let theme = Theme::nova();
        let entries = spread_out(Spread::Grid, true, 2).entries;
        let rooms = [(900.0, 900.0), (260.0, 900.0)];
        let mut draw = |(entry, room)| {
            let drawn = Larger { entry }.draw(&face, &mut fonts, &theme, scale, room);
            drawn.expect("room for it")
        };
        sheet(
            &entries
                .into_iter()
                .zip(rooms)
                .map(&mut draw)
                .collect::<Vec<_>>(),
        )
    });
}

/// Every way to open, a third and two thirds of its time in.
#[test]
fn a_view_on_its_way() {
    let mut views = Vec::new();
    for opening in Opening::ALL {
        for through in [0.35, 0.7] {
            let mut view = spread_out(Spread::Honeycomb, false, 8);
            view.opening = opening;
            views.push((view, through));
        }
    }
    draw_spreads("dock-opening", &views);
}

/// An icon carried off the dock: the bar without it, the icon by itself, its
/// puff, and the bar with the offer to put it back.
#[test]
fn an_icon_off_the_dock() {
    check_with("dock-off", &|scale| {
        let theme = Theme::nova();
        let locale = Locale::fallback();
        let values = |key: &str| widgets::sample("normal", key);
        let frame = Frame {
            theme: &theme,
            locale: &locale,
            values: &values,
            scale,
            background: theme.color(Token::Bg),
            radius: 8.0,
            now: Duration::ZERO,
            animations: true,
            picture: None,
            halo: false,
            effects: false,
            turning: false,
            scrolling: false,
        };
        let dock = Dock {
            bind: Some(Key::from("dock.items")),
            ..Dock::default()
        };
        let (w, h) = dock.size([false, false, false, true, false, false].into_iter());
        let (w, h) = ((w * scale).round() as u32, (h * scale).round() as u32);
        let mut fonts = Fonts::bundled();
        let root = Element::new(Kind::Dock(dock));
        let mut scene = Scene::new(root, &mut fonts, &UserFonts::default());
        scene.render(&mut fonts, &frame, w, h).expect("drawn");
        let bar = (5.0 * 48.0 + 5.0 * 8.0 + 6.0) * scale;
        let second = (
            w as f32 / 2.0 - bar / 2.0 + 80.0 * scale,
            h as f32 - 32.0 * scale,
        );
        assert_eq!(scene.drop_place(second), 1);
        assert!(scene.take(second) && !scene.off());
        scene.carry((second.0, second.1 - 300.0 * scale));
        assert!(scene.off() && scene.carried_off().is_none());
        let drawn = scene.render(&mut fonts, &frame, w, h).expect("drawn");
        let without = drawn.pixmap.clone();
        let off = scene.carried_off().expect("its pictures");
        assert!(scene.carried_off().is_none(), "given once");
        assert_eq!(scene.let_go(true), Some(LetGo::Off(1)));
        scene.offer(Some("Undo Remove Firefox"));
        let drawn = scene.render(&mut fonts, &frame, w, h).expect("drawn");
        let offered = drawn.pixmap.clone();
        // Over the middle of the bar.
        assert!(!scene.offered());
        assert!(scene.hover(Some((w as f32 / 2.0, h as f32 - 79.0 * scale))));
        assert!(scene.offered());
        let of = |rgba: &Vec<u8>| {
            let size = tiny_skia::IntSize::from_wh(off.side, off.side).expect("a size");
            Pixmap::from_vec(rgba.clone(), size).expect("a picture")
        };
        let puffs = [0, 3, 6, 10].map(|n| of(&off.puff[n]));
        let mut all = vec![without, offered, of(&off.icon)];
        all.extend(puffs);
        sheet(&all)
    });
}

/// A dock on each edge, the pointer on an item: the bar alone is a panel,
/// and the label is beside it.
#[test]
fn a_dock_on_each_edge() {
    for edge in [Edge::Bottom, Edge::Top, Edge::Left, Edge::Right] {
        check_with(&format!("dock-{}", edge.as_str()), &|scale| {
            let theme = Theme::nova();
            let locale = Locale::fallback();
            let values = |key: &str| widgets::sample("normal", key);
            let frame = Frame {
                theme: &theme,
                locale: &locale,
                values: &values,
                scale,
                background: theme.color(Token::Bg),
                radius: 8.0,
                now: Duration::ZERO,
                animations: false,
                picture: None,
                halo: false,
                effects: false,
                turning: false,
                scrolling: false,
            };
            let dock = Dock {
                bind: Some(Key::from("dock.items")),
                edge,
                ..Dock::default()
            };
            let kinds = [false, false, false, true, false, false];
            let (w, h) = dock.size(kinds.into_iter());
            let (w, h) = ((w * scale).round() as u32, (h * scale).round() as u32);
            let mut fonts = Fonts::bundled();
            let root = Element::new(Kind::Dock(dock));
            let mut scene = Scene::new(root, &mut fonts, &UserFonts::default());
            scene.render(&mut fonts, &frame, w, h).expect("drawn");
            // On the second icon from the start, in the middle of the bar.
            let along = if edge.lies() { w } else { h } as f32 / 2.0;
            // The bar is as long to each side: five icons, a separator and
            // the gaps between them.
            let bar = (5.0 * 48.0 + 5.0 * 8.0 + 6.0) * scale;
            let (along, across) = (along - bar / 2.0 + 80.0 * scale, 32.0 * scale);
            let over = Some(match edge {
                Edge::Bottom => (along, h as f32 - across),
                Edge::Top => (along, across),
                Edge::Left => (across, along),
                Edge::Right => (w as f32 - across, along),
            });
            assert!(scene.hover(over) && !scene.hover(over));
            assert_eq!(scene.hovered(), Some(1));
            let drawn = scene.render(&mut fonts, &frame, w, h).expect("drawn");
            assert!(drawn.changed.is_some());
            drawn.pixmap.clone()
        });
    }
}

/// The other marks of a running app; the dots are on every dock above.
#[test]
fn a_docks_other_marks() {
    for mark in ["line", "glow"] {
        let own = Setting::Text(mark.into());
        let settings = Settings::from([("indicator".to_owned(), own)]);
        let definition = made("dock", &settings);
        check_definition(&format!("widget-dock-{mark}"), &definition, "normal");
    }
}

/// A separator in each of its other styles, and in a colour of the
/// user's own (FEAT-0112).
#[test]
fn a_docks_separators() {
    let text = |text: &str| Setting::Text(text.into());
    for style in [
        "line", "dots", "dashes", "diamond", "chevrons", "wave", "star", "none",
    ] {
        let settings = Settings::from([("separator".to_owned(), text(style))]);
        let definition = made("dock", &settings);
        check_definition(
            &format!("widget-dock-separator-{style}"),
            &definition,
            "normal",
        );
    }
    let settings = Settings::from([
        ("separator".to_owned(), text("diamond")),
        ("separator_color".to_owned(), text("#FFAA00")),
    ]);
    let definition = made("dock", &settings);
    check_definition("widget-dock-separator-own", &definition, "normal");
}

#[test]
fn the_clocks_other_faces() {
    for (face, definition) in other_clock_faces() {
        for state in ["normal", "unavailable"] {
            let name = format!("widget-clock-{face}-{state}");
            check_definition(&name, &definition, state);
        }
    }
}

/// A second calendar's date is a line under the month's name.
#[test]
fn a_calendar_with_another_ones_date() {
    let text = |text: &str| Setting::Text(text.into());
    let settings = Settings::from([
        ("system".to_owned(), text("persian")),
        ("also".to_owned(), text("islamic")),
    ]);
    let definition = made("calendar", &settings);
    check_definition("widget-calendar-also", &definition, "normal");
}

#[test]
fn every_value_a_widget_shows_is_one_of_the_fixed_ones() {
    for definition in every_definition() {
        for key in definition.root.keys() {
            assert!(
                widgets::sample("normal", &key).is_some(),
                "{}: no fixed value for {key}",
                definition.widget.id
            );
        }
    }
}

#[test]
fn widgets_with_their_values() {
    for definition in built_in() {
        check_widget(&definition, "normal");
    }
}

#[test]
fn widgets_whose_providers_have_nothing() {
    for definition in built_in() {
        check_widget(&definition, "unavailable");
    }
}

/// The widgets with a threshold: a load, a full disk, a low battery and a
/// loud sound, the last one muted too.
#[test]
fn widgets_past_warn_and_past_crit() {
    for definition in built_in() {
        if ["system-monitor", "disk-space", "battery", "volume"]
            .contains(&definition.widget.id.name())
        {
            check_widget(&definition, "warn");
            check_widget(&definition, "crit");
        }
    }
}

/// The clock's time as the digits of a liquid-crystal display (owner,
/// 2026-12-31): alone, and under a dial.
#[test]
fn the_clock_with_lcd_digits() {
    check_definition(
        "widget-clock-lcd",
        &clock("digital", &[("lcd", true)]),
        "normal",
    );
    check_definition(
        "widget-clock-analog-lcd",
        &clock("analog-digital", &[("lcd", true)]),
        "normal",
    );
}

/// System Monitor with each of its other indicators (FEAT-0116), under
/// load and past crit; none has anything that does not fit.
#[test]
fn system_monitor_with_each_indicator() {
    for indicator in ["bars", "bullet", "donut", "needle", "tank", "waffle"] {
        let mut settings = Settings::new();
        settings.insert("indicator".to_owned(), Setting::Text(indicator.into()));
        let one = made("system-monitor", &settings);
        let none: [&str; 0] = [];
        assert_eq!(layout_problems(&one, one.size, 1.0), none, "{indicator}");
        assert_eq!(
            layout_problems(&one, one.min_size, 1.0),
            none,
            "{indicator}"
        );
        let name = format!("widget-system-monitor-{indicator}");
        check_definition(&name, &one, "normal");
        check_definition(&format!("{name}-crit"), &one, "crit");
    }
    // Without their marks the bullet and the needle are other pictures.
    let mut settings = Settings::new();
    settings.insert("indicator".to_owned(), Setting::Text("needle".into()));
    settings.insert("percent_marks".to_owned(), Setting::Bool(false));
    let bare = made("system-monitor", &settings);
    check_definition("widget-system-monitor-needle-bare", &bare, "normal");
}

/// The Animation with each of its scenes, at the beginning of its loop
/// (FEAT-0120); nothing in it that does not fit.
#[test]
fn the_animation_with_each_scene() {
    for scene in ["cockpit", "hack", "tower", "war"] {
        let mut settings = Settings::new();
        settings.insert("scene".to_owned(), Setting::Text(scene.into()));
        let one = made("animation", &settings);
        let none: [&str; 0] = [];
        assert_eq!(layout_problems(&one, one.size, 1.0), none, "{scene}");
        assert_eq!(layout_problems(&one, one.min_size, 1.0), none, "{scene}");
        check_definition(&format!("widget-animation-{scene}"), &one, "normal");
    }
}

/// The Battery with each corner mark, a mark in each outline, and a
/// reflection on each corner (FEAT-0117).
#[test]
fn a_widget_with_each_corner_mark_outline_and_reflection() {
    let battery = |settings: &[(&str, &str)]| {
        let settings: Settings = settings
            .iter()
            .map(|(key, value)| ((*key).to_owned(), Setting::Text((*value).into())))
            .collect();
        made("battery", &settings)
    };
    for mark in [
        "circle", "cross", "diamond", "hexagon", "pentagon", "square", "star", "triangle",
    ] {
        let one = battery(&[("corner", mark)]);
        check_definition(&format!("corner-{mark}"), &one, "normal");
    }
    for outline in ["bold", "double", "filled", "glow"] {
        let one = battery(&[("corner", "hexagon"), ("corner_outline", outline)]);
        check_definition(&format!("corner-hexagon-{outline}"), &one, "normal");
    }
    let lit = battery(&[("corner", "bracket"), ("corner_outline", "glow")]);
    check_definition("corner-bracket-glow", &lit, "normal");
    for corner in ["north-east", "north-west", "south-east", "south-west"] {
        let one = battery(&[("corner", "none"), ("reflection", corner)]);
        check_definition(&format!("corner-reflection-{corner}"), &one, "normal");
    }
}

/// Resized, a widget's parts stay beside one another (owner, 2026-12-31):
/// the Weather made taller keeps its two lines beside its drawing.
#[test]
fn the_weather_made_taller_keeps_its_lines_beside_its_drawing() {
    let weather = made("weather", &Settings::new());
    let tall = Definition {
        size: (weather.size.0, weather.size.1 + 120.0),
        ..weather
    };
    check_definition("widget-weather-tall", &tall, "normal");
}

#[test]
fn the_comparison_can_fail() {
    let golden = render(bar_scene(), 1.0);
    assert_eq!(differs(&golden, &golden), None);
    // A different value is a different picture.
    let mut other = golden.clone();
    for pixel in other.data_mut().as_chunks_mut::<4>().0.iter_mut().take(200) {
        pixel[1] = pixel[1].wrapping_add(40);
    }
    assert!(differs(&golden, &other).is_some());
    // The last bit of a blend is not.
    let mut close = golden.clone();
    for pixel in close.data_mut().as_chunks_mut::<4>().0 {
        pixel[3] = pixel[3].saturating_sub(1);
    }
    assert_eq!(differs(&golden, &close), None);
    assert!(differs(&golden, &render(bar_scene(), 2.0)).is_some());
}

/// Each built-in widget laid out at its minimum size, its default size and
/// twice its default, at 100 % and 200 %: nothing overlaps, nothing leaves
/// its group, no label or figure is cut short. Only user data of any
/// length (an adapter's name, a volume's label) may end in an ellipsis
/// (docs/specs/settings-app.md §4.2).
#[test]
fn widgets_reflow_at_their_minimum_default_and_twice_default_size() {
    let mut problems = Vec::new();
    for definition in every_definition() {
        let (w, h) = definition.size;
        for size in [definition.min_size, (w, h), (2.0 * w, 2.0 * h)] {
            for scale in [1.0_f32, 2.0] {
                problems.extend(
                    layout_problems(&definition, size, scale)
                        .into_iter()
                        .map(|p| format!("{} at {size:?} x{scale}: {p}", definition.widget.id)),
                );
            }
        }
        // The check can fail: at half its minimum, every widget is cramped,
        // but for the one that has no text to cut and those whose lines
        // are cut at any size.
        if [
            "wireframe",
            "log-scroller",
            "code-scroller",
            "console-runner",
            "dock",
        ]
        .contains(&definition.widget.id.name())
        {
            continue;
        }
        let (mw, mh) = definition.min_size;
        assert!(
            !layout_problems(&definition, (mw / 2.0, mh / 2.0), 1.0).is_empty(),
            "{}",
            definition.widget.id
        );
    }
    // A clock's switches leave it room at the same three sizes. Not asked
    // to be cramped at half its minimum: a dial alone has no text to cut.
    for definition in clocks_with_other_switches() {
        let (w, h) = definition.size;
        for size in [definition.min_size, (w, h), (2.0 * w, 2.0 * h)] {
            for scale in [1.0_f32, 2.0] {
                problems.extend(
                    layout_problems(&definition, size, scale)
                        .into_iter()
                        .map(|p| format!("clock {:?} at {size:?} x{scale}: {p}", definition.size)),
                );
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// The widget `id` in `shape`, `settings` beside it.
fn in_shape(id: &str, shape: (PanelShape, Flip), settings: &[(&str, &str)]) -> Definition {
    let mut all = Settings::from([
        (
            zenith_core::shape::PANEL_SHAPE.to_owned(),
            Setting::Text(shape.0.as_str().into()),
        ),
        (FLIP_ACROSS.to_owned(), Setting::Bool(shape.1.across)),
        (FLIP_DOWN.to_owned(), Setting::Bool(shape.1.down)),
    ]);
    for (name, value) in settings {
        let value = match *value {
            "true" | "false" => Setting::Bool(*value == "true"),
            text => Setting::Text(text.into()),
        };
        all.insert((*name).to_owned(), value);
    }
    made(id, &all)
}

/// Every shape as it is.
fn plain_shapes() -> Vec<(PanelShape, Flip)> {
    let shapes = PanelShape::ALL.into_iter();
    shapes.map(|shape| (shape, Flip::default())).collect()
}

/// Every other way round a shape has.
fn turned_shapes() -> Vec<(PanelShape, Flip)> {
    let mut all = Vec::new();
    for shape in PanelShape::ALL {
        for (across, down) in [(true, false), (false, true), (true, true)] {
            if (!across || shape.flips_across()) && (!down || shape.flips_down()) {
                all.push((shape, Flip { across, down }));
            }
        }
    }
    all
}

/// Every other way round, with a Volume.
#[test]
fn every_way_round_of_a_panel() {
    check_with("shapes-turned", &|scale| {
        let all = turned_shapes().into_iter().map(|shape| {
            let one = in_shape("volume", shape, &[]);
            let panel = (shape, one.radius);
            render_shaped(one.root.clone(), scale, one.size, panel, &|key| {
                widgets::sample("normal", key)
            })
        });
        spread_sheet(&all.collect::<Vec<_>>())
    });
}

/// Each shape round a System Monitor and a clock.
#[test]
fn every_shape_of_a_panel() {
    check_with("shapes", &|scale| {
        let mut pictures = Vec::new();
        for shape in plain_shapes() {
            for (id, face) in [("system-monitor", ""), ("clock", "analog-digital")] {
                let face = [("face", face)];
                let settings = if id == "clock" { &face[..] } else { &[] };
                let one = in_shape(id, shape, settings);
                pictures.push(render_shaped(
                    one.root.clone(),
                    scale,
                    one.size,
                    (shape, one.radius),
                    &|key| widgets::sample("normal", key),
                ));
            }
        }
        spread_sheet(&pictures)
    });
}

/// `one` in `shape` with `filler` at its edge, as the host draws it.
fn filled(one: &Definition, shape: (PanelShape, Flip), filler: Filler, scale: f32) -> Pixmap {
    filled_with_card(one, shape, filler, scale).0
}

/// [`filled`], and the card its title stands on.
fn filled_with_card(
    one: &Definition,
    shape: (PanelShape, Flip),
    filler: Filler,
    scale: f32,
) -> (Pixmap, Option<(f32, f32, f32, f32)>) {
    let mut fonts = Fonts::bundled();
    let mut scene = Scene::new(one.root.clone(), &mut fonts, &UserFonts::default())
        .shaped(shape, one.radius)
        .filled(filler);
    let values = |key: &str| widgets::sample("normal", key);
    let picture = render_scene(&mut scene, &mut fonts, scale, one.size, one.radius, &values).0;
    (picture, scene.title_card(scale))
}

/// With a filler a title stands on a card that is as long as what it says
/// (docs/specs/edge-fillers.md §2.1).
#[test]
fn a_title_stands_on_a_card_as_long_as_it_when_a_filler_is_drawn() {
    let hexagon = (PanelShape::Hexagon, Flip::default());
    let card = |shape, filler, settings: &[(&str, &str)]| {
        let one = in_shape("system-monitor", shape, settings);
        filled_with_card(&one, shape, filler, 1.0).1
    };
    let short = card(hexagon, Filler::Dots, &[("title", "CPU")]).expect("a card");
    let long = [("title", "Everything This PC Does")];
    let long = card(hexagon, Filler::Dots, &long).expect("a card");
    assert!(long.2 > short.2 + 60.0, "{short:?} and {long:?}");
    assert_eq!((short.0, short.1, short.3), (long.0, long.1, long.3));
    // None without a filler, without a title, in a rounded rectangle, and
    // in the raised part of a notched panel.
    assert_eq!(card(hexagon, Filler::None, &[]), None);
    let bare = [("show_title", "false"), ("icons", "false")];
    assert_eq!(card(hexagon, Filler::Dots, &bare), None);
    let rounded = (PanelShape::Rounded, Flip::default());
    assert_eq!(card(rounded, Filler::Dots, &[]), None);
    let notched = (PanelShape::Notched, Flip::default());
    assert_eq!(card(notched, Filler::Dots, &[]), None);
}

/// Every edge filler round a System Monitor (docs/specs/edge-fillers.md §1).
#[test]
fn every_edge_filler() {
    let shape = (PanelShape::Hexagon, Flip::default());
    check_with("edge-fillers", &|scale| {
        let fillers = Filler::ALL.into_iter().filter(|f| *f != Filler::None);
        let pictures: Vec<_> = fillers
            .map(|filler| {
                let one = in_shape("system-monitor", shape, &[(EDGE_FILLER, filler.as_str())]);
                assert_eq!(one.filler, filler);
                filled(&one, shape, one.filler, scale)
            })
            .collect();
        spread_sheet(&pictures)
    });
}

/// A filler changes only pixels that were the bare panel: none of what a
/// widget shows, none of its frame line, none outside its shape; and it
/// does show where a shape leaves room (docs/specs/edge-fillers.md §2).
#[test]
fn an_edge_filler_is_only_on_the_bare_panel() {
    let shapes = [
        PanelShape::Oval,
        PanelShape::Hexagon,
        PanelShape::Notched,
        PanelShape::CornerCurve,
    ];
    let mut shown = 0;
    for shape in shapes.map(|shape| (shape, Flip::default())) {
        let empty = in_shape("clock", shape, &[]);
        let empty = Definition {
            root: group(Layout::Column, Vec::new()),
            ..empty
        };
        let bare = filled(&empty, shape, Filler::None, 1.0);
        // The bare panel is what most of an empty one is.
        let rgba = |p: &tiny_skia::PremultipliedColorU8| (p.red(), p.green(), p.blue(), p.alpha());
        let mut counts = std::collections::HashMap::new();
        for pixel in bare.pixels().iter().filter(|pixel| pixel.alpha() > 0) {
            *counts.entry(rgba(pixel)).or_insert(0u32) += 1;
        }
        let most = counts.into_iter().max_by_key(|(_, count)| *count);
        let bare = most.expect("a panel").0;
        for id in built_in().iter().map(|one| one.widget.id.name().to_owned()) {
            if id == "dock" {
                continue;
            }
            // Without its corner marks, which lie over a filler.
            let one = in_shape(&id, shape, &[("corner", "none")]);
            let plain = filled(&one, shape, Filler::None, 1.0);
            for filler in [Filler::Grid, Filler::Stardust] {
                let (with, card) = filled_with_card(&one, shape, filler, 1.0);
                // The title's card is its own, under the title.
                let (x, y, w, h) = card.unwrap_or_default();
                let on_card = |n: usize| {
                    let at = (
                        (n as u32 % plain.width()) as f32,
                        (n as u32 / plain.width()) as f32,
                    );
                    (x - 1.0..x + w + 1.0).contains(&at.0) && (y - 1.0..y + h + 1.0).contains(&at.1)
                };
                let changed = plain.pixels().iter().zip(with.pixels()).enumerate();
                let changed = changed.filter(|(n, (a, b))| a != b && !on_card(*n));
                for (_, (was, _)) in changed {
                    assert_eq!(rgba(was), bare, "{id} in {shape:?} with {filler:?}");
                    shown += 1;
                }
            }
        }
    }
    assert!(shown > 1000, "only {shown} pixels of any filler were seen");
    // A rounded rectangle has no such room.
    let rounded = (PanelShape::Rounded, Flip::default());
    let one = in_shape("system-monitor", rounded, &[]);
    let (plain, with) = (
        filled(&one, rounded, Filler::None, 1.0),
        filled(&one, rounded, Filler::Grid, 1.0),
    );
    assert_eq!(plain.data(), with.data());
}

/// The raised part `one` has in `shape` at its own size.
fn raised_in(one: &Definition, shape: (PanelShape, Flip)) -> Option<zenith_core::shape::Raised> {
    let mut fonts = Fonts::bundled();
    let values = |key: &str| widgets::sample("normal", key);
    let mut scene =
        Scene::new(one.root.clone(), &mut fonts, &UserFonts::default()).shaped(shape, one.radius);
    render_scene(&mut scene, &mut fonts, 1.0, one.size, one.radius, &values).1
}

/// A notched panel whose raised part is on top, left or right, and no other
/// panel, holds the title in that part, which grows with it up to a limit; a title too
/// long for that is cut.
#[test]
fn a_title_goes_into_the_raised_part() {
    let across = Flip {
        across: true,
        down: false,
    };
    for id in [
        "battery",
        "calendar",
        "clock",
        "code-scroller",
        "console-runner",
        "log-scroller",
        "uptime",
        "volume",
        "wireframe",
    ] {
        // These show a title only when they are asked to.
        let title = [("title", "Mine"), ("show_title", "true")];
        let settings = if matches!(id, "clock" | "wireframe") {
            &title[..]
        } else {
            &[]
        };
        let one = |shape| in_shape(id, shape, settings);
        let there = (PanelShape::Notched, across);
        let left = (PanelShape::Notched, Flip::default());
        for on_top in [there, left] {
            let one = one(on_top);
            assert!(raised_in(&one, on_top).is_some(), "{id} {on_top:?}");
            assert_eq!(layout_problems(&one, one.size, 1.0), [""; 0]);
        }
        for shape in plain_shapes().into_iter().chain(turned_shapes()) {
            if shape != there && shape != left {
                assert_eq!(raised_in(&one(shape), shape), None, "{id} {shape:?}");
            }
        }
    }
    let there = (PanelShape::Notched, across);
    let long = "A title too long for this panel to show";
    let wide = |title: &str| {
        let one = in_shape("uptime", there, &[("title", title)]);
        (raised_in(&one, there).expect("it has a title"), one)
    };
    let ((short, high), one) = wide("Up");
    assert_eq!(short, one.size.0 * 0.45);
    let (longer, _) = wide("How long this machine is up").0;
    let ((longest, _), one) = wide(long);
    assert!(
        short < longer && longer < longest,
        "{short} {longer} {longest}"
    );
    assert!(longest + high <= one.size.0 * 0.9 + 0.5);
    let problems = layout_problems(&one, one.size, 1.0);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains(long), "{problems:?}");
}

/// The first line of `picture` with something of the widget's content on it:
/// brighter than the panel, away from its edge.
fn first_shown(picture: &Pixmap) -> u32 {
    let (w, h) = (picture.width(), picture.height());
    let bright = |x, y| {
        let at = picture.pixel(x, y);
        at.is_some_and(|p| u16::from(p.red()) + u16::from(p.green()) + u16::from(p.blue()) > 240)
    };
    (0..h)
        .find(|y| (8..w - 8).any(|x| bright(x, *y)))
        .expect("it shows something")
}

/// Without its icon and title a widget's content is where they were: at the
/// top of a plain panel, and in Notched right under a step (CR-0013).
#[test]
fn without_a_heading_the_content_takes_its_place() {
    let notched = |across| {
        let flip = Flip {
            across,
            down: false,
        };
        (PanelShape::Notched, flip)
    };
    let plain = (PanelShape::ALL[0], Flip::default());
    for (id, face) in [
        // The digital face stands in the middle of its panel.
        ("clock", "analog"),
        ("clock", "digital-ring"),
        ("code-scroller", ""),
        ("console-runner", ""),
        ("uptime", ""),
        ("wireframe", ""),
    ] {
        for shape in [plain, notched(false), notched(true)] {
            // How high its raised part is, and where its content begins.
            let of = |on: &'static str| {
                let mut settings = vec![("icons", on), ("show_title", on), ("corner", "none")];
                if !face.is_empty() {
                    settings.push(("face", face));
                }
                let one = in_shape(id, shape, &settings);
                assert_eq!(layout_problems(&one, one.size, 1.0), [""; 0]);
                let raised = raised_in(&one, shape).map_or(0.0, |(_, high)| high);
                let picture = render_shaped(
                    one.root.clone(),
                    1.0,
                    one.size,
                    (shape, one.radius),
                    &|key| widgets::sample("normal", key),
                );
                (raised, first_shown(&picture) as f32)
            };
            let (high, _) = of("true");
            let (step, top) = of("false");
            assert!(
                step <= 8.0 && (high > step || shape == plain),
                "{id} {high}"
            );
            // The padding, and what the first line or a dial leaves over it.
            // Uptime's lines stand beside the middle of its rings (BUG-0016),
            // so its rings are its first thing, in the middle of their room.
            // What stands on a card begins the card's padding lower (CR-0020).
            let card = match id {
                "clock" | "code-scroller" | "console-runner" | "uptime" | "wireframe" => 8.0,
                _ => 0.0,
            };
            // Uptime is 16 DIPs taller with its card, and its rings stand in
            // the middle of that.
            let most = step + 12.0 + card + if id == "uptime" { 26.0 } else { 12.0 };
            assert!(
                top <= most,
                "{id} {face} {shape:?} begins at {top}, not {most}"
            );
        }
    }
}

/// Windows gives a click on a clear pixel to what is behind the window: the
/// corners of the box that are outside the shape must be clear, and its
/// middle must not.
#[test]
fn the_box_outside_a_shape_is_clear() {
    for id in ["system-monitor", "network", "console-runner"] {
        for shape in plain_shapes().into_iter().chain(turned_shapes()) {
            let one = in_shape(id, shape, &[]);
            let picture = render_shaped(
                one.root.clone(),
                1.0,
                one.size,
                (shape, one.radius),
                &|key| widgets::sample("normal", key),
            );
            let (w, h) = (picture.width(), picture.height());
            let size = (w as f32, h as f32);
            let mut points = shape
                .0
                .outline_with(size, one.radius, raised_in(&one, shape));
            shape.1.turn(&mut points, w as f32, h as f32);
            let inside = |x: f32, y: f32| {
                let mut odd = false;
                for (n, a) in points.iter().enumerate() {
                    let b = points[(n + 1) % points.len()];
                    if (a.1 <= y) != (b.1 <= y) {
                        odd ^= x < a.0 + (b.0 - a.0) * (y - a.1) / (b.1 - a.1);
                    }
                }
                odd
            };
            let shown = |x: u32, y: u32| picture.pixel(x, y).is_some_and(|p| p.alpha() > 0);
            for y in (2..h - 2).step_by(3) {
                for x in (2..w - 2).step_by(3) {
                    let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                    // Not judged where the edge runs through the pixel.
                    let near = [(-1.5, 0.0), (1.5, 0.0), (0.0, -1.5), (0.0, 1.5)];
                    let here = inside(fx, fy);
                    if near.iter().any(|(dx, dy)| inside(fx + dx, fy + dy) != here) {
                        continue;
                    }
                    assert_eq!(shown(x, y), here, "{id} {shape:?} at {x}, {y}");
                }
            }
        }
    }
}

/// Every widget in every shape at its minimum, default and one and a half
/// times its default size: nothing overlaps, no label or figure is cut
/// short and nothing is past the panel's edge.
#[test]
fn widgets_fit_inside_every_shape() {
    widgets_fit_inside("shapes", &plain_shapes());
}

#[test]
fn widgets_fit_inside_every_shape_turned_round() {
    widgets_fit_inside("turned", &turned_shapes());
}

fn widgets_fit_inside(name: &str, shapes: &[(PanelShape, Flip)]) {
    let drawn = std::env::var_os("ZENITH_DRAW_SHAPES").is_some();
    let ids: Vec<String> = built_in()
        .iter()
        .map(|d| d.widget.id.name().to_owned())
        .filter(|id| id != "dock")
        .collect();
    let one = |id: &String| {
        let faces: &[&str] = match id.as_str() {
            "clock" => &[
                "digital",
                "analog",
                "ring",
                "analog-digital",
                "digital-ring",
                // With a title.
                "digital+",
                "digital-ring+",
            ],
            // The title is a whole date, and the longest is a Hijri one
            // (CR-0029). With another calendar's date under each day the
            // days are too low in some shapes (BUG-0024), so not yet
            // "islamic/gregorian" and "gregorian/islamic".
            "calendar" => &["", "islamic"],
            _ => &[""],
        };
        let mut problems = Vec::new();
        for face in faces {
            let mut pictures = Vec::new();
            for &shape in shapes {
                let title = if face.ends_with('+') { "true" } else { "false" };
                let face_is = [("face", face.trim_end_matches('+')), ("show_title", title)];
                let (system, also) = face.split_once('/').unwrap_or((face, "none"));
                let calendar_is = [("system", system), ("also", also)];
                let settings = if face.is_empty() {
                    &[][..]
                } else if id == "calendar" {
                    &calendar_is
                } else {
                    &face_is
                };
                let definition = in_shape(id, shape, settings);
                assert_eq!((definition.shape, definition.flip), shape);
                let (w, h) = definition.size;
                for size in [definition.min_size, (w, h), (1.5 * w, 1.5 * h)] {
                    problems.extend(
                        layout_problems(&definition, size, 1.0)
                            .into_iter()
                            .map(|p| format!("{id} {face} {shape:?} at {size:?}: {p}")),
                    );
                }
                if drawn {
                    for size in [definition.size, definition.min_size] {
                        pictures.push(render_shaped(
                            definition.root.clone(),
                            1.0,
                            size,
                            (shape, definition.radius),
                            &|key| widgets::sample("normal", key),
                        ));
                    }
                }
            }
            if drawn {
                let file = Path::new(env!("CARGO_TARGET_TMPDIR"));
                let file = file.join(format!("{name}-{id}{face}.png"));
                spread_sheet(&pictures).save_png(&file).expect("written");
            }
        }
        problems
    };
    let problems: Vec<String> = std::thread::scope(|scope| {
        let all: Vec<_> = ids.iter().map(|id| scope.spawn(move || one(id))).collect();
        all.into_iter()
            .flat_map(|t| t.join().expect("no panic"))
            .collect()
    });
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// Draws `all` beside each other, six a row.
fn spread_sheet(all: &[Pixmap]) -> Pixmap {
    let wide = all.iter().map(Pixmap::width).max().unwrap_or(1) + 8;
    let rows: Vec<u32> = all
        .chunks(6)
        .map(|row| row.iter().map(Pixmap::height).max().unwrap_or(1) + 8)
        .collect();
    let mut sheet = Pixmap::new(wide * 6, rows.iter().sum()).expect("a size");
    let mut y = 0;
    for (row, high) in all.chunks(6).zip(rows) {
        for (n, one) in row.iter().enumerate() {
            let paint = tiny_skia::PixmapPaint::default();
            let none = tiny_skia::Transform::identity();
            sheet.draw_pixmap(n as i32 * wide as i32, y, one.as_ref(), &paint, none, None);
        }
        y += high as i32;
    }
    sheet
}

/// What [`Scene::layout_problems`] says of `definition` at `size` DIPs and
/// `scale`, but for user data that may be cut short.
fn layout_problems(definition: &Definition, size: (f32, f32), scale: f32) -> Vec<String> {
    let mut fonts = Fonts::bundled();
    let mut scene = Scene::new(definition.root.clone(), &mut fonts, &UserFonts::default())
        .shaped((definition.shape, definition.flip), definition.radius);
    let theme = Theme::nova();
    let locale = Locale::fallback();
    let values = |key: &str| widgets::sample("normal", key);
    scene
        .render(
            &mut fonts,
            &Frame {
                theme: &theme,
                locale: &locale,
                values: &values,
                scale,
                background: theme.color(Token::Bg),
                radius: definition.radius,
                now: Duration::ZERO,
                animations: false,
                picture: None,
                halo: false,
                effects: true,
                turning: false,
                scrolling: false,
            },
            (size.0 * scale).round() as u32,
            (size.1 * scale).round() as u32,
        )
        .expect("a non-zero size");
    scene
        .layout_problems(scale)
        .into_iter()
        .filter(|p| !p.contains("Intel(R)") && !p.contains("A long label"))
        .collect()
}
