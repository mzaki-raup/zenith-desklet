//! JAKIM's prayer-time zones, and which one a place is in
//! (docs/specs/prayer-times.md §3).
//!
//! The list is JAKIM's own, read from its e-Solat page; where each zone's
//! towns are is from GeoNames (CC BY 4.0). Both files came from the
//! owner's OmniToaster, whose `data/README.md` says how they were made.

use std::sync::OnceLock;

const ZONES: &str = include_str!("../prayer_data/jakim_zones.csv");
const POINTS: &str = include_str!("../prayer_data/jakim_zone_points.csv");

/// A place further than this from every town of every zone is not in
/// Malaysia.
pub const FURTHEST_KM: f64 = 120.0;

/// One of JAKIM's zones.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Zone {
    /// `SGR01`.
    pub code: String,
    pub state: String,
    /// The districts and towns it covers.
    pub areas: String,
}

/// A town of a zone.
#[derive(Clone, Debug, PartialEq)]
pub struct Point {
    pub code: String,
    pub latitude: f64,
    pub longitude: f64,
}

/// The fields of a line, a field with a comma in it in quotes.
fn fields(line: &str) -> Vec<String> {
    let (mut all, mut field, mut quoted) = (Vec::new(), String::new(), false);
    for c in line.chars() {
        match c {
            '"' => quoted = !quoted,
            ',' if !quoted => all.push(std::mem::take(&mut field)),
            c => field.push(c),
        }
    }
    all.push(field);
    all
}

/// Every zone, in JAKIM's order.
pub fn all() -> &'static [Zone] {
    static ALL: OnceLock<Vec<Zone>> = OnceLock::new();
    ALL.get_or_init(|| {
        let rows = ZONES.lines().skip(1).map(fields);
        // code, state_ms, state_en, areas_ms, areas_en.
        rows.filter(|row| row.len() == 5)
            .map(|mut row| Zone {
                areas: row.swap_remove(4),
                state: row.swap_remove(2),
                code: row.swap_remove(0),
            })
            .collect()
    })
}

fn points() -> &'static [Point] {
    static ALL: OnceLock<Vec<Point>> = OnceLock::new();
    ALL.get_or_init(|| {
        let rows = POINTS.lines().skip(1).map(fields);
        // code, place, latitude, longitude, geonameid.
        rows.filter_map(|row| {
            Some(Point {
                code: row.first()?.clone(),
                latitude: row.get(2)?.parse().ok()?,
                longitude: row.get(3)?.parse().ok()?,
            })
        })
        .collect()
    })
}

/// The zone with this code, in capitals or not.
pub fn zone(code: &str) -> Option<&'static Zone> {
    all()
        .iter()
        .find(|zone| zone.code.eq_ignore_ascii_case(code))
}

/// Where a zone's times are worked out for when JAKIM's cannot be had:
/// its first town. One zone has none that could be placed.
pub fn reference(code: &str) -> Option<(f64, f64)> {
    let found = points()
        .iter()
        .find(|point| point.code.eq_ignore_ascii_case(code));
    found.map(|point| (point.latitude, point.longitude))
}

/// Kilometres between two places on the globe.
fn apart(from: (f64, f64), to: (f64, f64)) -> f64 {
    let (lat1, lat2) = (from.0.to_radians(), to.0.to_radians());
    let (d_lat, d_lon) = (lat2 - lat1, (to.1 - from.1).to_radians());
    let h = (d_lat / 2.0).sin().powi(2) + lat1.cos() * lat2.cos() * (d_lon / 2.0).sin().powi(2);
    2.0 * 6371.0 * h.sqrt().asin()
}

/// The zone whose town is nearest to a place, if the place is in
/// Malaysia. Near a border it can be the neighbour's, so the widget
/// always says which zone it shows.
pub fn at(latitude: f64, longitude: f64) -> Option<&'static Zone> {
    let here = (latitude, longitude);
    let km = |point: &Point| apart(here, (point.latitude, point.longitude));
    let nearest = points().iter().min_by(|a, b| km(a).total_cmp(&km(b)))?;
    (km(nearest) <= FURTHEST_KM).then(|| zone(&nearest.code))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_jakims_sixty_zones_each_with_a_state_and_its_areas() {
        let zones = all();
        assert_eq!(zones.len(), 60);
        assert_eq!(zones[0].code, "JHR01");
        let selangor = zone("sgr01").unwrap();
        assert_eq!(selangor.state, "Selangor");
        assert!(selangor.areas.contains("Shah Alam"), "{}", selangor.areas);
        assert_eq!(zone("WLY01").unwrap().areas, "Kuala Lumpur, Putrajaya");
        assert_eq!(zone("XXX99"), None);
        for zone in zones {
            assert!(zone.code.len() == 5 && !zone.state.is_empty() && !zone.areas.is_empty());
        }
        // Every town belongs to a zone, and every zone but one has a town.
        assert!(points().len() > 200);
        assert!(points().iter().all(|point| zone(&point.code).is_some()));
        let without: Vec<&str> = zones
            .iter()
            .filter(|zone| reference(&zone.code).is_none())
            .map(|zone| zone.code.as_str())
            .collect();
        assert_eq!(without, ["SWK09"]);
    }

    #[test]
    fn a_place_is_in_the_zone_of_its_nearest_town_or_not_in_malaysia() {
        let code = |lat, lon| at(lat, lon).map(|zone| zone.code.as_str());
        assert_eq!(code(3.139, 101.687), Some("WLY01"));
        assert_eq!(code(1.4655, 103.7578), Some("JHR02"));
        assert_eq!(code(5.98, 116.07), Some("SBH07"));
        assert_eq!(code(5.2831, 115.2308), Some("WLY02"));
        // Jakarta, Bangkok, London.
        assert_eq!(code(-6.2, 106.8), None);
        assert_eq!(code(13.75, 100.5), None);
        assert_eq!(code(51.5, -0.13), None);
        assert!((apart((0.0, 0.0), (0.0, 1.0)) - 111.19).abs() < 0.1);
    }
}
