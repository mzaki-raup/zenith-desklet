//! A widget on the desktop, drawn from its definition (DESIGN §4.5,
//! docs/specs/widgets.md): `zenith-render` says what it is made of and
//! draws it, the bus holds the values it shows, `zenith-platform-win` puts
//! it in a window. It redraws when the bus says a value changed, and runs
//! the frame clock only while one of its meters is moving (DESIGN §13.4).
//! It has no timer of its own.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use zenith_core::bus::Bus;
use zenith_core::clock::TimeFormat;
use zenith_core::config::{self, AccentMode, Appearance, Background, Rgb};
use zenith_core::entrance::{Easing, Entrance};
use zenith_core::fonts::{InstanceFonts, UserFonts};
use zenith_core::format::Locale;
use zenith_core::shape::Shape;
use zenith_core::snap::{Rect, SnapSettings, snap};
use zenith_core::value::{Key, Value};
use zenith_core::widget::{Outline, Setting, Settings};
use zenith_platform_win::appearance;
use zenith_platform_win::carried::CarriedOff;
use zenith_platform_win::system;
use zenith_platform_win::widget::{
    Choice, Clicked, Frame, LetGo, PxRect, Side, Tick, WidgetContent,
};
use zenith_render::hiding::{self, AutoHide, Hides, Hiding};
use zenith_render::{
    ClockEvent, Definition, Edge, Fonts, FrameClock, Playing, Scene, Theme, Token,
};

use crate::code;
use crate::consoles;
use crate::dock;

/// DESIGN §13.4.
const FRAMES_PER_SECOND: u32 = 60;
/// The rate while nothing but a wireframe moves (docs/specs/elements.md
/// §4.22).
const TURNING_FRAMES_PER_SECOND: u32 = 30;
/// Identify: the accent frame on and off three times
/// (docs/specs/settings-app.md §4.2).
const FLASH: Duration = Duration::from_millis(250);
const FLASHES: u32 = 3;

/// Fonts that can change while a widget is shown, and a count that goes up
/// each time they do: the widget builds its scene again when it sees a new
/// count.
pub type Shared<T> = Rc<RefCell<(u64, T)>>;

/// How long a widget plays in for when its window first draws
/// (docs/specs/elements.md §4.19).
const APPEAR: Duration = Duration::from_millis(450);

/// How long after the one before it each widget that comes in with others
/// starts (docs/specs/elements.md §4.24).
const IN_TURN: Duration = Duration::from_millis(90);

/// How long a dock that hides stays after one of its settings changed, for
/// the user to see it.
const SHOW_CHANGE: Duration = Duration::from_millis(2500);

/// A widget's own entrance and easing, where it has them.
pub type Coming = (Option<Entrance>, Option<Easing>);

/// A widget on its way in, or out.
struct Passing {
    entrance: Entrance,
    easing: Easing,
    /// Going: the same backwards.
    out: bool,
    /// How long it waits for the ones before it.
    wait: Duration,
    /// When its first frame was drawn, on the scene's clock.
    began: Option<Duration>,
    seed: u32,
    /// The picture that goes: its size and its pixels. What the widget
    /// shows has stopped already.
    still: (u32, u32, Vec<u8>),
}

/// Where a [`Passing`] is.
enum At {
    /// It starts after this long.
    Waiting(Duration),
    /// How much of its time has gone, 0 to 1.
    Playing(f32),
    Done,
}

impl Passing {
    fn at(&mut self, now: Duration) -> At {
        let gone = now.saturating_sub(*self.began.get_or_insert(now));
        if gone < self.wait {
            return At::Waiting(self.wait - gone);
        }
        let t = (gone - self.wait).as_secs_f32() / self.easing.length().as_secs_f32();
        if t >= 1.0 { At::Done } else { At::Playing(t) }
    }

    /// The same one the other way, from where it is at `now`.
    fn turn(&mut self, now: Duration) {
        let length = self.easing.length();
        let gone = match self.at(now) {
            At::Waiting(_) => Duration::ZERO,
            At::Playing(t) => length.mul_f32(t),
            At::Done => length,
        };
        self.out = !self.out;
        self.wait = Duration::ZERO;
        // Near the clock's own start there may be no time to go back to.
        self.began = Some(now.saturating_sub(length - gone));
    }

    /// The frame at `t`, from the finished picture `rgba`, into `into`.
    fn draw(
        &self,
        t: f32,
        scale: f32,
        accent: tiny_skia::Color,
        rgba: &[u8],
        size: (u32, u32),
        into: &mut Vec<u8>,
    ) {
        let time = if self.out { 1.0 - t } else { t };
        let step = zenith_render::entrance::Step {
            open: self.easing.at(time),
            time,
            seed: self.seed,
            scale,
            accent,
        };
        zenith_render::entrance::draw(self.entrance, &step, rgba, size, into);
    }
}

pub struct DefinitionWidget {
    /// The instance's id (`clock#1`), for the animation log.
    id: String,
    /// Where the feed publishes this instance's own log lines, which its
    /// definition calls `log.lines`.
    lines: Key,
    /// The same for its `code.lines`; what reads them, and how they play.
    code_lines: Key,
    code: Rc<code::Feed>,
    /// The same for its `terminal.lines`.
    console_lines: Key,
    /// Where it is told what its weather's keys start with, and what its
    /// place is called (`crate::weather`).
    weather_at: Key,
    weather_place: Key,
    weather_coords: Key,
    /// What the keys it is told its map's place by start with
    /// (`crate::place`).
    place_at: String,
    /// Where it is told what its prayer times' keys start with
    /// (`crate::prayer`).
    prayer_at: Key,
    /// Where it is told what its adapter's keys start with (`crate::network`).
    network_at: Key,
    /// Where it is told what its feeds' keys start with (`crate::feed`).
    feed_at: Key,
    console: Rc<consoles::Feed>,
    /// The same for its `dock.items`; what is on it, and the item the
    /// pointer is on.
    dock_items: Key,
    dock: Rc<crate::dock::Shared>,
    on_item: Option<usize>,
    playing: Option<Playing>,
    /// What its last click asked for, for a second one to undo.
    clicked: Option<usize>,
    /// How far the wheel turned with Ctrl held, short of a notch.
    turned: i32,
    bus: Arc<Bus>,
    /// The pointer is over it.
    pointed: bool,
    /// One set of loaded fonts for every widget.
    fonts: Rc<RefCell<Fonts>>,
    user_fonts: UserFonts,
    /// `[fonts]` as it is now, and this instance's own fonts.
    app_fonts: Shared<UserFonts>,
    own_fonts: Shared<InstanceFonts>,
    /// The counts of those two the scene was built at.
    fonts_seen: (u64, u64),
    definition: Definition,
    /// The instance's settings, for a definition made from them (a
    /// clock's face and switches).
    settings: Settings,
    /// The text the definition was last shaped by, if it follows one.
    shaped: Option<Arc<str>>,
    scene: Scene,
    appearance: Appearance,
    /// This instance's own accent, if it has one (DESIGN §4.5).
    accent: Option<Rgb>,
    /// Its own secondary colour, if it has one.
    secondary: Option<Rgb>,
    /// Its own main and label text colours, if it has them.
    text: Option<Rgb>,
    label: Option<Rgb>,
    /// Its own frame line, if it has one.
    outline: Option<Outline>,
    theme: Theme,
    locale: Locale,
    /// The user's setting and Windows' "Animation effects", both on.
    /// Meters move, and effects play: the user's switches and Windows'
    /// "Animation effects", all on.
    animations: bool,
    effects: bool,
    /// Its wireframes turn: the same switches.
    turning: bool,
    /// Its code glides and types: the same switches.
    scrolling: bool,
    /// What the scene's time and the frame clock's are counted from.
    started: Instant,
    clock: FrameClock,
    snap: SnapSettings,
    /// What the scene shows now, to ask whether any of it is the last
    /// run's.
    keys: Vec<Key>,
    /// Drawn dimmed: something it shows is the last run's value, until a
    /// fresh one arrives (DESIGN §11.2).
    dimmed: bool,
    /// The dimmed or framed picture, kept so it doesn't allocate each time.
    dim: Vec<u8>,
    /// The size the user gave it, in DIPs; `None` follows the definition.
    size: Option<(f32, f32)>,
    /// When Identify began, on the scene's clock.
    identify: Option<Duration>,
    /// Selected on the desktop: framed, with the grips it is resized by.
    selected: bool,
    /// What its panel is made of; the host changes it.
    background: Rc<Cell<Background>>,
    /// How much of a solid panel shows, in percent, if it has its own;
    /// the host changes it.
    panel_opacity: Rc<Cell<Option<u8>>>,
    /// Where the `backdrop` thread publishes its panel picture.
    backdrop: Key,
    /// Its own entrance and easing; the host changes them.
    coming: Rc<Cell<Coming>>,
    /// While it comes in or goes, and the frame made for that.
    passing: Option<Passing>,
    /// What Random was when it last came in: it goes the same way.
    came: Option<Entrance>,
    passed: Vec<u8>,
    /// How its dock hides, if it has one, and where it is with that.
    hides: Option<(Hides, Edge)>,
    hiding: Hiding,
    /// What it last showed was not all of it, because it hides.
    partly: bool,
    /// It showed something at all.
    seen: bool,
    /// The pointer is on the strip at its edge; it has a menu open or is
    /// being dragged.
    touched: bool,
    busy: bool,
    /// The scale it was last drawn at.
    scale: f32,
    /// `[appearance]` as the Appearance page sets it now; `appearance` is
    /// the one it was last drawn with.
    global: Rc<Cell<Appearance>>,
}

/// How much of the panel colour a widget keeps when its acrylic, Mica or
/// picture could not be made: a translucent solid (§4.3).
const FALLBACK_ALPHA: f32 = 0.72;

/// How much of itself a widget showing the last run's values keeps, of
/// 255: dimmed slightly, and plainly not live.
const CACHED_OPACITY: u32 = 153;

/// `rgba` (premultiplied) at [`CACHED_OPACITY`], into `out`.
fn dim(rgba: &[u8], out: &mut Vec<u8>) {
    out.clear();
    out.extend(
        rgba.iter()
            .map(|&c| ((u32::from(c) * CACHED_OPACITY + 127) / 255) as u8),
    );
}

impl DefinitionWidget {
    /// Loads the fonts the definition's texts use here, before the window
    /// exists, so no frame waits for Windows' font cache.
    pub fn new(
        definition: Definition,
        bus: Arc<Bus>,
        fonts: Rc<RefCell<Fonts>>,
        appearance: Appearance,
        user_fonts: &UserFonts,
        accent: Option<Rgb>,
        snap: SnapSettings,
    ) -> Self {
        let began = Instant::now();
        let mut scene = Scene::new(definition.root.clone(), &mut fonts.borrow_mut(), user_fonts)
            .shaped((definition.shape, definition.flip), definition.radius)
            .filled(definition.filler);
        let moves = appearance.animations && system::animations_enabled();
        if moves && appearance.motion.appear {
            scene.appear(APPEAR);
        }
        tracing::info!(
            target: "perf",
            "{} built in {} ms",
            definition.widget.id,
            began.elapsed().as_millis()
        );
        Self {
            hides: scene.hides(),
            hiding: Hiding::default(),
            partly: false,
            seen: true,
            touched: false,
            busy: false,
            id: definition.widget.id.to_string(),
            keys: definition.root.keys(),
            dimmed: false,
            dim: Vec::new(),
            size: None,
            identify: None,
            selected: false,
            background: Rc::new(Cell::new(appearance.background)),
            panel_opacity: Rc::new(Cell::new(None)),
            backdrop: Key::from(""),
            coming: Rc::default(),
            passing: None,
            came: None,
            passed: Vec::new(),
            scale: 1.0,
            lines: Key::from(""),
            code_lines: Key::from(""),
            code: Rc::default(),
            console_lines: Key::from(""),
            weather_at: Key::from(""),
            weather_place: Key::from(""),
            weather_coords: Key::from(""),
            place_at: String::new(),
            prayer_at: Key::from(""),
            network_at: Key::from(""),
            feed_at: Key::from(""),
            console: Rc::default(),
            dock_items: Key::from(""),
            dock: Rc::default(),
            on_item: None,
            playing: None,
            clicked: None,
            turned: 0,
            pointed: false,
            global: Rc::new(Cell::new(appearance)),
            bus,
            fonts,
            user_fonts: user_fonts.clone(),
            app_fonts: Rc::new(RefCell::new((0, user_fonts.clone()))),
            own_fonts: Rc::default(),
            fonts_seen: (0, 0),
            definition,
            settings: Settings::new(),
            shaped: None,
            scene,
            appearance,
            accent,
            secondary: None,
            text: None,
            label: None,
            outline: None,
            theme: instance_theme(&appearance, accent, None, None, None),
            locale: windows_locale(),
            animations: moves && appearance.motion.meters,
            effects: moves && appearance.motion.effects,
            turning: moves && appearance.motion.shapes,
            scrolling: moves && appearance.motion.code,
            started: Instant::now(),
            clock: FrameClock::new(FRAMES_PER_SECOND),
            snap,
        }
    }

    /// Names it in the animation log by its instance's id (`clock#1`)
    /// rather than its type's.
    pub fn named(mut self, id: String) -> Self {
        self.lines = crate::logs::key(&id);
        self.code_lines = code::key(&id);
        self.console_lines = consoles::key(&id);
        self.weather_at = crate::weather::at_key(&id);
        self.weather_place = crate::weather::name_key(&id);
        self.weather_coords = crate::weather::coords_key(&id);
        self.place_at = crate::place::at(&id);
        self.prayer_at = crate::prayer::at_key(&id);
        self.network_at = crate::network::at_key(&id);
        self.feed_at = crate::feed::at_key(&id);
        self.dock_items = crate::dock::key(&id);
        self.id = id;
        self
    }

    /// Tells `code` where it is in the text it plays.
    pub fn with_code(mut self, code: Rc<code::Feed>) -> Self {
        self.code = code;
        self
    }

    /// Asks `console` for each round it plays.
    pub fn with_console(mut self, console: Rc<consoles::Feed>) -> Self {
        self.console = console;
        self
    }

    /// Plays what its settings say from its first round, on an empty screen.
    fn play_console(&mut self) {
        self.scene.wipe();
        self.console.play(&self.settings);
    }

    /// Tells `dock` which item is clicked.
    pub fn with_dock(mut self, dock: Rc<crate::dock::Shared>) -> Self {
        self.dock = dock;
        self
    }

    /// Draws its panel as `background` says, from the picture published
    /// under `backdrop`.
    pub fn with_background(mut self, background: Rc<Cell<Background>>, backdrop: Key) -> Self {
        self.background = background;
        self.backdrop = backdrop;
        self
    }

    /// Comes in and goes as `coming` says, and the app's choice for the
    /// rest.
    pub fn with_coming(mut self, coming: Rc<Cell<Coming>>) -> Self {
        self.coming = coming;
        self
    }

    /// One frame of it going, from the picture kept of it: what it shows
    /// has stopped.
    fn tick_out(&mut self, began: Duration) -> Tick<'_> {
        let accent = self.theme.color(Token::Accent);
        let Some(passing) = &mut self.passing else {
            return Tick {
                frame: None,
                next: None,
            };
        };
        let going = if let At::Playing(t) = passing.at(began) {
            let size = (passing.still.0, passing.still.1);
            passing.draw(
                t,
                self.scale,
                accent,
                &passing.still.2,
                size,
                &mut self.passed,
            );
            Some(size)
        } else {
            None
        };
        if going.is_none() {
            self.passing = None;
            self.passed = Vec::new();
        }
        let ended = self.started.elapsed();
        self.clock.set_rate(FRAMES_PER_SECOND);
        let (next, event) = self.clock.drawn(began, ended, going.is_some());
        log_animation(&self.id, self.clock.is_running(), event, ended - began);
        Tick {
            frame: going.map(|(width, height)| Frame {
                width,
                height,
                rgba: &self.passed,
            }),
            next,
        }
    }

    /// The entrance and easing to play now; `None` when it plays none.
    fn to_play(&self) -> Option<(Entrance, Easing)> {
        let global = self.global.get();
        let moves = global.animations && global.motion.appear && system::animations_enabled();
        let (entrance, easing) = self.coming.get();
        let entrance = entrance.unwrap_or(global.motion.entrance);
        (moves && entrance != Entrance::None)
            .then(|| (entrance, easing.unwrap_or(global.motion.easing)))
    }

    /// Draws in its own secondary colour, if it has one.
    pub fn with_secondary(mut self, secondary: Option<Rgb>) -> Self {
        self.secondary = secondary;
        self.theme = self.own_theme();
        self
    }

    /// Draws main text and labels in its own colours, if it has them.
    pub fn with_text(mut self, text: Option<Rgb>, label: Option<Rgb>) -> Self {
        self.text = text;
        self.label = label;
        self.theme = self.own_theme();
        self
    }

    /// Keeps the instance's settings, which `definition` was made from.
    pub fn with_settings(mut self, settings: Settings) -> Self {
        self.settings = settings;
        self
    }

    /// Draws its own frame line, if it has one.
    pub fn with_outline(mut self, outline: Option<Outline>) -> Self {
        self.outline = outline;
        self.theme = self.own_theme();
        self
    }

    /// The theme this instance is drawn in now.
    fn own_theme(&self) -> Theme {
        let theme = instance_theme(
            &self.appearance,
            self.accent,
            self.secondary,
            self.text,
            self.label,
        );
        match self.outline {
            Some(outline) => {
                let Rgb(r, g, b) = outline.color;
                theme.with_outline(r, g, b, f32::from(outline.opacity) / 100.0, outline.width)
            }
            None => theme,
        }
    }

    /// Draws a solid panel as much as `opacity` says, the text over it
    /// whole.
    pub fn with_panel_opacity(mut self, opacity: Rc<Cell<Option<u8>>>) -> Self {
        self.panel_opacity = opacity;
        self
    }

    /// Follows `app` for `[fonts]` and `own` for this instance's fonts:
    /// its texts are laid out again when either's count goes up.
    pub fn with_fonts(mut self, app: Shared<UserFonts>, own: Shared<InstanceFonts>) -> Self {
        self.app_fonts = app;
        self.own_fonts = own;
        // Built at count 0 with the app's fonts and none of its own.
        self.fonts_seen = (self.app_fonts.borrow().0, 0);
        self.follow_fonts();
        self
    }

    /// Builds the scene again if the fonts are not the ones it was built
    /// with.
    fn follow_fonts(&mut self) {
        let now = (self.app_fonts.borrow().0, self.own_fonts.borrow().0);
        if now == self.fonts_seen {
            return;
        }
        self.fonts_seen = now;
        self.user_fonts = self.app_fonts.borrow().1.clone();
        self.rebuild(self.definition.clone());
    }

    /// Follows `global` for the accent and animations.
    pub fn with_global(mut self, global: Rc<Cell<Appearance>>) -> Self {
        self.global = global;
        self
    }

    /// For a definition that follows a value (Disk Space and its volumes):
    /// builds it again when that value's text is another.
    fn reshape(&mut self) {
        if self.definition.rebuilt_on.is_empty() {
            return;
        }
        let mut now = String::new();
        for key in &self.definition.rebuilt_on {
            let Some(Value::Text(text)) = self.bus.get(key) else {
                return;
            };
            now.push_str(&text);
            now.push('\n');
        }
        if self.shaped.as_deref() == Some(now.as_str()) {
            return;
        }
        if let Some(definition) = self.made() {
            self.rebuild(definition);
        }
        tracing::info!(target: "activity", "{} made again for \"{}\"", self.id, now.trim_end());
        self.shaped = Some(Arc::from(now));
    }

    /// The definition this widget's settings and the values it is made
    /// from ask for now.
    fn made(&self) -> Option<Definition> {
        crate::skins::definition_with(&self.definition.widget.id, &self.settings, &|key| {
            self.text(key)
        })
    }

    /// The text the bus has under `key`.
    fn text(&self, key: &str) -> Option<String> {
        match self.bus.get(key) {
            Some(Value::Text(text)) => Some(text.to_string()),
            _ => None,
        }
    }

    /// Becomes `definition`, drawn afresh at the next tick.
    fn rebuild(&mut self, definition: Definition) {
        self.definition = definition;
        self.keys = self.definition.root.keys();
        let mut scene = Scene::with_fonts(
            self.definition.root.clone(),
            &mut self.fonts.borrow_mut(),
            &self.user_fonts,
            &self.own_fonts.borrow().1,
        )
        .shaped(
            (self.definition.shape, self.definition.flip),
            self.definition.radius,
        )
        .filled(self.definition.filler);
        scene.turn_on_from(&self.scene);
        scene.point(self.pointed);
        self.scene = scene;
        self.hides = self.scene.hides();
    }

    /// Hides its dock or lets it out, as far as it is by `now`: whether it
    /// is on its way, and else how long until it goes. One that is
    /// `offered` something keeps still for that.
    fn hide(&mut self, now: Duration, offered: bool) -> (bool, Option<Duration>) {
        let Some((hides, _)) = self.hides else {
            return (false, None);
        };
        let uncovered = hides.when == AutoHide::Covered && !self.dock.covered.get();
        let kept = hides.when == AutoHide::Never
            || uncovered
            || self.pointed
            || self.touched
            || self.busy
            || offered
            || self.dock.held.get()
            || self.passing.is_some()
            || self.scene.carrying();
        let moves = self.appearance.animations && system::animations_enabled();
        let length = if moves { hides.length } else { Duration::ZERO };
        self.hiding.advance(now, kept, hides.delay, length)
    }

    /// One of its settings changed: a dock that hides is there to be seen.
    fn show_change(&mut self) {
        self.hiding.show_until(self.started.elapsed() + SHOW_CHANGE);
    }
}

impl DefinitionWidget {
    /// What it is drawn at, in DIPs: the user's size or the definition's
    /// own, never under its minimum, which a wide padding raises.
    fn size(&self) -> (f32, f32) {
        let (w, h) = self.size.unwrap_or(self.definition.size);
        let min = self.definition.min_size;
        let (w, h) = (w.max(min.0), h.max(min.1));
        // A circle in a box that is no square leaves its ends empty.
        match self.definition.shape {
            Shape::Circle => (w.min(h), w.min(h)),
            _ => (w, h),
        }
    }
}

/// Whether the identify frame begun at `identify` shows at `now`, and how
/// long until that changes; `None`, and `identify` cleared, once the
/// flashes are over.
fn flash(identify: &mut Option<Duration>, now: Duration) -> Option<(bool, Duration)> {
    let into = now.saturating_sub((*identify)?);
    let step = (into.as_millis() / FLASH.as_millis()) as u32;
    if step >= 2 * FLASHES {
        *identify = None;
        return None;
    }
    Some((step.is_multiple_of(2), FLASH * (step + 1) - into))
}

/// The global theme (DESIGN §4.4): Zenith Nova with the user's accent, the
/// fixed one or Windows'.
pub(crate) fn global_theme(appearance: &Appearance) -> Theme {
    instance_theme(appearance, None, None, None, None)
}

/// The accent every widget without its own is drawn in: the fixed one, or
/// Windows' in Follow Windows, or the backdrop's in From Backdrop.
fn global_accent(appearance: &Appearance) -> Rgb {
    match appearance.accent_mode {
        AccentMode::Fixed => appearance.accent,
        // Until a colour was found, and with none to find, the fixed one.
        AccentMode::Backdrop => appearance
            .found
            .map_or(appearance.accent, |found| found.accent),
        AccentMode::Windows => appearance::accent_color()
            .map(|(r, g, b)| Rgb(r, g, b))
            .unwrap_or_else(|| {
                tracing::warn!(
                    target: "render",
                    "Windows gave no accent colour; using the fixed accent"
                );
                appearance.accent
            }),
    }
}

/// `definition` drawn once with made-up values, in the app's colours and
/// fonts, for the Widgets page's gallery: width, height and premultiplied
/// BGRA, as a snapshot carries them.
pub fn thumbnail(
    definition: &Definition,
    fonts: &mut Fonts,
    user_fonts: &UserFonts,
    appearance: &Appearance,
    scale: f32,
) -> Option<(u32, u32, Vec<u8>)> {
    let theme = instance_theme(appearance, None, None, None, None);
    let mut scene = Scene::new(definition.root.clone(), fonts, user_fonts)
        .shaped((definition.shape, definition.flip), definition.radius)
        .filled(definition.filler);
    let values = |key: &str| zenith_render::widgets::sample("normal", key);
    let (width, height) = definition.size;
    let drawn = scene.render(
        fonts,
        &zenith_render::Frame {
            theme: &theme,
            locale: &windows_locale(),
            values: &values,
            scale,
            background: theme.color(Token::Bg),
            radius: definition.radius,
            now: Duration::ZERO,
            animations: false,
            picture: None,
            halo: false,
            effects: false,
            turning: false,
            scrolling: false,
        },
        (width * scale).round() as u32,
        (height * scale).round() as u32,
    )?;
    let mut bgra = drawn.pixmap.data().to_vec();
    for pixel in bgra.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Some((drawn.pixmap.width(), drawn.pixmap.height(), bgra))
}

/// The theme one instance is drawn in (DESIGN §4.4, widget override): its
/// own accent, else the global one; its own secondary colour, else the
/// global custom one or, on Auto, the harmony of the accent it is drawn in;
/// and its main and label text colours as `config::text_colours` picks them.
fn instance_theme(
    appearance: &Appearance,
    accent: Option<Rgb>,
    secondary: Option<Rgb>,
    text: Option<Rgb>,
    label: Option<Rgb>,
) -> Theme {
    // The picture's second colour goes beside its first, not beside a
    // widget's own.
    let beside = appearance.found_second().filter(|_| accent.is_none());
    let accent = accent.unwrap_or_else(|| global_accent(appearance));
    let secondary = secondary.or(beside).unwrap_or_else(|| {
        config::secondary(
            appearance.secondary_mode,
            appearance.harmony,
            appearance.secondary,
            accent,
        )
    });
    let (Rgb(r, g, b), Rgb(sr, sg, sb)) = (accent, secondary);
    let mut theme = Theme::nova()
        .with_accent(r, g, b)
        .with_accent_alt(sr, sg, sb);
    theme.icons = appearance.widget_icons;
    let (text, label) = config::text_colours(appearance, text, label);
    if let Some(Rgb(r, g, b)) = text {
        theme = theme.with_text(r, g, b);
    }
    if let Some(Rgb(r, g, b)) = label {
        theme = theme.with_text_dim(r, g, b);
    }
    theme
}

/// The animation log (DESIGN §12.1) for one draw of `widget`, which took
/// `took`: the frame clock's start and stop, with the run's frame count,
/// slow frames and draw times, at info; each frame of a run at debug.
/// Off by default, and `tracing` checks the level before formatting.
pub(crate) fn log_animation(
    widget: &str,
    running: bool,
    event: Option<ClockEvent>,
    took: Duration,
) {
    if running || event.is_some() {
        tracing::debug!(target: "animation", widget, "frame drawn in {} µs", took.as_micros());
    }
    match event {
        Some(ClockEvent::Started) => {
            tracing::info!(target: "animation", widget, "frame clock started");
        }
        Some(ClockEvent::Stopped {
            frames,
            ran,
            slow,
            longest,
            drawing,
        }) => tracing::info!(
            target: "animation",
            widget,
            "frame clock stopped: {frames} frames in {} ms, {slow} slower than a frame, longest {:.2} ms, average {:.2} ms",
            ran.as_millis(),
            longest.as_secs_f64() * 1000.0,
            drawing.as_secs_f64() * 1000.0 / f64::from(frames.max(1)),
        ),
        None => {}
    }
}

/// Whether a size made for one of these looks suits the other: they start
/// at the same size and shrink as far (a wireframe's shapes, but no two of
/// a clock's faces).
pub(crate) fn same_shape(a: &Definition, b: &Definition) -> bool {
    a.size == b.size && a.min_size == b.min_size
}

/// Windows' time format, or 24-hour time if Windows doesn't answer.
pub fn windows_time_format() -> TimeFormat {
    match system::time_format() {
        Some((pattern, am, pm)) => TimeFormat::new(&pattern, &am, &pm),
        None => {
            tracing::warn!(target: "render", "Windows gave no time format; showing 24-hour time");
            TimeFormat::fallback()
        }
    }
}

/// How Windows writes times and short dates.
pub(crate) fn windows_locale() -> Locale {
    Locale {
        time: windows_time_format(),
        short_date: system::short_date_format().unwrap_or_else(|| Locale::fallback().short_date),
    }
}

impl WidgetContent for DefinitionWidget {
    fn tick(&mut self, dpi: u32, redraw: bool) -> Tick<'_> {
        let global = self.global.get();
        if global != self.appearance {
            // A new theme draws the static layer again in the scene.
            self.appearance = global;
            self.theme = self.own_theme();
            let moves = global.animations && system::animations_enabled();
            self.animations = moves && global.motion.meters;
            self.effects = moves && global.motion.effects;
            self.turning = moves && global.motion.shapes;
            self.scrolling = moves && global.motion.code;
        }
        self.dock.drawn_in(&self.theme);
        let began = self.started.elapsed();
        self.scale = dpi as f32 / 96.0;
        if self.leaving() {
            return self.tick_out(began);
        }
        let mut coming = self.passing.as_mut().map(|p| p.at(began));
        if let Some(At::Waiting(left)) = coming {
            // Not drawn yet, so that its own play-in starts with it: a
            // clear window of its size, for where it goes.
            let (w, h) = self.size();
            let (w, h) = ((w * self.scale).round(), (h * self.scale).round());
            self.passed.clear();
            self.passed.resize(w as usize * h as usize * 4, 0);
            return Tick {
                frame: Some(Frame {
                    width: w as u32,
                    height: h as u32,
                    rgba: &self.passed,
                }),
                next: Some(left),
            };
        }
        let arrived = matches!(coming, Some(At::Done));
        if arrived {
            self.passing = None;
            // A whole frame, not needed again until it goes.
            self.passed = Vec::new();
            coming = None;
        }
        self.follow_fonts();
        self.reshape();
        let dimmed = self.bus.any_cached(&self.keys);
        // The picture can be the same and still have to be shown again:
        // the fresh value equal to the cached one.
        let turned = dimmed != self.dimmed;
        self.dimmed = dimmed;
        let offer = self.dock.offer();
        self.scene.offer(offer.as_ref().map(|(offer, _)| &**offer));
        let (hiding, waits) = self.hide(began, offer.is_some());
        let was_partly = self.partly;
        self.partly = self.hiding.away() > 0.0;
        if self.hiding.is_away() {
            // Nothing is made of what nobody sees: only a clear window.
            let ended = self.started.elapsed();
            let (_, event) = self.clock.drawn(began, ended, false);
            log_animation(&self.id, false, event, ended - began);
            let (w, h) = self.size();
            let (w, h) = ((w * self.scale).round(), (h * self.scale).round());
            self.passed.clear();
            self.passed.resize(w as usize * h as usize * 4, 0);
            let gone = redraw || self.seen;
            self.seen = false;
            return Tick {
                frame: gone.then_some(Frame {
                    width: w as u32,
                    height: h as u32,
                    rgba: &self.passed,
                }),
                next: waits,
            };
        }
        self.seen = true;
        let pieces = if self.partly {
            self.scene.dock_pieces()
        } else {
            Vec::new()
        };
        let scale = dpi as f32 / 96.0;
        let bus = &self.bus;
        let (lines, code_lines) = (&self.lines, &self.code_lines);
        let (dock_items, console_lines) = (&self.dock_items, &self.console_lines);
        let (weather_at, weather_place) = (&self.weather_at, &self.weather_place);
        let weather_coords = &self.weather_coords;
        let place_at = &self.place_at;
        let prayer_at = &self.prayer_at;
        let network_at = &self.network_at;
        let feed_at = &self.feed_at;
        // A widget has no lines but its own.
        let values = |key: &str| {
            if key.starts_with(crate::logs::PREFIX) {
                bus.get(lines)
            } else if key.starts_with(code::PREFIX) {
                bus.get(code_lines)
            } else if key.starts_with(consoles::PREFIX) {
                bus.get(console_lines)
            } else if key.starts_with(crate::dock::PREFIX) {
                bus.get(dock_items)
            } else if key == crate::weather::PLACE {
                bus.get(weather_place)
            } else if key == crate::weather::COORDS {
                bus.get(weather_coords)
            } else if let Some(name) = key.strip_prefix(crate::weather::PREFIX) {
                // Its place's weather; its last line says why there is none.
                let value = match bus.get(weather_at) {
                    Some(Value::Text(prefix)) => bus.get(&format!("{prefix}{name}")),
                    none => none,
                };
                match value {
                    Some(Value::Unavailable(why)) if key == crate::weather::AGE => {
                        Some(Value::Text(crate::weather::said(why)))
                    }
                    value => value,
                }
            } else if let Some(name) = key.strip_prefix(crate::prayer::PREFIX) {
                // Its own times; its last line says why there are none.
                match bus.get(prayer_at) {
                    Some(Value::Text(prefix)) => bus.get(&format!("{prefix}{name}")),
                    Some(Value::Unavailable(why)) if key == crate::prayer::SOURCE => {
                        Some(Value::Text(why))
                    }
                    none => none,
                }
            } else if let Some(name) = key.strip_prefix(crate::feed::PREFIX) {
                // The feeds it has in its settings.
                match bus.get(feed_at) {
                    Some(Value::Text(prefix)) => bus.get(&format!("{prefix}{name}")),
                    _ => None,
                }
            } else if let Some(name) = key.strip_prefix(crate::place::PREFIX) {
                bus.get(&format!("{place_at}{name}"))
            } else if let Some(name) = key.strip_prefix(crate::network::PREFIX) {
                // The adapter it chose; all of them when it chose none.
                match bus.get(network_at) {
                    Some(Value::Text(prefix)) => bus.get(&format!("{prefix}{name}")),
                    _ => bus.get(key),
                }
            } else {
                bus.get(key)
            }
        };
        let (width, height) = self.size();
        let mode = self.background.get();
        let made = match mode {
            Background::Transparent => None,
            _ => bus.get(&self.backdrop),
        };
        let picture = match &made {
            Some(Value::Image(picture)) if mode != Background::Solid => Some(picture),
            _ => None,
        };
        let behind = match &made {
            Some(Value::Number(behind)) => *behind as f32,
            _ => 0.0,
        };
        let bg = self.theme.color(Token::Bg);
        let mut panel = solid_panel(bg, mode, self.panel_opacity.get(), behind);
        let mut radius = self.definition.radius;
        match (mode, &made) {
            (Background::Transparent, _) => {
                panel = tiny_skia::Color::TRANSPARENT;
                // No panel and no frame line, unless it has its own
                // outline: that is drawn around nothing.
                if self.outline.is_none() {
                    radius = 0.0;
                }
            }
            (Background::Solid, _) => {}
            (_, Some(Value::Unavailable(note))) if !note.is_empty() => {
                panel.apply_opacity(FALLBACK_ALPHA);
            }
            _ => {}
        }
        let drawn = self.scene.render(
            &mut self.fonts.borrow_mut(),
            &zenith_render::Frame {
                theme: &self.theme,
                locale: &self.locale,
                values: &values,
                scale,
                background: panel,
                radius,
                now: began,
                animations: self.animations,
                picture,
                halo: self.definition.halo && matches!(mode, Background::Transparent),
                effects: self.effects,
                turning: self.turning,
                scrolling: self.scrolling,
            },
            (width * scale).round() as u32,
            (height * scale).round() as u32,
        );
        let Some(drawn) = drawn else {
            return Tick {
                frame: None,
                next: None,
            };
        };
        let ended = self.started.elapsed();
        let turning = drawn.turning.then_some(TURNING_FRAMES_PER_SECOND);
        let rate = turning.max(drawn.rate);
        self.clock
            .set_rate(if drawn.animating || coming.is_some() || hiding {
                FRAMES_PER_SECOND
            } else {
                rate.unwrap_or(TURNING_FRAMES_PER_SECOND)
            });
        let (mut next, event) = self.clock.drawn(
            began,
            ended,
            drawn.animating || coming.is_some() || hiding || rate.is_some(),
        );
        if let Some(wait) = waits {
            next = Some(next.map_or(wait, |n| n.min(wait)));
        }
        if let Some(wake) = drawn.wake {
            next = Some(next.map_or(wake, |n| n.min(wake)));
        }
        if let Some((_, left)) = offer {
            next = Some(next.map_or(left, |n| n.min(left)));
        }
        log_animation(&self.id, self.clock.is_running(), event, ended - began);
        let (w, h) = (drawn.pixmap.width(), drawn.pixmap.height());
        let changed = drawn.changed.is_some();
        // Identify draws every step: the frame turns on and off.
        let flash = flash(&mut self.identify, began);
        let framed = flash.is_some_and(|(on, _)| on) || self.selected;
        if dimmed {
            dim(drawn.pixmap.data(), &mut self.dim);
        } else if framed {
            self.dim.clear();
            self.dim.extend_from_slice(drawn.pixmap.data());
        } else if self.dim.capacity() > 0 {
            self.dim = Vec::new();
        }
        if framed {
            zenith_render::outline(
                &mut self.dim,
                w,
                h,
                self.theme.color(Token::Accent),
                scale,
                (
                    (self.definition.shape, self.definition.flip),
                    self.definition.radius,
                    drawn.raised,
                ),
            );
        }
        if self.selected {
            let colors = (self.theme.color(Token::Accent), self.theme.color(Token::Bg));
            zenith_render::grips(&mut self.dim, (w, h), colors, scale);
        }
        if let Some((_, left)) = flash {
            next = Some(next.map_or(left, |n| n.min(left)));
        }
        let rgba = if dimmed || framed {
            &self.dim
        } else {
            drawn.pixmap.data()
        };
        let rgba = match (&self.passing, &coming) {
            (Some(passing), Some(At::Playing(t))) => {
                let accent = self.theme.color(Token::Accent);
                passing.draw(*t, scale, accent, rgba, (w, h), &mut self.passed);
                &self.passed
            }
            _ => match self.hides {
                Some((hides, edge)) if self.partly => {
                    let whole = hiding::Whole {
                        rgba,
                        size: (w, h),
                        edge,
                        pieces: &pieces,
                    };
                    let away = self.hiding.away();
                    hiding::draw(hides.effect, &whole, away, &mut self.passed);
                    &self.passed
                }
                _ => rgba,
            },
        };
        let partly = self.partly || was_partly;
        let playing = drawn.playing;
        if playing.map(|p| p.top) != self.playing.map(|p| p.top)
            && let Some(playing) = playing
        {
            self.code.at(playing.top);
        }
        if let Some(playing) = playing
            && self.console.is_on()
        {
            self.console.at(playing.ended, &self.settings);
        }
        self.playing = playing;
        Tick {
            frame: (redraw
                || turned
                || changed
                || flash.is_some()
                || arrived
                || coming.is_some()
                || partly)
                .then_some(Frame {
                    width: w,
                    height: h,
                    rgba,
                }),
            next,
        }
    }

    fn strip(&self) -> Option<(Side, bool)> {
        let (hides, edge) = self.hides?;
        let hidden = match hides.when {
            AutoHide::Never => false,
            AutoHide::Always => true,
            AutoHide::Covered => self.dock.covered.get(),
        };
        let side = match edge {
            Edge::Bottom => Side::Below,
            Edge::Top => Side::Above,
            Edge::Left => Side::Left,
            Edge::Right => Side::Right,
        };
        hidden.then(|| (side, !self.hiding.is_away()))
    }

    fn touched(&mut self, on: bool) -> bool {
        std::mem::replace(&mut self.touched, on) != on
    }

    fn busy(&mut self, on: bool) {
        self.busy = on;
    }

    fn enter(&mut self, nth: usize) {
        self.hiding = Hiding::default();
        let now = self.started.elapsed();
        // Shown again on its way out: back in from where it is.
        if let Some(passing) = self.passing.as_mut().filter(|p| p.out) {
            passing.turn(now);
            passing.still = (0, 0, Vec::new());
            return;
        }
        let in_turn = self.global.get().motion.in_turn;
        self.passing = self.to_play().map(|(entrance, easing)| {
            // Enough chance for a picture: the clock's fastest digits.
            let seed = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.subsec_nanos() / 100)
                .wrapping_add(self.id.bytes().fold(0, |n, b| n * 31 % 9973 + u32::from(b)));
            Passing {
                entrance: entrance.picked(seed),
                easing,
                out: false,
                wait: if in_turn {
                    IN_TURN * nth as u32
                } else {
                    Duration::ZERO
                },
                began: None,
                seed,
                still: (0, 0, Vec::new()),
            }
        });
        self.came = self.passing.as_ref().map(|p| p.entrance);
    }

    fn leave(&mut self) -> bool {
        let away = self.hiding.is_away();
        let Some((entrance, _)) = self.to_play().filter(|_| !away) else {
            self.passing = None;
            return false;
        };
        let Some(picture) = self.scene.picture() else {
            // Nothing of it was seen yet.
            self.passing = None;
            return false;
        };
        let mut still = (picture.width(), picture.height(), Vec::new());
        if self.dimmed {
            dim(picture.data(), &mut still.2);
        } else {
            still.2.extend_from_slice(picture.data());
        }
        let now = self.started.elapsed();
        if self.passing.is_none() {
            let came = self.came.filter(|_| entrance == Entrance::Random);
            self.enter(0);
            if let (Some(passing), Some(came)) = (&mut self.passing, came) {
                passing.entrance = came;
            }
        }
        if let Some(passing) = &mut self.passing {
            if passing.began.is_some() {
                passing.turn(now);
            } else {
                passing.out = true;
            }
            passing.still = still;
        }
        self.leaving()
    }

    fn leaving(&self) -> bool {
        self.passing.as_ref().is_some_and(|p| p.out)
    }

    fn snap(&mut self, proposed: PxRect, work_area: PxRect, others: &[PxRect], dpi: u32) -> PxRect {
        let r = |p: PxRect| Rect {
            left: p.left,
            top: p.top,
            right: p.right,
            bottom: p.bottom,
        };
        let others: Vec<Rect> = others.iter().map(|&o| r(o)).collect();
        let to = snap(
            r(proposed),
            r(work_area),
            &others,
            &self.snap,
            f64::from(dpi) / 96.0,
        );
        PxRect {
            left: to.left,
            top: to.top,
            right: to.right,
            bottom: to.bottom,
        }
    }

    fn pointer(&mut self, over: bool) {
        self.pointed = over;
        self.scene.point(over);
        if !over {
            self.scene.hover(None);
            self.on_item = None;
        }
    }

    fn moved(&mut self, at: (i32, i32)) -> bool {
        let changed = self.scene.hover(Some((at.0 as f32, at.1 as f32)));
        let on_item = self.scene.hovered();
        if on_item.is_some() && on_item != self.on_item {
            self.dock.beside.set(self.scene.beside_item());
        }
        self.on_item = on_item;
        changed
    }

    fn holdable(&mut self) -> bool {
        self.scene.holdable()
    }

    fn holds(&mut self, at: (i32, i32)) -> Option<Duration> {
        self.scene.holds((at.0 as f32, at.1 as f32))
    }

    fn take(&mut self, at: (i32, i32)) -> bool {
        self.on_item = None;
        self.scene.take((at.0 as f32, at.1 as f32))
    }

    fn carry(&mut self, at: (i32, i32)) -> bool {
        self.scene.carry((at.0 as f32, at.1 as f32))
    }

    fn let_go(&mut self, done: bool) -> Option<LetGo> {
        Some(match self.scene.let_go(done)? {
            zenith_render::LetGo::Moved(from, to) => LetGo::Moved(from, to),
            zenith_render::LetGo::Off(from) => LetGo::Off(from),
        })
    }

    fn off(&mut self) -> bool {
        self.scene.off()
    }

    fn carried_off(&mut self) -> Option<CarriedOff> {
        let zenith_render::CarriedOff { side, icon, puff } = self.scene.carried_off()?;
        Some(CarriedOff { side, icon, puff })
    }

    fn drop_place(&mut self, at: (i32, i32)) -> usize {
        self.scene.drop_place((at.0 as f32, at.1 as f32))
    }

    fn wheel(&mut self, at: (i32, i32), delta: i32) -> bool {
        // Three lines a notch, away from the user towards what is above.
        let lines = delta as f32 / 120.0 * 3.0;
        self.scene.wheel((at.0 as f32, at.1 as f32), lines)
    }

    fn click(&mut self, at: (i32, i32)) -> Option<Clicked> {
        self.moved(at);
        if self.scene.offered() {
            return Some(Clicked::Command(crate::dock::UNDO));
        }
        if self.on_item.is_some() {
            self.dock.pick(self.on_item);
            let moves = self.appearance.animations && system::animations_enabled();
            let spot = self.scene.item_place().filter(|_| moves);
            let accent = self.theme.accent.to_color_u8();
            self.dock
                .spot
                .set(spot.map(|(icon, edge)| crate::dock::Spot {
                    icon,
                    edge,
                    accent: [accent.red(), accent.green(), accent.blue()],
                }));
            let names = if self.scene.lists_windows() {
                self.dock.list()
            } else {
                None
            };
            let Some(names) = names else {
                return Some(Clicked::Command(crate::dock::CLICK));
            };
            let beside = self.scene.beside_item().map(|((x, y), edge)| {
                let side = match edge {
                    Edge::Bottom => Side::Above,
                    Edge::Top => Side::Below,
                    Edge::Left => Side::Right,
                    Edge::Right => Side::Left,
                };
                ((x.round() as i32, y.round() as i32), side)
            });
            let items = self.bus.get(&self.dock_items);
            return Some(Clicked::Menu {
                names,
                first: crate::dock::LISTED,
                icon: items.and_then(|items| crate::dock::icon_of(&items, self.on_item?)),
                beside,
            });
        }
        self.scene
            .click((at.0 as f32, at.1 as f32), &self.locale)
            .map(|clicked| match clicked {
                zenith_render::Clicked::Jumped => Clicked::Taken,
                zenith_render::Clicked::Copy(line) => Clicked::Copy(line),
                zenith_render::Clicked::Open(link) => Clicked::Link(link),
            })
            .or_else(|| {
                let playing = self.playing?;
                let asked = if playing.ended {
                    code::RESTART
                } else {
                    code::PAUSE
                };
                self.clicked = Some(asked);
                Some(Clicked::Command(asked))
            })
    }

    fn other_click(&mut self, at: (i32, i32)) -> Option<usize> {
        self.moved(at);
        self.dock.pick(Some(self.on_item?));
        Some(crate::dock::NEW)
    }

    fn double_click(&mut self, _at: (i32, i32)) -> Option<usize> {
        self.playing.filter(|_| self.code.opens())?;
        if self.clicked.take() == Some(code::PAUSE) {
            self.scene.toggle_pause();
        }
        Some(code::OPEN)
    }

    fn ctrl_wheel(&mut self, delta: i32) -> Option<usize> {
        self.playing?;
        self.turned += delta;
        if self.turned.abs() < 120 {
            return None;
        }
        let up = self.turned > 0;
        self.turned = 0;
        Some(if up { code::FASTER } else { code::SLOWER })
    }

    fn commands(&self) -> Vec<String> {
        self.dock.pick(self.on_item);
        let titles = self.dock.titles();
        if !titles.is_empty() {
            return titles;
        }
        let Some(playing) = self.playing else {
            return Vec::new();
        };
        let mut all = vec![
            if playing.paused { "Go On" } else { "Pause" },
            "Restart",
            "Faster",
            "Slower",
        ];
        if self.code.opens() {
            all.push("Open File...");
        } else if self.console.is_on() {
            all.push("Next Command");
        }
        all.into_iter().map(str::to_owned).collect()
    }

    fn command(&mut self, n: usize) {
        if let Some(item) = self.on_item {
            // The menu's first opens it too; the rest is the host's part.
            if matches!(n, 0 | crate::dock::CLICK | crate::dock::NEW) {
                self.scene.pressed(item);
            }
            return;
        }
        match n {
            code::PAUSE => {
                self.scene.toggle_pause();
            }
            code::RESTART if self.console.is_on() => self.play_console(),
            consoles::NEXT if self.console.is_on() => self.scene.skip(),
            code::FASTER | code::SLOWER => {
                let paces = code::paces(&self.definition, &self.settings, n == code::FASTER);
                let mut said = Vec::new();
                for (setting, n, text) in paces {
                    self.settings.insert(setting, Setting::Integer(n));
                    said.push(text);
                }
                if let Some(definition) = self.made() {
                    self.rebuild(definition);
                }
                self.scene.say(&said.join(", "));
            }
            // The host's part.
            _ => {}
        }
    }

    fn locale_changed(&mut self) {
        self.locale = windows_locale();
        tracing::info!(target: "activity", "Windows' time or date format changed");
    }

    fn colors_changed(&mut self) {
        let theme = self.own_theme();
        if theme != self.theme {
            // The scene draws its static layer again for a new theme.
            self.theme = theme;
            tracing::info!(target: "activity", "Windows' accent colour changed; widget redrawn");
        }
    }

    fn resize(&mut self, size: (f32, f32)) {
        // A circle's side follows the edge that was moved.
        let now = self.size();
        self.size = Some(match self.definition.shape {
            Shape::Circle if (size.0 - now.0).abs() < (size.1 - now.1).abs() => (size.1, size.1),
            Shape::Circle => (size.0, size.0),
            _ => size,
        });
    }

    fn identify(&mut self) {
        self.identify = Some(self.started.elapsed());
    }

    fn sizable(&self) -> bool {
        // A dock's size is its items' and its settings'.
        !dock::is_dock(&self.definition)
    }

    fn selected(&mut self, on: bool) {
        self.selected = on;
    }

    fn choice(&self) -> Option<Choice> {
        if self.console.is_on() {
            let (options, current) = self.console.names();
            return (!options.is_empty()).then_some(Choice {
                title: "Collection".into(),
                options,
                current,
            });
        }
        let looks = self.definition.looks.as_ref()?;
        Some(Choice {
            title: looks.title.clone(),
            options: looks
                .options
                .iter()
                .map(|(_, title)| title.clone())
                .collect(),
            current: looks.current,
        })
    }

    fn choose(&mut self, option: usize) {
        if self.console.is_on() {
            self.show_change();
            self.scene.wipe();
            self.console.choose(option, &self.settings);
            return;
        }
        let Some(looks) = self.definition.looks.clone() else {
            return;
        };
        let Some((value, _)) = looks.options.get(option) else {
            return;
        };
        if option == looks.current {
            return;
        }
        self.settings
            .insert(looks.setting, Setting::Text(value.clone()));
        let Some(definition) = self.made() else {
            return;
        };
        // Another look with another shape starts at its own size.
        if !same_shape(&definition, &self.definition) {
            self.size = None;
        }
        self.rebuild(definition);
    }

    fn remake(&mut self) {
        let definition = crate::skins::definition_or_missing(
            &self.definition.widget.id,
            &self.settings,
            &|key| self.text(key),
        );
        if definition == self.definition {
            return;
        }
        // Another size in its file is its size, as for a switch.
        if definition.size != self.definition.size {
            self.size = None;
        }
        self.rebuild(definition);
    }

    fn set_switch(&mut self, setting: &str, on: bool) {
        self.show_change();
        self.settings.insert(setting.into(), Setting::Bool(on));
        let Some(definition) = self.made() else {
            return;
        };
        // A clock without its date is another shape: its own size again.
        if definition.size != self.definition.size {
            self.size = None;
        }
        self.rebuild(definition);
    }

    fn set_number(&mut self, setting: &str, n: i64) {
        self.show_change();
        self.settings.insert(setting.into(), Setting::Integer(n));
        if let Some(definition) = self.made() {
            self.rebuild(definition);
        }
    }

    fn set_option(&mut self, setting: &str, value: &str) {
        self.show_change();
        self.settings
            .insert(setting.into(), Setting::Text(value.into()));
        if setting == consoles::COLLECTION && self.console.is_on() {
            self.play_console();
            return;
        }
        if let Some(definition) = self.made() {
            // Another shape is another size too.
            if definition.size != self.definition.size {
                self.size = None;
            }
            self.rebuild(definition);
        }
    }

    fn set_accent(&mut self, accent: Option<(u8, u8, u8)>) {
        self.accent = accent.map(|(r, g, b)| Rgb(r, g, b));
        self.theme = self.own_theme();
    }

    fn set_secondary(&mut self, secondary: Option<(u8, u8, u8)>) {
        self.secondary = secondary.map(|(r, g, b)| Rgb(r, g, b));
        self.theme = self.own_theme();
    }

    fn set_text(&mut self, text: Option<(u8, u8, u8)>) {
        self.text = text.map(|(r, g, b)| Rgb(r, g, b));
        self.theme = self.own_theme();
    }

    fn set_label(&mut self, label: Option<(u8, u8, u8)>) {
        self.label = label.map(|(r, g, b)| Rgb(r, g, b));
        self.theme = self.own_theme();
    }

    fn set_outline(&mut self, outline: Option<((u8, u8, u8), u8, u8)>) {
        self.outline = outline.map(|((r, g, b), halves, opacity)| Outline {
            color: Rgb(r, g, b),
            width: f32::from(halves) / 2.0,
            opacity,
        });
        self.theme = self.own_theme();
    }

    fn animations_changed(&mut self) {
        let moves = self.appearance.animations && system::animations_enabled();
        self.effects = moves && self.appearance.motion.effects;
        self.turning = moves && self.appearance.motion.shapes;
        self.scrolling = moves && self.appearance.motion.code;
        let animations = moves && self.appearance.motion.meters;
        if animations != self.animations {
            self.animations = animations;
            tracing::info!(
                target: "activity",
                "animations are {}", if animations { "on" } else { "off" }
            );
        }
    }
}

/// The colour a panel is filled with: `bg`, and for a solid one with its
/// own opacity that much of it in place of the token's strength; without
/// one it shows less of a wallpaper that is as light as `behind`. The other
/// modes are pictures, or nothing, and keep `bg` as it is.
fn solid_panel(
    bg: tiny_skia::Color,
    mode: Background,
    own: Option<u8>,
    behind: f32,
) -> tiny_skia::Color {
    match (mode, own) {
        (Background::Solid, Some(percent)) => {
            let mut panel = bg;
            panel.set_alpha(f32::from(percent.min(100)) / 100.0);
            panel
        }
        (Background::Solid, None) => zenith_render::backdrop::solid(bg, behind),
        _ => bg,
    }
}

#[cfg(test)]
mod tests {
    use zenith_core::config::Background;
    use zenith_core::fonts::{EmojiStyle, FontId, Role};
    use zenith_render::Fonts;

    #[test]
    fn a_dimmed_picture_keeps_three_fifths_of_every_channel() {
        let mut out = vec![9; 3];
        super::dim(&[255, 100, 0, 255, 1, 2, 3, 4], &mut out);
        assert_eq!(out, [153, 60, 0, 153, 1, 1, 2, 2]);
    }

    /// FEAT-0044: a solid panel at 100 % hides what is behind it, whatever
    /// the theme's own strength is.
    #[test]
    fn a_solid_panel_shows_as_much_as_its_own_opacity_says() {
        let bg = tiny_skia::Color::from_rgba8(0x0A, 0x0E, 0x1A, 140);
        let alpha = |mode, own| super::solid_panel(bg, mode, own, 0.0).alpha();
        assert_eq!(alpha(Background::Solid, Some(100)), 1.0);
        assert_eq!(alpha(Background::Solid, Some(0)), 0.0);
        assert_eq!(alpha(Background::Solid, Some(50)), 0.5);
        // Past 100 is 100.
        assert_eq!(alpha(Background::Solid, Some(250)), 1.0);
        // Without its own, the theme's strength, as before.
        assert_eq!(alpha(Background::Solid, None), bg.alpha());
        // The other modes don't follow it.
        for mode in [
            Background::Transparent,
            Background::Image,
            Background::Acrylic,
            Background::Mica,
        ] {
            assert_eq!(alpha(mode, Some(100)), bg.alpha());
        }
        // Over a light wallpaper it hides more, but never against the
        // user's own word, and no other mode does (CR-0014).
        let light = |mode, own| super::solid_panel(bg, mode, own, 250.0).alpha();
        assert!(light(Background::Solid, None) > 0.7);
        assert_eq!(light(Background::Solid, Some(50)), 0.5);
        assert_eq!(light(Background::Acrylic, None), bg.alpha());
        // Only the alpha moves: the colour is the token's.
        let full = super::solid_panel(bg, Background::Solid, Some(100), 0.0);
        assert_eq!(
            (full.red(), full.green(), full.blue()),
            (bg.red(), bg.green(), bg.blue())
        );
    }

    fn passing(easing: super::Easing, wait: u64) -> super::Passing {
        super::Passing {
            entrance: super::Entrance::Appear,
            easing,
            out: false,
            wait: std::time::Duration::from_millis(wait),
            began: None,
            seed: 1,
            still: (0, 0, Vec::new()),
        }
    }

    /// FEAT-0057: one of several waits its turn, plays for the easing's
    /// time and is over, so the frame clock can stop.
    #[test]
    fn an_entrance_waits_its_turn_plays_and_is_over() {
        use super::At;
        use std::time::Duration;
        let ms = Duration::from_millis;
        let mut one = passing(super::Easing::Steady, 180);
        // Counted from its first frame, not from when it was made.
        assert!(matches!(one.at(ms(5000)), At::Waiting(left) if left == ms(180)));
        assert!(matches!(one.at(ms(5100)), At::Waiting(left) if left == ms(80)));
        assert!(matches!(one.at(ms(5180)), At::Playing(0.0)));
        assert!(matches!(one.at(ms(5530)), At::Playing(t) if (t - 0.5).abs() < 0.01));
        assert!(matches!(one.at(ms(5880)), At::Done));
    }

    /// Hidden while it comes in, or shown while it goes, it turns round
    /// where it is instead of starting again.
    #[test]
    fn a_widget_turned_round_on_its_way_goes_on_from_where_it_is() {
        use super::At;
        use std::time::Duration;
        let ms = Duration::from_millis;
        let open = |one: &mut super::Passing, now| {
            let At::Playing(t) = one.at(now) else {
                panic!("it is not on its way");
            };
            one.easing.at(if one.out { 1.0 - t } else { t })
        };
        for easing in super::Easing::ALL {
            let mut one = passing(easing, 0);
            one.at(ms(9000));
            let before = open(&mut one, ms(9210));
            one.turn(ms(9210));
            assert!(one.out);
            assert!(
                (open(&mut one, ms(9210)) - before).abs() < 0.001,
                "{easing:?}"
            );
            // As long out as it was in.
            assert!(matches!(one.at(ms(9211 + 210)), At::Done), "{easing:?}");
            // And round once more.
            one.began = Some(ms(9210));
            let before = open(&mut one, ms(9300));
            one.turn(ms(9300));
            assert!((open(&mut one, ms(9300)) - before).abs() < 0.001);
        }
        // One still waiting for its turn was never seen, and is gone.
        let mut one = passing(super::Easing::Steady, 500);
        one.at(ms(9000));
        one.turn(ms(9100));
        assert!(matches!(one.at(ms(9100)), At::Done));
    }

    #[test]
    fn identify_flashes_the_frame_three_times_and_stops() {
        use std::time::Duration;
        let ms = Duration::from_millis;
        let mut identify = Some(ms(1000));
        assert_eq!(super::flash(&mut identify, ms(1000)), Some((true, ms(250))));
        assert_eq!(super::flash(&mut identify, ms(1100)), Some((true, ms(150))));
        assert_eq!(
            super::flash(&mut identify, ms(1250)),
            Some((false, ms(250)))
        );
        assert_eq!(
            super::flash(&mut identify, ms(2400)),
            Some((false, ms(100)))
        );
        let shown = (0..6)
            .filter(|n| super::flash(&mut identify, ms(1000 + 250 * n)).is_some_and(|f| f.0))
            .count();
        assert_eq!(shown, 3);
        assert_eq!(super::flash(&mut identify, ms(2500)), None);
        assert_eq!(identify, None);
        assert_eq!(super::flash(&mut identify, ms(1000)), None);
    }

    /// With the fonts Windows has, as the host loads them.
    #[test]
    fn arabic_after_latin_text_has_glyphs_in_every_role() {
        for role in [Role::WidgetDisplay, Role::WidgetText, Role::WidgetMono] {
            let mut fonts = Fonts::new(
                Box::new(zenith_platform_win::fonts::family_files),
                EmojiStyle::default(),
            );
            let face = fonts.face(&FontId::Default, role);
            // "Fajr" in Arabic, a Hebrew letter and a Cyrillic one.
            let line = fonts.line(
                &face,
                "Fajr \u{0627}\u{0644}\u{0641}\u{062C}\u{0631} \u{05D0} \u{0416}",
                24.0,
                false,
            );
            assert_eq!(line.missing_glyphs(), 0, "{role:?}");
        }
    }

    #[test]
    fn a_widget_follows_the_backdrops_colours_unless_it_has_its_own() {
        use super::instance_theme;
        use zenith_core::config::{AccentMode, Appearance, Rgb, SecondaryMode};
        use zenith_core::palette::PictureColours;
        let (green, red, own) = (Rgb(40, 220, 80), Rgb(230, 60, 50), Rgb(1, 2, 3));
        let mut look = Appearance {
            accent_mode: AccentMode::Backdrop,
            ..Appearance::default()
        };
        let drawn = |look: &Appearance, accent| {
            let theme = instance_theme(look, accent, None, None, None);
            [theme.accent, theme.accent_alt].map(|c| {
                let c = c.to_color_u8();
                Rgb(c.red(), c.green(), c.blue())
            })
        };
        // Nothing found yet: the fixed one.
        assert_eq!(drawn(&look, None)[0], look.accent);
        look.found = Some(PictureColours {
            accent: green,
            second: Some(red),
        });
        assert_eq!(drawn(&look, None), [green, red]);
        assert_eq!(drawn(&look, Some(own)), [own, look.harmony.apply(own)]);
        look.secondary_mode = SecondaryMode::Custom;
        assert_eq!(drawn(&look, None), [green, look.secondary]);
        look.secondary_mode = SecondaryMode::Auto;
        look.found = Some(PictureColours {
            accent: green,
            second: None,
        });
        assert_eq!(drawn(&look, None), [green, look.harmony.apply(green)]);
        look.accent_mode = AccentMode::Fixed;
        assert_eq!(drawn(&look, None)[0], look.accent);
    }
}
