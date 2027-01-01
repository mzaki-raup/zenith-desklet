//! Widget types and instances (DESIGN §4.5). A type is a template; what is
//! on the desktop is an instance of one, with its own id (`clock#2`), name,
//! overrides and settings. Anything an instance doesn't set follows its type.

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;
use std::sync::Arc;

use crate::bus::WidgetId;
use crate::config::Rgb;

/// A widget type's id: `<skin>/<name>`, such as `zenith-nova/clock`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TypeId(Arc<str>);

impl TypeId {
    pub fn new(id: &str) -> Self {
        Self(Arc::from(id))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The part after the skin, which instance ids are made from: `clock`.
    pub fn name(&self) -> &str {
        self.0.rsplit('/').next().unwrap_or(&self.0)
    }
}

impl fmt::Display for TypeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// An instance's stable id: its type's name and a number from 1, written
/// `clock#2`. It is what `layout.toml`, the logs and a crash report call
/// the widget.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct InstanceId {
    name: Arc<str>,
    n: u32,
}

impl InstanceId {
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn number(&self) -> u32 {
        self.n
    }
}

impl fmt::Display for InstanceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}#{}", self.name, self.n)
    }
}

/// Why a text is not an instance id.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("\"{0}\" is not a widget id: expected a name, \"#\" and a number from 1, like clock#1")]
pub struct BadInstanceId(String);

impl FromStr for InstanceId {
    type Err = BadInstanceId;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let bad = || BadInstanceId(text.to_owned());
        let (name, n) = text.rsplit_once('#').ok_or_else(bad)?;
        // No sign, no leading zero: one id has one spelling.
        if name.is_empty()
            || name.contains('/')
            || n.starts_with('0')
            || !n.bytes().all(|b| b.is_ascii_digit())
        {
            return Err(bad());
        }
        let n = n.parse().map_err(|_| bad())?;
        Ok(Self {
            name: Arc::from(name),
            n,
        })
    }
}

/// One setting's value, as a type's defaults and an instance's
/// `[instance.settings]` hold it.
#[derive(Clone, Debug, PartialEq)]
pub enum Setting {
    Bool(bool),
    Integer(i64),
    Float(f64),
    Text(String),
    List(Vec<Setting>),
    Table(Settings),
}

/// How long a text setting may be, in characters.
pub const LINE_CHARS: usize = 60;

/// `text` can be a text setting: one line, and not too long.
pub fn is_line(text: &str) -> bool {
    text.chars().count() <= LINE_CHARS && !text.contains(char::is_control)
}

/// How long a feed's address may be.
pub const ADDRESS_CHARS: usize = 300;

/// `text` can be an address setting: `https://`, a site with no name and
/// password before it, one line.
pub fn is_address(text: &str) -> bool {
    let Some(rest) = text.strip_prefix("https://") else {
        return false;
    };
    let site = rest.split(['/', '?', '#']).next().unwrap_or_default();
    text.len() <= ADDRESS_CHARS
        && !site.is_empty()
        && !site.starts_with(':')
        && !site.contains('@')
        && !text.contains(|c: char| c.is_control() || c.is_whitespace())
}

/// Settings by name.
pub type Settings = BTreeMap<String, Setting>;

/// A widget type: what every instance of it starts from.
#[derive(Clone, Debug, PartialEq)]
pub struct WidgetType {
    pub id: TypeId,
    /// Its name as shown to the user: "Clock".
    pub title: String,
    pub defaults: Settings,
}

/// The widest an instance's own outline may be, in DIPs. 0 is no line.
pub const OUTLINE_WIDTH_MAX: f32 = 8.0;

/// An instance's own frame line (DESIGN §4.5): its colour, how thick it is
/// in DIPs (0 to [`OUTLINE_WIDTH_MAX`]) and how much of it shows, in
/// percent (0 to 100).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outline {
    pub color: Rgb,
    pub width: f32,
    pub opacity: u8,
}

impl Outline {
    /// A line of `color` as thick as the theme's, fully shown: where an
    /// own outline starts.
    pub fn new(color: Rgb) -> Self {
        Self {
            color,
            width: 1.0,
            opacity: 100,
        }
    }

    /// This outline with its width and opacity brought inside their ranges
    /// and the width to the half DIP a file holds.
    pub fn clamped(self) -> Self {
        let width = if self.width.is_finite() {
            (self.width.clamp(0.0, OUTLINE_WIDTH_MAX) * 2.0).round() / 2.0
        } else {
            1.0
        };
        Self {
            color: self.color,
            width,
            opacity: self.opacity.min(100),
        }
    }
}

/// What an instance changes about its type's look. `None` follows the
/// skin and the global theme (DESIGN §4.4).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Overrides {
    pub accent: Option<Rgb>,
    pub secondary: Option<Rgb>,
    /// Main and label text.
    pub text: Option<Rgb>,
    pub label: Option<Rgb>,
    /// Its own frame line.
    pub outline: Option<Outline>,
}

/// One widget on the desktop.
#[derive(Clone, Debug, PartialEq)]
pub struct Instance {
    pub id: InstanceId,
    /// What the bus and the scheduler call it while the host runs. Not
    /// saved: a new run gives new ones.
    pub widget: WidgetId,
    pub type_id: TypeId,
    /// The user's name for it ("Game server log"), if they gave one.
    pub name: Option<String>,
    pub overrides: Overrides,
    /// Only what this instance sets; the rest follows the type.
    pub settings: Settings,
}

/// An instance with its type's defaults filled in: what is drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct Resolved {
    /// What settings and the logs show: the user's name, or the type's
    /// title when there is none.
    pub label: String,
    pub accent: Option<Rgb>,
    pub secondary: Option<Rgb>,
    pub text: Option<Rgb>,
    /// Its own label text colour (not its name: that is `label`).
    pub label_colour: Option<Rgb>,
    pub outline: Option<Outline>,
    pub settings: Settings,
}

/// `instance` as it is drawn: each setting it names replaces the type's
/// default of that name whole (a list or table is not merged into), and
/// every other default stands.
pub fn resolve(widget_type: &WidgetType, instance: &Instance) -> Resolved {
    let mut settings = widget_type.defaults.clone();
    settings.extend(
        instance
            .settings
            .iter()
            .map(|(name, value)| (name.clone(), value.clone())),
    );
    Resolved {
        label: instance
            .name
            .clone()
            .unwrap_or_else(|| widget_type.title.clone()),
        accent: instance.overrides.accent,
        secondary: instance.overrides.secondary,
        text: instance.overrides.text,
        label_colour: instance.overrides.label,
        outline: instance.overrides.outline,
        settings,
    }
}

/// The widgets on the desktop, in the order they were added.
#[derive(Debug, Default)]
pub struct Instances {
    list: Vec<Instance>,
    /// The highest number given so far, by type name. A number is never
    /// given twice, so a log line about `clock#2` is about one widget.
    highest: BTreeMap<Arc<str>, u32>,
    widgets: u64,
}

impl Instances {
    /// A new instance of `type_id` with nothing overridden, under the next
    /// free id for that type's name. Two skins' types of one name count
    /// together, so an id is never shared.
    pub fn add(&mut self, type_id: &TypeId) -> &mut Instance {
        let name: Arc<str> = Arc::from(type_id.name());
        let n = self.highest.entry(Arc::clone(&name)).or_insert(0);
        *n += 1;
        self.widgets += 1;
        self.list.push(Instance {
            id: InstanceId { name, n: *n },
            widget: WidgetId(self.widgets),
            type_id: type_id.clone(),
            name: None,
            overrides: Overrides::default(),
            settings: Settings::new(),
        });
        let last = self.list.len() - 1;
        &mut self.list[last]
    }

    /// An instance `layout.toml` holds, under the id it has there, so a
    /// widget keeps its id from one run to the next. New ids count on from
    /// the highest restored. `None` if that id is already on the desktop.
    pub fn restore(&mut self, id: InstanceId, type_id: &TypeId) -> Option<&mut Instance> {
        if self.list.iter().any(|i| i.id == id) {
            return None;
        }
        let highest = self.highest.entry(Arc::clone(&id.name)).or_insert(0);
        *highest = (*highest).max(id.n);
        self.widgets += 1;
        self.list.push(Instance {
            id,
            widget: WidgetId(self.widgets),
            type_id: type_id.clone(),
            name: None,
            overrides: Overrides::default(),
            settings: Settings::new(),
        });
        self.list.last_mut()
    }

    pub fn get(&self, widget: WidgetId) -> Option<&Instance> {
        self.list.iter().find(|i| i.widget == widget)
    }

    pub fn get_mut(&mut self, widget: WidgetId) -> Option<&mut Instance> {
        self.list.iter_mut().find(|i| i.widget == widget)
    }

    /// Takes an instance off the desktop. Its number is not given again
    /// in this run.
    pub fn remove(&mut self, widget: WidgetId) -> Option<Instance> {
        let at = self.list.iter().position(|i| i.widget == widget)?;
        Some(self.list.remove(at))
    }

    pub fn iter(&self) -> impl Iterator<Item = &Instance> {
        self.list.iter()
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;
    use crate::provider::{Provider, ProviderError, ProviderKey, SampleCtx};
    use crate::scheduler::Schedule;
    use crate::value::{Key, Value};

    fn clock() -> TypeId {
        TypeId::new("zenith-nova/clock")
    }

    #[test]
    fn ids_count_from_one_per_type_name_and_are_never_given_twice() {
        let mut all = Instances::default();
        assert_eq!(all.add(&clock()).id.to_string(), "clock#1");
        assert_eq!(all.add(&clock()).id.to_string(), "clock#2");
        assert_eq!(
            all.add(&TypeId::new("zenith-nova/log-scroller"))
                .id
                .to_string(),
            "log-scroller#1"
        );
        // Another skin's clock is still a "clock": the number goes on.
        assert_eq!(
            all.add(&TypeId::new("other-skin/clock")).id.to_string(),
            "clock#3"
        );
        let ids: Vec<String> = all.iter().map(|i| i.id.to_string()).collect();
        assert_eq!(ids, ["clock#1", "clock#2", "log-scroller#1", "clock#3"]);
        let widgets: std::collections::BTreeSet<WidgetId> = all.iter().map(|i| i.widget).collect();
        assert_eq!(widgets.len(), 4, "each has its own id on the bus");
        let second = all.iter().nth(1).map(|i| i.widget);
        assert_eq!(
            second
                .and_then(|w| all.get(w))
                .map(|i| i.id.to_string())
                .as_deref(),
            Some("clock#2")
        );
    }

    #[test]
    fn a_restored_instance_keeps_its_id_and_new_ones_count_on_from_it() {
        let clock = TypeId::new("zenith-nova/clock");
        let mut instances = Instances::default();
        let id: InstanceId = "clock#4".parse().unwrap();
        let restored = instances.restore(id.clone(), &clock).unwrap().widget;
        // The same id a second time is not another widget.
        assert!(instances.restore(id, &clock).is_none());
        instances
            .restore("clock#2".parse().unwrap(), &clock)
            .unwrap();
        assert_eq!(instances.add(&clock).id.to_string(), "clock#5");
        // A removed instance's number is not given again.
        let last = instances.add(&clock).widget;
        assert_eq!(instances.remove(last).unwrap().id.to_string(), "clock#6");
        assert!(instances.remove(last).is_none());
        assert_eq!(instances.add(&clock).id.to_string(), "clock#7");
        assert_eq!(instances.get(restored).unwrap().id.to_string(), "clock#4");
    }

    #[test]
    fn an_id_reads_back_from_its_text_and_a_wrong_one_says_why() {
        let id: InstanceId = "log-scroller#12".parse().unwrap();
        assert_eq!((id.name(), id.number()), ("log-scroller", 12));
        assert_eq!(id.to_string(), "log-scroller#12");
        for bad in [
            "clock",
            "#1",
            "clock#",
            "clock#0",
            "clock#01",
            "clock#-1",
            "clock#+1",
            "clock#x",
            "zenith-nova/clock#1",
            "clock#99999999999",
        ] {
            let e = bad.parse::<InstanceId>().unwrap_err();
            assert!(e.to_string().contains(bad), "{bad}: {e}");
        }
    }

    #[test]
    fn an_outline_is_brought_inside_its_ranges() {
        let outline = Outline {
            color: Rgb(1, 2, 3),
            width: 2.3,
            opacity: 250,
        };
        assert_eq!(
            outline.clamped(),
            Outline {
                width: 2.5,
                opacity: 100,
                ..outline
            }
        );
        let wide = Outline {
            width: 40.0,
            ..outline
        };
        assert_eq!(wide.clamped().width, OUTLINE_WIDTH_MAX);
        let none = Outline {
            width: -1.0,
            ..outline
        };
        assert_eq!(none.clamped().width, 0.0);
        let nan = Outline {
            width: f32::NAN,
            ..outline
        };
        assert_eq!(nan.clamped().width, 1.0);
    }

    #[test]
    fn an_instance_overrides_what_it_sets_and_follows_its_type_for_the_rest() {
        let text = |t: &str| Setting::Text(t.into());
        let widget_type = WidgetType {
            id: clock(),
            title: "Clock".into(),
            defaults: Settings::from([
                ("seconds".to_owned(), Setting::Bool(true)),
                ("zone".to_owned(), text("local")),
                (
                    "cities".to_owned(),
                    Setting::List(vec![text("Kuala Lumpur"), text("Tokyo")]),
                ),
            ]),
        };
        let mut all = Instances::default();
        let plain = all.add(&clock()).clone();
        let resolved = resolve(&widget_type, &plain);
        assert_eq!(resolved.label, "Clock");
        assert_eq!(resolved.accent, None);
        assert_eq!(resolved.settings, widget_type.defaults);

        let changed = all.add(&clock());
        changed.name = Some("Tokyo office".into());
        changed.overrides.accent = Rgb::parse("#2EF2A0");
        changed.settings = Settings::from([
            ("zone".to_owned(), text("Asia/Tokyo")),
            ("cities".to_owned(), Setting::List(vec![text("Osaka")])),
            ("label".to_owned(), text("JST")),
        ]);
        let changed = changed.clone();
        let resolved = resolve(&widget_type, &changed);
        assert_eq!(resolved.label, "Tokyo office");
        assert_eq!(resolved.accent, Rgb::parse("#2EF2A0"));
        assert_eq!(resolved.settings["seconds"], Setting::Bool(true));
        assert_eq!(resolved.settings["zone"], text("Asia/Tokyo"));
        assert_eq!(
            resolved.settings["cities"],
            Setting::List(vec![text("Osaka")]),
            "a list is replaced, not added to"
        );
        assert_eq!(resolved.settings["label"], text("JST"));
        // The type is untouched, so the first instance still follows it.
        assert_eq!(resolve(&widget_type, &plain).settings, widget_type.defaults);
    }

    struct Fixed;

    impl Provider for Fixed {
        fn kind(&self) -> &'static str {
            "weather"
        }

        fn min_interval(&self) -> Duration {
            Duration::from_secs(1)
        }

        fn sample(&mut self, _ctx: &mut SampleCtx) -> Result<Vec<(Key, Value)>, ProviderError> {
            Ok(Vec::new())
        }
    }

    #[test]
    fn two_instances_with_the_same_parameters_share_one_provider() {
        let mut all = Instances::default();
        let ty = TypeId::new("zenith-nova/weather");
        let (a, b, c) = (
            all.add(&ty).widget,
            all.add(&ty).widget,
            all.add(&ty).widget,
        );
        let city = |name: &str| {
            let mut key = ProviderKey::plain("weather");
            key.params.insert("city".into(), name.into());
            key
        };
        let now = Instant::now();
        let mut schedule = Schedule::default();
        let every = Duration::from_secs(900);
        let keys = || vec![Key::from("weather.temp")];
        schedule.subscribe(a, city("Kuala Lumpur"), Box::new(Fixed), every, keys(), now);
        schedule.subscribe(b, city("Kuala Lumpur"), Box::new(Fixed), every, keys(), now);
        assert_eq!(schedule.instances(), 1, "one city, one fetch");
        schedule.subscribe(c, city("Tokyo"), Box::new(Fixed), every, keys(), now);
        assert_eq!(schedule.instances(), 2, "another city is another fetch");
        // One of the two leaving keeps the shared one for the other.
        schedule.unsubscribe(a);
        assert_eq!(schedule.instances(), 2);
        schedule.unsubscribe(b);
        assert_eq!(schedule.instances(), 1);
    }
}
