//! No control of a page lies over another, at the narrowest window and at a
//! wide one, with every widget's settings open: the pages are laid out off
//! the screen and the places of their controls compared.

use std::sync::Arc;

use eframe::egui;
use egui::{Pos2, Rect, Vec2};
use zenith_core::config::{
    AccentMode, AppTheme, Backdrop, BackdropArea, Background, Harmony, LabelMode, LogLevel, Motion,
    Recovery, Rgb, SecondaryMode, Startup, TextMode, WidgetIcons,
};
use zenith_core::fonts::{FontId, UserFonts};
use zenith_core::ipc::{
    ChoiceInfo, ColorInfo, ConsoleInfo, InstanceInfo, Kinds, LogsCount, Monitor, NumberInfo,
    RunnerInfo, State, SwitchInfo, TextInfo,
};
use zenith_core::snap::SnapSettings;
use zenith_core::widget::{Outline, Settings};

use crate::desktop::DesktopPage;
use crate::fonts::FontPicker;
use crate::{form, look};

/// The window's least width less the list of pages, and a wide one.
const WIDTHS: [f32; 2] = [690.0, 1500.0];

fn choice(setting: &str, title: &str, options: &[&str]) -> ChoiceInfo {
    ChoiceInfo {
        setting: setting.into(),
        title: title.into(),
        options: options.iter().map(|o| (*o).to_owned()).collect(),
        current: 0,
    }
}

/// Every built-in widget's own settings, with everything the pane can show.
fn instances() -> Vec<InstanceInfo> {
    let mut all = Vec::new();
    let (skin, widgets) = zenith_skin::built_in().expect("built in").value;
    for widget in widgets {
        let definition = widget.definition(&skin.id, &Settings::new(), &|_| None);
        let type_id = definition.widget.id.as_str();
        let mut one = crate::widgets::tests::instance(&format!("{type_id}#1"), type_id);
        one.choices = definition
            .choices
            .iter()
            .map(|c| {
                let names: Vec<&str> = c.options.iter().map(|(_, name)| name.as_str()).collect();
                choice(&c.setting, &c.title, &names)
            })
            .collect();
        one.numbers = definition
            .numbers
            .iter()
            .map(|n| NumberInfo {
                setting: n.setting.clone(),
                title: n.title.clone(),
                unit: n.unit.clone(),
                min: n.min,
                max: n.max,
                now: n.max,
                default: n.default,
            })
            .collect();
        one.switches = definition
            .switches
            .iter()
            .map(|s| SwitchInfo {
                setting: s.setting.clone(),
                title: s.title.clone(),
                on: true,
            })
            .collect();
        one.colors = definition
            .colors
            .iter()
            .map(|c| ColorInfo {
                setting: c.setting.clone(),
                title: c.title.clone(),
                own: Some(Rgb(0, 200, 200)),
            })
            .collect();
        one.texts = definition
            .texts
            .iter()
            .map(|t| TextInfo {
                setting: t.setting.clone(),
                title: t.title.clone(),
                now: String::new(),
                default: t.default.clone(),
                place: t.place,
                address: t.address,
            })
            .collect();
        one.groups.clone_from(&definition.groups);
        one.rect = Some(zenith_core::snap::Rect {
            left: 100,
            top: 100,
            right: 400,
            bottom: 300,
        });
        let own = Some(Rgb(200, 100, 50));
        (one.accent, one.secondary, one.text, one.label) = (own, own, own, own);
        one.outline = Some(Outline::new(Rgb(200, 100, 50)));
        one.background = Background::Image;
        one.background_image = Some(r"C:\Pictures\A picture with a rather long name.jpg".into());
        one.background_note = Some("The picture could not be read".into());
        one.dock = (type_id == "dock").then_some(12);
        one.logs = (type_id == "log-scroller").then_some(LogsCount {
            sources: 3,
            waiting: 1,
            problems: 1,
        });
        // The one with the most to say: a mistake in the user's own.
        let collection = |id: &str, wrong: Option<String>| ConsoleInfo {
            id: id.into(),
            name: "A collection with a rather long name".into(),
            description: "Machines are found on a network, and one stands out".into(),
            wrong,
        };
        one.runner = (type_id == "console-runner").then(|| RunnerInfo {
            collections: vec![
                collection("vault", None),
                collection(
                    "user:my-collection.toml",
                    Some("Line 12: answer must be a text or a list of lines".into()),
                ),
            ],
            current: 1,
            list: false,
            from: Kinds::Both,
            random: true,
            order: vec![(1, true), (0, false)],
        });
        if let Some(runner) = &one.runner {
            let mut other = one.clone();
            other.id = "console-runner#2".into();
            other.runner = Some(RunnerInfo {
                list: true,
                ..runner.clone()
            });
            all.push(other);
        }
        all.push(one);
    }
    all
}

fn state() -> State {
    let accent = Rgb(0x00, 0xE5, 0xFF);
    State {
        theme: AppTheme::Dark,
        // With no colour found, which has the most to say.
        accent_mode: AccentMode::Backdrop,
        accent,
        windows_accent: Some(accent),
        found: None,
        secondary_mode: SecondaryMode::Auto,
        harmony: Harmony::Nova,
        widget_icons: WidgetIcons::Mono,
        panel_shape: None,
        edge_filler: zenith_core::filler::Filler::None,
        secondary: accent,
        text_mode: TextMode::Custom,
        text: accent,
        label_mode: LabelMode::Custom,
        label: accent,
        background: Background::Mica,
        opacity: 80,
        backdrop: Backdrop::Picture,
        backdrop_behind_icons: true,
        animations: true,
        motion: Motion::default(),
        backdrop_area: BackdropArea::Screen,
        backdrop_picture: Some("wallpapers/A picture with a rather long name.jpg".into()),
        backdrop_note: Some("The picture could not be read".into()),
        fonts: UserFonts::default(),
        startup: Startup::default(),
        start_disabled_by_windows: true,
        recovery: Recovery::default(),
        log_levels: ["activity", "animation", "fetch", "provider", "render"]
            .map(|name| (name.to_owned(), LogLevel::Info))
            .to_vec(),
        snap: SnapSettings::default(),
        monitors: vec![Monitor {
            work: zenith_core::snap::Rect {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1040,
            },
            dpi: 96,
        }],
        types: Vec::new(),
        instances: instances(),
        skins: Vec::new(),
    }
}

fn picker() -> FontPicker {
    FontPicker::new(
        Arc::new(|_| Vec::new()),
        Box::new(Vec::new),
        FontId::Default,
    )
}

/// Lays `page` out in a window `width` wide and high enough for all of it,
/// and says which of its controls lie over each other.
fn overlaps(width: f32, mut page: impl FnMut(&mut egui::Ui)) -> Vec<(Rect, Rect)> {
    let ctx = egui::Context::default();
    look::install(&ctx, look::settings_font(&FontId::Default, &|_| Vec::new()));
    ctx.all_styles_mut(form::style);
    // A grid knows its columns from the frame before.
    for _ in 0..4 {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, 4000.0))),
            ..Default::default()
        };
        ctx.run_ui(input, |ui| page(ui))
            .drop_without_applying_deltas();
    }
    let rects: Vec<Rect> = ctx.viewport(|viewport| {
        let widgets = &viewport.prev_pass.widgets;
        let mut all: Vec<Rect> = Vec::new();
        for (_, layer) in widgets.layers() {
            // A label, a field, a button: not the panes they are in.
            all.extend(layer.iter().map(|w| w.rect).filter(|r| {
                r.is_finite()
                    && r.width() > 2.0
                    && (2.0..=form::FIELD_HEIGHT + 2.0).contains(&r.height())
            }));
        }
        all
    });
    assert!(rects.len() > 5, "nothing was laid out");
    let mut found = Vec::new();
    for (n, a) in rects.iter().enumerate() {
        for b in &rects[n + 1..] {
            let both = a.intersect(*b);
            let inside = a.expand(1.0).contains_rect(*b) || b.expand(1.0).contains_rect(*a);
            if both.width() > 1.0 && both.height() > 1.0 && !inside {
                found.push((*a, *b));
            }
        }
    }
    found
}

#[test]
fn no_widgets_settings_lie_over_each_other() {
    let state = state();
    for instance in &state.instances {
        for width in WIDTHS {
            let mut desktop = DesktopPage::new();
            desktop.select(instance.id.clone());
            let mut picker = picker();
            let found = overlaps(width, |ui| {
                desktop.ui(ui, Some(&state), 1, false, &mut picker, &mut Vec::new());
            });
            assert!(found.is_empty(), "{} at {width}: {found:#?}", instance.id);
        }
    }
}

#[test]
fn nothing_on_the_other_pages_lies_over_anything() {
    let state = state();
    for width in WIDTHS {
        let mut desktop = DesktopPage::new();
        let mut fonts = picker();
        let found = overlaps(width, |ui| {
            crate::appearance::ui(
                ui,
                &state,
                &mut desktop,
                false,
                &mut Vec::new(),
                &mut fonts,
                &mut Vec::new(),
            );
        });
        assert!(found.is_empty(), "Appearance at {width}: {found:#?}");
        let mut startup =
            crate::StartupPage::new(Arc::new(|| Ok(Vec::new())), Box::new(|_| Ok(())));
        let found = overlaps(width, |ui| {
            startup.ui(ui, Some(&state), None, &mut Vec::new());
        });
        assert!(found.is_empty(), "Startup at {width}: {found:#?}");
        let mut packs = crate::packs::PacksPage::new("skins".into());
        let found = overlaps(width, |ui| {
            packs.ui(
                ui,
                Some(&state),
                None,
                false,
                &|| Ok(()),
                &mut Vec::new(),
                &mut false,
            );
        });
        assert!(found.is_empty(), "Import / Export at {width}: {found:#?}");
    }
}
