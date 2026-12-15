//! The M0 clock widget: `zenith-core` decides what it shows and when,
//! `zenith-render` draws it, `zenith-platform-win` puts it on the desktop.
//! It reads the time on its own timer until the bus and the scheduler arrive
//! in M1 (DESIGN §3).

use std::time::SystemTime;

use zenith_core::clock::{ClockFace, TimeFormat, next_tick_delay};
use zenith_core::snap::{Rect, SnapSettings, snap};
use zenith_log::LocalTime;
use zenith_platform_win::system;
use zenith_platform_win::widget::{Frame, PxRect, Tick, WidgetContent};
use zenith_render::{ClockRenderer, Fonts, Theme};

pub struct ClockWidget {
    fonts: Fonts,
    theme: Theme,
    face: ClockFace,
    /// The renderer and the DPI it was built for.
    renderer: Option<(u32, ClockRenderer)>,
    snap: SnapSettings,
}

impl ClockWidget {
    pub fn new() -> Self {
        Self {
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
        let now = LocalTime::new(SystemTime::now(), system::utc_offset_minutes());
        let next = next_tick_delay(now.millis);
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
        let Some(text) = self.face.update(now.hour, now.minute, now.second) else {
            return Tick { frame: None, next };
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
