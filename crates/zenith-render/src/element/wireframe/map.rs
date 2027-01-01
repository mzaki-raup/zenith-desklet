//! The world laid flat, with the day on it and a dot at a place
//! (docs/specs/elements.md §4.28).

use std::sync::OnceLock;
use std::time::Duration;

use tiny_skia::{Color, FillRule, PathBuilder, Pixmap, Transform};
use zenith_core::config::Rgb;
use zenith_core::value::Key;

use super::coast::COAST;
use super::lines::{self, Trace};
use crate::element::{Frame, Px, solid};
use crate::theme::{Theme, Token, own_colour};

/// How long a ring of the dot's signal is on its way.
const SIGNAL: Duration = Duration::from_millis(2400);
/// The steps a ring takes on its way: what the dot costs while it blinks.
const STEPS: u128 = 96;
/// The rings on their way at once.
const RINGS: usize = 2;
/// How far a ring goes, of the map's height.
const REACH: f32 = 0.11;
/// The dot's radius, in thicknesses of a line.
const DOT: f32 = 2.4;
/// The degrees between two lines of the grid.
const GRID: i16 = 30;

/// A colour of the theme's, or the user's own.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tint {
    pub token: Token,
    pub own: Option<Rgb>,
}

impl Tint {
    pub const fn of(token: Token) -> Self {
        Self { token, own: None }
    }

    fn color(self, theme: &Theme) -> Color {
        self.own.map_or_else(|| theme.color(self.token), own_colour)
    }
}

/// A place marked on a map: a dot and the rings of its signal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pin {
    /// Its latitude and longitude in degrees.
    pub at: (f32, f32),
    pub dot: Tint,
    pub ring: Tint,
    /// How far its rings go, of the usual way: 0.2 to 2.
    pub reach: f32,
}

impl Pin {
    pub const fn at(at: (f32, f32)) -> Self {
        Self {
            at,
            dot: Tint::of(Token::AccentAlt),
            ring: Tint::of(Token::AccentAlt),
            reach: 1.0,
        }
    }
}

/// An equirectangular map of the world: twice as wide as it is high, in
/// the middle of its room.
#[derive(Clone, Debug, PartialEq)]
pub struct Map {
    /// The time the day and the night are drawn for; without one there
    /// is neither.
    pub bind: Option<Key>,
    /// Where the dot is: a series of a latitude and a longitude in
    /// degrees. Without one, or while it is not known, there is no dot.
    pub place: Option<Key>,
    /// The coast, the grid and the day.
    pub color: Token,
    /// The dot at `place`, the rings of its signal and how far they go
    /// of the usual way.
    pub light: Tint,
    pub ring: Tint,
    pub reach: f32,
    /// The land a shade darker than the sea.
    pub land: bool,
    /// Other places, each with its own dot and rings.
    pub pins: Vec<Pin>,
    /// The coast's thickness in DIPs.
    pub thickness: f32,
    pub grid: bool,
    pub daylight: bool,
    pub dot: bool,
}

impl Default for Map {
    fn default() -> Self {
        Self {
            bind: None,
            place: None,
            color: Token::Accent,
            light: Tint::of(Token::AccentAlt),
            ring: Tint::of(Token::AccentAlt),
            reach: 1.0,
            land: false,
            pins: Vec::new(),
            thickness: 1.0,
            grid: true,
            daylight: true,
            dot: true,
        }
    }
}

impl Map {
    /// How far the dot's signal is at `now`, in [`STEPS`] of its way.
    pub(in crate::element) fn signal(&self, now: Duration) -> u8 {
        ((now.as_millis() % SIGNAL.as_millis()) * STEPS / SIGNAL.as_millis()) as u8
    }

    /// What never changes: the grid and the coast.
    pub(in crate::element) fn still(&self, rect: Px, frame: &Frame<'_>, pixmap: &mut Pixmap) {
        let Some(area) = fit(rect) else {
            return;
        };
        let color = frame.theme.color(self.color);
        let thin = frame.scale.max(1.0);
        if self.land {
            let mut shade = PathBuilder::new();
            for ring in land() {
                for (n, (lat, lon)) in ring.iter().enumerate() {
                    let (x, y) = spot(area, *lat, *lon);
                    if n == 0 {
                        shade.move_to(x, y);
                    } else {
                        shade.line_to(x, y);
                    }
                }
                shade.close();
            }
            // A sea inside a land is a ring inside its ring.
            if let Some(shade) = shade.finish() {
                let paint = solid(faded(color, 0.14));
                pixmap.fill_path(
                    &shade,
                    &paint,
                    FillRule::EvenOdd,
                    Transform::identity(),
                    None,
                );
            }
        }
        if self.grid {
            let mut grid = Trace::default();
            for lon in (-180..=180).step_by(GRID as usize) {
                let (x, _) = spot(area, 0.0, lon as f32);
                grid.move_to(x, area.y);
                grid.line_to(x, area.y + area.h);
            }
            for lat in (-90..=90).step_by(GRID as usize) {
                let (_, y) = spot(area, lat as f32, 0.0);
                grid.move_to(area.x, y);
                grid.line_to(area.x + area.w, y);
            }
            lines::stroke(pixmap, &grid, thin, faded(color, 0.16));
        }
        let mut coast = Trace::default();
        for line in COAST {
            for (n, [lon, lat]) in line.iter().enumerate() {
                let (x, y) = spot(area, f32::from(*lat) / 10.0, f32::from(*lon) / 10.0);
                if n == 0 {
                    coast.move_to(x, y);
                } else {
                    coast.line_to(x, y);
                }
            }
        }
        let thickness = (self.thickness * frame.scale).max(1.0);
        lines::stroke(pixmap, &coast, thickness, faded(color, 0.9));
    }

    /// The day at `minute` (minutes since 1970 UTC) and the dot at `at`
    /// (its latitude and longitude), its signal `signal` of [`STEPS`] on
    /// its way, or still.
    pub(in crate::element) fn paint(
        &self,
        minute: Option<i64>,
        at: Option<(f32, f32)>,
        signal: Option<u8>,
        rect: Px,
        frame: &Frame<'_>,
        pixmap: &mut Pixmap,
    ) {
        let Some(area) = fit(rect) else {
            return;
        };
        let thin = frame.scale.max(1.0);
        if let Some(minute) = minute.filter(|_| self.daylight) {
            self.day(sun(minute), area, thin, frame, pixmap);
        }
        let thickness = (self.thickness * frame.scale).max(1.0);
        // No two places send their rings out at the same moment.
        for (n, pin) in self.pins.iter().enumerate() {
            let signal =
                signal.map(|part| ((u32::from(part) + n as u32 * 13) % STEPS as u32) as u8);
            mark(pin, signal, area, thickness, frame.theme, pixmap);
        }
        if let Some(at) = at.filter(|_| self.dot) {
            let own = Pin {
                at,
                dot: self.light,
                ring: self.ring,
                reach: self.reach,
            };
            mark(&own, signal, area, thickness, frame.theme, pixmap);
        }
    }

    /// The half of the world the sun at `sun` shines on, lit faintly,
    /// and the line between it and the night.
    fn day(&self, sun: (f64, f64), area: Px, thin: f32, frame: &Frame<'_>, pixmap: &mut Pixmap) {
        let color = frame.theme.color(self.color);
        // A point every two pixels is as smooth as the line can be.
        let pieces = ((area.w / 2.0) as usize).clamp(24, 720);
        let mut line = Trace::default();
        let mut lit = PathBuilder::new();
        // The pole that has the day is the lit half's other side.
        let pole = if sun.0 >= 0.0 {
            area.y
        } else {
            area.y + area.h
        };
        lit.move_to(area.x, pole);
        for n in 0..=pieces {
            let lon = -180.0 + 360.0 * n as f64 / pieces as f64;
            let (x, y) = spot(area, dusk(sun, lon) as f32, lon as f32);
            lit.line_to(x, y);
            if n == 0 {
                line.move_to(x, y);
            } else {
                line.line_to(x, y);
            }
        }
        lit.line_to(area.x + area.w, pole);
        lit.close();
        if let Some(lit) = lit.finish() {
            let paint = solid(faded(color, 0.1));
            pixmap.fill_path(&lit, &paint, FillRule::Winding, Transform::identity(), None);
        }
        lines::stroke(pixmap, &line, thin, faded(color, 0.45));
    }
}

/// The dot of `pin` and its rings, `signal` of [`STEPS`] on their way, or
/// one standing half-way. Nothing of it is drawn outside `area`.
fn mark(
    pin: &Pin,
    signal: Option<u8>,
    area: Px,
    thickness: f32,
    theme: &Theme,
    pixmap: &mut Pixmap,
) {
    let (x, y) = spot(area, pin.at.0, pin.at.1);
    let (rings, along) = match signal {
        Some(part) => (RINGS, f32::from(part) / STEPS as f32),
        None => (1, 0.5),
    };
    let whole = pin.ring.color(theme);
    for n in 0..rings {
        let gone = (along + n as f32 / RINGS as f32) % 1.0;
        let radius = thickness * DOT + gone * REACH * pin.reach * area.h;
        let mut ring = Trace::default();
        let mut drawing = false;
        for t in 0..=40 {
            let (sin, cos) = (t as f32 / 40.0 * std::f32::consts::TAU).sin_cos();
            let p = (x + cos * radius, y + sin * radius);
            let inside = within(area, p);
            match (inside, drawing) {
                (true, true) => ring.line_to(p.0, p.1),
                (true, false) => ring.move_to(p.0, p.1),
                (false, _) => {}
            }
            drawing = inside;
        }
        lines::stroke(pixmap, &ring, thickness, faded(whole, 1.0 - gone));
    }
    if let Some(dot) =
        PathBuilder::from_circle(x, y, thickness * DOT).filter(|_| within(area, (x, y)))
    {
        // Bright as each ring leaves it.
        let part = signal.map_or(1.0, |_| 1.0 - 0.6 * (along * RINGS as f32 % 1.0));
        let paint = solid(faded(pin.dot.color(theme), part));
        pixmap.fill_path(&dot, &paint, FillRule::Winding, Transform::identity(), None);
    }
}

/// The land as rings of latitudes and longitudes: the coast's closed
/// lines, and its open ones joined end to end and closed along the edge
/// of the map, by way of the pole where they end on both sides of it.
fn land() -> &'static [Vec<(f32, f32)>] {
    static LAND: OnceLock<Vec<Vec<(f32, f32)>>> = OnceLock::new();
    LAND.get_or_init(|| {
        type Line = Vec<[i16; 2]>;
        let (mut rings, mut open): (Vec<Line>, Vec<Line>) = COAST
            .iter()
            .map(|line| line.to_vec())
            .partition(|line| line.first() == line.last());
        while let Some(mut chain) = open.pop() {
            // From its end, then from its beginning.
            for _ in 0..2 {
                while let Some(n) = open
                    .iter()
                    .position(|line| line.first() == chain.last() || line.last() == chain.last())
                {
                    let mut next = open.swap_remove(n);
                    if next.last() == chain.last() {
                        next.reverse();
                    }
                    chain.extend(next.into_iter().skip(1));
                }
                chain.reverse();
            }
            if let (Some(&[from, lat]), Some(&[to, _])) = (chain.first(), chain.last())
                && from != to
            {
                let pole = if lat < 0 { -900 } else { 900 };
                chain.extend([[to, pole], [from, pole]]);
            }
            rings.push(chain);
        }
        let degrees = |[lon, lat]: [i16; 2]| (f32::from(lat) / 10.0, f32::from(lon) / 10.0);
        rings
            .into_iter()
            .map(|ring| ring.into_iter().map(degrees).collect())
            .collect()
    })
}

fn faded(mut color: Color, part: f32) -> Color {
    color.set_alpha(color.alpha() * part);
    color
}

fn within(area: Px, p: (f32, f32)) -> bool {
    p.0 >= area.x && p.0 <= area.x + area.w && p.1 >= area.y && p.1 <= area.y + area.h
}

/// The map's own area in `rect`: as large as fits at two to one, on whole
/// pixels, in the middle. `None` with no room for one.
fn fit(rect: Px) -> Option<Px> {
    let h = rect.h.min(rect.w / 2.0).floor();
    let w = h * 2.0;
    (h >= 8.0).then(|| Px {
        x: (rect.x + (rect.w - w) / 2.0).round(),
        y: (rect.y + (rect.h - h) / 2.0).round(),
        w,
        h,
    })
}

/// Where the place at `lat` and `lon` degrees is on the map in `area`.
fn spot(area: Px, lat: f32, lon: f32) -> (f32, f32) {
    (
        area.x + (lon + 180.0) / 360.0 * area.w,
        area.y + (90.0 - lat) / 180.0 * area.h,
    )
}

/// Where on the earth the sun is overhead at `minute` (minutes since
/// 1970 UTC): its latitude and longitude in degrees, to about a
/// hundredth of one (the Astronomical Almanac's low-precision formulas).
pub fn sun(minute: i64) -> (f64, f64) {
    // Days since noon on 1 January 2000.
    let d = minute as f64 / 1440.0 - 10_957.5;
    let g = (357.529 + 0.985_600_28 * d).to_radians();
    let q = 280.459 + 0.985_647_36 * d;
    let l = (q + 1.915 * g.sin() + 0.020 * (2.0 * g).sin()).to_radians();
    let e = (23.439 - 0.000_000_36 * d).to_radians();
    let lat = (e.sin() * l.sin()).asin().to_degrees();
    let ascension = (e.cos() * l.sin()).atan2(l.cos()).to_degrees();
    // Greenwich's star time: the sun is overhead where that is its own.
    let greenwich = 280.460_618_37 + 360.985_647_366_29 * d;
    let lon = (ascension - greenwich + 180.0).rem_euclid(360.0) - 180.0;
    (lat, lon)
}

/// The latitude at which the sun at `sun` rises or sets on the meridian
/// `lon`: the line between the day and the night.
pub fn dusk(sun: (f64, f64), lon: f64) -> f64 {
    // At an equinox the line stands upright; a sliver off it divides.
    let lat = if sun.0.abs() < 0.01 {
        0.01_f64.copysign(sun.0)
    } else {
        sun.0
    };
    let hour = (lon - sun.1).to_radians();
    (-hour.cos() / lat.to_radians().tan()).atan().to_degrees()
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Px = Px {
        x: 10.0,
        y: 20.0,
        w: 360.0,
        h: 180.0,
    };

    /// Minutes since 1970 of a moment in 2026 UTC.
    fn minute(month: i64, day: i64, hour: i64, min: i64) -> i64 {
        // 1 January 2026 is 20,454 days after 1 January 1970.
        let before = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
        (20_454 + before[month as usize - 1] + day - 1) * 1440 + hour * 60 + min
    }

    #[test]
    fn a_place_lands_on_its_pixel() {
        assert_eq!(spot(AREA, 0.0, 0.0), (190.0, 110.0));
        assert_eq!(spot(AREA, 90.0, -180.0), (10.0, 20.0));
        assert_eq!(spot(AREA, -90.0, 180.0), (370.0, 200.0));
        // Kuala Lumpur, a degree a pixel.
        let (x, y) = spot(AREA, 3.15, 101.7);
        assert!((x - 291.7).abs() < 0.01 && (y - 106.85).abs() < 0.01);
    }

    #[test]
    fn the_map_is_two_to_one_in_the_middle_of_its_room() {
        let wide = Px {
            x: 0.0,
            y: 0.0,
            w: 500.0,
            h: 100.0,
        };
        let map = fit(wide).expect("room");
        assert_eq!((map.x, map.y, map.w, map.h), (150.0, 0.0, 200.0, 100.0));
        let tall = Px { h: 400.0, ..wide };
        let map = fit(tall).expect("room");
        assert_eq!((map.x, map.y, map.w, map.h), (0.0, 75.0, 500.0, 250.0));
        assert!(fit(Px { h: 6.0, ..wide }).is_none());
    }

    #[test]
    fn the_sun_is_over_the_equator_at_an_equinox_and_a_tropic_at_a_solstice() {
        // 20 March 2026, 14:46 UTC.
        let (lat, _) = sun(minute(3, 20, 14, 46));
        assert!(lat.abs() < 0.05, "{lat}");
        // 21 June 2026, 08:24 UTC and 21 December 2026, 20:50 UTC.
        let (lat, _) = sun(minute(6, 21, 8, 24));
        assert!((lat - 23.44).abs() < 0.05, "{lat}");
        let (lat, _) = sun(minute(12, 21, 20, 50));
        assert!((lat + 23.44).abs() < 0.05, "{lat}");
    }

    #[test]
    fn the_sun_is_over_greenwich_at_its_noon() {
        // In mid April and at the start of September the sundial and
        // the clock agree; in early November the sun is 16 minutes early.
        let (_, lon) = sun(minute(4, 15, 12, 0));
        assert!(lon.abs() < 0.3, "{lon}");
        let (_, lon) = sun(minute(11, 3, 12, 0));
        assert!((lon + 4.1).abs() < 0.3, "{lon}");
        // Six hours on it is a quarter of the way round, to the west.
        let (_, lon) = sun(minute(4, 15, 18, 0));
        assert!((lon + 90.0).abs() < 0.3, "{lon}");
    }

    #[test]
    fn the_line_of_dusk_stands_upright_at_an_equinox_and_leans_at_a_solstice() {
        // At an equinox: at the poles all round, but a quarter of the
        // way round from the sun, where it crosses.
        let equinox = (0.0, 30.0);
        assert!(dusk(equinox, 30.0).abs() > 89.0);
        assert!(dusk(equinox, 100.0).abs() > 89.0);
        assert!(dusk(equinox, 119.0).abs() > 80.0);
        // At the June solstice: the day reaches 23.44° past the north
        // pole at midnight's meridian, and stops as far short of the
        // south pole at noon's.
        let june = (23.44, 0.0);
        assert!((dusk(june, 0.0) + 66.56).abs() < 0.01);
        assert!((dusk(june, 180.0) - 66.56).abs() < 0.01);
        assert!(dusk(june, 90.0).abs() < 0.01);
        // In December it is the other way up.
        assert!((dusk((-23.44, 0.0), 0.0) - 66.56).abs() < 0.01);
    }

    /// Whether the place is on the land, as the shade is filled.
    fn is_land(lat: f32, lon: f32) -> bool {
        let mut crossed = 0;
        for ring in land() {
            let closed = ring.iter().zip(ring.iter().cycle().skip(1));
            for (&(a_lat, a_lon), &(b_lat, b_lon)) in closed {
                if (a_lat > lat) != (b_lat > lat) {
                    let at = a_lon + (lat - a_lat) / (b_lat - a_lat) * (b_lon - a_lon);
                    crossed += usize::from(at > lon);
                }
            }
        }
        crossed % 2 == 1
    }

    #[test]
    fn the_land_is_the_coasts_inside_and_a_sea_within_it_is_not() {
        // The Americas, Europe with Asia and Africa, Antarctica and the
        // end of Siberia beyond the date line are each joined to one.
        let open = COAST.iter().filter(|l| l.first() != l.last()).count();
        assert_eq!(open, 8);
        assert_eq!(land().len(), COAST.len() - open + 4);
        for (name, lat, lon, land) in [
            ("Kuala Lumpur", 3.15, 101.7, true),
            ("Brazil", -10.0, -55.0, true),
            ("Kansas", 38.5, -98.0, true),
            ("Sahara", 23.0, 10.0, true),
            ("Siberia", 62.0, 100.0, true),
            ("Chukotka", 67.0, -178.0, true),
            ("Australia", -25.0, 134.0, true),
            ("the South Pole", -88.0, 0.0, true),
            ("the Pacific", 0.0, -140.0, false),
            ("the Atlantic", 30.0, -40.0, false),
            ("the Indian Ocean", -30.0, 80.0, false),
            ("the Caspian Sea", 41.5, 51.0, false),
            ("the Arctic Ocean", 88.0, 0.0, false),
        ] {
            assert_eq!(is_land(lat, lon), land, "{name}");
        }
    }

    #[test]
    fn a_ring_takes_a_whole_number_of_steps() {
        let map = Map::default();
        assert_eq!(map.signal(Duration::ZERO), 0);
        assert_eq!(map.signal(Duration::from_millis(1200)), 48);
        assert_eq!(map.signal(Duration::from_millis(2399)), 95);
        assert_eq!(map.signal(SIGNAL), 0);
    }
}
