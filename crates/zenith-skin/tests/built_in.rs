//! The built-in skin, read from its files: the nine widgets, and what
//! each is for an instance's settings. What they look like is
//! `zenith-render`'s golden images.

use std::collections::BTreeSet;

use zenith_core::config::Rgb;
use zenith_core::format::Locale;
use zenith_core::widget::{Setting, Settings};
use zenith_render::{Action, ArcMeter, Definition, Element, Icon, Kind, Shape, Token, Wireframe};
use zenith_skin::{BUILT_IN_ID, Widget, built_in, built_in_files};

fn widgets() -> Vec<Widget> {
    let loaded = built_in().expect("the built-in skin loads");
    assert_eq!(loaded.warnings, Vec::<String>::new());
    assert_eq!(loaded.value.0.id, BUILT_IN_ID);
    assert_eq!(loaded.value.0.name, "Zenith Nova");
    loaded.value.1
}

/// The widget `id` as an instance with `settings` is, with the drive
/// letters `letters`.
fn made(id: &str, settings: &Settings, letters: Option<&str>) -> Definition {
    let widget = widgets()
        .into_iter()
        .find(|widget| widget.id == id)
        .expect("the widget is in the skin");
    widget.definition(BUILT_IN_ID, settings, &|key| {
        (key == "disks.letters")
            .then(|| letters.map(str::to_owned))
            .flatten()
    })
}

fn plain(id: &str) -> Definition {
    made(id, &Settings::new(), None)
}

fn clock(pairs: &[(&str, Setting)]) -> Definition {
    let settings = pairs
        .iter()
        .map(|(name, value)| ((*name).to_owned(), value.clone()))
        .collect();
    made("clock", &settings, None)
}

fn any(element: &Element, wanted: &dyn Fn(&Kind) -> bool) -> bool {
    wanted(&element.kind)
        || matches!(&element.kind, Kind::Group(g) if g.children.iter().any(|c| any(c, wanted)))
}

fn has(keys: &[zenith_core::value::Key], name: &str) -> bool {
    keys.iter().any(|key| &**key == name)
}

#[test]
fn every_built_in_widget_but_the_dock_has_a_padding_to_set() {
    let (_, widgets) = zenith_skin::built_in().expect("built in").value;
    for widget in widgets {
        let made = widget.definition(BUILT_IN_ID, &Settings::new(), &|_| None);
        let found = made
            .numbers
            .iter()
            .find(|n| n.setting == zenith_skin::PADDING);
        let least = found.map(|n| (n.min, n.max, n.default));
        let expected = match widget.id.as_str() {
            "dock" => None,
            "wireframe" => Some((0, 32, 16)),
            _ => Some((0, 32, 12)),
        };
        assert_eq!(least, expected, "{}", widget.id);
    }
}

#[test]
fn the_table_of_files_is_the_folder() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../skins/zenith-nova");
    let mut on_disk = BTreeSet::new();
    let mut folders = vec![root.clone()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).expect("the skin's folder") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                folders.push(path);
            } else {
                let inside = path.strip_prefix(&root).expect("inside the skin");
                on_disk.insert(inside.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    let embedded: BTreeSet<String> = built_in_files().map(|(file, _)| file.to_owned()).collect();
    assert_eq!(embedded, on_disk);
}

#[test]
fn there_are_seventeen_built_in_widgets_each_with_its_own_type() {
    let all: Vec<Definition> = widgets().iter().map(|w| plain(&w.id)).collect();
    let ids: Vec<&str> = all.iter().map(|d| d.widget.id.as_str()).collect();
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
            "zenith-nova/uptime",
            "zenith-nova/prayer-times",
            "zenith-nova/weather",
            "zenith-nova/animation",
            "zenith-nova/world-map",
            "zenith-nova/ip-addresses",
            "zenith-nova/feed-ticker",
            "zenith-nova/wireframe",
            "zenith-nova/code-scroller",
            "zenith-nova/console-runner",
            "zenith-nova/log-scroller",
            "zenith-nova/dock",
        ]
    );
    for definition in &all {
        assert!(!definition.widget.title.is_empty());
        assert!(!definition.description.is_empty());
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
    for widget in widgets() {
        let definition = plain(&widget.id);
        // An animation alone shows no value, and so asks for none.
        let valueless = widget.id == "animation";
        assert_eq!(definition.keys().is_empty(), valueless, "{}", widget.id);
        assert_eq!(definition.sources.is_empty(), valueless, "{}", widget.id);
        for key in definition.keys() {
            let kind = key.split('.').next().unwrap_or("");
            assert!(
                definition.sources.iter().any(|s| s.kind == kind),
                "{}: {key} has no source",
                widget.id
            );
        }
        // What it draws now is among what it subscribes to.
        for key in definition.root.keys() {
            assert!(has(definition.keys(), &key), "{}: {key}", widget.id);
        }
    }
}

#[test]
fn a_clocks_settings_choose_its_face_its_date_its_numbers_and_its_second_hand() {
    // The date is the one text in label colour at its size.
    let dated = |d: &Definition| {
        any(
            &d.root,
            &|k| matches!(k, Kind::Text(t) if t.size == 15.0 && t.color == Token::TextDim),
        )
    };
    let text = |value: &str| Setting::Text(value.into());
    for (i, (face, name)) in [
        ("digital", "Digital"),
        ("analog", "Analog"),
        ("ring", "Neon Ring"),
        ("analog-digital", "Analog + Digital"),
        ("digital-ring", "Digital + Neon Ring"),
    ]
    .into_iter()
    .enumerate()
    {
        let with = clock(&[("face", text(face))]);
        assert_eq!(with.widget.id.as_str(), "zenith-nova/clock");
        let looks = with.looks.clone().expect("a clock has looks");
        assert_eq!(
            (looks.title.as_str(), looks.setting.as_str()),
            ("Face", "face")
        );
        assert_eq!(looks.current, i);
        assert_eq!(looks.options.len(), 5);
        assert_eq!(looks.options[i], (face.to_owned(), name.to_owned()));
        assert!(dated(&with));
        // Only the dial has numbers, marks and a second hand to switch;
        // every face has the heading's and the frame's two after its own.
        let names: Vec<&str> = with.switches.iter().map(|s| s.setting.as_str()).collect();
        let (own, frame) = names.split_at(names.len() - 4);
        assert_eq!(frame, ["icons", "show_title", "cards", "halo"]);
        // A face with the time as digits can show them as an LCD's (FEAT-0109).
        let own = match (face, own) {
            ("analog", own) => own,
            (_, ["lcd", own @ ..]) => own,
            _ => panic!("{face} has no LCD Digits: {own:?}"),
        };
        match face {
            "analog" | "analog-digital" => {
                assert_eq!(own, ["date", "numbers", "marks", "second_hand"])
            }
            "digital" => assert_eq!(own, ["date"]),
            _ => assert_eq!(own, ["date", "ring_hours", "ring_minutes", "ring_seconds"]),
        }
        // Without the date it is shorter by the date's line, at its
        // minimum too, and the date is gone.
        let bare = clock(&[("face", text(face)), ("date", Setting::Bool(false))]);
        assert!(!dated(&bare), "{face}");
        assert_eq!(bare.size, (with.size.0, with.size.1 - 44.0));
        assert_eq!(bare.min_size, (with.min_size.0, with.min_size.1 - 44.0));
        // A title makes it taller by a line, with the user's text.
        let titled = clock(&[
            ("face", text(face)),
            ("show_title", Setting::Bool(true)),
            ("title", text("Kuala Lumpur")),
        ]);
        let line = 26.0;
        assert_eq!(titled.size, (with.size.0, with.size.1 + line));
        assert_eq!(titled.min_size, (with.min_size.0, with.min_size.1 + line));
        assert_eq!((with.texts.len(), titled.texts.len()), (0, 1));
        assert_eq!(titled.texts[0].default, "Clock");
        assert!(format!("{:?}", titled.root).contains("Kuala Lumpur"));
        // Every face shows the time, and subscribes to every other
        // face's values too: the ring's seconds are there the moment it
        // is chosen.
        assert!(has(&with.root.keys(), "time.now"), "{face}");
        assert!(has(with.keys(), "time.second"), "{face}");
        assert!(with.keys().iter().all(|k| k.starts_with("time.")));
    }
    assert_eq!(clock(&[]).size, (288.0, 120.0));
    assert_eq!(clock(&[("face", text("analog"))]).size, (216.0, 252.0));
    assert_eq!(clock(&[("face", text("ring"))]).min_size, (216.0, 252.0));
    let kind =
        |face: &str, wanted: fn(&Kind) -> bool| any(&clock(&[("face", text(face))]).root, &wanted);
    assert!(kind("analog", |k| matches!(k, Kind::Dial(_))));
    assert!(kind("ring", |k| matches!(k, Kind::Arc(_))));
    assert!(!kind("digital", |k| matches!(
        k,
        Kind::Dial(_) | Kind::Arc(_)
    )));

    let analog = |pairs: &[(&str, bool)]| {
        let mut all = vec![("face", text("analog"))];
        all.extend(pairs.iter().map(|(name, on)| (*name, Setting::Bool(*on))));
        clock(&all)
    };
    let dial = |d: &Definition, wanted: fn(&zenith_render::Dial) -> bool| {
        any(&d.root, &|k| matches!(k, Kind::Dial(dial) if wanted(dial)))
    };
    assert!(dial(&analog(&[]), |d| !d.numbers && d.seconds && d.marks));
    assert!(dial(&analog(&[("marks", false)]), |d| !d.marks));
    assert!(dial(&analog(&[("numbers", true)]), |d| d.numbers && d.seconds));
    assert!(dial(&analog(&[("second_hand", false)]), |d| !d.seconds));
    // A face that isn't one, and a switch that isn't on or off, are the
    // defaults.
    let odd = clock(&[("face", text("sundial")), ("date", text("no"))]);
    assert_eq!(odd, clock(&[]));
}

#[test]
fn the_calendar_has_todays_date_seven_heads_and_forty_two_days() {
    let calendar = plain("calendar");
    // Its own calendar's date, which the scanline goes by too (CR-0029).
    assert_eq!(calendar.root.keys().len(), 1 + 7 + 42 * 2);
    assert!(!has(calendar.keys(), "calendar.system.gregorian.title"));
    for name in [
        "calendar.weekday.6",
        "calendar.system.gregorian.date",
        "calendar.system.gregorian.day.0",
        "calendar.system.gregorian.today.41",
    ] {
        assert!(has(calendar.keys(), name), "{name}");
    }
}

#[test]
fn disk_space_has_a_bar_for_each_volume_and_grows_with_them() {
    let disk = |letters| made("disk-space", &Settings::new(), letters);
    let one = disk(Some("C"));
    let three = disk(Some("C D E"));
    assert!(has(&one.root.keys(), "disks.c.percent"));
    assert!(!has(&one.root.keys(), "disks.d.percent"));
    assert!(has(&three.root.keys(), "disks.e.free"));
    assert_eq!(one.size, (320.0, 168.0));
    assert_eq!(three.size, (320.0, 236.0));
    assert_eq!(three.min_size, (320.0, 236.0));
    // Before the provider has said, C alone; whatever the text holds, a
    // volume is shown once, in order, and what is no drive letter is not.
    assert_eq!(disk(None), one);
    assert_eq!(disk(Some("C C")), one);
    assert_eq!(disk(Some("C 7 DD")), one);
    assert_eq!(disk(Some("E C D")), three);
    // It subscribes to every volume it may come to show, and is made
    // again when the letters change.
    assert_eq!(one.rebuilt_on.len(), 1);
    assert_eq!(&*one.rebuilt_on[0], "disks.letters");
    assert!(has(one.keys(), "disks.z.label"));
    assert!(has(one.keys(), "disks.letters"));
}

#[test]
fn only_the_volume_widget_acts_on_a_click_or_the_wheel() {
    for widget in widgets() {
        let acts = widget.id == "volume";
        assert_eq!(widget.on_click.is_some(), acts, "{}", widget.id);
        assert_eq!(widget.on_scroll.is_some(), acts, "{}", widget.id);
    }
    let volume = plain("volume");
    assert_eq!(volume.on_click, Some(Action::ToggleMute));
    assert_eq!(volume.on_scroll, Some(Action::ChangeVolume));
    // Its own switch, its icon's, its card's, then the two every Zenith Nova widget has.
    let names: Vec<&str> = volume.switches.iter().map(|s| s.setting.as_str()).collect();
    assert_eq!(names, ["beep", "icons", "cards", "halo"]);
    assert!(volume.switches[0].default);
}

#[test]
fn the_battery_warns_as_it_runs_low() {
    // The ring is the first thing in the face, which sits in the skin's
    // bracket frame.
    fn first_arc(element: &Element) -> Option<&ArcMeter> {
        match &element.kind {
            Kind::Arc(arc) => Some(arc),
            Kind::Group(group) => group.children.iter().find_map(first_arc),
            _ => None,
        }
    }
    let battery = plain("battery");
    let arc = first_arc(&battery.root).expect("a ring");
    assert_eq!(arc.thresholds.token(0.5, Token::Accent), Token::Accent);
    assert_eq!(arc.thresholds.token(0.15, Token::Accent), Token::Warn);
    assert_eq!(arc.thresholds.token(0.05, Token::Accent), Token::Crit);
}

#[test]
fn every_widget_can_hide_its_brackets_and_its_halo() {
    // Its corners have marks while Widget Corner is not None (FEAT-0117).
    let has_brackets = |root: &Element| {
        any(root, &|kind| {
            matches!(kind, Kind::Brackets(corners)
                if corners.mark != zenith_render::Mark::None && corners.shine.is_none())
        })
    };
    // A dock's frame is its bar, not the clear window around it.
    for widget in widgets().iter().filter(|w| w.id != "dock") {
        let made = |settings: &[(&str, Setting)]| {
            let settings: Settings = settings
                .iter()
                .map(|(key, value)| ((*key).to_owned(), value.clone()))
                .collect();
            widget.definition(BUILT_IN_ID, &settings, &|_| None)
        };
        // Both are there until switched off, each by its own setting.
        let plain = made(&[]);
        assert!(has_brackets(&plain.root) && plain.halo, "{}", widget.id);
        let bare = made(&[("corner", Setting::Text("none".into()))]);
        assert!(!has_brackets(&bare.root) && bare.halo, "{}", widget.id);
        let flat = made(&[("halo", Setting::Bool(false))]);
        assert!(has_brackets(&flat.root) && !flat.halo, "{}", widget.id);
        // A reflection lies on one corner in place of the marks.
        let lit = made(&[("reflection", Setting::Text("north-west".into()))]);
        let shines = any(&lit.root, &|kind| {
            matches!(kind, Kind::Brackets(corners)
                if corners.shine == Some(zenith_render::Compass::NorthWest))
        });
        assert!(shines && !has_brackets(&lit.root), "{}", widget.id);
        // Its cards are lit on the same corner, and none without it.
        let cards = |root: &Element, lit: bool| {
            !any(
                root,
                &|kind| matches!(kind, Kind::Card(card) if card.shine.is_some() != lit),
            )
        };
        assert!(
            cards(&lit.root, true) && cards(&plain.root, false),
            "{}",
            widget.id
        );
    }
}

/// Every icon under `element`.
fn icons(element: &Element) -> Vec<&Icon> {
    match &element.kind {
        Kind::Icon(icon) => vec![icon],
        Kind::Group(group) => group.children.iter().flat_map(icons).collect(),
        _ => Vec::new(),
    }
}

#[test]
fn each_widget_shows_or_hides_its_icons_in_a_colour_of_its_own() {
    for widget in widgets() {
        // The Weather's drawings are what it shows, not only its heading:
        // `the_weather_keeps_its_drawings_without_its_heading_icon`.
        if widget.id.as_str() == "weather" {
            continue;
        }
        let made = |settings: &[(&str, Setting)]| {
            let settings: Settings = settings
                .iter()
                .map(|(key, value)| ((*key).to_owned(), value.clone()))
                .collect();
            widget.definition(BUILT_IN_ID, &settings, &|_| None)
        };
        let plain = made(&[]);
        let shown = icons(&plain.root);
        let expected = match widget.id.as_str() {
            // Each with the one in its heading (CR-0018).
            "system-monitor" => 6,
            "network" => 3,
            "disk-space" => 2,
            "wireframe" | "dock" => 0,
            _ => 1,
        };
        assert_eq!(shown.len(), expected, "{}", widget.id);
        if expected == 0 {
            // No icon's colour: the Dock has its separators' alone (FEAT-0112).
            let colors: Vec<&str> = plain.colors.iter().map(|c| c.setting.as_str()).collect();
            let own: &[&str] = match widget.id.as_str() {
                "dock" => &["separator_color"],
                _ => &[],
            };
            assert_eq!(colors, own, "{}", widget.id);
            continue;
        }
        // In the accent until it has a colour of its own.
        assert!(
            shown
                .iter()
                .all(|i| i.color == Token::Accent && i.own.is_none())
        );
        assert_eq!(plain.colors[0].setting, "icon_color");
        let own = made(&[("icon_color", Setting::Text("#0A141E".into()))]);
        assert!(
            icons(&own.root)
                .iter()
                .all(|i| i.own == Some(Rgb(10, 20, 30)))
        );
        let warn = made(&[("icon_color", Setting::Text("warn".into()))]);
        assert!(icons(&warn.root).iter().all(|i| i.color == Token::Warn));
        // What is no colour is the default.
        assert_eq!(made(&[("icon_color", Setting::Text("#12".into()))]), plain);
        // Hidden, they are gone and so is their colour's row, and the
        // widget is the size it was.
        let bare = made(&[("icons", Setting::Bool(false))]);
        assert!(icons(&bare.root).is_empty(), "{}", widget.id);
        assert!(
            bare.colors.iter().all(|c| c.setting != "icon_color"),
            "{}",
            widget.id
        );
        assert_eq!(bare.size, plain.size, "{}", widget.id);
    }
}

/// Weather (docs/specs/weather.md §3): one icon in the heading, the sky
/// now and on each of five days as drawings that follow it, and one in
/// front of each of six small figures.
#[test]
fn the_weather_keeps_its_drawings_without_its_heading_icon() {
    let made = |settings: &[(&str, Setting)]| {
        let settings: Settings = settings
            .iter()
            .map(|(key, value)| ((*key).to_owned(), value.clone()))
            .collect();
        made("weather", &settings, None)
    };
    let off = |key: &'static str| (key, Setting::Bool(false));
    let plain = made(&[]);
    let shown = icons(&plain.root);
    assert_eq!(shown.len(), 13);
    let follows = |icon: &&&Icon| icon.bind.is_some();
    assert_eq!(shown.iter().filter(follows).count(), 6);
    let small = |icon: &&&Icon| icon.color == Token::AccentAlt;
    assert_eq!(shown.iter().filter(small).count(), 6);
    // The heading's icon goes; the drawings are the weather itself.
    let bare = made(&[off("icons")]);
    assert_eq!(icons(&bare.root).len(), 12);
    assert_eq!(bare.size, plain.size);
    // Each part has its own switch.
    for (part, left) in [
        ("feels", 12),
        ("humidity_wind", 11),
        ("rain", 12),
        ("sun", 11),
        ("days", 8),
    ] {
        assert_eq!(icons(&made(&[off(part)]).root).len(), left, "{part}");
    }
    // Only the sky now moves, and not when the user wants it still.
    let moving = |icon: &&&Icon| icon.moving;
    assert_eq!(shown.iter().filter(moving).count(), 1);
    let still = made(&[off("moving")]);
    let shown_still = icons(&still.root);
    assert_eq!(shown_still.len(), 13);
    assert_eq!(shown_still.iter().filter(moving).count(), 0);
    // The heading's icon is in the look every widget's is; the sky, the
    // days and the small figures are painted in their own colours until
    // the user wants one colour.
    let painted = |icon: &&&Icon| icon.sky == Some(zenith_render::SkyLook::Colour);
    assert_eq!(icons(&plain.root).iter().filter(painted).count(), 12);
    let neon = made(&[("sky", Setting::Text("neon".into()))]);
    let tubes = |icon: &&&Icon| icon.sky == Some(zenith_render::SkyLook::Neon);
    assert_eq!(icons(&neon.root).iter().filter(tubes).count(), 12);
    let colours: Vec<&str> = plain.colors.iter().map(|c| &*c.setting).collect();
    assert_eq!(colours, ["icon_color"]);
    let own = made(&[
        ("sky", Setting::Text("plain".into())),
        ("sky_color", Setting::Text("#0A141E".into())),
        ("detail_color", Setting::Text("warn".into())),
    ]);
    let shown = icons(&own.root);
    let dark = |icon: &&&Icon| icon.own == Some(Rgb(10, 20, 30));
    assert_eq!(shown.iter().filter(dark).count(), 6);
    let warn = |icon: &&&Icon| icon.color == Token::Warn;
    assert_eq!(shown.iter().filter(warn).count(), 6);
    assert!(shown.iter().all(|icon| icon.sky.is_none()));
    assert_eq!(own.colors.len(), 3);
}

#[test]
fn a_clock_of_two_faces_has_the_chosen_one_on_top() {
    /// The parts of the face from the top: a dial, a ring, or a time.
    fn parts(element: &Element, out: &mut Vec<&'static str>) {
        match &element.kind {
            Kind::Dial(_) => out.push("analog"),
            Kind::Arc(_) => out.push("ring"),
            Kind::Text(text) if text.size == 18.0 => out.push("digital"),
            Kind::Group(group) => group.children.iter().for_each(|c| parts(c, out)),
            _ => {}
        }
    }
    let text = |value: &str| Setting::Text(value.into());
    for (face, key, tops) in [
        (
            "analog-digital",
            "analog_digital_top",
            ["analog", "digital"],
        ),
        ("digital-ring", "digital_ring_top", ["digital", "ring"]),
    ] {
        for top in tops {
            let made = clock(&[("face", text(face)), (key, text(top))]);
            let mut found = Vec::new();
            parts(&made.root, &mut found);
            // The rings are one inside the other.
            found.dedup();
            assert_eq!(found.len(), 2, "{face}: {found:?}");
            assert_eq!(found[0], top, "{face}: {found:?}");
            // Its pane offers which is on top, and only its own, beside the
            // panel's shape every widget has.
            let offered: Vec<&str> = made.choices.iter().map(|c| c.setting.as_str()).collect();
            // And the corners every widget has (FEAT-0117).
            let corners = ["corner", "corner_outline", "reflection"];
            let all = [
                &[key, "date_form"][..],
                &corners[..],
                &["panel_shape", "edge_filler"][..],
            ]
            .concat();
            assert_eq!(offered, all);
        }
    }
    let one = clock(&[]);
    let offered: Vec<&str> = one.choices.iter().map(|c| c.setting.as_str()).collect();
    assert_eq!(
        offered,
        [
            "date_form",
            "corner",
            "corner_outline",
            "reflection",
            "panel_shape",
            "edge_filler"
        ]
    );
}

#[test]
fn a_clocks_rings_are_switched_and_coloured_one_by_one() {
    fn arcs(element: &Element, inset: f32, out: &mut Vec<(String, f32, Option<Rgb>)>) {
        match &element.kind {
            Kind::Arc(arc) => {
                let key = arc.bind.as_ref().map(|k| k.to_string());
                out.push((key.unwrap_or_default(), inset, arc.own));
            }
            Kind::Group(group) => {
                let inset = inset + group.padding;
                group.children.iter().for_each(|c| arcs(c, inset, out));
            }
            _ => {}
        }
    }
    for shown in 0..8 {
        let on = |bit: i32| Setting::Bool(shown & bit != 0);
        let made = clock(&[
            ("face", Setting::Text("ring".into())),
            ("ring_seconds", on(1)),
            ("ring_minutes", on(2)),
            ("ring_hours", on(4)),
            ("ring_hour_color", Setting::Text("#0A141E".into())),
        ]);
        let mut found = Vec::new();
        arcs(&made.root, 0.0, &mut found);
        let keys: Vec<&str> = found.iter().map(|(key, ..)| key.as_str()).collect();
        let all = [(1, "time.second"), (2, "time.minute"), (4, "time.hour")];
        let wanted = all.iter().filter(|(bit, _)| shown & bit != 0);
        assert_eq!(keys, wanted.map(|(_, key)| *key).collect::<Vec<_>>());
        // The outermost has all the room of its card (CR-0021), and each is inside the last.
        assert!(found.first().is_none_or(|(_, inset, _)| *inset == 20.0));
        assert!(found.windows(2).all(|two| two[0].1 < two[1].1));
        let own = found.iter().find(|(key, ..)| key == "time.hour");
        assert!(own.is_none_or(|(_, _, own)| *own == Some(Rgb(10, 20, 30))));
    }
}

#[test]
fn a_title_is_the_users_words_and_the_default_without_any() {
    fn texts(element: &Element, out: &mut Vec<String>) {
        match &element.kind {
            Kind::Text(text) => {
                let mut shown = String::new();
                text.format
                    .write(&mut shown, None, &|_| None, &Locale::fallback());
                out.push(shown);
            }
            Kind::Group(group) => group.children.iter().for_each(|c| texts(c, out)),
            _ => {}
        }
    }
    for id in ["log-scroller", "code-scroller", "console-runner", "uptime"] {
        let widgets = widgets();
        let widget = widgets.iter().find(|w| w.id == id).expect("built in");
        let shown = |settings: &[(&str, Setting)]| {
            let settings: Settings = settings
                .iter()
                .map(|(key, value)| ((*key).to_owned(), value.clone()))
                .collect();
            let made = widget.definition(BUILT_IN_ID, &settings, &|_| None);
            let mut all = Vec::new();
            texts(&made.root, &mut all);
            (all.first().cloned().unwrap_or_default(), made.texts)
        };
        let words = |text: &str| ("title", Setting::Text(text.into()));
        let (plain, offered) = shown(&[]);
        assert_eq!(plain, offered[0].default);
        assert_eq!(shown(&[words("My {x} & co")]).0, "My {x} & co");
        assert_eq!(shown(&[words("")]).0, plain);
        assert_eq!(shown(&[words(&"x".repeat(61))]).0, plain);
        let off = ("show_title", Setting::Bool(false));
        let (first, offered) = shown(&[off, words("Mine")]);
        assert!(first != "Mine" && offered.is_empty());
        // Without the icon the title stays.
        let bare = ("icons", Setting::Bool(false));
        assert_eq!(shown(&[bare, words("Mine")]).0, "Mine");
    }
}

#[test]
fn a_calendar_shows_the_calendar_it_is_set_to() {
    let widgets = widgets();
    let widget = widgets
        .iter()
        .find(|w| w.id == "calendar")
        .expect("built in");
    let made = |system: &str, also: &str| {
        let text = |text: &str| Setting::Text(text.into());
        let settings = Settings::from([
            ("system".to_owned(), text(system)),
            ("also".to_owned(), text(also)),
        ]);
        widget.definition(BUILT_IN_ID, &settings, &|_| None)
    };
    let maya = made("maya", "none");
    assert!(has(&maya.root.keys(), "calendar.system.maya.day.41"));
    assert!(!has(&maya.root.keys(), "calendar.system.gregorian.title"));
    let both = made("gregorian", "islamic");
    assert!(has(&both.root.keys(), "calendar.system.islamic.date"));
    assert_eq!(both.size.1, maya.size.1 + 116.0);
    // Each day has the other calendar's number under it, from one table.
    assert!(has(&both.root.keys(), "calendar.system.gregorian.with"));
    assert!(!has(&maya.root.keys(), "calendar.system.maya.with"));
    // It subscribes to every one, so another is there when it is chosen.
    assert_eq!(both.keys(), maya.keys());
    assert!(has(both.keys(), "calendar.system.attic.today.0"));
}

/// The scenes an Animation has, and what one set to a scene that is no
/// more plays (CR-0027).
#[test]
fn an_animation_set_to_a_scene_that_is_gone_plays_the_first_it_had() {
    fn scene(element: &Element) -> Option<zenith_render::Vista> {
        match &element.kind {
            Kind::Scenery(scenery) => Some(scenery.scene),
            Kind::Group(group) => group.children.iter().find_map(scene),
            _ => None,
        }
    }
    let set = |value: &str| {
        let settings = Settings::from([("scene".to_owned(), Setting::Text(value.into()))]);
        scene(&made("animation", &settings, None).root)
    };
    use zenith_render::Vista;
    assert_eq!(scene(&plain("animation").root), Some(Vista::Cockpit));
    for (value, vista) in Vista::ALL {
        assert_eq!(set(value), Some(vista), "{value}");
    }
    for gone in ["car", "grid", "plane", "porthole"] {
        assert_eq!(set(gone), Some(Vista::Cockpit), "{gone}");
    }
}

#[test]
fn a_world_map_marks_as_many_other_places_as_it_is_set_to_each_in_its_colours() {
    fn map(element: &Element) -> Option<&zenith_render::Map> {
        match &element.kind {
            Kind::Map(map) => Some(map),
            Kind::Group(group) => group.children.iter().find_map(map),
            _ => None,
        }
    }
    let at = |settings: &[(&str, Setting)]| {
        let settings = settings
            .iter()
            .map(|(key, value)| ((*key).to_owned(), value.clone()))
            .collect();
        made("world-map", &settings, None)
    };
    let text = |text: &str| Setting::Text(text.into());
    // At first: its own dot in the secondary colour, the land shaded,
    // and no other place.
    let first = plain("world-map");
    let plain = map(&first.root).expect("a map");
    assert!(plain.dot && plain.land && plain.daylight && plain.grid);
    assert_eq!(plain.light.token, Token::AccentAlt);
    assert_eq!((plain.reach, plain.pins.len()), (1.0, 0));
    // Its own dot's colours and reach, and three places of ten.
    let definition = at(&[
        ("dot_color", text("#102030")),
        ("ring_color", text("accent")),
        ("ring_size", Setting::Integer(10)),
        ("land", Setting::Bool(false)),
        ("places", text("3")),
        ("place_2", text("3.15° N, 101.7° E")),
        ("dot_2", text("#FFD400")),
        ("ring_2", text("text")),
        ("size_2", Setting::Integer(1)),
        // Beyond the three: not shown.
        ("dot_4", text("#FFFFFF")),
    ]);
    let set = map(&definition.root).expect("a map");
    assert_eq!(set.light.own, Some(Rgb(0x10, 0x20, 0x30)));
    assert_eq!((set.ring.token, set.ring.own), (Token::Accent, None));
    assert_eq!((set.reach, set.land), (2.0, false));
    assert_eq!(set.pins.len(), 3);
    // Tokyo as the file has it, in the file's colour and at the usual reach.
    assert_eq!(set.pins[0].at, (35.6762, 139.6503));
    assert_eq!(set.pins[0].dot.token, Token::Warn);
    assert_eq!(set.pins[0].reach, 1.0);
    assert_eq!(set.pins[1].at, (3.15, 101.7));
    assert_eq!(set.pins[1].dot.own, Some(Rgb(0xFF, 0xD4, 0x00)));
    assert_eq!(set.pins[1].ring.token, Token::Text);
    assert_eq!(set.pins[1].reach, 0.2);
    // Its settings show only the places it has.
    let shown = |d: &Definition, setting: &str| d.numbers.iter().any(|n| n.setting == setting);
    assert!(shown(&definition, "size_3") && !shown(&definition, "size_4"));
    assert!(!shown(&first, "size_1"));
}

#[test]
fn a_wireframe_is_the_shape_it_is_set_to_at_that_shapes_own_speed() {
    fn shape(element: &Element) -> Option<&Wireframe> {
        match &element.kind {
            Kind::Wireframe(wireframe) => Some(wireframe),
            Kind::Group(group) => group.children.iter().find_map(shape),
            _ => None,
        }
    }
    let at = |settings: &[(&str, Setting)]| {
        let settings = settings
            .iter()
            .map(|(key, value)| ((*key).to_owned(), value.clone()))
            .collect();
        made("wireframe", &settings, None)
    };
    let first = plain("wireframe");
    let options = first.looks.clone().expect("it has shapes").options;
    assert_eq!(options.len(), Shape::ALL.len());
    for (value, _) in &options {
        let chosen = Setting::Text(value.clone());
        let definition = at(&[("shape", chosen.clone())]);
        // Its own speed is the only number it offers beside the padding and
        // the corner radius, within its bounds.
        let planet = matches!(value.as_str(), "planet" | "earth");
        let numbers: Vec<&str> = (definition.numbers.iter())
            .map(|n| n.setting.as_str())
            .collect();
        let own = format!("{value}_speed");
        assert_eq!(numbers.len(), 3, "{value}: {numbers:?}");
        for key in [own.as_str(), "padding", "corner_radius"] {
            assert!(numbers.contains(&key), "{value}: {numbers:?}");
        }
        assert_eq!(definition.texts.len(), usize::from(planet), "{value}");
        let speed = &definition.numbers[0];
        let drawn = shape(&definition.root).expect("a shape");
        assert!(Shape::ALL.contains(&(value.as_str(), drawn.shape)));
        assert_eq!(drawn.dot, planet);
        assert_eq!(speed.setting, format!("{value}_speed"));
        let turning = |n: i64| {
            let key = speed.setting.as_str();
            let made = at(&[("shape", chosen.clone()), (key, Setting::Integer(n))]);
            shape(&made.root).expect("a shape").speed
        };
        assert_eq!(turning(speed.min), speed.min as f32);
        assert_eq!(turning(speed.max), speed.max as f32);
        // Out of bounds is the default, as any value it can't have.
        assert_eq!(turning(speed.max + 1), speed.default as f32);
        assert_eq!(turning(0), speed.default as f32);
        // The accent, until the user wants the real thing's.
        assert!(!drawn.real);
        let real = ("colours", Setting::Text("real".into()));
        let real = at(&[("shape", chosen.clone()), real]);
        let real = shape(&real.root).expect("a shape");
        let solids = &Shape::ALL[..7];
        assert_eq!(real.real, !solids.iter().any(|(name, _)| name == value));
        // Every shape is the same size, so choosing one keeps a size the
        // user gave.
        assert_eq!(definition.size, first.size);
        assert_eq!(definition.min_size, first.min_size);
    }
    // The dot is where the user puts it, and goes with its switch.
    let earth = ("shape", Setting::Text("earth".into()));
    let placed = at(&[
        earth.clone(),
        (
            "coordinates",
            Setting::Text("2.9228° N, 101.6572° E".into()),
        ),
    ]);
    let drawn = shape(&placed.root).expect("the earth");
    assert_eq!((drawn.latitude, drawn.longitude), (2.9228, 101.6572));
    // What is not a place is the default's.
    let wrong = at(&[
        earth.clone(),
        ("coordinates", Setting::Text("Cyberjaya".into())),
    ]);
    let drawn = shape(&wrong.root).expect("the earth");
    assert_eq!((drawn.latitude, drawn.longitude), (51.4779, 0.0));
    let without = at(&[earth, ("place", Setting::Bool(false))]);
    assert!(!shape(&without.root).expect("the earth").dot);
    assert_eq!(without.numbers.len(), 3);
    assert!(without.texts.is_empty());
}
