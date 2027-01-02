//! From a widget as written to the elements one instance is drawn from:
//! `when`, `repeat`, `[[size]]` and `[[resize]]` applied
//! (docs/specs/skin-format.md §4.6–§4.8). The host, the Settings gallery
//! and the tests all come through [`Widget::resolve`].

use zenith_core::filler::{EDGE_FILLER, Filler};
use zenith_core::format::Format;
use zenith_core::shape::{CORNER_RADIUS, FLIP_ACROSS, FLIP_DOWN, Flip, PANEL_SHAPE, Shape};
use zenith_core::value::Key;
use zenith_core::widget::{Setting, Settings};
use zenith_core::widget::{TypeId, WidgetType};
use zenith_render::{
    ColorChoice, Definition, Element, Group, Kind, Looks, Number, Pin, Source, Switch, TextChoice,
    Tint,
};

use crate::schema::{
    APP_FILLER, APP_SHAPE, Body, Each, Leaf, Node, PADDING, Picked, Repeat, SHAPED, SettingKind,
    SettingSpec, When, Widget,
};

/// The smallest a widget may be, in DIPs.
pub(crate) const SMALLEST: (f32, f32) = (40.0, 24.0);

/// One instance's widget: its size, the smallest it may be resized to,
/// and its tree of elements.
#[derive(Clone, Debug, PartialEq)]
pub struct Resolved {
    pub size: (f32, f32),
    pub min_size: (f32, f32),
    pub root: Element,
}

/// Puts `padding` round what `root` holds: inside its brackets if it is a
/// `frame`.
fn pad(root: &mut Element, frame: bool, padding: f32) {
    let Kind::Group(group) = &mut root.kind else {
        return;
    };
    if !frame {
        group.padding = padding;
        return;
    }
    for child in &mut group.children {
        if let Kind::Group(inside) = &mut child.kind {
            inside.padding = padding;
        }
    }
}

/// One turn of a `repeat`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Sub<'a> {
    pub n: usize,
    pub item: Option<&'a str>,
}

/// `text` with `${n}`, `${item}`, `${item:lower}` and `${item:upper}`
/// filled in.
pub(crate) fn substitute(text: &str, sub: Option<Sub>) -> String {
    let Some(sub) = sub else {
        return text.to_owned();
    };
    let mut out = text.replace("${n}", &sub.n.to_string());
    if let Some(item) = sub.item {
        out = out
            .replace("${item:lower}", &item.to_lowercase())
            .replace("${item:upper}", &item.to_uppercase())
            .replace("${item}", item);
    }
    out
}

/// The setting the first `${setting.<key>}` of `text` names.
fn named_setting(text: &str) -> Option<&str> {
    let (_, rest) = text.split_once("${setting.")?;
    rest.split_once('}').map(|(key, _)| key)
}

/// The choice a leaf's key or format goes by, if it goes by one.
fn chosen_by(leaf: &Leaf) -> Option<&str> {
    let mut texts = leaf.bind.iter().chain(&leaf.format);
    texts.find_map(|text| named_setting(text))
}

/// The element `leaf` is in one turn of its `repeat`, with `value` saying
/// what a setting is.
pub(crate) fn build_leaf(
    leaf: &Leaf,
    sub: Option<Sub>,
    value: &dyn Fn(&str) -> Option<Setting>,
) -> Result<Kind, String> {
    let filled = |text: &String| {
        let mut text = substitute(text, sub);
        // A choice names what is shown: the Calendar's calendar.
        while let Some(setting) = named_setting(&text).map(str::to_owned) {
            let Some(Setting::Text(chosen)) = value(&setting) else {
                break;
            };
            text = text.replace(&format!("${{setting.{setting}}}"), &chosen);
        }
        match text.find("${") {
            Some(_) => Err(format!(
                "{text} has a ${{…}} that no repeat around it fills in"
            )),
            None => Ok(text),
        }
    };
    let bind: Option<Key> = match &leaf.bind {
        Some(bind) => Some(Key::from(filled(bind)?.as_str())),
        None => None,
    };
    let mut kind = leaf.kind.clone();
    match &mut kind {
        Kind::Text(text) => {
            text.bind = bind;
            for (_, setting) in &leaf.flags {
                text.lcd = value(setting) == Some(Setting::Bool(true));
            }
            if let Some(format) = &leaf.format {
                text.format = Format::parse(&filled(format)?).map_err(|e| e.to_string())?;
            }
            // The user's words, whatever braces are in them.
            if let Some(Setting::Text(words)) = leaf.text.as_deref().and_then(value) {
                let words = words.replace('{', "{{").replace('}', "}}");
                text.format = Format::parse(&words).map_err(|e| e.to_string())?;
            }
        }
        Kind::Bar(bar) => bar.bind = bind,
        Kind::Arc(arc) => {
            arc.bind = bind;
            if let Some(Setting::Text(text)) = leaf.color.as_deref().and_then(value) {
                match Picked::parse(&text) {
                    Some(Picked::Token(token)) => arc.color = token,
                    Some(Picked::Own(own)) => arc.own = Some(own),
                    None => {}
                }
            }
        }
        Kind::Dial(dial) => {
            dial.bind = bind;
            for (field, setting) in &leaf.flags {
                let on = value(setting) == Some(Setting::Bool(true));
                match *field {
                    "seconds" => dial.seconds = on,
                    "marks" => dial.marks = on,
                    _ => dial.numbers = on,
                }
            }
        }
        Kind::Graph(graph) => graph.bind = bind,
        Kind::Histogram(histogram) => histogram.bind = bind,
        Kind::Image(image) => image.bind = bind,
        Kind::Table(table) => table.bind = bind,
        Kind::Ticker(ticker) => {
            ticker.bind = bind;
            if let Some(Setting::Integer(n)) = leaf.speed.as_deref().and_then(value) {
                ticker.speed = n as f32 * 4.0;
            }
        }
        Kind::Console(console) => {
            console.bind = bind;
            if let Some(format) = &leaf.format {
                console.format = Format::parse(&filled(format)?).map_err(|e| e.to_string())?;
            }
            for (_, setting) in &leaf.flags {
                console.newest_first = value(setting) == Some(Setting::Bool(true));
            }
            for (format, setting) in &leaf.prefix {
                let format = Format::parse(&filled(format)?).map_err(|e| e.to_string())?;
                let on = setting
                    .as_ref()
                    .is_none_or(|key| value(key) == Some(Setting::Bool(true)));
                if on {
                    console.prefix.push(format);
                }
            }
        }
        Kind::Chart(chart) => {
            for slice in &mut chart.slices {
                slice.bind = Key::from(filled(&slice.bind.to_string())?.as_str());
            }
        }
        Kind::Anim(anim) => anim.bind = bind,
        Kind::Map(map) => {
            map.bind = bind;
            for (field, setting) in &leaf.flags {
                let on = value(setting) == Some(Setting::Bool(true));
                match *field {
                    "grid" => map.grid = on,
                    "daylight" => map.daylight = on,
                    "land" => map.land = on,
                    _ => map.dot = on,
                }
            }
            fn tint(tint: &mut Tint, picked: Option<Setting>) {
                let Some(Setting::Text(text)) = picked else {
                    return;
                };
                match Picked::parse(&text) {
                    Some(Picked::Token(token)) => *tint = Tint::of(token),
                    Some(Picked::Own(own)) => tint.own = Some(own),
                    None => {}
                }
            }
            // 1 to 10 of a setting, the middle being the usual way.
            let reach = |picked: Option<Setting>| match picked {
                Some(Setting::Integer(n)) => Some(n.clamp(1, 10) as f32 / 5.0),
                _ => None,
            };
            let mut count = leaf.pins.len();
            for (field, setting) in &leaf.names {
                match *field {
                    "dot_color" => tint(&mut map.light, value(setting)),
                    "ring_color" => tint(&mut map.ring, value(setting)),
                    "reach" => map.reach = reach(value(setting)).unwrap_or(map.reach),
                    _ => {
                        if let Some(Setting::Text(text)) = value(setting) {
                            count = text.parse().unwrap_or(count);
                        }
                    }
                }
            }
            map.pins.clear();
            for [place, dot, ring, far] in leaf.pins.iter().take(count) {
                let Some(Setting::Text(text)) = value(place) else {
                    continue;
                };
                let Some((lat, lon)) = zenith_core::place::parse(&text) else {
                    continue;
                };
                let mut pin = Pin::at((lat as f32, lon as f32));
                tint(&mut pin.dot, value(dot));
                tint(&mut pin.ring, value(ring));
                pin.reach = reach(value(far)).unwrap_or(pin.reach);
                map.pins.push(pin);
            }
        }
        Kind::Scenery(scenery) => {
            if let Some(Setting::Integer(n)) = leaf.speed.as_deref().and_then(value) {
                scenery.speed = n as f32;
            }
        }
        Kind::Wireframe(wireframe) => {
            wireframe.bind = bind;
            if let Some(Setting::Integer(n)) = leaf.speed.as_deref().and_then(value) {
                wireframe.speed = n as f32;
            }
            if let Some(Setting::Text(text)) = leaf.place.as_deref().and_then(value)
                && let Some((latitude, longitude)) = zenith_core::place::parse(&text)
            {
                wireframe.latitude = latitude as f32;
                wireframe.longitude = longitude as f32;
            }
            if let Some(Setting::Text(text)) = leaf.colors.as_deref().and_then(value) {
                wireframe.real = text == "real";
            }
            for (_, setting) in &leaf.flags {
                wireframe.dot = value(setting) == Some(Setting::Bool(true));
            }
        }
        Kind::Icon(icon) => {
            icon.bind = bind;
            // What is no look of the weather's is the icon as any other.
            if let Some(Setting::Text(text)) = leaf.look.as_deref().and_then(value) {
                icon.sky = zenith_render::SkyLook::named(&text);
            }
            if let Some(Setting::Text(text)) = leaf.color.as_deref().and_then(value) {
                match Picked::parse(&text) {
                    Some(Picked::Token(token)) => icon.color = token,
                    Some(Picked::Own(own)) => icon.own = Some(own),
                    None => {}
                }
            }
        }
        Kind::Code(code) => {
            code.bind = bind;
            code.follow(value);
        }
        Kind::Terminal(terminal) => {
            terminal.bind = bind;
            terminal.follow(value);
        }
        Kind::Dock(dock) => {
            dock.bind = bind;
            dock.follow(value);
            if let Some(Setting::Text(text)) = value("separator_color") {
                match Picked::parse(&text) {
                    Some(Picked::Token(token)) => dock.divider_color = token,
                    Some(Picked::Own(own)) => dock.divider_own = Some(own),
                    None => {}
                }
            }
        }
        Kind::Brackets(brackets) => brackets.follow(value),
        Kind::Card(card) => card.follow(value),
        Kind::Group(_) => {}
    }
    Ok(kind)
}

impl Each {
    /// The items `text` holds: its words that are among those that can
    /// appear, each once and sorted.
    pub(crate) fn items(&self, text: Option<&str>) -> Vec<String> {
        let mut items: Vec<String> = match text {
            Some(text) => text
                .split_whitespace()
                .filter(|word| self.among.iter().any(|a| a == word))
                .map(str::to_owned)
                .collect(),
            None => self.default.clone(),
        };
        items.sort_unstable();
        items.dedup();
        items
    }
}

impl Widget {
    fn spec(&self, key: &str) -> Option<&SettingSpec> {
        self.settings.iter().find(|spec| spec.key == key)
    }

    /// What `key` is for an instance with `settings`: its own value when
    /// that is one the setting can have, the default otherwise.
    pub fn value(&self, settings: &Settings, key: &str) -> Option<Setting> {
        let spec = self.spec(key)?;
        let own = settings.get(key).filter(|own| match (&spec.kind, own) {
            (SettingKind::Switch { .. }, Setting::Bool(_)) => true,
            (SettingKind::Choice { options, .. }, Setting::Text(text)) => {
                options.iter().any(|(value, _)| value == text)
            }
            (SettingKind::Number { min, max, .. }, Setting::Integer(n)) => (min..=max).contains(&n),
            (SettingKind::Color { .. }, Setting::Text(text)) => Picked::parse(text).is_some(),
            (SettingKind::Text { .. }, Setting::Text(text)) => {
                !text.trim().is_empty() && zenith_core::widget::is_line(text)
            }
            (SettingKind::Place { .. }, Setting::Text(text)) => {
                zenith_core::place::parse(text).is_some()
            }
            (SettingKind::Address { .. }, Setting::Text(text)) => {
                zenith_core::widget::is_address(text)
            }
            _ => false,
        });
        Some(own.cloned().unwrap_or_else(|| spec.default()))
    }

    fn holds(&self, when: &When, settings: &Settings) -> bool {
        when.iter().all(|(key, values)| {
            let value = match key.as_str() {
                PANEL_SHAPE if self.shapeable => {
                    Some(Setting::Text(self.shape(settings).as_str().into()))
                }
                SHAPED if self.spec(SHAPED).is_none() => {
                    Some(Setting::Bool(self.shape(settings) != Shape::Rounded))
                }
                key => self.value(settings, key),
            };
            value.is_some_and(|v| values.contains(&v))
        })
    }

    /// The shape of the panel of an instance with `settings`: its own, the
    /// one the user chose for the whole app, or the file's.
    pub fn shape(&self, settings: &Settings) -> Shape {
        let named = |key: &str| match settings.get(key) {
            Some(Setting::Text(name)) => Shape::parse(name),
            _ => None,
        };
        if !self.shapeable {
            return Shape::Rounded;
        }
        let own = named(PANEL_SHAPE).or_else(|| named(APP_SHAPE));
        own.unwrap_or(self.shape)
    }

    /// What is drawn at the edge of the panel of an instance with
    /// `settings`: its own, or the one the user chose for the whole app.
    pub fn filler(&self, settings: &Settings) -> Filler {
        let named = |key: &str| match settings.get(key) {
            Some(Setting::Text(name)) => Filler::parse(name),
            _ => None,
        };
        if !self.shapeable {
            return Filler::None;
        }
        let own = named(EDGE_FILLER).or_else(|| named(APP_FILLER));
        own.unwrap_or_default()
    }

    /// Whether the switch `key` turns the panel round: only one the shape
    /// has.
    fn flipped(&self, key: &str, settings: &Settings) -> bool {
        self.shapeable
            && self
                .spec(key)
                .is_some_and(|spec| self.applies(spec, settings))
            && self.value(settings, key) == Some(Setting::Bool(true))
    }

    /// Whether `spec` applies to an instance with `settings`: Settings
    /// hides it otherwise.
    pub fn applies(&self, spec: &SettingSpec, settings: &Settings) -> bool {
        self.holds(&spec.when, settings)
    }

    /// Every key the widget can show, with any settings and any items:
    /// what an instance subscribes to, so another look or another drive
    /// has its values at once.
    pub fn keys(&self) -> Vec<Key> {
        fn walk(widget: &Widget, node: &Node, around: Option<&Repeat>, keys: &mut Vec<Key>) {
            let repeat = node.repeat.as_ref().or(around);
            match &node.body {
                Body::Group { children, .. } => {
                    for child in children {
                        walk(widget, child, repeat, keys);
                    }
                }
                Body::Leaf(leaf) => {
                    let chosen = chosen_by(leaf).and_then(|key| widget.spec(key));
                    let options = match chosen.map(|spec| &spec.kind) {
                        Some(SettingKind::Choice { options, .. }) => options.as_slice(),
                        _ => &[],
                    };
                    let mut add = |sub| {
                        let mut with = |value: &dyn Fn(&str) -> Option<Setting>| {
                            if let Ok(kind) = build_leaf(leaf, sub, value) {
                                keys.extend(Element::new(kind).keys());
                            }
                        };
                        if options.is_empty() {
                            with(&|_| None);
                        }
                        for (option, _) in options {
                            with(&|_| Some(Setting::Text(option.clone())));
                        }
                    };
                    match repeat {
                        None => add(None),
                        Some(Repeat::Count(count)) => {
                            for n in 0..*count as usize {
                                add(Some(Sub { n, item: None }));
                            }
                        }
                        Some(Repeat::Each(each)) => {
                            for (n, item) in each.among.iter().enumerate() {
                                add(Some(Sub {
                                    n,
                                    item: Some(item),
                                }));
                            }
                        }
                    }
                }
            }
        }
        let mut keys: Vec<Key> = self.rebuilt_on().map(Key::from).collect();
        for root in &self.roots {
            walk(self, root, None, &mut keys);
        }
        keys.sort();
        keys.dedup();
        keys
    }

    /// The definition an instance with `settings` is drawn from, as the
    /// widget `<skin>/<id>`, with `text` giving the text under a key.
    pub fn definition(
        &self,
        skin: &str,
        settings: &Settings,
        text: &dyn Fn(&str) -> Option<String>,
    ) -> Definition {
        let resolved = self.resolve(settings, text);
        let applies = |spec: &&SettingSpec| self.applies(spec, settings);
        let mut choices =
            self.settings
                .iter()
                .filter(applies)
                .filter_map(|spec| match &spec.kind {
                    SettingKind::Choice { options, .. } => {
                        let now = self.value(settings, &spec.key);
                        Some(Looks {
                            title: spec.title.clone(),
                            setting: spec.key.clone(),
                            options: options.clone(),
                            current: options
                                .iter()
                                .position(|(value, _)| Some(Setting::Text(value.clone())) == now)
                                .unwrap_or_default(),
                        })
                    }
                    _ => None,
                });
        // The first is the widget's look, in its menu too.
        // Its panel's shape is none of its looks.
        let is_look = |looks: &Looks| ![PANEL_SHAPE, EDGE_FILLER].contains(&&*looks.setting);
        let first = choices.next();
        let (looks, first) = match first {
            Some(first) if is_look(&first) => (Some(first), None),
            first => (None, first),
        };
        let choices = first.into_iter().chain(choices).collect();
        let switches = self
            .settings
            .iter()
            .filter(applies)
            .filter_map(|spec| match spec.kind {
                SettingKind::Switch { default } => Some(Switch {
                    setting: spec.key.clone(),
                    title: spec.title.clone(),
                    default,
                }),
                _ => None,
            })
            .collect();
        let numbers = self
            .settings
            .iter()
            .filter(applies)
            .filter_map(|spec| match &spec.kind {
                SettingKind::Number {
                    min,
                    max,
                    default,
                    unit,
                } => Some(Number {
                    setting: spec.key.clone(),
                    title: spec.title.clone(),
                    min: *min,
                    max: *max,
                    default: *default,
                    unit: unit.clone(),
                }),
                _ => None,
            })
            .collect();
        let colors = self
            .settings
            .iter()
            .filter(applies)
            .filter_map(|spec| match &spec.kind {
                SettingKind::Color { default } => Some(ColorChoice {
                    setting: spec.key.clone(),
                    title: spec.title.clone(),
                    default: default.clone(),
                }),
                _ => None,
            })
            .collect();
        let texts = self.settings.iter().filter(applies).filter_map(|spec| {
            let (default, place, address) = match &spec.kind {
                SettingKind::Text { default } => (default, false, false),
                SettingKind::Place { default } => (default, true, false),
                SettingKind::Address { default } => (default, false, true),
                _ => return None,
            };
            Some(TextChoice {
                setting: spec.key.clone(),
                title: spec.title.clone(),
                default: default.clone(),
                place,
                address,
            })
        });
        let groups = self.settings.iter().filter(applies).filter_map(|spec| {
            let group = spec.group.as_ref()?;
            Some((spec.key.clone(), group.clone()))
        });
        // Any widget may carry a `halo` switch; one without it has the halo.
        let halo = self.value(settings, "halo") != Some(Setting::Bool(false));
        Definition {
            halo,
            widget: WidgetType {
                id: TypeId::new(&format!("{skin}/{}", self.id)),
                title: self.name.clone(),
                defaults: self
                    .settings
                    .iter()
                    .map(|spec| (spec.key.clone(), spec.default()))
                    .collect(),
            },
            size: resolved.size,
            min_size: resolved.min_size,
            radius: match self.value(settings, CORNER_RADIUS) {
                // No radius at all would say that there is no panel.
                Some(Setting::Integer(n)) if settings.contains_key(CORNER_RADIUS) => {
                    (n as f32).max(0.01)
                }
                _ => self.radius,
            },
            shape: self.shape(settings),
            filler: self.filler(settings),
            flip: Flip {
                across: self.flipped(FLIP_ACROSS, settings),
                down: self.flipped(FLIP_DOWN, settings),
            },
            sources: self
                .sources
                .iter()
                .map(|source| Source {
                    kind: source.kind.clone(),
                    interval: source.interval,
                })
                .collect(),
            root: resolved.root,
            on_click: self.on_click,
            on_scroll: self.on_scroll,
            looks,
            choices,
            description: self.description.clone(),
            switches,
            numbers,
            colors,
            texts: texts.collect(),
            groups: groups.collect(),
            keys: self.keys(),
            rebuilt_on: self.rebuilt_on().map(Key::from).collect(),
        }
    }

    /// The text values this widget is rebuilt on: each `repeat`'s key.
    pub fn rebuilt_on(&self) -> impl Iterator<Item = &str> {
        self.eaches.iter().map(|each| each.key.as_str())
    }

    /// The widget an instance with `settings` is, with `text` giving the
    /// text under a key (`None` until its provider has said).
    pub fn resolve(&self, settings: &Settings, text: &dyn Fn(&str) -> Option<String>) -> Resolved {
        let value = |key: &str| self.value(settings, key);
        let items = |each: &Each| each.items(text(&each.key).as_deref());

        let rule = self
            .sizes
            .iter()
            .find(|rule| self.holds(&rule.when, settings));
        let (mut size, mut min_size) = rule.map_or((self.size, self.min_size), |rule| {
            (rule.size, rule.min_size)
        });
        // A size written for a shape is the size in it.
        let written = rule.is_some_and(|rule| {
            let mut asks = rule.when.iter().map(|(key, _)| key.as_str());
            asks.any(|key| key == PANEL_SHAPE || (key == SHAPED && self.spec(SHAPED).is_none()))
        });
        for resize in &self.resizes {
            if !self.holds(&resize.when, settings) {
                continue;
            }
            let times = match &resize.each {
                Some(key) => self
                    .eaches
                    .iter()
                    .find(|each| &each.key == key)
                    .map_or(0, |each| items(each).len()),
                None => 1,
            } as f32;
            size = (size.0 + times * resize.add.0, size.1 + times * resize.add.1);
            min_size = (
                min_size.0 + times * resize.add.0,
                min_size.1 + times * resize.add.1,
            );
        }
        let shape = self.shape(settings);
        if !written {
            (size, min_size) = (shape.grown(size), shape.grown_least(min_size));
            size = (size.0.max(min_size.0), size.1.max(min_size.1));
        }
        let at_least = |(w, h): (f32, f32)| (w.max(SMALLEST.0), h.max(SMALLEST.1));

        let mut found = Vec::with_capacity(1);
        for root in &self.roots {
            if self.holds(&root.when, settings) {
                self.expand(root, None, settings, &value, &items, &mut found);
                if let (Some(own), Some(made)) = (root.panel_padding(), found.last_mut())
                    && let Some(wanted) = self.own_padding(settings)
                {
                    pad(made, root.is_frame(), wanted);
                    // More padding takes no room from the content.
                    let more = 2.0 * (wanted - own).max(0.0);
                    min_size = (min_size.0 + more, min_size.1 + more);
                }
                break;
            }
        }
        Resolved {
            size: at_least(size),
            min_size: at_least(min_size),
            // The loader refuses a file whose last root has a `when`, so
            // one always holds.
            root: found
                .pop()
                .unwrap_or_else(|| Element::new(Kind::Group(Group::default()))),
        }
    }

    /// The padding an instance with `settings` sets; `None` leaves the
    /// file's, as does one it cannot be.
    fn own_padding(&self, settings: &Settings) -> Option<f32> {
        let set = self.padded.then(|| settings.get(PADDING)).flatten()?;
        match self.value(settings, PADDING)? {
            Setting::Integer(n) if set == &Setting::Integer(n) => Some(n as f32),
            _ => None,
        }
    }

    /// `node` into `out`: nothing when its `when` fails, once, or once per
    /// turn of its `repeat`.
    fn expand(
        &self,
        node: &Node,
        sub: Option<Sub>,
        settings: &Settings,
        value: &dyn Fn(&str) -> Option<Setting>,
        items: &dyn Fn(&Each) -> Vec<String>,
        out: &mut Vec<Element>,
    ) {
        if !self.holds(&node.when, settings) {
            return;
        }
        match &node.repeat {
            None => self.build(node, sub, settings, value, items, out),
            Some(Repeat::Count(count)) => {
                for n in 0..*count as usize {
                    let sub = Some(Sub { n, item: None });
                    self.build(node, sub, settings, value, items, out);
                }
            }
            Some(Repeat::Each(each)) => {
                for (n, item) in items(each).iter().enumerate() {
                    let sub = Some(Sub {
                        n,
                        item: Some(item),
                    });
                    self.build(node, sub, settings, value, items, out);
                }
            }
        }
    }

    fn build(
        &self,
        node: &Node,
        sub: Option<Sub>,
        settings: &Settings,
        value: &dyn Fn(&str) -> Option<Setting>,
        items: &dyn Fn(&Each) -> Vec<String>,
        out: &mut Vec<Element>,
    ) {
        let kind = match &node.body {
            // The loader built every leaf once for every turn it can have,
            // so a leaf that fails here is one it never saw: left out.
            Body::Leaf(leaf) => match build_leaf(leaf, sub, value) {
                Ok(kind) => kind,
                Err(_) => return,
            },
            Body::Group {
                layout,
                padding,
                gap,
                children,
            } => {
                let mut inside = Vec::with_capacity(children.len());
                for child in children {
                    self.expand(child, sub, settings, value, items, &mut inside);
                }
                Kind::Group(Group {
                    layout: *layout,
                    padding: *padding,
                    gap: *gap,
                    children: inside,
                })
            }
        };
        out.push(Element::new(kind).at(node.area).titled(node.title));
    }
}
