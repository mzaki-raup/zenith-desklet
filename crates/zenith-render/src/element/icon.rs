//! The `icon` element: a small line drawing that says what a widget or a
//! part of it is about (docs/specs/elements.md §4.25). Drawn as strokes, so
//! it is sharp at every size and takes any colour.

use tiny_skia::{LineCap, LineJoin, PathBuilder, Pixmap, Stroke, Transform};
use zenith_core::config::{Rgb, WidgetIcons};
use zenith_core::value::Key;

use super::sky::{self, SkyLook};
use super::{Frame, Px, icon_art, push_arc, solid};
use crate::theme::{Token, own_colour};

/// What an [`Icon`] is a drawing of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glyph {
    Cpu,
    Memory,
    Gpu,
    Download,
    Upload,
    Drive,
    Volume,
    Calendar,
    Clock,
    Battery,
    /// Lines in a book.
    Log,
    /// An angle bracket on each side of a stroke.
    Code,
    /// A prompt and a line behind it.
    Console,
    /// The sign of a power button.
    Uptime,
    /// A dome between two minarets.
    Mosque,
    /// The earth with its equator and a meridian.
    Globe,
    // The sky (docs/specs/weather.md §5).
    Sun,
    Moon,
    CloudSun,
    CloudMoon,
    Cloud,
    Fog,
    /// A sun over dust in the air.
    Haze,
    /// A moon over dust in the air.
    HazeMoon,
    Drizzle,
    Rain,
    /// Rain and snow together.
    Sleet,
    Snow,
    /// A cloud with lightning.
    Storm,
    Thermometer,
    /// A drop.
    Humidity,
    Wind,
    Umbrella,
    Sunrise,
    Sunset,
}

impl Glyph {
    /// Every glyph by the name a widget file and a value have for it.
    pub const NAMES: [(&'static str, Self); 35] = [
        ("cpu", Self::Cpu),
        ("memory", Self::Memory),
        ("gpu", Self::Gpu),
        ("download", Self::Download),
        ("upload", Self::Upload),
        ("drive", Self::Drive),
        ("volume", Self::Volume),
        ("calendar", Self::Calendar),
        ("clock", Self::Clock),
        ("battery", Self::Battery),
        ("log", Self::Log),
        ("code", Self::Code),
        ("console", Self::Console),
        ("uptime", Self::Uptime),
        ("mosque", Self::Mosque),
        ("globe", Self::Globe),
        ("sun", Self::Sun),
        ("moon", Self::Moon),
        ("cloud-sun", Self::CloudSun),
        ("cloud-moon", Self::CloudMoon),
        ("cloud", Self::Cloud),
        ("fog", Self::Fog),
        ("haze", Self::Haze),
        ("haze-moon", Self::HazeMoon),
        ("drizzle", Self::Drizzle),
        ("rain", Self::Rain),
        ("sleet", Self::Sleet),
        ("snow", Self::Snow),
        ("storm", Self::Storm),
        ("thermometer", Self::Thermometer),
        ("humidity", Self::Humidity),
        ("wind", Self::Wind),
        ("umbrella", Self::Umbrella),
        ("sunrise", Self::Sunrise),
        ("sunset", Self::Sunset),
    ];

    pub fn named(name: &str) -> Option<Self> {
        let found = Self::NAMES.iter().find(|(known, _)| *known == name);
        found.map(|(_, glyph)| *glyph)
    }

    pub const ALL: [Self; 35] = [
        Self::Cpu,
        Self::Memory,
        Self::Gpu,
        Self::Download,
        Self::Upload,
        Self::Drive,
        Self::Volume,
        Self::Calendar,
        Self::Clock,
        Self::Battery,
        Self::Log,
        Self::Code,
        Self::Console,
        Self::Uptime,
        Self::Mosque,
        Self::Globe,
        Self::Sun,
        Self::Moon,
        Self::CloudSun,
        Self::CloudMoon,
        Self::Cloud,
        Self::Fog,
        Self::Haze,
        Self::HazeMoon,
        Self::Drizzle,
        Self::Rain,
        Self::Sleet,
        Self::Snow,
        Self::Storm,
        Self::Thermometer,
        Self::Humidity,
        Self::Wind,
        Self::Umbrella,
        Self::Sunrise,
        Self::Sunset,
    ];
}

/// A line drawing, as large as fits in the middle of its area.
#[derive(Clone, Debug, PartialEq)]
pub struct Icon {
    /// What it draws while it follows no value.
    pub glyph: Glyph,
    /// The key whose text names the glyph to draw (§4.25); the icon is
    /// then drawn with the values and not with the static layer.
    pub bind: Option<Key>,
    pub color: Token,
    /// The user's own colour, in place of the token's.
    pub own: Option<Rgb>,
    /// The line's thickness in DIPs.
    pub thickness: f32,
    /// One of the weather's in its own colours, in this look; any other
    /// glyph is drawn as without it.
    pub sky: Option<SkyLook>,
    /// One of the weather's in a look of its own moves: its sun's rays go
    /// round, its rain falls (§4.25). Only while it follows a value.
    pub moving: bool,
}

/// Every glyph is drawn on a grid of this many units a side, its lines'
/// middles at least one and a half from the edge.
pub(super) const GRID: f32 = 24.0;

/// Lines on the grid, put where the icon is.
struct Pen {
    path: PathBuilder,
    x: f32,
    y: f32,
    unit: f32,
}

impl Pen {
    fn at(&self, (x, y): (f32, f32)) -> (f32, f32) {
        (self.x + x * self.unit, self.y + y * self.unit)
    }

    /// A line through `points`.
    fn line(&mut self, points: &[(f32, f32)]) {
        for (n, point) in points.iter().enumerate() {
            let (x, y) = self.at(*point);
            if n == 0 {
                self.path.move_to(x, y);
            } else {
                self.path.line_to(x, y);
            }
        }
    }

    /// The same, back to where it began.
    fn closed(&mut self, points: &[(f32, f32)]) {
        self.line(points);
        self.path.close();
    }

    fn frame(&mut self, left: f32, top: f32, right: f32, bottom: f32) {
        self.closed(&[(left, top), (right, top), (right, bottom), (left, bottom)]);
    }

    /// Part of a circle, in degrees clockwise from three o'clock.
    fn arc(&mut self, centre: (f32, f32), r: f32, from: f32, to: f32) {
        let (x, y) = self.at(centre);
        push_arc(&mut self.path, x, y, r * self.unit, from, to);
    }

    fn draw(&mut self, glyph: Glyph) {
        match glyph {
            Glyph::Cpu => {
                self.frame(6.0, 6.0, 18.0, 18.0);
                self.frame(10.0, 10.0, 14.0, 14.0);
                for at in [9.0, 15.0] {
                    self.line(&[(at, 2.0), (at, 6.0)]);
                    self.line(&[(at, 18.0), (at, 22.0)]);
                    self.line(&[(2.0, at), (6.0, at)]);
                    self.line(&[(18.0, at), (22.0, at)]);
                }
            }
            Glyph::Memory => {
                self.frame(2.0, 6.0, 22.0, 16.0);
                for at in [7.0, 12.0, 17.0] {
                    self.line(&[(at, 9.0), (at, 13.0)]);
                    self.line(&[(at, 16.0), (at, 19.5)]);
                }
            }
            Glyph::Gpu => {
                self.line(&[(2.0, 4.0), (4.5, 4.0), (4.5, 21.0)]);
                self.frame(4.5, 6.0, 22.0, 17.0);
                self.arc((13.5, 11.5), 3.2, 0.0, 360.0);
                self.line(&[(8.0, 17.0), (8.0, 20.0), (15.0, 20.0), (15.0, 17.0)]);
            }
            Glyph::Download | Glyph::Upload => {
                let (tail, head, wing) = match glyph {
                    Glyph::Download => (3.0, 15.0, 10.0),
                    _ => (15.0, 3.0, 8.0),
                };
                self.line(&[(12.0, tail), (12.0, head)]);
                self.line(&[(7.0, wing), (12.0, head), (17.0, wing)]);
                self.line(&[(3.0, 16.0), (3.0, 21.0), (21.0, 21.0), (21.0, 16.0)]);
            }
            Glyph::Globe => {
                self.arc((12.0, 12.0), 10.0, 0.0, 360.0);
                self.line(&[(2.0, 12.0), (22.0, 12.0)]);
                self.line(&globe_meridian());
            }
            Glyph::Uptime => {
                self.arc((12.0, 13.0), 8.5, -55.0, 290.0);
                self.line(&[(12.0, 2.5), (12.0, 12.0)]);
            }
            Glyph::Log => {
                self.frame(4.0, 2.5, 20.0, 21.5);
                for (y, to) in [(7.5, 16.0), (12.0, 16.0), (16.5, 13.0)] {
                    self.line(&[(8.0, y), (to, y)]);
                }
            }
            Glyph::Code => {
                self.line(&[(7.5, 6.5), (2.0, 12.0), (7.5, 17.5)]);
                self.line(&[(16.5, 6.5), (22.0, 12.0), (16.5, 17.5)]);
                self.line(&[(14.0, 4.0), (10.0, 20.0)]);
            }
            Glyph::Console => {
                self.frame(2.0, 4.0, 22.0, 20.0);
                self.line(&[(6.0, 8.5), (9.5, 12.0), (6.0, 15.5)]);
                self.line(&[(12.0, 15.5), (17.5, 15.5)]);
            }
            Glyph::Drive => {
                self.closed(&[(5.5, 5.0), (18.5, 5.0), (22.0, 13.0), (2.0, 13.0)]);
                self.line(&[(2.0, 13.0), (2.0, 19.0), (22.0, 19.0), (22.0, 13.0)]);
                self.line(&[(15.0, 16.0), (18.0, 16.0)]);
            }
            Glyph::Volume => {
                self.closed(&[
                    (2.5, 9.0),
                    (6.5, 9.0),
                    (11.5, 5.0),
                    (11.5, 19.0),
                    (6.5, 15.0),
                    (2.5, 15.0),
                ]);
                self.arc((11.5, 12.0), 5.0, -45.0, 45.0);
                self.arc((11.5, 12.0), 9.5, -45.0, 45.0);
            }
            Glyph::Calendar => {
                self.frame(3.0, 5.0, 21.0, 21.0);
                self.line(&[(3.0, 10.0), (21.0, 10.0)]);
                self.line(&[(8.0, 2.0), (8.0, 6.5)]);
                self.line(&[(16.0, 2.0), (16.0, 6.5)]);
                self.line(&[(7.5, 15.5), (11.0, 15.5)]);
            }
            Glyph::Clock => {
                self.arc((12.0, 12.0), 10.0, 0.0, 360.0);
                self.line(&[(12.0, 6.0), (12.0, 12.0), (16.0, 14.5)]);
            }
            Glyph::Battery => {
                self.frame(2.0, 7.0, 19.0, 17.0);
                self.line(&[(22.0, 10.5), (22.0, 13.5)]);
                self.line(&[(6.0, 10.5), (6.0, 13.5)]);
                self.line(&[(10.0, 10.5), (10.0, 13.5)]);
            }
            // The sky is drawn once, for every look.
            _ => {
                let place = Transform::from_row(self.unit, 0.0, 0.0, self.unit, self.x, self.y);
                if let Some(lines) = icon_art::lines(glyph).and_then(|l| l.transform(place)) {
                    self.path.push_path(&lines);
                }
            }
        }
    }
}

impl Icon {
    pub fn new(glyph: Glyph) -> Self {
        Self {
            glyph,
            bind: None,
            color: Token::Accent,
            own: None,
            thickness: 1.25,
            sky: None,
            moving: false,
        }
    }

    /// Whether it is drawn again and again while it shows `glyph`.
    pub(super) fn moves(&self, glyph: Glyph) -> bool {
        self.moving && self.sky.is_some() && sky::moves(glyph)
    }

    /// Draws `glyph` in `rect`, as it is `seconds` after any fixed moment
    /// if it moves.
    pub(super) fn paint(
        &self,
        glyph: Glyph,
        rect: Px,
        seconds: Option<f32>,
        frame: &Frame<'_>,
        pixmap: &mut Pixmap,
    ) {
        let side = rect.w.min(rect.h);
        let color = match self.own {
            Some(own) => own_colour(own),
            None => frame.theme.color(self.color),
        };
        let (x, y) = (
            rect.x + (rect.w - side) / 2.0,
            rect.y + (rect.h - side) / 2.0,
        );
        let area = Px {
            x,
            y,
            w: side,
            h: side,
        };
        let thickness = self.thickness * frame.scale;
        if let Some(look) = self.sky
            && sky::paint(
                glyph,
                look,
                area,
                (thickness, color.alpha()),
                seconds,
                pixmap,
            )
        {
            return;
        }
        if frame.theme.icons != WidgetIcons::Simple {
            let colors = (color, frame.theme.accent_alt);
            icon_art::paint(glyph, frame.theme.icons, area, thickness, colors, pixmap);
            return;
        }
        let mut pen = Pen {
            path: PathBuilder::new(),
            x,
            y,
            unit: side / GRID,
        };
        pen.draw(glyph);
        let stroke = Stroke {
            // No thicker than what keeps a line inside the area.
            width: (self.thickness * frame.scale).min(3.0 * pen.unit),
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        if let Some(path) = pen.path.finish() {
            pixmap.stroke_path(&path, &solid(color), &stroke, Transform::identity(), None);
        }
    }
}

/// The meridian of the globe's icon: a narrow oval from pole to pole.
pub(super) fn globe_meridian() -> Vec<(f32, f32)> {
    (0..=24)
        .map(|step| {
            let (sin, cos) = (step as f32 * 15.0).to_radians().sin_cos();
            (12.0 + 4.4 * cos, 12.0 + 10.0 * sin)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_glyph_has_one_name_and_lines_to_draw() {
        assert_eq!(Glyph::NAMES.map(|(_, glyph)| glyph), Glyph::ALL);
        for (n, (name, glyph)) in Glyph::NAMES.into_iter().enumerate() {
            assert_eq!(Glyph::named(name), Some(glyph));
            assert!(Glyph::NAMES[..n].iter().all(|(other, _)| *other != name));
            let mut pen = Pen {
                path: PathBuilder::new(),
                x: 0.0,
                y: 0.0,
                unit: 1.0,
            };
            pen.draw(glyph);
            let bounds = pen.path.finish().expect(name).bounds();
            // Inside the grid, the handles of its curves too.
            let inside = bounds.left() >= 1.0
                && bounds.top() >= 1.0
                && bounds.right() <= 23.0
                && bounds.bottom() <= 23.0;
            assert!(inside, "{name}: {bounds:?}");
        }
        assert_eq!(Glyph::named("sunshine"), None);
    }
}
