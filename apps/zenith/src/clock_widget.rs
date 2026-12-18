//! The M0 clock widget: `zenith-core` decides what it shows and when,
//! `zenith-render` draws it, `zenith-platform-win` puts it on the desktop.
//! The time comes from the bus: the scheduler samples the `time` provider
//! just past each second and the widget redraws when the bus says the value
//! changed (DESIGN §3). It has no timer of its own.

use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use zenith_core::bus::Bus;
use zenith_core::clock::{ClockFace, TimeFormat};
use zenith_core::config::{AccentMode, Appearance, Rgb};
use zenith_core::fonts::{Role, UserFonts};
use zenith_core::snap::{Rect, SnapSettings, snap};
use zenith_core::value::Value;
use zenith_log::LocalTime;
use zenith_platform_win::appearance;
use zenith_platform_win::system;
use zenith_platform_win::widget::{Frame, PxRect, Tick, WidgetContent};
use zenith_render::{ClockRenderer, Face, FontNotice, Fonts, Theme, Thresholds, Token};

pub struct ClockWidget {
    bus: Arc<Bus>,
    fonts: Fonts,
    /// The time is the widget's display text (DESIGN §13.2).
    display: Face,
    appearance: Appearance,
    /// This instance's own accent, if it has one (DESIGN §4.5).
    accent: Option<Rgb>,
    theme: Theme,
    /// On the seconds, as a part of the minute. None are set outside a
    /// debug run, so the time is drawn in the accent.
    thresholds: Thresholds,
    /// Drawn after the time; empty outside a debug run.
    suffix: String,
    face: ClockFace,
    /// The renderer and the DPI it was built for.
    renderer: Option<(u32, ClockRenderer)>,
    snap: SnapSettings,
}

impl ClockWidget {
    /// Finds and loads the clock's font here, before the window exists,
    /// so no frame waits for Windows' font cache.
    pub fn new(
        bus: Arc<Bus>,
        appearance: Appearance,
        user_fonts: &UserFonts,
        accent: Option<Rgb>,
    ) -> Self {
        let started = std::time::Instant::now();
        let mut fonts = Fonts::new(
            Box::new(zenith_platform_win::fonts::family_files),
            user_fonts.emoji,
        );
        // No element, instance or skin has a say until the skin format (M3).
        let id = user_fonts.resolve(Role::WidgetDisplay, None, None, None);
        let display = fonts.face(&id, Role::WidgetDisplay);
        tracing::info!(
            target: "perf",
            "clock font {id} ready in {} ms",
            started.elapsed().as_millis()
        );
        Self {
            bus,
            fonts,
            display,
            appearance,
            accent,
            theme: instance_theme(&appearance, accent),
            thresholds: debug_thresholds(),
            suffix: debug_suffix(),
            face: ClockFace::new(windows_time_format()),
            renderer: None,
            // `[snap]` in config.toml once the config model exists (M1).
            snap: SnapSettings::default(),
        }
    }
}

impl ClockWidget {
    /// The chosen fonts that aren't on this PC, each told once.
    pub fn take_font_notices(&mut self) -> Vec<FontNotice> {
        self.fonts.take_notices()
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

/// Debug builds only: `ZENITH_DEBUG_THRESHOLDS=1` puts `warn_at` at second
/// 20 and `crit_at` at second 40 of each minute, to see the `warn` and
/// `crit` tokens in the running app before any meter exists.
fn debug_thresholds() -> Thresholds {
    #[cfg(debug_assertions)]
    if std::env::var_os("ZENITH_DEBUG_THRESHOLDS").is_some() {
        tracing::warn!(target: "render", "debug: the clock warns from second 20 and is critical from second 40");
        return Thresholds {
            warn_at: Some(20.0 / 60.0),
            crit_at: Some(40.0 / 60.0),
        };
    }
    Thresholds::default()
}

/// Debug builds only: the text in `ZENITH_DEBUG_CLOCK_SUFFIX` is drawn
/// after the time, to see an emoji or another script's glyphs in the
/// running app before any widget shows text of its own.
fn debug_suffix() -> String {
    #[cfg(debug_assertions)]
    if let Ok(suffix) = std::env::var("ZENITH_DEBUG_CLOCK_SUFFIX") {
        tracing::warn!(target: "render", "debug: the clock shows {suffix:?} after the time");
        return suffix;
    }
    String::new()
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

impl WidgetContent for ClockWidget {
    fn tick(&mut self, dpi: u32, redraw: bool) -> Tick<'_> {
        let next = None;
        if self.renderer.as_ref().is_none_or(|(d, _)| *d != dpi) {
            let widest = self.face.format().widest() + &self.suffix;
            let scale = dpi as f32 / 96.0;
            let renderer =
                ClockRenderer::new(&mut self.fonts, &self.theme, scale, &widest, &self.display);
            self.renderer = Some((dpi, renderer));
            self.face.invalidate();
        }
        if redraw {
            self.face.invalidate();
        }
        let placeholder;
        let mut ink = Token::Accent;
        let text = match self.bus.get(zenith_providers::time::NOW) {
            Some(Value::Time(t)) => {
                let when =
                    UNIX_EPOCH + Duration::from_millis(u64::try_from(t.unix_ms).unwrap_or(0));
                let now = LocalTime::new(when, t.offset_minutes);
                ink = self
                    .thresholds
                    .token(now.second as f32 / 60.0, Token::Accent);
                match self.face.update(now.hour, now.minute, now.second) {
                    Some(text) => text,
                    None => return Tick { frame: None, next },
                }
            }
            // No time yet (the first frame, before the first sample), or the
            // provider faulted (DESIGN §3): the widest text with dashes, so
            // the window has its real size when it is placed and a stopped
            // clock never shows a time that looks right.
            v @ (Some(Value::Unavailable(_)) | None) if redraw || v.is_some() => {
                // The time that comes back must be drawn, even if it's the
                // second the face last showed.
                self.face.invalidate();
                placeholder = self
                    .face
                    .format()
                    .widest()
                    .chars()
                    .map(|c| if c.is_ascii_digit() { '-' } else { c })
                    .collect::<String>();
                &placeholder
            }
            _ => return Tick { frame: None, next },
        };
        let Some((_, renderer)) = self.renderer.as_mut() else {
            return Tick { frame: None, next };
        };
        let suffixed;
        let text = if self.suffix.is_empty() {
            text
        } else {
            suffixed = format!("{text}{}", self.suffix);
            &suffixed
        };
        let pixmap = renderer.render(&mut self.fonts, &self.theme, text, ink);
        Tick {
            frame: Some(Frame {
                width: pixmap.width(),
                height: pixmap.height(),
                rgba: pixmap.data(),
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
        self.face = ClockFace::new(windows_time_format());
        // The widest text may have changed, and with it the size.
        self.renderer = None;
        tracing::info!(target: "activity", "time format changed; clock resized");
    }

    fn colors_changed(&mut self) {
        let theme = instance_theme(&self.appearance, self.accent);
        if theme != self.theme {
            self.theme = theme;
            // The static layer is drawn from the theme.
            self.renderer = None;
            tracing::info!(target: "activity", "Windows' accent colour changed; clock redrawn");
        }
    }
}

#[cfg(test)]
mod tests {
    use zenith_core::fonts::{EmojiStyle, FontId, Role};
    use zenith_render::Fonts;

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
