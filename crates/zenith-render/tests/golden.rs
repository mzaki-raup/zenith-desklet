//! Golden images of every element at 1.0, 1.5 and 2.0 scale with fixed
//! values (docs/specs/elements.md §9). Only bundled fonts are used, so
//! every machine draws the same pixels.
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
use zenith_core::value::{ImageRef, Key, Value};
use zenith_render::{
    Align, ArcMeter, Area, Bar, Direction, Element, Fit, Fonts, Frame, Graph, GraphStyle, Group,
    Histogram, Image, Kind, Layout, Length, Scene, Text, Theme, Thresholds, Token,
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
                values: &value,
                scale,
                background: theme.color(Token::Bg),
                now: Duration::ZERO,
                animations: true,
            },
            (W * scale) as u32,
            (H * scale) as u32,
        )
        .expect("a non-zero size")
        .pixmap
        .clone()
}

/// Compares `root` at each scale with its golden; with
/// `ZENITH_UPDATE_GOLDEN` set, writes the goldens instead.
fn check(name: &str, root: Element) {
    let update = std::env::var_os("ZENITH_UPDATE_GOLDEN").is_some();
    let mut failures = Vec::new();
    for (scale, label) in SCALES {
        let actual = render(root.clone(), scale);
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
