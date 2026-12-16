//! The M0 clock widget: `zenith-core` decides what it shows and when,
//! `zenith-render` draws it, `zenith-platform-win` puts it on the desktop.
//! The time comes from the bus: the scheduler samples the `time` provider
//! just past each second and the widget redraws when the bus says the value
//! changed (DESIGN §3). It has no timer of its own.

use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use zenith_core::bus::{Bus, WidgetId};
use zenith_core::clock::{ClockFace, TimeFormat};
use zenith_core::snap::{Rect, SnapSettings, snap};
use zenith_core::value::Value;
use zenith_log::LocalTime;
use zenith_platform_win::system;
use zenith_platform_win::widget::{Frame, PxRect, Tick, WidgetContent};
use zenith_render::{ClockRenderer, Fonts, Theme};

/// The one clock's id on the bus, until widget instances (FEAT-0022).
pub const CLOCK_ID: WidgetId = WidgetId(1);

pub struct ClockWidget {
    bus: Arc<Bus>,
    fonts: Fonts,
    theme: Theme,
    face: ClockFace,
    /// The renderer and the DPI it was built for.
    renderer: Option<(u32, ClockRenderer)>,
    snap: SnapSettings,
}

impl ClockWidget {
    pub fn new(bus: Arc<Bus>) -> Self {
        Self {
            bus,
            fonts: Fonts::bundled(),
            theme: Theme::nova(),
            face: ClockFace::new(windows_time_format()),
            renderer: None,
            // `[snap]` in config.toml once the config model exists (M1).
            snap: SnapSettings::default(),
        }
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

impl WidgetContent for ClockWidget {
    fn tick(&mut self, dpi: u32, redraw: bool) -> Tick<'_> {
        // Only one widget yet, so the marks are all ours (FEAT-0022 sorts
        // them per instance).
        self.bus.take_dirty();
        let next = None;
        if self.renderer.as_ref().is_none_or(|(d, _)| *d != dpi) {
            let widest = self.face.format().widest();
            let scale = dpi as f32 / 96.0;
            let renderer = ClockRenderer::new(&mut self.fonts, &self.theme, scale, &widest);
            self.renderer = Some((dpi, renderer));
            self.face.invalidate();
        }
        if redraw {
            self.face.invalidate();
        }
        let placeholder;
        let text = match self.bus.get(zenith_providers::time::NOW) {
            Some(Value::Time(t)) => {
                let when =
                    UNIX_EPOCH + Duration::from_millis(u64::try_from(t.unix_ms).unwrap_or(0));
                let now = LocalTime::new(when, t.offset_minutes);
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
        let pixmap = renderer.render(&mut self.fonts, &self.theme, text);
        Tick {
            frame: Some(Frame {
                width: pixmap.width(),
                height: pixmap.height(),
                rgba: pixmap.data(),
            }),
            next,
        }
    }

    fn snap(&mut self, proposed: PxRect, work_area: PxRect, dpi: u32) -> PxRect {
        let r = |p: PxRect| Rect {
            left: p.left,
            top: p.top,
            right: p.right,
            bottom: p.bottom,
        };
        let to = snap(
            r(proposed),
            r(work_area),
            &[],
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
}
