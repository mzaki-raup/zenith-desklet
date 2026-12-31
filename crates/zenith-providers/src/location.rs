//! Where the user is, when a service is asked (docs/specs/location.md):
//! the search for a place by its name, and the place of the PC's public
//! address. Both go through the fetcher, block their caller, and check
//! every field of what comes back.

use serde_json::Value;
use zenith_core::config::Place;
use zenith_core::ipc::{PLACES_MAX, PlaceFound};

use crate::net::{Cancel, Net, NetError, Request};

/// The search's name as a service, and in `fetch.log`.
pub const SEARCH: &str = "places";
/// Location by IP address, as a service and in `fetch.log`.
pub const BY_IP: &str = "location";

/// Open-Meteo's geocoding (DESIGN §7).
const SEARCH_URL: &str = "https://geocoding-api.open-meteo.com/v1/search";
/// GeoJS (ADR-057).
const BY_IP_URL: &str = "https://get.geojs.io/v1/ip/geo.json";

/// The fewest characters a search is made with: the service answers
/// nothing for fewer.
pub const QUERY_MIN: usize = 2;

/// The places called `query`, the likeliest first; never an empty list.
/// The error is a sentence for the page.
pub fn search(net: &Net, query: &str, cancel: &Cancel) -> Result<Vec<PlaceFound>, String> {
    search_at(net, SEARCH_URL, query, cancel)
}

fn search_at(
    net: &Net,
    base: &str,
    query: &str,
    cancel: &Cancel,
) -> Result<Vec<PlaceFound>, String> {
    let query = query.trim();
    if query.chars().count() < QUERY_MIN {
        return Err("type two letters or more".to_owned());
    }
    let url = format!(
        "{base}?name={}&count={PLACES_MAX}&language=en&format=json",
        encoded(query)
    );
    parse_search(&body(net, SEARCH, &url, cancel)?)
}

/// Where the PC's public address is, as the service places it.
pub fn by_ip(net: &Net, cancel: &Cancel) -> Result<Place, String> {
    by_ip_at(net, BY_IP_URL, cancel)
}

fn by_ip_at(net: &Net, url: &str, cancel: &Cancel) -> Result<Place, String> {
    parse_by_ip(&body(net, BY_IP, url, cancel)?)
}

/// The body of a 2xx answer.
fn body(net: &Net, who: &'static str, url: &str, cancel: &Cancel) -> Result<Vec<u8>, String> {
    let answer = net
        .get(&Request::new(who, url), cancel)
        .map_err(|e: NetError| e.to_string())?;
    if !(200..300).contains(&answer.status) {
        return Err(format!("the service answered {}", answer.status));
    }
    Ok(answer.body)
}

/// `text` as a query value: everything but letters, digits and `-_.~` as
/// `%XX` of its UTF-8.
fn encoded(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

const UNREADABLE: &str = "the answer could not be read";

/// What a search answered. A result without a name, or with coordinates
/// that are no place on the earth, is left out.
fn parse_search(body: &[u8]) -> Result<Vec<PlaceFound>, String> {
    let answer: Value = serde_json::from_slice(body).map_err(|_| UNREADABLE.to_owned())?;
    let answer = answer.as_object().ok_or(UNREADABLE)?;
    // Nothing found comes without the key.
    let results = match answer.get("results") {
        None => &Vec::new(),
        Some(results) => results.as_array().ok_or(UNREADABLE)?,
    };
    let found: Vec<PlaceFound> = results
        .iter()
        .filter_map(|result| {
            let text = |key: &str| result.get(key).and_then(Value::as_str).unwrap_or_default();
            let number = |key: &str| result.get(key).and_then(Value::as_f64);
            let name = text("name").trim();
            if name.is_empty() {
                return None;
            }
            let place = Place::new(name, number("latitude")?, number("longitude")?)?;
            let region = [text("admin1"), text("country")]
                .into_iter()
                .filter(|part| !part.is_empty() && *part != name)
                .collect::<Vec<_>>()
                .join(", ");
            Some(PlaceFound { place, region })
        })
        .take(PLACES_MAX)
        .collect();
    if found.is_empty() {
        return Err("nothing was found".to_owned());
    }
    Ok(found)
}

/// What GeoJS answered: its coordinates are text, "for historic reasons",
/// and `nil` when it does not know.
fn parse_by_ip(body: &[u8]) -> Result<Place, String> {
    let answer: Value = serde_json::from_slice(body).map_err(|_| UNREADABLE.to_owned())?;
    let number = |key: &str| match answer.get(key)? {
        Value::String(text) => text.trim().parse::<f64>().ok(),
        other => other.as_f64(),
    };
    let name = answer
        .get("city")
        .and_then(Value::as_str)
        .unwrap_or_default();
    number("latitude")
        .zip(number("longitude"))
        .and_then(|(lat, lon)| Place::new(name, lat, lon))
        .ok_or_else(|| "the service did not say where this is".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::net::testing::{reply, server, test_net};

    /// Open-Meteo's answer for "Kuala Lumpur", cut to two results and with
    /// two that must be left out.
    const SEARCH_ANSWER: &str = r#"{"results":[
        {"id":1735161,"name":"Kuala Lumpur","latitude":3.1412,"longitude":101.68653,
         "elevation":56.0,"feature_code":"PPLC","country_code":"MY","timezone":"Asia/Kuala_Lumpur",
         "population":1453975,"country":"Malaysia","admin1":"Kuala Lumpur"},
        {"id":1,"name":"Kuala Lumpur","latitude":3.0,"longitude":101.5,"country":"Malaysia","admin1":"Selangor"},
        {"id":2,"latitude":3.0,"longitude":101.5},
        {"id":3,"name":"Nowhere","latitude":93.0,"longitude":101.5},
        {"id":4,"name":"Lonely","latitude":"3.0","longitude":101.5}
    ],"generationtime_ms":0.5}"#;

    #[test]
    fn a_search_gives_each_usable_place_with_its_region() {
        let found = parse_search(SEARCH_ANSWER.as_bytes()).unwrap();
        let shown: Vec<_> = found
            .iter()
            .map(|one| (one.place.name.as_str(), one.region.as_str(), one.place.lat))
            .collect();
        assert_eq!(
            shown,
            [
                ("Kuala Lumpur", "Malaysia", 3.1412),
                ("Kuala Lumpur", "Selangor, Malaysia", 3.0)
            ]
        );
    }

    #[test]
    fn a_search_with_nothing_usable_says_so() {
        for (body, says) in [
            (r#"{"generationtime_ms":0.2}"#, "nothing was found"),
            (r#"{"results":[]}"#, "nothing was found"),
            (r#"{"results":[{"name":"X"}]}"#, "nothing was found"),
            (r#"{"results":"no"}"#, UNREADABLE),
            ("[1]", UNREADABLE),
            ("<html>", UNREADABLE),
        ] {
            assert_eq!(
                parse_search(body.as_bytes()),
                Err(says.to_owned()),
                "{body}"
            );
        }
    }

    #[test]
    fn at_most_ten_places_are_taken() {
        let one = r#"{"name":"A","latitude":1.0,"longitude":2.0}"#;
        let body = format!(r#"{{"results":[{}]}}"#, vec![one; 30].join(","));
        assert_eq!(parse_search(body.as_bytes()).unwrap().len(), PLACES_MAX);
    }

    #[test]
    fn the_place_of_an_address_is_read_from_text_or_numbers() {
        let geojs = r#"{"organization_name":"X","accuracy":50,"asn":1,"timezone":"Asia/Kuala_Lumpur",
            "longitude":"101.6865","country_code3":"MYS","ip":"203.0.113.7","city":"Kuala Lumpur",
            "country":"Malaysia","latitude":"3.1412","country_code":"MY"}"#;
        let place = parse_by_ip(geojs.as_bytes()).unwrap();
        assert_eq!(
            (place.name.as_str(), place.lat, place.lon),
            ("Kuala Lumpur", 3.1412, 101.6865)
        );
        let place = parse_by_ip(br#"{"latitude":-33.5,"longitude":151}"#).unwrap();
        assert_eq!(
            (place.name.as_str(), place.lat, place.lon),
            ("", -33.5, 151.0)
        );
        for body in [
            r#"{"latitude":"nil","longitude":"nil"}"#,
            r#"{"latitude":"3.1"}"#,
            r#"{"latitude":"300","longitude":"10"}"#,
            "{}",
        ] {
            assert_eq!(
                parse_by_ip(body.as_bytes()),
                Err("the service did not say where this is".to_owned()),
                "{body}"
            );
        }
        assert_eq!(parse_by_ip(b"nope"), Err(UNREADABLE.to_owned()));
    }

    #[test]
    fn a_search_sends_the_words_encoded_and_asks_for_ten() {
        let (address, requests) = server(|s, _| reply(s, "200 OK", "", SEARCH_ANSWER.as_bytes()));
        let net = test_net();
        let base = format!("{address}/v1/search");
        let found = search_at(&net, &base, "  Kota Bharu & é ", &Cancel::new()).unwrap();
        assert_eq!(found.len(), 2);
        let request = requests.recv().unwrap();
        assert!(
            request.starts_with(
                "GET /v1/search?name=Kota%20Bharu%20%26%20%C3%A9&count=10&language=en&format=json "
            ),
            "{request}"
        );
        assert_eq!(net.asked()[0].who, SEARCH);
    }

    #[test]
    fn too_few_letters_a_bad_status_and_a_switch_ask_nothing_or_say_why() {
        let (address, requests) = server(|s, _| reply(s, "500 Oops", "", b"{}"));
        let net = test_net();
        assert_eq!(
            search_at(&net, &address, " k ", &Cancel::new()),
            Err("type two letters or more".to_owned())
        );
        assert!(requests.try_recv().is_err());
        assert_eq!(
            by_ip_at(&net, &address, &Cancel::new()),
            Err("the service answered 500".to_owned())
        );
        net.set_off(&[BY_IP.to_owned()]);
        assert_eq!(
            by_ip_at(&net, &address, &Cancel::new()),
            Err("the service is switched off in Data & Privacy".to_owned())
        );
        net.set_allowed(false);
        assert_eq!(
            search_at(&net, &address, "Ipoh", &Cancel::new()),
            Err("the network is switched off".to_owned())
        );
    }
}
