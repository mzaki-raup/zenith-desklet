//! The built-in skin's files say what the Rust definitions they replace
//! said: the same elements, sizes, sources and settings (FEAT-0045).

use std::collections::BTreeSet;

use zenith_core::widget::{Setting, Settings};
use zenith_render::Definition;
use zenith_render::widgets::{
    ClockFace, ClockOptions, battery, calendar, clock_with, disk_space, network, system_monitor,
    volume,
};
use zenith_skin::{BUILT_IN_ID, Host, SettingKind, Widget, built_in, built_in_files};

const HOST: Host = Host {
    providers: &[
        "time", "calendar", "audio", "battery", "cpu", "memory", "gpu", "disks", "diskio",
        "network",
    ],
};

fn widgets() -> Vec<Widget> {
    let loaded = built_in(&HOST).expect("the built-in skin loads");
    assert_eq!(loaded.warnings, Vec::<String>::new());
    assert_eq!(loaded.value.0.id, BUILT_IN_ID);
    assert_eq!(loaded.value.0.name, "Zenith Nova");
    loaded.value.1
}

fn widget(id: &str) -> Widget {
    widgets()
        .into_iter()
        .find(|widget| widget.id == id)
        .expect("the widget is in the skin")
}

/// `widget`, for an instance with `settings` and the drive letters
/// `letters`, is what `was` is.
fn same(widget: &Widget, settings: &Settings, letters: Option<&str>, was: &Definition) {
    let resolved = widget.resolve(settings, &|key| {
        (key == "disks.letters")
            .then(|| letters.map(str::to_owned))
            .flatten()
    });
    assert_eq!(resolved.root, was.root, "{}: elements", widget.id);
    assert_eq!(resolved.size, was.size, "{}: size", widget.id);
    assert_eq!(resolved.min_size, was.min_size, "{}: min size", widget.id);
    assert_eq!(widget.radius, was.radius);
    assert_eq!(widget.name, was.widget.title);
    assert_eq!(widget.description, was.description);
    assert_eq!(
        format!("{BUILT_IN_ID}/{}", widget.id),
        was.widget.id.as_str()
    );
    assert_eq!(widget.on_click, was.on_click);
    assert_eq!(widget.on_scroll, was.on_scroll);
    let sources: Vec<_> = widget
        .sources
        .iter()
        .map(|s| (s.kind.as_str(), s.interval))
        .collect();
    let were: Vec<_> = was.sources.iter().map(|s| (s.kind, s.interval)).collect();
    assert_eq!(sources, were, "{}: sources", widget.id);
    // The switches Settings shows for this instance, in order.
    let switches: Vec<_> = widget
        .settings
        .iter()
        .filter(|spec| widget.applies(spec, settings))
        .filter_map(|spec| match spec.kind {
            SettingKind::Switch { default } => {
                Some((spec.key.as_str(), spec.title.as_str(), default))
            }
            SettingKind::Choice { .. } => None,
        })
        .collect();
    let were: Vec<_> = was
        .switches
        .iter()
        .map(|s| (s.setting, s.title, s.default))
        .collect();
    assert_eq!(switches, were, "{}: switches", widget.id);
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
fn the_six_plain_widgets_are_what_they_were() {
    let none = Settings::new();
    same(&widget("calendar"), &none, None, &calendar());
    same(&widget("volume"), &none, None, &volume());
    same(&widget("battery"), &none, None, &battery());
    same(&widget("system-monitor"), &none, None, &system_monitor());
    same(&widget("network"), &none, None, &network());
}

#[test]
fn disk_space_has_a_row_for_each_drive_and_grows_with_them() {
    let widget = widget("disk-space");
    let none = Settings::new();
    // Before the provider has said: C alone, as a new desktop showed it.
    same(&widget, &none, None, &disk_space("c"));
    same(&widget, &none, Some("C"), &disk_space("C"));
    same(&widget, &none, Some("C D E"), &disk_space("C D E"));
    same(&widget, &none, Some("E C"), &disk_space("C E"));
    // Something that is not a drive letter is left out.
    same(&widget, &none, Some("C 7 DD"), &disk_space("C"));
    assert_eq!(widget.rebuilt_on().collect::<Vec<_>>(), ["disks.letters"]);
}

#[test]
fn the_clock_is_each_face_with_each_switch() {
    let widget = widget("clock");
    for face in ClockFace::ALL {
        for bits in 0..16 {
            let options = ClockOptions {
                date: bits & 1 != 0,
                numbers: bits & 2 != 0,
                marks: bits & 4 != 0,
                second_hand: bits & 8 != 0,
            };
            let mut settings = Settings::new();
            settings.insert("face".into(), Setting::Text(face.as_str().into()));
            settings.insert("date".into(), Setting::Bool(options.date));
            settings.insert("numbers".into(), Setting::Bool(options.numbers));
            settings.insert("marks".into(), Setting::Bool(options.marks));
            settings.insert("second_hand".into(), Setting::Bool(options.second_hand));
            same(&widget, &settings, None, &clock_with(face, options));
        }
    }
    // No settings, and a face that is not one: the digital clock.
    let digital = clock_with(ClockFace::Digital, ClockOptions::default());
    same(&widget, &Settings::new(), None, &digital);
    let mut odd = Settings::new();
    odd.insert("face".into(), Setting::Text("sundial".into()));
    same(&widget, &odd, None, &digital);
    // The faces, as the menu lists them.
    let faces = widget
        .settings
        .iter()
        .find_map(|spec| match &spec.kind {
            SettingKind::Choice { options, default } if spec.key == "face" => {
                Some((spec.title.as_str(), options.clone(), default.as_str()))
            }
            _ => None,
        })
        .expect("the clock has faces");
    let looks = digital.looks.expect("the Rust clock has looks");
    assert_eq!(faces.0, looks.title);
    assert_eq!(faces.2, "digital");
    let were: Vec<_> = looks
        .options
        .iter()
        .map(|(value, name)| ((*value).to_owned(), (*name).to_owned()))
        .collect();
    assert_eq!(faces.1, were);
}
