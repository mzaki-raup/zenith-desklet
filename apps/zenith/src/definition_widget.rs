//! A widget on the desktop, drawn from its definition (DESIGN §4.5,
//! docs/specs/widgets.md): `zenith-render` says what it is made of and
//! draws it, the bus holds the values it shows, `zenith-platform-win` puts
//! it in a window. It redraws when the bus says a value changed, and runs
//! the frame clock only while one of its meters is moving (DESIGN §13.4).
//! It has no timer of its own.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use zenith_core::bus::Bus;
use zenith_core::clock::TimeFormat;
use zenith_core::config::{AccentMode, Appearance, Rgb};
use zenith_core::fonts::UserFonts;
use zenith_core::format::Locale;
use zenith_core::snap::{Rect, SnapSettings, snap};
use zenith_core::value::{Key, Value};
use zenith_platform_win::appearance;
use zenith_platform_win::system;
use zenith_platform_win::widget::{Frame, PxRect, Tick, WidgetContent};
use zenith_render::{ClockEvent, Definition, Fonts, FrameClock, Scene, Theme, Token};

/// DESIGN §13.4.
const FRAMES_PER_SECOND: u32 = 60;

pub struct DefinitionWidget {
    /// The instance's id (`clock#1`), for the animation log.
    id: String,
    bus: Arc<Bus>,
    /// One set of loaded fonts for every widget.
    fonts: Rc<RefCell<Fonts>>,
    user_fonts: UserFonts,
    definition: Definition,
    /// The text the definition was last shaped by, if it follows one.
    shaped: Option<Arc<str>>,
    scene: Scene,
    appearance: Appearance,
    /// This instance's own accent, if it has one (DESIGN §4.5).
    accent: Option<Rgb>,
    theme: Theme,
    locale: Locale,
    /// The user's setting and Windows' "Animation effects", both on.
    animations: bool,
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
    /// The dimmed picture, kept so dimming doesn't allocate each time.
    dim: Vec<u8>,
}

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
        let scene = Scene::new(definition.root.clone(), &mut fonts.borrow_mut(), user_fonts);
        tracing::info!(
            target: "perf",
            "{} built in {} ms",
            definition.widget.id,
            began.elapsed().as_millis()
        );
        Self {
            id: definition.widget.id.to_string(),
            keys: definition.root.keys(),
            dimmed: false,
            dim: Vec::new(),
            bus,
            fonts,
            user_fonts: user_fonts.clone(),
            definition,
            shaped: None,
            scene,
            appearance,
            accent,
            theme: instance_theme(&appearance, accent),
            locale: windows_locale(),
            animations: appearance.animations && system::animations_enabled(),
            started: Instant::now(),
            clock: FrameClock::new(FRAMES_PER_SECOND),
            snap,
        }
    }

    /// Names it in the animation log by its instance's id (`clock#1`)
    /// rather than its type's.
    pub fn named(mut self, id: String) -> Self {
        self.id = id;
        self
    }

    /// For a definition that follows a value (Disk Space and its volumes):
    /// builds it again when that value's text is another.
    fn reshape(&mut self) {
        let Some(shape) = self.definition.shape else {
            return;
        };
        let Some(Value::Text(text)) = self.bus.get(shape.key) else {
            return;
        };
        if self.shaped.as_ref() == Some(&text) {
            return;
        }
        self.definition = (shape.build)(&text);
        self.keys = self.definition.root.keys();
        self.scene = Scene::new(
            self.definition.root.clone(),
            &mut self.fonts.borrow_mut(),
            &self.user_fonts,
        );
        tracing::info!(target: "activity", "{} is now \"{text}\"", shape.key);
        self.shaped = Some(text);
    }
}

/// The global theme (DESIGN §4.4): Zenith Nova with the user's accent, the
/// fixed one or Windows'.
pub(crate) fn global_theme(appearance: &Appearance) -> Theme {
    let Rgb(r, g, b) = appearance.accent;
    let (r, g, b) = match appearance.accent_mode {
        AccentMode::Fixed => (r, g, b),
        AccentMode::Windows => appearance::accent_color().unwrap_or_else(|| {
            tracing::warn!(
                target: "render",
                "Windows gave no accent colour; using the fixed accent"
            );
            (r, g, b)
        }),
    };
    Theme::nova().with_accent(r, g, b)
}

/// The theme one instance is drawn in: its own accent over the global
/// theme's (DESIGN §4.4, widget override), whatever the accent mode.
fn instance_theme(appearance: &Appearance, accent: Option<Rgb>) -> Theme {
    match accent {
        Some(Rgb(r, g, b)) => Theme::nova().with_accent(r, g, b),
        None => global_theme(appearance),
    }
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
        let began = self.started.elapsed();
        self.reshape();
        let dimmed = self.bus.any_cached(&self.keys);
        // The picture can be the same and still have to be shown again:
        // the fresh value equal to the cached one.
        let turned = dimmed != self.dimmed;
        self.dimmed = dimmed;
        let scale = dpi as f32 / 96.0;
        let bus = &self.bus;
        let values = |key: &str| bus.get(key);
        let (width, height) = self.definition.size;
        let drawn = self.scene.render(
            &mut self.fonts.borrow_mut(),
            &zenith_render::Frame {
                theme: &self.theme,
                locale: &self.locale,
                values: &values,
                scale,
                background: self.theme.color(Token::Bg),
                radius: self.definition.radius,
                now: began,
                animations: self.animations,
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
        let (next, event) = self.clock.drawn(began, ended, drawn.animating);
        log_animation(&self.id, self.clock.is_running(), event, ended - began);
        let rgba = if dimmed {
            dim(drawn.pixmap.data(), &mut self.dim);
            &self.dim
        } else {
            drawn.pixmap.data()
        };
        Tick {
            frame: (redraw || turned || drawn.changed.is_some()).then_some(Frame {
                width: drawn.pixmap.width(),
                height: drawn.pixmap.height(),
                rgba,
            }),
            next,
        }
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

    fn locale_changed(&mut self) {
        self.locale = windows_locale();
        tracing::info!(target: "activity", "Windows' time or date format changed");
    }

    fn colors_changed(&mut self) {
        let theme = instance_theme(&self.appearance, self.accent);
        if theme != self.theme {
            // The scene draws its static layer again for a new theme.
            self.theme = theme;
            tracing::info!(target: "activity", "Windows' accent colour changed; widget redrawn");
        }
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

#[cfg(test)]
mod tests {
    use zenith_core::fonts::{EmojiStyle, FontId, Role};
    use zenith_render::Fonts;

    #[test]
    fn a_dimmed_picture_keeps_three_fifths_of_every_channel() {
        let mut out = vec![9; 3];
        super::dim(&[255, 100, 0, 255, 1, 2, 3, 4], &mut out);
        assert_eq!(out, [153, 60, 0, 153, 1, 1, 2, 2]);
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
}
