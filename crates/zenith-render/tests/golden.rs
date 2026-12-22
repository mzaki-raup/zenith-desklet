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
use zenith_core::fonts::{Role, UserFonts};
use zenith_core::format::Locale;
use zenith_core::value::{ImageRef, Key, Time, Value};
use zenith_render::{
    Align, ArcMeter, Area, Bar, Definition, Direction, Element, Fit, Fonts, Frame, Graph,
    GraphStyle, Group, Histogram, Image, Kind, Layout, Length, Scene, Text, Theme, Thresholds,
    Token, widgets, widgets::ClockFace,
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
        _ => return None,
    })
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
    let mut fonts = Fonts::bundled();
    let mut scene = Scene::new(root, &mut fonts, &UserFonts::default());
    let theme = Theme::nova();
    let locale = Locale::fallback();
    scene
        .render(
            &mut fonts,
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
            },
            (size.0 * scale).round() as u32,
            (size.1 * scale).round() as u32,
        )
        .expect("a non-zero size")
        .pixmap
        .clone()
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
            &|key| widget_value(state, key),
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
fn group_layouts() {
    check("group", group_scene());
}

/// The fixed values a widget is drawn with in `state`: `normal`, `warn`,
/// `crit` (a load, a full disk, a low battery, a loud sound) or
/// `unavailable` (every provider faulted or its hardware absent).
fn widget_value(state: &str, key: &str) -> Option<Value> {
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

/// The seven built-in widgets, Disk Space with two volumes.
fn built_in() -> Vec<Definition> {
    widgets::built_in()
        .into_iter()
        .map(|definition| match definition.shape {
            Some(shape) => (shape.build)("C D"),
            None => definition,
        })
        .collect()
}

/// The clock's faces other than the digital one `built_in` has.
fn other_clock_faces() -> Vec<(ClockFace, Definition)> {
    [ClockFace::Analog, ClockFace::Ring]
        .into_iter()
        .map(|face| (face, widgets::clock_face(face)))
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

#[test]
fn the_clocks_other_faces() {
    for (face, definition) in other_clock_faces() {
        for state in ["normal", "unavailable"] {
            let name = format!("widget-clock-{}-{state}", face.as_str());
            check_definition(&name, &definition, state);
        }
    }
}

#[test]
fn every_value_a_widget_shows_is_one_of_the_fixed_ones() {
    for definition in every_definition() {
        for key in definition.root.keys() {
            assert!(
                widget_value("normal", &key).is_some(),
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
        // The check can fail: at half its minimum, every widget is cramped.
        let (mw, mh) = definition.min_size;
        assert!(
            !layout_problems(&definition, (mw / 2.0, mh / 2.0), 1.0).is_empty(),
            "{}",
            definition.widget.id
        );
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// What [`Scene::layout_problems`] says of `definition` at `size` DIPs and
/// `scale`, but for user data that may be cut short.
fn layout_problems(definition: &Definition, size: (f32, f32), scale: f32) -> Vec<String> {
    let mut fonts = Fonts::bundled();
    let mut scene = Scene::new(definition.root.clone(), &mut fonts, &UserFonts::default());
    let theme = Theme::nova();
    let locale = Locale::fallback();
    let values = |key: &str| widget_value("normal", key);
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
